//! Owns: a picture part prepared for a vision model, as Python reads it (round 71, P5):
//! `ooxml_core.Prepared`, its `Image`s, `GridTile`s and `Tile`s, and `PreparedTiles`, the
//! tiles made as the decode reaches them -- one set of handles for every format's reader
//! (`ooxml_prepare`'s records, converted). A format's reader gives [`prepare`] a
//! [`PictureSource`]: how its part is read again, and how a read error is raised.
//!
//! Every call is made with the interpreter released (`py.detach`); a tile iterator's place is
//! behind a mutex taken only while released, so the handles can be shared by threads of a
//! free-threaded interpreter, and many pictures prepared at once (memory adds up per call).
//!
//! Must not: prepare anything itself (`ooxml_prepare` does), keep a pool, or call back into
//! Python.

use ooxml_prepare::{GridTile, Image, Options, PrepareError, Region, Reopen, Tile, Tiles};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use std::io::{self, Read};
use std::sync::{Arc, Mutex, PoisonError};

/// The bytes read to tell a metafile, which needs the Office font tables, from a picture.
const SNIFF: u64 = 64;

/// A picture part as a format's reader reads it: opened afresh for each pass (a progressive
/// JPEG's tiles take several).
pub(crate) trait PictureSource: Send + Sync {
    /// A fresh reader of the part, from its start.
    ///
    /// # Errors
    /// The package's.
    fn open(&self) -> io::Result<Box<dyn Read + Send>>;

    /// A read error, raised as the format's reader raises it.
    fn read_error(&self, py: Python<'_>, error: io::Error) -> PyErr;
}

/// A picture source as the decoders read it: opened afresh for each pass (once for most
/// pictures; once a pass for a progressive JPEG).
pub(crate) struct Reopener(Arc<dyn PictureSource>);

impl Reopen for Reopener {
    type Reader = Box<dyn Read + Send>;

