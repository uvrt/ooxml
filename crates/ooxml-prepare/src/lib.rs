//! A picture part prepared for a vision model (round 71, plan section 3; layer 2, over
//! ooxml-raster and ooxml-metafile): an overview whose long side is at most `max_side`, and,
//! for a picture the overview shrinks by more than `min_shrink`, tiles at source resolution
//! (or at the halvings that keep them within `max_tiles`), each with its detail measure.
//!
//! Two passes over the part's reader (ooxml-opc's `PartReader`, a `StreamedPackage`'s entry
//! reader, any [`Read`]): [`prepare`] reads it once for the overview, its SHA-256 and each
//! tile's detail; [`Prepared::tiles`] reads it again, from a fresh reader of the same part,
//! and makes the tiles as the rows reach them. A PNG is read row by row in both: nothing is
//! held but rows, the encoders' state and at most two bands of encoded tiles.
//!
//! Owns: the records ([`Prepared`], [`Image`], [`Tile`], [`GridTile`]), the options and their
//! refusals ([`Options`]), the overview's box means (ooxml-raster's
//! [`Blocks`](ooxml_raster::reduce::Blocks), exact means over an integer step).
//!
//! Formats: PNG streamed; a JPEG's overview through jpeg-decoder's scaled IDCT (tiles for a
//! JPEG come in a later release, and its record says so); an interlaced PNG, a progressive
//! JPEG, a GIF's first frame, a WebP and an uncompressed BMP decoded whole within
//! ooxml-raster's budgets; EMF, WMF and SVG drawn at the overview's size, no tiles. Output is
//! PNG (JPEG output comes in a later release).
//!
//! Must not: hold a streamed picture's pixels whole, cut anything silently (every reduction
//! and every tile not made is in [`Prepared::notes`] or [`Prepared::skipped`]), keep anything
//! after it returns, or call back into a caller.
#![forbid(unsafe_code)]

mod decode;
mod detail;
mod plan;
mod rows;
mod tiles;

pub use detail::{luma_over_white, BUSY_RANGE};
pub use plan::{Grid, Region, Span};
pub use tiles::Tiles;

use ooxml_raster::reduce::{premultiplied, Blocks};
use ooxml_raster::FontSet;
use rows::{PngOut, Source};
use sha2::Digest;
use std::io::Read;
use std::sync::Arc;

/// The bytes read before a picture's format is decided (and a JPEG's frame header looked for).
const HEAD: u64 = 256 * 1024;

/// A picture part's format, from its first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureFormat {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// GIF.
    Gif,
    /// WebP.
    Webp,
    /// BMP.
    Bmp,
    /// EMF.
    Emf,
    /// WMF.
    Wmf,
    /// SVG.
    Svg,
}

impl PictureFormat {
    /// Its name, as a note gives it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            PictureFormat::Png => "PNG",
            PictureFormat::Jpeg => "JPEG",
            PictureFormat::Gif => "GIF",
            PictureFormat::Webp => "WebP",
            PictureFormat::Bmp => "BMP",
            PictureFormat::Emf => "EMF",
            PictureFormat::Wmf => "WMF",
            PictureFormat::Svg => "SVG",
        }
    }
}

/// What went wrong.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PrepareError {
    /// Not prepared, and why; the message says what to send instead.
    #[error("{0}")]
    Refused(String),
    /// The reader failed.
    #[error("the picture could not be read: {0}")]
    Read(#[from] std::io::Error),
    /// The picture's bytes could not be decoded.
    #[error("the {format} picture could not be decoded: {message}")]
    Decode {
        /// Its format's name.
        format: &'static str,
        /// The decoder's words.
        message: String,
    },
    /// An image could not be written.
    #[error("the image could not be written: {0}")]
    Encode(String),
}

/// How a picture is prepared. `quality` is used from the release with JPEG output.
#[derive(Debug, Clone)]
pub struct Options {
    /// The overview's long side, at most (pixels).
    pub max_side: u32,
    /// A tile's side, at most (pixels).
    pub tile: u32,
    /// Tiles are made only where the overview shrinks the picture by more than this.
    pub min_shrink: f64,
    /// The pixels neighbouring tiles share.
    pub overlap: u32,
    /// The output formats allowed, by name (`"png"`, `"jpeg"`).
    pub formats: Vec<String>,
    /// JPEG output's quality (used from the release with JPEG output).
    pub quality: u8,
    /// The tiles at most; past it, tiles are made at the halvings that fit
    /// ([`Prepared::tile_scale`]).
    pub max_tiles: u32,
    /// Tiles whose detail is below it are not made, only listed ([`Prepared::skipped`]).
    pub min_detail: Option<f64>,
    /// How an EMF or WMF is drawn (the session's font tables); one is refused without it.
    pub metafile: Option<Arc<ooxml_metafile::Options>>,
    /// The faces an SVG's or metafile's text is drawn with (none by default).
    pub fonts: Option<Arc<FontSet>>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            max_side: 2048,
            tile: 1536,
            min_shrink: 2.0,
            overlap: 0,
            formats: vec!["jpeg".into(), "png".into()],
            quality: 85,
            max_tiles: 64,
            min_detail: None,
            metafile: None,
            fonts: None,
        }
    }
}

