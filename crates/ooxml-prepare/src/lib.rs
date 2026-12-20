//! A picture part prepared for a vision model (round 71, plan section 3; layer 2, over
//! ooxml-raster and ooxml-metafile): an overview whose long side is at most `max_side`, and,
//! for a picture the overview shrinks by more than `min_shrink`, tiles at source resolution
//! (or at the halvings that keep them within `max_tiles`), each with its detail measure.
//!
//! The part is read through [`Reopen`] (ooxml-opc's `PartReader` opened afresh, a byte
//! slice, any closure that opens a reader): [`prepare`] reads it once for the overview, its
//! SHA-256 and each tile's detail; [`Prepared::tiles`] reads it again and makes the tiles as
//! the rows reach them. A PNG or baseline JPEG is read row by row in both: nothing is held
//! but rows, the encoders' state and at most two bands of encoded tiles. A progressive JPEG,
//! whose every scan covers the whole picture, is read once a pass, each pass keeping the
//! coefficients of one band of rows within [`Options::pass_bytes`].
//!
//! Owns: the records ([`Prepared`], [`Image`], [`Tile`], [`GridTile`]), the options and their
//! refusals ([`Options`]), the overview's box means (ooxml-raster's
//! [`Blocks`](ooxml_raster::reduce::Blocks), exact means over an integer step).
//!
//! Formats: PNG and JPEG (baseline, extended and progressive Huffman, 8-bit) read by rows,
//! the JPEG by our own decoder ([`JpegReader`]): its overview alone through the scaled IDCT,
//! or, where it gets tiles, read at full size in both passes (so each tile's detail is exact
//! and the overview shows the same pixels); an interlaced PNG, a GIF's first frame, a WebP
//! and an uncompressed BMP decoded whole within ooxml-raster's budgets; a TIFF's first page
//! read one band (strip or row of tiles) at a time (`src/tiff.rs`); EMF, WMF and SVG drawn at the overview's size, no tiles. Output is
//! JPEG (written row by row by [`JpegWriter`]) or PNG, as [`Options::formats`] allows: a
//! JPEG stays JPEG; a picture with alpha or a palette, or a vector one, is PNG; any other,
//! where both are allowed, has its overview written both ways as the rows pass and keeps the
//! smaller, its tiles following (noted); where the one preferred is not allowed, the other is
//! used (alpha flattened onto white for JPEG, and noted).
//!
//! Must not: hold a streamed picture's pixels whole, cut anything silently (every reduction
//! and every tile not made is in [`Prepared::notes`] or [`Prepared::skipped`]), keep anything
//! after it returns, or call back into a caller.
#![forbid(unsafe_code)]

mod decode;
mod detail;
mod jpeg;
mod jpegdec;
mod lossless;
mod plan;
mod rows;
mod tiff;
mod tiles;

pub use detail::{luma_over_white, BUSY_RANGE};
pub use jpeg::{JpegError, JpegSettings, JpegWriter, Sampling, MAX_SIDE as JPEG_MAX_SIDE};
pub use jpegdec::{JpegColour, JpegDecodeError, JpegReader, MAX_HISTORY_BYTES, MAX_ICC_BYTES, PASS_BYTES};
pub use plan::{Grid, Region, Span};
pub use tiles::Tiles;

use ooxml_raster::reduce::{premultiplied, Blocks};
use ooxml_raster::FontSet;
use rows::{Encoding, Out, Source};
use sha2::Digest;
use std::io::Read;
use std::sync::Arc;

/// A picture part, read from its start as often as asked: once for most pictures, once a
/// pass for a JPEG read in passes (a progressive one). A byte slice is one, and so is any
/// closure that opens a fresh reader of the part.
pub trait Reopen {
    /// What reads it.
    type Reader: Read;

    /// A fresh reader of the part, from its first byte.
    ///
    /// # Errors
    /// The part's.
    fn open(&mut self) -> std::io::Result<Self::Reader>;
}

impl<'a> Reopen for &'a [u8] {
    type Reader = &'a [u8];