    fn open(&mut self) -> io::Result<Box<dyn Read + Send>> {
        self.0.open()
    }
}

/// Box tuples as Python gives them: `(x, y, width, height)` in source pixels.
type BoxTuple = (u32, u32, u32, u32);

fn region(r: Region) -> BoxTuple {
    (r.x, r.y, r.width, r.height)
}

fn prepare_error(py: Python<'_>, source: &dyn PictureSource, error: PrepareError) -> PyErr {
    match error {
        PrepareError::Read(error) => source.read_error(py, error),
        other => PyValueError::new_err(other.to_string()),
    }
}

/// An image made (`ooxml_core.Image`): its format (`jpeg` or `png`), its bytes, its pixels across and
/// down, the source pixels it shows (`box`, `(x, y, width, height)`) and its scale (its pixels
/// to the source's).
#[pyclass(frozen, name = "Image", module = "ooxml_core", get_all)]
pub struct PyImage {
    format: &'static str,
    data: Py<PyBytes>,
    pixels: (u32, u32),
    #[pyo3(name = "box")]
    region: BoxTuple,
    scale: f64,
}

#[pymethods]
impl PyImage {
    fn __repr__(&self, py: Python<'_>) -> String {
        format!(
            "Image(format={:?}, pixels={:?}, box={:?}, scale={}, {} bytes)",
            self.format,
            self.pixels,
            self.region,
            self.scale,
            self.data.bind(py).as_bytes().len()
        )
    }
}

fn image(py: Python<'_>, image: Image) -> PyImage {
    PyImage {
        format: image.format,
        data: PyBytes::new(py, &image.data).unbind(),
        pixels: image.pixels,
        region: region(image.region),
        scale: image.scale,
    }
}

/// A tile planned (`ooxml_core.GridTile`): its row and column in the grid, the source pixels
/// it shows (`box`) and its detail (the share of its 8 x 8 blocks that are not flat, 0 to 1).
#[pyclass(frozen, name = "GridTile", module = "ooxml_core", get_all)]
pub struct PyGridTile {
    row: u32,
    col: u32,
    #[pyo3(name = "box")]
    region: BoxTuple,
    detail: f64,
}

#[pymethods]
impl PyGridTile {
    fn __repr__(&self) -> String {
        format!(
            "GridTile(row={}, col={}, box={:?}, detail={:.3})",
            self.row, self.col, self.region, self.detail
        )
    }
}

fn grid_tile(tile: &GridTile) -> PyGridTile {
    PyGridTile {
        row: tile.row,
        col: tile.col,
        region: region(tile.region),
        detail: tile.detail,
    }
}

/// A tile made (`ooxml_core.Tile`): its image, its detail, its row and column in the grid.
#[pyclass(frozen, name = "Tile", module = "ooxml_core", get_all)]
pub struct PyTile {
    image: Py<PyImage>,
    detail: f64,
    row: u32,
    col: u32,
}

#[pymethods]
impl PyTile {
    fn __repr__(&self) -> String {
        format!("Tile(row={}, col={}, detail={:.3})", self.row, self.col, self.detail)
    }
}

/// A picture prepared (`ooxml_core.Prepared`): its key, format and size, its overview, its
/// tiles planned (`grid`, at `tile_scale`; those below `min_detail` in `skipped`, not made),
/// and what a reader should know (`notes`). [`PyPrepared::tiles`] makes the tiles.
#[pyclass(frozen, name = "Prepared", module = "ooxml_core")]
pub struct PyPrepared {
    prepared: ooxml_prepare::Prepared,
    source: Arc<dyn PictureSource>,
    overview: Py<PyImage>,
}

#[pymethods]
impl PyPrepared {
    /// The SHA-256 digest of the part's bytes, as lower-case hex (the same key as the
    /// records' `sha256`).
    #[getter]
    fn sha256(&self) -> String {
        self.prepared.sha256.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Its format, lower-case (`png`, `jpeg`, `gif`, `webp`, `bmp`, `tiff`, `emf`, `wmf`, `svg`).
    #[getter]
    fn format(&self) -> String {
        self.prepared.format.name().to_ascii_lowercase()
    }

    /// Its size in pixels (a vector picture's at 96 to the inch).
    #[getter]
    fn source_pixels(&self) -> (u32, u32) {
        self.prepared.source_pixels
    }

    /// The overview, its long side at most `max_side`.
    #[getter]
    fn overview(&self, py: Python<'_>) -> Py<PyImage> {
        self.overview.clone_ref(py)
    }

    /// Every tile planned, row by row (empty where the picture gets none).
    #[getter]
    fn grid(&self) -> Vec<PyGridTile> {
        self.prepared.grid.iter().map(grid_tile).collect()
    }

    /// The tiles' pixels to the source's: 1, or 1/2^k where `max_tiles` needed k halvings.
    #[getter]
    fn tile_scale(&self) -> f64 {
        self.prepared.tile_scale
    }

    /// The tiles planned whose detail is below `min_detail`: not made.
    #[getter]
    fn skipped(&self) -> Vec<PyGridTile> {
        self.prepared.skipped.iter().map(grid_tile).collect()
    }

    /// What was done that a reader should know (reductions, tiles not made and why).
    #[getter]
    fn notes(&self) -> Vec<String> {
        self.prepared.notes.clone()
    }

    /// The tiles (those of `grid` not in `skipped`), each made as the decode reaches it: the
    /// part is read and decoded again for each call.
    fn tiles(&self, py: Python<'_>) -> PyResult<PyPreparedTiles> {
        let source = &self.source;
        let made = py.detach(|| self.prepared.tiles(Reopener(Arc::clone(source))));
        let tiles = made.map_err(|e| prepare_error(py, source.as_ref(), e))?;
        Ok(PyPreparedTiles {
            tiles: Mutex::new(Some(tiles)),
            source: Arc::clone(source),
        })
    }

    fn __repr__(&self) -> String {
        format!(
            "Prepared(format={:?}, source_pixels={:?}, grid={} tiles, skipped={}, tile_scale={})",
            self.format(),
            self.prepared.source_pixels,
            self.prepared.grid.len(),
            self.prepared.skipped.len(),
            self.prepared.tile_scale
        )
    }
}

/// A prepared picture's tiles, made as its decode reaches them (`ooxml_core.PreparedTiles`).
/// Threads may share it: each tile is handed out once.
#[pyclass(frozen, name = "PreparedTiles", module = "ooxml_core")]
pub struct PyPreparedTiles {
    tiles: Mutex<Option<Tiles<Reopener>>>,
    source: Arc<dyn PictureSource>,
}

#[pymethods]
impl PyPreparedTiles {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__(&self, py: Python<'_>) -> PyResult<Option<PyTile>> {
        let next = py.detach(|| {
            let mut held = self.tiles.lock().unwrap_or_else(PoisonError::into_inner);
            let next = held.as_mut()?.next();
            if !matches!(next, Some(Ok(_))) {
                *held = None;
            }
            next
        });
        match next {
            None => Ok(None),
            Some(Ok(Tile {
                image: made,
                detail,
                row,
                col,
            })) => Ok(Some(PyTile {
                image: Py::new(py, image(py, made))?,
                detail,
                row,
                col,
            })),
            Some(Err(error)) => Err(prepare_error(py, self.source.as_ref(), error)),
        }
    }
}

/// The picture `source` reads, prepared as `options` ask; a metafile drawn with the Office
/// font tables (the font bundle's, asked for only when the part is one).
///
/// # Errors
/// `ValueError` for a refusal (the options, a format not prepared, a picture over its budget)
/// and a picture that cannot be decoded; the source's read errors; the font bundle's.
pub(crate) fn prepare(py: Python<'_>, source: Arc<dyn PictureSource>, mut options: Options) -> PyResult<PyPrepared> {
    let head = py.detach(|| -> io::Result<Vec<u8>> {
        let mut head = Vec::new();
        source.open()?.take(SNIFF).read_to_end(&mut head)?;
        Ok(head)
    });
    let head = head.map_err(|e| source.read_error(py, e))?;
    if ooxml_metafile::is_metafile(&head) {
        options.metafile = Some(Arc::new(ooxml_metafile::Options::new(crate::host::office_tables(py)?)));
    }
    let prepared = py.detach(|| ooxml_prepare::prepare(Reopener(Arc::clone(&source)), &options));
    let mut prepared = prepared.map_err(|e| prepare_error(py, source.as_ref(), e))?;
    // The overview's bytes move to Python; the record keeps the rest.
    let overview = Image {
        data: std::mem::take(&mut prepared.overview.data),
        ..prepared.overview.clone()
    };
    Ok(PyPrepared {
        overview: Py::new(py, image(py, overview))?,
        prepared,
        source,
    })
}