impl Options {
    /// Refused where they cannot be met; else the notes they give (JPEG output asked for).
    fn check(&self) -> Result<Vec<String>, PrepareError> {
        let refuse = |why: String| Err(PrepareError::Refused(why));
        if self.max_side == 0 || self.tile == 0 || self.max_tiles == 0 {
            return refuse(format!(
                "max_side ({}), tile ({}) and max_tiles ({}) must each be at least 1; the defaults are 2048, 1536 and 64",
                self.max_side, self.tile, self.max_tiles
            ));
        }
        if self.overlap >= self.tile {
            return refuse(format!(
                "overlap ({}) must be less than tile ({}); send an overlap below {}",
                self.overlap, self.tile, self.tile
            ));
        }
        if !self.min_shrink.is_finite() || self.min_shrink < 1.0 {
            return refuse(format!(
                "min_shrink ({}) must be a number of at least 1; the default is 2",
                self.min_shrink
            ));
        }
        if let Some(least) = self.min_detail.filter(|d| !(0.0..=1.0).contains(d)) {
            return refuse(format!(
                "min_detail ({least}) is a share of blocks: send a number from 0 to 1, or none"
            ));
        }
        let (mut png, mut jpeg) = (false, false);
        for name in &self.formats {
            match name.to_ascii_lowercase().as_str() {
                "png" => png = true,
                "jpeg" | "jpg" => jpeg = true,
                _ => return refuse(format!("formats names {name:?}; the formats are \"png\" and \"jpeg\"")),
            }
        }
        if !png {
            return refuse(
                "JPEG output comes in a later release, and formats does not allow PNG; send formats [\"png\"] (or [\"jpeg\", \"png\"])"
                    .into(),
            );
        }
        Ok(if jpeg {
            vec!["JPEG output comes in a later release; these images are PNG".into()]
        } else {
            Vec::new()
        })
    }
}

/// One image made: its format, its bytes, its size, the source pixels it shows and its scale.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// Its format's name (`"png"`).
    pub format: &'static str,
    /// Its bytes.
    pub data: Vec<u8>,
    /// Its pixels across and down.
    pub pixels: (u32, u32),
    /// The source pixels it shows.
    pub region: Region,
    /// Its pixels to the source's (1 / the source pixels each of its pixels averages, across).
    pub scale: f64,
}

/// A tile planned: where it is in the grid and in the source, and its detail.
#[derive(Debug, Clone, PartialEq)]
pub struct GridTile {
    /// Its row in the grid.
    pub row: u32,
    /// Its column in the grid.
    pub col: u32,
    /// The source pixels it shows.
    pub region: Region,
    /// The share of its 8 x 8 blocks with a luma range of [`BUSY_RANGE`] or more.
    pub detail: f64,
}

/// A tile made.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// The image.
    pub image: Image,
    /// Its detail ([`GridTile::detail`]).
    pub detail: f64,
    /// Its row in the grid.
    pub row: u32,
    /// Its column in the grid.
    pub col: u32,
}

/// A picture prepared: its key, its overview, its tiles planned (made by [`Prepared::tiles`]).
#[derive(Debug, Clone)]
pub struct Prepared {
    /// The SHA-256 of the part's bytes.
    pub sha256: [u8; 32],
    /// Its format.
    pub format: PictureFormat,
    /// Its size in pixels (a vector picture's: its own size at 96 to the inch).
    pub source_pixels: (u32, u32),
    /// The overview, its long side at most `max_side`.
    pub overview: Image,
    /// Every tile planned, row by row; empty where the picture gets none.
    pub grid: Vec<GridTile>,
    /// The tiles' pixels to the source's: 1, or 1/2^k where `max_tiles` needed k halvings.
    pub tile_scale: f64,
    /// The tiles below `min_detail`, not made.
    pub skipped: Vec<GridTile>,
    /// What was done that a reader should know: reductions, tiles not made and why, whole
    /// decodes, what comes later.
    pub notes: Vec<String>,
    layout: Option<Grid>,
}