    fn open(&mut self) -> std::io::Result<&'a [u8]> {
        Ok(self)
    }
}

impl<R: Read, F: FnMut() -> std::io::Result<R>> Reopen for F {
    type Reader = R;

    fn open(&mut self) -> std::io::Result<R> {
        self()
    }
}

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
    /// TIFF (its first page).
    Tiff,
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
            PictureFormat::Tiff => "TIFF",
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

/// How a picture is prepared.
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
    /// The output formats allowed, by name (`"jpeg"`, `"png"`). With both, a picture that is
    /// neither JPEG nor has alpha, a palette or vector content takes the one smaller at its
    /// overview (the first named on a tie); name one alone to force it.
    pub formats: Vec<String>,
    /// JPEG output's quality, 1 to 100 (the standard's tables scaled as libjpeg does).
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
    /// The coefficient bytes a pass over a progressive JPEG keeps ([`PASS_BYTES`] by
    /// default): fewer bytes, more passes (the notes say how many).
    pub pass_bytes: usize,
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
            pass_bytes: PASS_BYTES,
        }
    }
}

impl Options {
    /// Refused where they cannot be met; else the formats allowed.
    fn check(&self) -> Result<Allowed, PrepareError> {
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
        if !(1..=100).contains(&self.quality) {
            return refuse(format!(
                "quality ({}) must be 1 to 100; the default is 85",
                self.quality
            ));
        }
        let (mut png, mut jpeg, mut jpeg_first) = (false, false, None);
        for name in &self.formats {
            let is_jpeg = match name.to_ascii_lowercase().as_str() {
                "png" => false,
                "jpeg" | "jpg" => true,
                _ => return refuse(format!("formats names {name:?}; the formats are \"jpeg\" and \"png\"")),
            };
            png |= !is_jpeg;
            jpeg |= is_jpeg;
            jpeg_first.get_or_insert(is_jpeg);
        }
        let Some(jpeg_first) = jpeg_first else {
            return refuse("formats is empty; send [\"jpeg\", \"png\"] (the default), [\"png\"] or [\"jpeg\"]".into());
        };
        Ok(Allowed {
            png,
            jpeg,
            jpeg_first,
            quality: self.quality,
        })
    }
}

/// The output formats allowed, and JPEG's quality.
#[derive(Debug, Clone, Copy)]
struct Allowed {
    png: bool,
    jpeg: bool,
    jpeg_first: bool,
    quality: u8,
}

/// What a picture is, as the output format is chosen.
#[derive(Debug, Clone, Copy, Default)]
struct Kind {
    jpeg: bool,
    alpha: bool,
    palette: bool,
    vector: bool,
    grey: bool,
}

impl Kind {
    /// A vector picture (drawn with a transparent background).
    const VECTOR: Kind = Kind {
        jpeg: false,
        alpha: true,
        palette: false,
        vector: true,
        grey: false,
    };
}

impl Allowed {
    /// How the images of a picture of `kind` are written, whose sides are at most `largest`:
    /// both formats tried on the overview for an opaque raster (neither JPEG nor with alpha, a
    /// palette or vector content) where both are allowed, else one, as [`Allowed::encoding`]
    /// says.
    fn choice(&self, kind: Kind, largest: u32, notes: &mut Vec<String>) -> Choice {
        let opaque_raster = !(kind.jpeg || kind.alpha || kind.palette || kind.vector);
        if opaque_raster && self.png && self.jpeg && largest <= JPEG_MAX_SIDE {
            return Choice::Smaller {
                png: Encoding::Png { alpha: false },
                jpeg: self.jpeg_settings(kind),
                jpeg_first: self.jpeg_first,
            };
        }
        Choice::One(self.encoding(kind, largest, notes))
    }

    /// JPEG output for a picture of `kind`: 4:2:0, or grey for a grey one.
    fn jpeg_settings(&self, kind: Kind) -> Encoding {
        Encoding::Jpeg(JpegSettings {
            quality: self.quality,
            sampling: if kind.grey { Sampling::Grey } else { Sampling::S420 },
            restart: None,
        })
    }

    /// How the images of a picture of `kind` are written in one format, whose sides are at
    /// most `largest`; noted where a format not preferred is used.
    fn encoding(&self, kind: Kind, largest: u32, notes: &mut Vec<String>) -> Encoding {
        let prefer_jpeg = kind.jpeg || (!(kind.alpha || kind.palette || kind.vector) && self.jpeg_first);
        let jpeg = if prefer_jpeg { self.jpeg } else { !self.png };
        if !jpeg {
            return Encoding::Png { alpha: kind.alpha };
        }
        if largest > JPEG_MAX_SIDE {
            notes.push(format!(
                "these images are PNG: a JPEG is at most {JPEG_MAX_SIDE} pixels a side, and they are up to {largest}"
            ));
            return Encoding::Png { alpha: kind.alpha };
        }
        if !prefer_jpeg {
            let what = if kind.vector {
                "this vector picture is a JPEG, its transparency flattened onto white"
            } else if kind.alpha {
                "its transparency is flattened onto white"
            } else {
                "this palette picture is a JPEG"
            };
            notes.push(format!(
                "formats allows only JPEG, so {what}; allow \"png\" to keep it exact"
            ));
        }
        self.jpeg_settings(kind)
    }
}

/// How an overview is written: in one format, or in both, the smaller kept.
#[derive(Debug, Clone, Copy)]
enum Choice {
    One(Encoding),
    /// Both written as the rows pass; the smaller is kept (on a tie, the first in `formats`),
    /// and the tiles follow it.
    Smaller {
        png: Encoding,
        jpeg: Encoding,
        jpeg_first: bool,
    },
}

/// A byte count with thousands separators (as a note gives it).
fn bytes_text(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// One image made: its format, its bytes, its size, the source pixels it shows and its scale.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// Its format's name (`"jpeg"` or `"png"`).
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
    encoding: Encoding,
    pass_bytes: usize,
    /// A progressive JPEG's: where each band's data is in each scan, as prepare's first pass
    /// recorded it (a few bytes a scan and band), so that its tiles' first pass need not
    /// decode the whole picture again.
    index: Option<Arc<jpegdec::JpegIndex>>,
}

impl Prepared {
    /// The tiles, made as the decode of `part` (the same part, read afresh, as often as a
    /// progressive JPEG's passes need) reaches them; none where the picture has no grid.
    ///
    /// # Errors
    /// The part's or the picture's (a part that is no longer the picture prepared).
    pub fn tiles<P: Reopen>(&self, part: P) -> Result<Tiles<P>, PrepareError> {
        let Some(grid) = self.layout.clone() else {
            return Ok(Tiles::none());
        };
        let skip = self.grid.iter().map(|t| self.skipped.contains(t)).collect();
        let detail = self.grid.iter().map(|t| t.detail).collect();
        let source = match self.format {
            PictureFormat::Jpeg => Source::jpeg(part, |_, _| 1, self.pass_bytes, self.index.clone())?,
            format => Source::open(part, format)?,
        };
        Tiles::new(source, grid, skip, detail, self.encoding)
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

/// The first read of the part (its head, then the rest hashed), or a later one.
enum Pass<A, B> {
    First(A),
    Again(B),
}

impl<A: Read, B: Read> Read for Pass<A, B> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Pass::First(a) => a.read(buf),
            Pass::Again(b) => b.read(buf),
        }
    }
}

/// The part as prepare reads it: first through the hash, then opened afresh.
struct Hashed<'a, A, P> {
    first: Option<A>,
    part: &'a mut P,
}

impl<A: Read, P: Reopen> Reopen for Hashed<'_, A, P> {
    type Reader = Pass<A, P::Reader>;

    fn open(&mut self) -> std::io::Result<Self::Reader> {
        match self.first.take() {
            Some(first) => Ok(Pass::First(first)),
            None => self.part.open().map(Pass::Again),
        }
    }
}