impl Prepared {
    /// The tiles, made as `reader` (a fresh reader of the same part) reaches them; none where
    /// the picture has no grid.
    ///
    /// # Errors
    /// The reader's or the picture's (a part that is no longer the picture prepared).
    pub fn tiles<R: Read>(&self, reader: R) -> Result<Tiles<R>, PrepareError> {
        let Some(grid) = self.layout.clone() else {
            return Ok(Tiles::none());
        };
        let skip = self.grid.iter().map(|t| self.skipped.contains(t)).collect();
        let detail = self.grid.iter().map(|t| t.detail).collect();
        Tiles::new(Source::open(reader, self.format)?, grid, skip, detail)
    }
}

/// Hashes what it reads.
struct Hashing<R> {
    inner: R,
    hasher: sha2::Sha256,
}

impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buf)?;
        self.hasher.update(buf.get(..read).unwrap_or_default());
        Ok(read)
    }
}

/// The picture `reader` reads prepared as `options` ask: its overview and its tiles planned.
///
/// # Errors
/// [`PrepareError::Refused`] for options that cannot be met, a format not prepared (TIFF, and
/// any other than PNG, JPEG, GIF, WebP, BMP, EMF, WMF, SVG) and a picture over its budget;
/// the reader's and the decoders' errors.
pub fn prepare<R: Read>(reader: R, options: &Options) -> Result<Prepared, PrepareError> {
    let mut notes = options.check()?;
    let mut hashing = Hashing {
        inner: reader,
        hasher: sha2::Sha256::new(),
    };
    let mut head = Vec::new();
    (&mut hashing).take(HEAD).read_to_end(&mut head)?;
    let format = decode::sniff(&head)?;
    let body = std::io::Cursor::new(&head[..]).chain(&mut hashing);
    let mut prepared = match format {
        PictureFormat::Jpeg => decode::jpeg(body, &head, options)?,
        PictureFormat::Emf | PictureFormat::Wmf | PictureFormat::Svg => decode::vector(body, format, options)?,
        _ => raster(Source::open(body, format)?, format, options)?,
    };
    std::io::copy(&mut hashing, &mut std::io::sink())?;
    prepared.sha256 = hashing.hasher.finalize().into();
    notes.append(&mut prepared.notes);
    prepared.notes = notes;
    Ok(prepared)
}

/// The integer box step that brings `size`'s long side to `max_side` at most.
fn step_for(size: (u32, u32), max_side: u32) -> u32 {
    size.0.max(size.1).div_ceil(max_side.max(1)).max(1)
}

/// Whether a picture of `size` gets tiles.
fn wants_tiles(size: (u32, u32), options: &Options) -> bool {
    f64::from(size.0.max(size.1)) / f64::from(options.max_side) > options.min_shrink
}

/// A record with no tiles, its overview made.
fn plain(format: PictureFormat, source_pixels: (u32, u32), overview: Image, notes: Vec<String>) -> Prepared {
    Prepared {
        sha256: [0; 32],
        format,
        source_pixels,
        overview,
        grid: Vec::new(),
        tile_scale: 1.0,
        skipped: Vec::new(),
        notes,
        layout: None,
    }
}

/// An overview written as rows of premultiplied pixels arrive: box means over `step` x
/// `step`, each averaged row encoded at once.
struct Overview {
    blocks: Blocks,
    out: PngOut,
    size: (u32, u32),
}

impl Overview {
    fn new(size: (u32, u32), step: u32, alpha: bool) -> Result<Overview, PrepareError> {
        let blocks = Blocks::new(size.0 as usize, step as usize);
        let out_size = (size.0.div_ceil(step), size.1.div_ceil(step));
        Ok(Overview {
            out: PngOut::new(out_size.0, out_size.1, alpha)?,
            blocks,
            size: out_size,
        })
    }

    fn row(&mut self, pixels: impl Iterator<Item = [u8; 4]>) -> Result<(), PrepareError> {
        match self.blocks.row(pixels) {
            Some(line) => self.out.premultiplied(line),
            None => Ok(()),
        }
    }

    /// The overview of `source` (`source_size`), each of its pixels the mean of `reduction`
    /// source pixels across.
    fn finish(mut self, source_size: (u32, u32), reduction: u32) -> Result<Image, PrepareError> {
        if let Some(line) = self.blocks.flush() {
            self.out.premultiplied(line)?;
        }
        Ok(Image {
            format: "png",
            data: self.out.finish()?,
            pixels: self.size,
            region: Region {
                x: 0,
                y: 0,
                width: source_size.0,
                height: source_size.1,
            },
            scale: 1.0 / f64::from(reduction),
        })
    }
}

/// A PNG, GIF, WebP or BMP prepared from its rows: the overview and each tile's detail in one
/// pass.
fn raster<R: Read>(mut source: Source<R>, format: PictureFormat, options: &Options) -> Result<Prepared, PrepareError> {
    let size = (source.width, source.height);
    let step = step_for(size, options.max_side);
    let mut overview = Overview::new(size, step, source.alpha)?;
    let grid = if wants_tiles(size, options) {
        Grid::plan(size.0, size.1, options.tile, options.overlap, options.max_tiles)
    } else {
        None
    };
    let mut scaled = grid.as_ref().map(|g| {
        (
            Blocks::new(size.0 as usize, 1 << g.halvings),
            detail::Detail::new(g.scaled.0),
            g.halvings,
        )
    });
    let mut row = Vec::new();
    let mut rows = 0u32;
    let mut premultiplied_row: Vec<[u8; 4]> = Vec::new();
    while rows < size.1 && source.next(&mut row)? {
        premultiplied_row.clear();
        premultiplied_row.extend(
            row.as_chunks::<4>()
                .0
                .iter()
                .map(|&[r, g, b, a]| premultiplied(r, g, b, a)),
        );
        let pixels = || premultiplied_row.iter().copied();
        overview.row(pixels())?;
        match &mut scaled {
            Some((_, detail, 0)) => detail.row(pixels()),
            Some((blocks, detail, _)) => {
                if let Some(line) = blocks.row(pixels()) {
                    detail.row(line.as_chunks::<4>().0.iter().copied());
                }
            }
            None => {}
        }
        rows += 1;
    }
    if rows < size.1 {
        return Err(PrepareError::Decode {
            format: format.name(),
            message: format!("it ends after {rows} of its {} rows", size.1),
        });
    }
    let overview = overview.finish(size, step)?;
    let mut notes = std::mem::take(&mut source.notes);
    let (Some(grid), Some((mut blocks, mut detail, _))) = (grid, scaled) else {
        return Ok(plain(format, size, overview, notes));
    };
    if let Some(line) = blocks.flush() {
        detail.row(line.as_chunks::<4>().0.iter().copied());
    }
    let (tiles, skipped) = planned(&grid, &detail.finish(), options, &mut notes);
    Ok(Prepared {
        tile_scale: 1.0 / f64::from(1u32 << grid.halvings.min(31)),
        grid: tiles,
        skipped,
        layout: Some(grid),
        ..plain(format, size, overview, notes)
    })
}

/// The tiles of `grid` with their detail, and those below `min_detail`; noted where they are
/// halved or skipped.
fn planned(
    grid: &Grid,
    map: &detail::DetailMap,
    options: &Options,
    notes: &mut Vec<String>,
) -> (Vec<GridTile>, Vec<GridTile>) {
    let mut tiles = Vec::with_capacity(grid.len());
    for (r, c) in (0..grid.rows.len()).flat_map(|r| (0..grid.columns.len()).map(move |c| (r, c))) {
        let (Some(scaled), Some(region)) = (grid.scaled_region(r, c), grid.source_region(r, c)) else {
            continue;
        };
        tiles.push(GridTile {
            row: u32::try_from(r).unwrap_or(u32::MAX),
            col: u32::try_from(c).unwrap_or(u32::MAX),
            region,
            detail: map.share(scaled),
        });
    }
    if grid.halvings > 0 {
        notes.push(format!(
            "the tiles are at 1/{} of the source's size, so that {} tiles stay within max_tiles {}; raise max_tiles for tiles at full size",
            1u64 << grid.halvings,
            tiles.len(),
            options.max_tiles
        ));
    }
    let skipped: Vec<GridTile> = match options.min_detail {
        Some(least) => tiles.iter().filter(|t| t.detail < least).cloned().collect(),
        None => Vec::new(),
    };
    if !skipped.is_empty() {
        notes.push(format!(
            "{} of {} tiles have detail below min_detail {} and are not made (listed in skipped)",
            skipped.len(),
            tiles.len(),
            options.min_detail.unwrap_or_default()
        ));
    }
    (tiles, skipped)
}