/// The picture `part` reads prepared as `options` ask: its overview and its tiles planned.
/// The part is read once (its SHA-256 taken as it is), and again only for each further pass
/// a progressive JPEG needs.
///
/// # Errors
/// [`PrepareError::Refused`] for options that cannot be met, a format not prepared (any
/// other than PNG, JPEG, GIF, WebP, BMP, TIFF, EMF, WMF, SVG), a TIFF kind not read (named),
/// a JPEG not read (arithmetic,
/// hierarchical, 12-bit; a lossless one in YCbCr or CMYK) and a picture over its budget; the part's and the decoders' errors.
pub fn prepare<P: Reopen>(mut part: P, options: &Options) -> Result<Prepared, PrepareError> {
    let allowed = options.check()?;
    let mut hashing = Hashing {
        inner: part.open()?,
        hasher: sha2::Sha256::new(),
    };
    let mut head = Vec::new();
    (&mut hashing).take(HEAD).read_to_end(&mut head)?;
    let format = decode::sniff(&head)?;
    let mut hashed = Hashed {
        first: Some(std::io::Cursor::new(&head[..]).chain(&mut hashing)),
        part: &mut part,
    };
    let mut prepared = match format {
        PictureFormat::Jpeg => decode::jpeg(hashed, options, &allowed)?,
        PictureFormat::Emf | PictureFormat::Wmf | PictureFormat::Svg => {
            decode::vector(hashed.open()?, format, options, &allowed)?
        }
        _ => raster(Source::open(hashed, format)?, format, options, &allowed)?,
    };
    std::io::copy(&mut hashing, &mut std::io::sink())?;
    prepared.sha256 = hashing.hasher.finalize().into();
    prepared.pass_bytes = options.pass_bytes;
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
fn plain(
    format: PictureFormat,
    source_pixels: (u32, u32),
    overview: Image,
    notes: Vec<String>,
    encoding: Encoding,
) -> Prepared {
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
        encoding,
        pass_bytes: PASS_BYTES,
        index: None,
    }
}

/// An overview written as rows of premultiplied pixels arrive: box means over `step` x
/// `step`, each averaged row encoded at once (in both formats where the choice is the
/// smaller).
struct Overview {
    blocks: Blocks,
    out: (Out, Encoding),
    /// The JPEG written beside the PNG in `out` (choice [`Choice::Smaller`]), and whether
    /// `formats` names JPEG first.
    jpeg: Option<(Out, Encoding, bool)>,
    straight: Vec<u8>,
    size: (u32, u32),
}

impl Overview {
    fn new(size: (u32, u32), step: u32, choice: Choice) -> Result<Overview, PrepareError> {
        let blocks = Blocks::new(size.0 as usize, step as usize);
        let (w, h) = (size.0.div_ceil(step), size.1.div_ceil(step));
        let (first, jpeg) = match choice {
            Choice::One(encoding) => (encoding, None),
            Choice::Smaller { png, jpeg, jpeg_first } => (png, Some((Out::new(w, h, jpeg)?, jpeg, jpeg_first))),
        };
        Ok(Overview {
            out: (Out::new(w, h, first)?, first),
            jpeg,
            blocks,
            straight: Vec::new(),
            size: (w, h),
        })
    }

    /// One averaged row, premultiplied, to each writer.
    fn write(
        out: &mut Out,
        jpeg: Option<&mut (Out, Encoding, bool)>,
        straight: &mut Vec<u8>,
        line: &[u8],
    ) -> Result<(), PrepareError> {
        straight.clear();
        straight.extend(line.as_chunks::<4>().0.iter().flat_map(|p| rows::demultiplied(*p)));
        if let Some((jpeg, _, _)) = jpeg {
            jpeg.straight(straight)?;
        }
        out.straight(straight)
    }

    fn row(&mut self, pixels: impl Iterator<Item = [u8; 4]>) -> Result<(), PrepareError> {
        match self.blocks.row(pixels) {
            Some(line) => Overview::write(&mut self.out.0, self.jpeg.as_mut(), &mut self.straight, line),
            None => Ok(()),
        }
    }

    /// The overview of `source` (`source_size`), each of its pixels the mean of `reduction`
    /// source pixels across, and how it is written: where both formats were, the smaller
    /// (on a tie, the first in `formats`), and a note says which and by how much.
    fn finish(
        mut self,
        source_size: (u32, u32),
        reduction: u32,
        notes: &mut Vec<String>,
    ) -> Result<(Image, Encoding), PrepareError> {
        if let Some(line) = self.blocks.flush() {
            Overview::write(&mut self.out.0, self.jpeg.as_mut(), &mut self.straight, line)?;
        }
        let (out, mut encoding) = self.out;
        let mut format = out.format();
        let mut data = out.finish()?;
        if let Some((jpeg, jpeg_encoding, jpeg_first)) = self.jpeg {
            let jpeg_data = jpeg.finish()?;
            let take_jpeg = jpeg_data.len() < data.len() || (jpeg_data.len() == data.len() && jpeg_first);
            if take_jpeg {
                notes.push(chosen_note("jpeg", jpeg_data.len(), "png", data.len()));
                (format, data, encoding) = ("jpeg", jpeg_data, jpeg_encoding);
            } else {
                notes.push(chosen_note("png", data.len(), "jpeg", jpeg_data.len()));
            }
        }
        let image = Image {
            format,
            data,
            pixels: self.size,
            region: Region {
                x: 0,
                y: 0,
                width: source_size.0,
                height: source_size.1,
            },
            scale: 1.0 / f64::from(reduction),
        };
        Ok((image, encoding))
    }
}

/// The note on a format chosen at the overview: `kept` (its bytes) over `other`.
fn chosen_note(kept: &str, kept_bytes: usize, other: &str, other_bytes: usize) -> String {
    #[allow(clippy::cast_precision_loss)]
    let times = other_bytes as f64 / kept_bytes.max(1) as f64;
    format!(
        "{kept} chosen: {times:.1}\u{d7} smaller than {other} at the overview ({} vs {} bytes); \
         send formats [\"{other}\"] or [\"{kept}\"] to force one",
        bytes_text(kept_bytes),
        bytes_text(other_bytes)
    )
}

/// A PNG, GIF, WebP or BMP prepared from its rows: the overview and each tile's detail in one
/// pass.
pub(crate) fn raster<P: Reopen>(
    mut source: Source<P>,
    format: PictureFormat,
    options: &Options,
    allowed: &Allowed,
) -> Result<Prepared, PrepareError> {
    let size = (source.width, source.height);
    let step = step_for(size, options.max_side);
    let grid = if wants_tiles(size, options) {
        Grid::plan(size.0, size.1, options.tile, options.overlap, options.max_tiles)
    } else {
        None
    };
    let mut notes = std::mem::take(&mut source.notes);
    let kind = Kind {
        jpeg: format == PictureFormat::Jpeg,
        alpha: source.alpha,
        palette: source.palette,
        grey: source.grey,
        ..Kind::default()
    };
    let tile_side = grid
        .as_ref()
        .map_or(0, |g| g.columns.iter().chain(&g.rows).map(|s| s.len).max().unwrap_or(0));
    let largest = size.0.max(size.1).div_ceil(step).max(tile_side);
    let choice = allowed.choice(kind, largest, &mut notes);
    let mut overview = Overview::new(size, step, choice)?;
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
        let pixels = row.as_chunks::<4>().0.iter();
        if kind.alpha {
            premultiplied_row.extend(pixels.map(|&[r, g, b, a]| premultiplied(r, g, b, a)));
        } else {
            premultiplied_row.extend(pixels); // opaque: premultiplied already
        }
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
    let index = source.index();
    if rows < size.1 {
        return Err(PrepareError::Decode {
            format: format.name(),
            message: format!("it ends after {rows} of its {} rows", size.1),
        });
    }
    let (overview, encoding) = overview.finish(size, step, &mut notes)?;
    let (Some(grid), Some((mut blocks, mut detail, _))) = (grid, scaled) else {
        return Ok(plain(format, size, overview, notes, encoding));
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
        index,
        ..plain(format, size, overview, notes, encoding)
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
