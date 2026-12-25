//! Owns: a TIFF's first page as rows of straight 8-bit RGBA ([`TiffRows`]), read band by band
//! (one strip, or one row of tiles, of every plane at a time): its layout read and checked
//! against [`BUDGETS`] before anything is decoded; its uncompressed, PackBits, LZW and Deflate
//! chunks (any predictor) by the `tiff` crate; its CCITT chunks (Modified Huffman, Group 3
//! 1-D, Group 4) and JPEG chunks read raw and decoded by `fax` and our own JPEG decoder. The
//! `tiff` crate is used here only: callers see rows, so it can be swapped.
//!
//! Must not: hold more than one band (its decoded samples and, for a raw chunk, its compressed
//! bytes) and the part's read-ahead; decode a band over [`BAND_BYTES`] (refused by name before
//! anything is decoded); read a kind it does not show as the TIFF says (refused, naming it).

use crate::jpegdec::JpegReader;
use crate::rows::{demultiplied, to_srgb, within, Reading};
use crate::{PictureFormat, PrepareError, Reopen};
use fax::decoder::{DecodeStatus, Group4Decoder};
use fax::BitReader;
use ooxml_raster::budget::{BUDGETS, PIXEL_BYTES};
use ooxml_raster::icc::{RgbProfile, ToSrgb};
use ooxml_raster::reduce::inks_to_srgb;
use std::convert::Infallible;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex, PoisonError};
use tiff::decoder::{ChunkType, Decoder, Limits};
use tiff::tags::Tag;
use tiff::{ColorType, TiffError};

const FORMAT: PictureFormat = PictureFormat::Tiff;

/// The bytes one band may take, decoded and (a raw chunk's) compressed: the bytes a picture
/// is decoded whole within (512 MiB).
pub(crate) const BAND_BYTES: u64 = BUDGETS.whole_pixels * PIXEL_BYTES;

/// The part is read at most this many times over (plus [`REREAD_SLACK`]): a TIFF whose chunks
/// come in an order that would read it more is refused.
const REREAD_TIMES: u64 = 16;
const REREAD_SLACK: u64 = 16 << 20;

/// The bytes read ahead at a time.
const READ_AHEAD: usize = 64 << 10;

fn decode_error(message: impl std::fmt::Display) -> PrepareError {
    PrepareError::Decode {
        format: FORMAT.name(),
        message: message.to_string(),
    }
}

fn refused(what: impl std::fmt::Display) -> PrepareError {
    PrepareError::Refused(format!("this TIFF is not read: {what}; convert it to PNG first"))
}

/// The part read more than [`REREAD_TIMES`] over.
#[derive(Debug)]
struct Reread;

impl std::fmt::Display for Reread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "its data is stored out of order")
    }
}

impl std::error::Error for Reread {}

fn tiff_error(error: TiffError) -> PrepareError {
    match error {
        TiffError::IoError(e) if e.get_ref().is_some_and(|i| i.is::<Reread>()) => PrepareError::Refused(format!(
            "this TIFF's data is stored out of order: reading its first page would read the part over {REREAD_TIMES} \
             times; convert it to PNG first"
        )),
        TiffError::IoError(e) => PrepareError::Read(e),
        TiffError::LimitsExceeded => PrepareError::Refused(format!(
            "this TIFF's tags or chunks are over the {} MiB a band is read within; convert it to PNG first",
            BAND_BYTES >> 20
        )),
        TiffError::UnsupportedError(e) => refused(e),
        e => decode_error(e),
    }
}

/// The part, opened by each plane's reader.
struct Shared<P>(Arc<Mutex<P>>);

impl<P: Reopen> Reopen for Shared<P> {
    type Reader = P::Reader;

    fn open(&mut self) -> std::io::Result<P::Reader> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).open()
    }
}

/// A part read with `Seek`: forward by reading on, backward by opening it again, the bytes
/// read held [`READ_AHEAD`] at a time.
struct Seeker<P: Reopen> {
    part: P,
    reader: P::Reader,
    /// Where the reader is.
    inner: u64,
    held: Vec<u8>,
    /// Where `held` starts.
    start: u64,
    at: u64,
    /// All bytes read from the part, and the furthest position read.
    pulled: u64,
    furthest: u64,
}

impl<P: Reopen> Seeker<P> {
    fn new(mut part: P) -> std::io::Result<Seeker<P>> {
        let reader = part.open()?;
        Ok(Seeker {
            part,
            reader,
            inner: 0,
            held: Vec::new(),
            start: 0,
            at: 0,
            pulled: 0,
            furthest: 0,
        })
    }

    /// Fills `held` from `at`.
    fn fill(&mut self) -> std::io::Result<()> {
        if self.at < self.inner {
            if self.pulled > REREAD_TIMES * self.furthest + REREAD_SLACK {
                return Err(std::io::Error::other(Reread));
            }
            self.reader = self.part.open()?;
            self.inner = 0;
        }
        let skip = self.at - self.inner;
        let skipped = std::io::copy(&mut (&mut self.reader).take(skip), &mut std::io::sink())?;
        self.held.clear();
        let read = (&mut self.reader).take(READ_AHEAD as u64).read_to_end(&mut self.held)?;
        self.inner += skipped + read as u64;
        self.pulled += skipped + read as u64;
        self.furthest = self.furthest.max(self.inner);
        self.start = self.at;
        Ok(())
    }
}

impl<P: Reopen> Read for Seeker<P> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let end = self.start + self.held.len() as u64;
        if self.at < self.start || self.at >= end {
            self.fill()?;
        }
        let from = usize::try_from(self.at - self.start).unwrap_or(usize::MAX);
        let held = self.held.get(from..).unwrap_or_default();
        let n = held.len().min(buf.len());
        if let (Some(to), Some(from)) = (buf.get_mut(..n), held.get(..n)) {
            to.copy_from_slice(from);
        }
        self.at += n as u64;
        Ok(n)
    }
}

impl<P: Reopen> Seek for Seeker<P> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.at = match to {
            SeekFrom::Start(at) => at,
            SeekFrom::Current(by) => self.at.saturating_add_signed(by),
            SeekFrom::End(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    "a part is not read from its end",
                ))
            }
        };
        Ok(self.at)
    }
}

/// How a chunk's bytes are decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Coding {
    /// By the `tiff` crate: none, PackBits, LZW, Deflate.
    Crate,
    /// CCITT Modified Huffman (compression 2): 1-D rows, each from a byte, no EOLs.
    Huffman,
    /// CCITT Group 3 1-D (compression 3): rows after EOLs.
    Group3,
    /// CCITT Group 4 (compression 4).
    Group4,
    /// JPEG (compression 7), each chunk a JPEG after the tables.
    Jpeg(Option<Vec<u8>>),
    /// A palette page's indices (tiff 0.11.3 has no palette colour type and does not decode
    /// one): none, PackBits, LZW or Deflate (its `compression`), decompressed here, with the
    /// horizontal predictor where `predictor`.
    Indexed { compression: u64, predictor: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Alpha {
    None,
    Straight,
    Premultiplied,
}

/// What a pixel's samples are.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Model {
    Grey(Alpha),
    Rgb(Alpha),
    Palette(Vec<[u8; 3]>),
    Cmyk,
    /// Rows our JPEG decoder gave, RGBA already.
    Rgba,
}

/// A TIFF's first page, given row by row.
pub(crate) struct TiffRows<P: Reopen> {
    /// One decoder a plane (planar), each reading forward through its own plane.
    decoders: Vec<Decoder<Seeker<Shared<P>>>>,
    size: (u32, u32),
    chunk: (u32, u32),
    across: u32,
    down: u32,
    bits: u8,
    /// Samples a pixel in a chunk's buffer (1 a plane where planar).
    samples: usize,
    planar: bool,
    coding: Coding,
    model: Model,
    /// A raw chunk's samples are white at zero (WhiteIsZero; the crate inverts its own).
    invert: bool,
    /// A raw chunk's bits come lowest first (FillOrder 2).
    reversed: bool,
    offsets: Vec<u64>,
    counts: Vec<u64>,
    srgb: Option<Box<ToSrgb>>,
    /// The band held: its chunks (plane-major), each with its row stride and width.
    band: Vec<(Vec<u8>, usize, u32)>,
    band_index: Option<u32>,
    next_y: u32,
    line: Vec<u16>,
    /// Each sample value at 8 bits: round(v × 255 / (2^bits − 1)).
    scaled: Vec<u8>,
    pub alpha: bool,
    pub palette: bool,
    pub grey: bool,
    /// What a 0 and a 1 show where a pixel is one bit and [`TiffRows::next`]'s rows are them.
    pub bilevel: Option<[[u8; 4]; 2]>,
    pub notes: Vec<String>,
}

fn unsigned(decoder: &mut Decoder<impl Read + Seek>, tag: Tag) -> Result<Option<u64>, PrepareError> {
    decoder.find_tag_unsigned::<u64>(tag).map_err(tiff_error)
}

fn list(decoder: &mut Decoder<impl Read + Seek>, tag: Tag) -> Result<Vec<u64>, PrepareError> {
    match decoder.find_tag(tag).map_err(tiff_error)? {
        Some(value) => value.into_u64_vec().map_err(tiff_error),
        None => Ok(Vec::new()),
    }
}

fn compression_name(compression: u64) -> String {
    let name = match compression {
        6 => "old-style JPEG (compression 6)",
        32_946 => "Deflate",
        34_712 => "JPEG 2000",
        34_887 | 34_892 => "lossy JPEG XL",
        34_925 => "LZMA",
        50_000 => "Zstandard",
        50_001 => "WebP",
        32_809 => "ThunderScan",
        34_676 | 34_677 => "SGI LogLuv",
        _ => return format!("compression {compression}"),
    };
    name.to_string()
}

/// A page's samples, as its tags say.
struct Samples {
    bits: u64,
    /// Samples a pixel, and those of colour (the rest extra).
    per_pixel: u64,
    colour: u64,
    alpha: Alpha,
    photometric: u64,
    planar: bool,
}

impl Samples {
    fn read(decoder: &mut Decoder<impl Read + Seek>) -> Result<Samples, PrepareError> {
        let photometric = unsigned(decoder, Tag::PhotometricInterpretation)?
            .ok_or_else(|| decode_error("it has no PhotometricInterpretation"))?;
        let per_pixel = unsigned(decoder, Tag::SamplesPerPixel)?.unwrap_or(1);
        let bits = list(decoder, Tag::BitsPerSample)?;
        let bits = match bits.first().copied().unwrap_or(1) {
            b if bits.iter().all(|&o| o == b) => b,
            _ => return Err(refused("its samples differ in depth")),
        };
        if list(decoder, Tag::SampleFormat)?.iter().any(|&f| f != 1) {
            return Err(refused(
                "its samples are not unsigned integers (signed or floating point)",
            ));
        }
        let extra = list(decoder, Tag::ExtraSamples)?;
        Ok(Samples {
            bits,
            per_pixel,
            colour: per_pixel.saturating_sub(extra.len() as u64),
            alpha: match extra.first() {
                Some(1) => Alpha::Premultiplied,
                Some(2) => Alpha::Straight,
                _ => Alpha::None,
            },
            photometric,
            planar: unsigned(decoder, Tag::PlanarConfiguration)? == Some(2),
        })
    }

    /// Refused where `coding` does not read these samples: CCITT other than one bilevel
    /// sample, JPEG not in one plane of grey, RGB or YCbCr, and bits stored lowest first
    /// (FillOrder 2) other than uncompressed or CCITT.
    fn check(&self, coding: &Coding, compression: u64, reversed: bool) -> Result<(), PrepareError> {
        let jpeg = matches!(coding, Coding::Jpeg(_));
        let fax = *coding != Coding::Crate && !jpeg;
        if fax && (self.bits != 1 || self.per_pixel != 1 || self.photometric > 1) {
            return Err(refused("its CCITT data is not one bilevel sample a pixel"));
        }
        if reversed && !fax && compression != 1 {
            return Err(refused(format!(
                "its {} data is stored lowest bit first (FillOrder 2)",
                compression_name(compression)
            )));
        }
        if jpeg && (self.planar || !matches!(self.photometric, 1 | 2 | 6)) {
            return Err(refused("its JPEG data is not grey, RGB or YCbCr in one plane"));
        }
        Ok(())
    }

    /// The model its samples are shown by; refused, naming the kind, where not read.
    fn model(&self, decoder: &mut Decoder<impl Read + Seek>, jpeg: bool) -> Result<Model, PrepareError> {
        let (bits, colour) = (self.bits, self.colour);
        let whole_bytes = matches!(bits, 8 | 16);
        Ok(match (self.photometric, colour) {
            _ if jpeg => Model::Rgba,
            (0 | 1, 1) if matches!(bits, 1 | 2 | 4 | 8 | 16) => Model::Grey(self.alpha),
            (2, 3) if whole_bytes => Model::Rgb(self.alpha),
            (3, 1) if matches!(bits, 1 | 2 | 4 | 8) => {
                let map = list(decoder, Tag::ColorMap)?;
                let n = 1usize << bits;
                if map.len() != 3 * n {
                    return Err(decode_error("its colour map is not 3 x 2^bits entries"));
                }
                let at = |i: usize| map.get(i).map_or(0, |&v| u8::try_from(v >> 8).unwrap_or(u8::MAX));
                Model::Palette((0..n).map(|i| [at(i), at(n + i), at(2 * n + i)]).collect())
            }
            (5, 4) if whole_bytes && unsigned(decoder, Tag::Unknown(332))?.unwrap_or(1) == 1 => Model::Cmyk,
            _ => {
                let kind = match self.photometric {
                    0 | 1 => "grey",
                    2 => "RGB",
                    3 => "palette",
                    4 => "a transparency mask",
                    5 => "separated (not CMYK)",
                    6 => "YCbCr not JPEG-compressed",
                    8..=10 => "CIE L*a*b*",
                    32_844 | 32_845 => "LogLuv",
                    _ => "of an unknown photometric interpretation",
                };
                return Err(refused(format!(
                    "it is {kind}, {colour} colour sample(s) of {bits} bits; grey and palette of 1, 2, 4, 8 \
                     (grey 16) bits, RGB and CMYK of 8 or 16 are read"
                )));
            }
        })
    }
}

/// How its chunks are decoded, from its compression; refused, naming it, where not read.
fn coding_of(decoder: &mut Decoder<impl Read + Seek>, compression: u64) -> Result<Coding, PrepareError> {
    Ok(match compression {
        1 | 5 | 8 | 32_773 | 32_946 => Coding::Crate,
        2 => Coding::Huffman,
        3 if unsigned(decoder, Tag::Unknown(292))?.unwrap_or(0) & 1 == 1 => {
            return Err(refused("its CCITT Group 3 data is 2-D coded"))
        }
        3 => Coding::Group3,
        4 => Coding::Group4,
        7 => Coding::Jpeg(
            decoder
                .find_tag(Tag::JPEGTables)
                .map_err(tiff_error)?
                .map(|v| v.into_u8_vec().map_err(tiff_error))
                .transpose()?,
        ),
        c => return Err(refused(format!("its data is {}-compressed", compression_name(c)))),
    })
}

/// Samples a pixel in a chunk's buffer: one a plane where planar, RGBA from our JPEG
/// decoder, else as the crate gives them (extra samples not alpha dropped).
fn in_buffer(decoder: &mut Decoder<impl Read + Seek>, planar: bool, coding: &Coding) -> Result<usize, PrepareError> {
    Ok(match (planar, coding) {
        (true, _) | (_, Coding::Indexed { .. }) => 1,
        (_, Coding::Jpeg(_)) => 4,
        _ => match decoder.colortype().map_err(tiff_error)? {
            ColorType::Multiband { num_samples, .. } => usize::from(num_samples),
            c => usize::from(c.num_samples()),
        },
    })
}

/// Each sample value of `bits` at 8 bits: round(v × 255 / (2^bits − 1)).
fn scaled(bits: u64) -> Vec<u8> {
    let top = (1u32 << bits.min(16)) - 1;
    (0..=top)
        .map(|v| u8::try_from((v * 255 + top / 2) / top.max(1)).unwrap_or(u8::MAX))
        .collect()
}

/// Where each chunk starts and its bytes.
fn chunk_table(decoder: &mut Decoder<impl Read + Seek>, tiled: bool) -> Result<(Vec<u64>, Vec<u64>), PrepareError> {
    let (offsets, counts) = if tiled {
        (Tag::TileOffsets, Tag::TileByteCounts)
    } else {
        (Tag::StripOffsets, Tag::StripByteCounts)
    };
    Ok((list(decoder, offsets)?, list(decoder, counts)?))
}

/// Its embedded RGB profile, where not sRGB's.
fn profile(decoder: &mut Decoder<impl Read + Seek>) -> Option<Box<ToSrgb>> {
    let icc = decoder.find_tag(Tag::Unknown(34_675)).ok()??.into_u8_vec().ok()?;
    RgbProfile::parse(&icc)
        .filter(|p| !p.is_srgb())
        .map(|p| Box::new(ToSrgb::new(&p)))
}

/// Refused where one band (a row of chunks of `chunk` pixels, `planes` of `row_bits` a
/// pixel, and, for a raw one, its compressed bytes from `counts`) is over [`BAND_BYTES`].
fn check_band(
    size: (u32, u32),
    chunk: (u32, u32),
    tiled: bool,
    pixel_bits: u64,
    counts: &[u64],
) -> Result<(), PrepareError> {
    let across = size.0.div_ceil(chunk.0);
    let decoded = u64::from(across) * u64::from(chunk.1) * (u64::from(chunk.0) * pixel_bits).div_ceil(8);
    let compressed = counts
        .chunks(across.max(1) as usize)
        .map(|band| band.iter().sum::<u64>())
        .max()
        .unwrap_or(0);
    let band = decoded.saturating_add(compressed);
    if band <= BAND_BYTES {
        return Ok(());
    }
    let shape = if tiled {
        format!("tiles of {} x {} pixels", chunk.0, chunk.1)
    } else {
        format!("strips of {} rows", chunk.1)
    };
    Err(PrepareError::Refused(format!(
        "this TIFF is {} x {} pixels in {shape}; one band of them takes {} MiB to decode, over the {} MiB a band \
         is read within; save it with smaller strips, or convert it to PNG",
        size.0,
        size.1,
        band.div_ceil(1 << 20),
        BAND_BYTES >> 20
    )))
}

/// What a reader should know of a page of `bits`-bit samples.
fn notes(decoder: &mut Decoder<impl Read + Seek>, bits: u64) -> Vec<String> {
    let notes = [
        decoder
            .more_images()
            .then(|| "this TIFF has more than one page: its first is prepared".to_string()),
        (bits == 16).then(|| "its 16-bit samples were scaled to 8 bits (v × 255 / 65535)".to_string()),
    ];
    notes.into_iter().flatten().collect()
}

/// A decoder of the part at its first page, its bands within [`BAND_BYTES`].
fn reader<P: Reopen>(part: &Arc<Mutex<P>>) -> Result<Decoder<Seeker<Shared<P>>>, PrepareError> {
    let seeker = Seeker::new(Shared(Arc::clone(part)))?;
    let mut limits = Limits::default();
    limits.decoding_buffer_size = usize::try_from(BAND_BYTES).unwrap_or(usize::MAX);
    Ok(Decoder::new(seeker).map_err(tiff_error)?.with_limits(limits))
}

impl<P: Reopen> TiffRows<P> {
    /// Opens `part` at its first page and checks it before anything is decoded: its size
    /// (within [`BUDGETS`]' side), its kind (refused by name where not read) and one band's
    /// bytes (within [`BAND_BYTES`]).
    pub(crate) fn open(part: P) -> Result<TiffRows<P>, PrepareError> {
        let part = Arc::new(Mutex::new(part));
        let mut decoder = reader(&part)?;
        let size = decoder.dimensions().map_err(tiff_error)?;
        within(FORMAT, size.0, size.1, Reading::Bits)?;
        let compression = unsigned(&mut decoder, Tag::Compression)?.unwrap_or(1);
        let samples = Samples::read(&mut decoder)?;
        let reversed = unsigned(&mut decoder, Tag::FillOrder)? == Some(2);
        let mut coding = coding_of(&mut decoder, compression)?;
        let jpeg = matches!(coding, Coding::Jpeg(_));
        samples.check(&coding, compression, reversed)?;
        let model = samples.model(&mut decoder, jpeg)?;
        if matches!(model, Model::Palette(_)) && coding == Coding::Crate {
            let predictor = match unsigned(&mut decoder, Tag::Predictor)?.unwrap_or(1) {
                1 => false,
                2 if samples.bits == 8 => true,
                p => return Err(refused(format!("its palette indices use predictor {p}"))),
            };
            coding = Coding::Indexed { compression, predictor };
        }
        let raw = coding != Coding::Crate;
        let tiled = decoder.get_chunk_type() == ChunkType::Tile;
        // a strip is as wide as the page, and at most as tall
        let chunk = match decoder.chunk_dimensions() {
            (0, _) | (_, 0) => return Err(decode_error("its strips or tiles have no size")),
            (w, h) if tiled => (w, h),
            (_, h) => (size.0, h.min(size.1)),
        };
        let planes = if samples.planar { samples.per_pixel } else { 1 };
        let in_buffer = in_buffer(&mut decoder, samples.planar, &coding)?;
        let (offsets, counts) = if raw {
            chunk_table(&mut decoder, tiled)?
        } else {
            Default::default()
        };
        let (across, down) = (size.0.div_ceil(chunk.0), size.1.div_ceil(chunk.1));
        if raw && ((offsets.len() as u64) < u64::from(across) * u64::from(down) || counts.len() < offsets.len()) {
            return Err(decode_error("it has fewer chunk offsets than chunks"));
        }
        let bits = if jpeg { 8 } else { samples.bits };
        check_band(size, chunk, tiled, planes * bits * in_buffer as u64, &counts)?;
        let srgb = matches!(model, Model::Rgb(_) | Model::Palette(_) | Model::Rgba)
            .then(|| profile(&mut decoder))
            .flatten();
        let notes = notes(&mut decoder, bits);
        let mut decoders = vec![decoder];
        for _ in 1..planes {
            decoders.push(reader(&part)?);
        }
        let mut rows = TiffRows {
            decoders,
            size,
            chunk,
            across,
            down,
            bits: u8::try_from(bits).unwrap_or(0),
            samples: in_buffer,
            planar: samples.planar,
            invert: samples.photometric == 0 && raw,
            coding,
            reversed,
            offsets,
            counts,
            alpha: samples.alpha != Alpha::None,
            palette: matches!(model, Model::Palette(_)),
            grey: matches!(model, Model::Grey(_)) && srgb.is_none(),
            model,
            srgb,
            band: Vec::new(),
            band_index: None,
            next_y: 0,
            line: Vec::new(),
            scaled: scaled(bits),
            bilevel: None,
            notes,
        };
        rows.bilevel = rows.two_colours();
        if rows.bilevel.is_none() {
            within(FORMAT, size.0, size.1, Reading::Rows)?;
        }
        Ok(rows)
    }

    /// What a 0 and a 1 show, where [`TiffRows::next`]'s rows are one bit a pixel, unbroken.
    fn two_colours(&mut self) -> Option<[[u8; 4]; 2]> {
        let unbroken = self.across == 1 || self.chunk.0.is_multiple_of(8);
        if self.bits != 1 || self.samples != 1 || self.decoders.len() != 1 || !unbroken {
            return None;
        }
        self.line = vec![0, 1];
        let mut shown = Vec::new();
        self.convert(&mut shown);
        to_srgb(self.srgb.as_deref(), &mut shown);
        shown.as_chunks::<4>().0.first_chunk::<2>().copied()
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        self.size
    }

    /// A raw chunk's bytes (its bits reversed where stored lowest first).
    fn raw(&mut self, index: usize) -> Result<Vec<u8>, PrepareError> {
        let (Some(&at), Some(&count)) = (self.offsets.get(index), self.counts.get(index)) else {
            return Err(decode_error("a chunk has no offset"));
        };
        let Some(decoder) = self.decoders.first_mut() else {
            return Err(decode_error("it has no planes"));
        };
        let reader = decoder.inner();
        reader.seek(SeekFrom::Start(at))?;
        let mut data = Vec::new();
        reader.take(count).read_to_end(&mut data)?;
        if self.reversed {
            data.iter_mut().for_each(|b| *b = b.reverse_bits());
        }
        Ok(data)
    }

    /// Reads band `b` (row of chunks `b`, every plane).
    fn load(&mut self, b: u32) -> Result<(), PrepareError> {
        let rows = self.chunk.1.min(self.size.1 - b * self.chunk.1);
        let mut band = std::mem::take(&mut self.band);
        band.resize_with(self.decoders.len() * self.across as usize, Default::default);
        for (plane, decoder_band) in band.chunks_mut(self.across as usize).enumerate() {
            for (col, (data, stride, width)) in decoder_band.iter_mut().enumerate() {
                let col = col as u32;
                let cols = self.chunk.0.min(self.size.0 - col * self.chunk.0);
                let index = (plane as u32 * self.down + b) * self.across + col;
                *width = cols;
                // a tile past the page's right edge is stored whole
                let stored = self.chunk.0;
                match &self.coding {
                    Coding::Crate => {
                        let Some(decoder) = self.decoders.get_mut(plane) else {
                            return Err(decode_error("a plane has no reader"));
                        };
                        let layout = decoder.image_chunk_buffer_layout(index).map_err(tiff_error)?;
                        data.clear();
                        data.resize(layout.len, 0);
                        decoder.read_chunk_bytes(index, data).map_err(tiff_error)?;
                        if self.reversed {
                            // uncompressed, stored lowest bit first (the crate does not reverse it)
                            data.iter_mut().for_each(|b| *b = b.reverse_bits());
                        }
                        *stride = layout.row_stride.map_or(0, std::num::NonZeroUsize::get);
                    }
                    Coding::Jpeg(tables) => {
                        let mut merged = match tables.as_deref() {
                            Some([head @ .., 0xFF, 0xD9]) if head.len() >= 2 => head.to_vec(),
                            _ => Vec::new(),
                        };
                        let raw = self.raw(index as usize)?;
                        merged.extend_from_slice(if merged.is_empty() {
                            &raw
                        } else {
                            raw.get(2..).unwrap_or_default()
                        });
                        let mut reader =
                            JpegReader::open(&merged[..], 1).map_err(|e| decode_error(format!("a JPEG chunk: {e}")))?;
                        let (w, h) = reader.size();
                        if w < cols || h < rows {
                            return Err(decode_error("a JPEG chunk is smaller than its strip or tile"));
                        }
                        data.clear();
                        let mut line = Vec::new();
                        for _ in 0..rows {
                            if !reader.next_row(&mut line).map_err(decode_error)? {
                                break;
                            }
                            data.extend_from_slice(&line);
                        }
                        *stride = w as usize * 4;
                    }
                    &Coding::Indexed { compression, predictor } => {
                        let raw = self.raw(index as usize)?;
                        *stride = (stored as usize * usize::from(self.bits)).div_ceil(8);
                        *data = decompressed(compression, &raw, *stride * rows as usize)?;
                        if predictor {
                            for row in data.chunks_exact_mut((*stride).max(1)) {
                                let mut previous = 0u8;
                                for v in row {
                                    *v = v.wrapping_add(previous);
                                    previous = *v;
                                }
                            }
                        }
                    }
                    coding => {
                        let fax = coding.clone();
                        let raw = self.raw(index as usize)?;
                        *stride = stored.div_ceil(8) as usize;
                        data.clear();
                        bilevel(&fax, &raw, stored, data, *stride, rows as usize)?;
                    }
                }
            }
        }
        self.band = band;
        self.band_index = Some(b);
        Ok(())
    }

    /// The bytes a chunk's row of `width` pixels takes, as decoded.
    fn row_bytes(&self, width: u32) -> usize {
        let bits = if self.model == Model::Rgba {
            32
        } else {
            self.samples * usize::from(self.bits)
        };
        (width as usize * bits).div_ceil(8)
    }

    /// The next row as decoded into `out`: its chunks' rows one after another (plane by plane),
    /// 0 past their data's end; `false` after the last.
    pub(crate) fn next(&mut self, out: &mut Vec<u8>) -> Result<bool, PrepareError> {
        let y = self.next_y;
        if y >= self.size.1 {
            return Ok(false);
        }
        let b = y / self.chunk.1;
        if self.band_index != Some(b) {
            self.load(b)?;
        }
        let in_band = (y - b * self.chunk.1) as usize;
        out.clear();
        for (data, stride, width) in &self.band {
            let end = out.len() + self.row_bytes(*width);
            let row = data.get(in_band * stride..).unwrap_or_default();
            out.extend_from_slice(row.get(..end - out.len()).unwrap_or(row));
            out.resize(end, 0);
        }
        self.next_y += 1;
        Ok(true)
    }

    /// A row [`TiffRows::next`] gave, as straight RGBA into `out`.
    pub(crate) fn straight(&mut self, row: &[u8], out: &mut Vec<u8>) {
        out.clear();
        if self.model == Model::Rgba {
            out.extend_from_slice(row);
        } else {
            self.samples_of(row);
            self.convert(out);
        }
        to_srgb(self.srgb.as_deref(), out);
    }

    /// The samples of a row [`TiffRows::next`] gave, interleaved, into `line`.
    fn samples_of(&mut self, mut rest: &[u8]) {
        let n = if self.planar { self.decoders.len() } else { self.samples };
        self.line.clear();
        self.line.resize(self.size.0 as usize * n, 0);
        let bits = usize::from(self.bits);
        let across = self.across as usize;
        for (k, (_, _, width)) in self.band.iter().enumerate() {
            let (plane, col) = (k / across, k % across);
            let (row, after) = rest.split_at_checked(self.row_bytes(*width)).unwrap_or((rest, &[]));
            rest = after;
            let x0 = col * self.chunk.0 as usize;
            let count = *width as usize * self.samples;
            if !self.planar {
                // chunky: the row's samples in order
                let to = self.line.get_mut(x0 * n..x0 * n + count).unwrap_or_default();
                match bits {
                    8 => to.iter_mut().zip(row).for_each(|(t, &v)| *t = u16::from(v)),
                    16 => {
                        let pairs = row.as_chunks::<2>().0;
                        to.iter_mut().zip(pairs).for_each(|(t, &p)| *t = u16::from_ne_bytes(p));
                    }
                    _ => {
                        for (to, &byte) in to.chunks_mut(8 / bits).zip(row) {
                            for (i, t) in to.iter_mut().enumerate() {
                                *t = u16::from(byte >> (8 - bits - i * bits)) & ((1 << bits) - 1);
                            }
                        }
                    }
                }
                continue;
            }
            for x in 0..*width as usize {
                for s in 0..self.samples {
                    let value = sample(row, x * self.samples + s, bits);
                    let at = (x0 + x) * n + if self.planar { plane } else { s };
                    if let Some(slot) = self.line.get_mut(at) {
                        *slot = value;
                    }
                }
            }
        }
    }

    /// The row's samples as straight RGBA.
    fn convert(&self, out: &mut Vec<u8>) {
        let largest = (1u32 << self.bits) - 1;
        let scale = |v: u16| self.scaled.get(usize::from(v)).copied().unwrap_or(u8::MAX);
        let n = if self.planar { self.decoders.len() } else { self.samples };
        let alpha = |pixel: [u8; 4], kind: Alpha| match kind {
            Alpha::Premultiplied => demultiplied(pixel),
            _ => pixel,
        };
        let top = u16::try_from(largest).unwrap_or(u16::MAX);
        for p in self.line.chunks_exact(n.max(1)) {
            let at = |i: usize| p.get(i).copied().unwrap_or(0);
            let pixel = match &self.model {
                Model::Grey(kind) => {
                    let v = scale(if self.invert { top - at(0) } else { at(0) });
                    let a = if *kind == Alpha::None { u8::MAX } else { scale(at(1)) };
                    alpha([v, v, v, a], *kind)
                }
                Model::Rgb(kind) => {
                    let a = if *kind == Alpha::None { u8::MAX } else { scale(at(3)) };
                    alpha([scale(at(0)), scale(at(1)), scale(at(2)), a], *kind)
                }
                Model::Palette(map) => {
                    let [r, g, b] = map.get(usize::from(at(0))).copied().unwrap_or([0, 0, 0]);
                    [r, g, b, u8::MAX]
                }
                Model::Cmyk => inks_to_srgb(scale(at(0)), scale(at(1)), scale(at(2)), scale(at(3))),
                Model::Rgba => [0, 0, 0, u8::MAX],
            };
            out.extend_from_slice(&pixel);
        }
    }
}

/// Sample `i` of a row of `bits`-bit samples (16-bit ones in native order, as the crate gives
/// them); 0 past its end.
fn sample(row: &[u8], i: usize, bits: usize) -> u16 {
    match bits {
        16 => row
            .get(2 * i..)
            .and_then(<[u8]>::first_chunk::<2>)
            .map_or(0, |b| u16::from_ne_bytes(*b)),
        8 => row.get(i).copied().map_or(0, u16::from),
        _ => {
            let bit = i * bits;
            let byte = row.get(bit / 8).copied().unwrap_or(0);
            u16::from((byte >> (8 - bits - bit % 8)) & ((1u8 << bits) - 1))
        }
    }
}

/// A palette chunk's `raw` bytes decompressed (`compression`: none, PackBits, LZW, Deflate)
/// to `size` bytes at most, zero past their end (as libtiff leaves a short strip).
fn decompressed(compression: u64, raw: &[u8], size: usize) -> Result<Vec<u8>, PrepareError> {
    let mut out = vec![0u8; size];
    match compression {
        5 => {
            let mut lzw = weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8);
            let (mut read, mut written) = (0, 0);
            while written < size {
                let step = lzw.decode_bytes(
                    raw.get(read..).unwrap_or_default(),
                    out.get_mut(written..).unwrap_or_default(),
                );
                (read, written) = (read + step.consumed_in, written + step.consumed_out);
                match step.status {
                    Ok(weezl::LzwStatus::Ok) => {}
                    Ok(_) => break,
                    Err(e) => return Err(decode_error(format!("its LZW data: {e}"))),
                }
            }
        }
        8 | 32_946 => {
            let mut inflate = flate2::read::ZlibDecoder::new(raw);
            let mut written = 0;
            while let Some(rest @ [_, ..]) = out.get_mut(written..) {
                match inflate.read(rest) {
                    Ok(0) => break,
                    Ok(n) => written += n,
                    Err(e) => return Err(decode_error(format!("its Deflate data: {e}"))),
                }
            }
        }
        32_773 => {
            let (mut at, mut written) = (0, 0);
            while let (Some(&n), true) = (raw.get(at), written < size) {
                let (run, take) = match n {
                    0..=127 => (None, usize::from(n) + 1),
                    128 => (None, 0),
                    _ => (raw.get(at + 1), 257 - usize::from(n)),
                };
                let take = take.min(size - written);
                let target = out.get_mut(written..written + take).unwrap_or_default();
                match (n, run) {
                    (128, _) => at += 1,
                    (129.., Some(&v)) => {
                        target.fill(v);
                        at += 2;
                    }
                    (129.., None) => break,
                    _ => {
                        let source = raw.get(at + 1..).unwrap_or_default();
                        let m = take.min(source.len());
                        if let (Some(to), Some(from)) = (target.get_mut(..m), source.get(..m)) {
                            to.copy_from_slice(from);
                        }
                        at += 2 + usize::from(n);
                    }
                }
                written += take;
            }
        }
        _ => {
            let n = raw.len().min(size);
            out.get_mut(..n)
                .unwrap_or_default()
                .copy_from_slice(raw.get(..n).unwrap_or_default());
        }
    }
    Ok(out)
}

/// A CCITT chunk (`coding`) decoded into packed rows of `width` bits (1 = black), `stride`
/// bytes each, `rows` at most: `out` ends with the data, and the rows past it are white.
fn bilevel(
    coding: &Coding,
    data: &[u8],
    width: u32,
    out: &mut Vec<u8>,
    stride: usize,
    rows: usize,
) -> Result<(), PrepareError> {
    out.reserve_exact(stride * rows); // not touched past the data
    let corrupt = |kind: &str| decode_error(format!("its CCITT {kind} data is corrupt"));
    let mut changes = Vec::new();
    if *coding == Coding::Group4 {
        let mut decoder =
            Group4Decoder::new(data.iter().map(|&b| Ok::<u8, Infallible>(b)), width).unwrap_or_else(|e| match e {});
        for _ in 0..rows {
            match decoder.advance() {
                Ok(DecodeStatus::Incomplete) => runs(decoder.transition(), width, stride, out),
                Ok(DecodeStatus::End) => break,
                Err(_) => return Err(corrupt("Group 4")),
            }
        }
        return Ok(());
    }
    let mut bits = Bits { data, at: 0 };
    let kind = if *coding == Coding::Huffman {
        "Modified Huffman"
    } else {
        "Group 3"
    };
    for _ in 0..rows {
        if *coding == Coding::Huffman {
            bits.at = bits.at.next_multiple_of(8);
        } else {
            bits.eol();
        }
        if bits.at >= data.len() * 8 {
            break;
        }
        changes.clear();
        let (mut a0, mut black) = (0u32, false);
        while a0 < width {
            let decode = if black {
                fax::maps::black::decode
            } else {
                fax::maps::white::decode
            };
            let mut run = 0u32;
            loop {
                let n = decode(&mut bits).ok_or_else(|| corrupt(kind))?;
                run = run.checked_add(u32::from(n)).ok_or_else(|| corrupt(kind))?;
                if n < 64 {
                    break;
                }
            }
            a0 = a0
                .checked_add(run)
                .filter(|&a| a <= width)
                .ok_or_else(|| corrupt(kind))?;
            changes.push(a0);
            black = !black;
        }
        runs(&changes, width, stride, out);
    }
    Ok(())
}

/// A row of `stride` bytes added to `out`, its black runs set: `changes` are where the colour
/// changes, from white, so each pair is a black run's start and end.
fn runs(changes: &[u32], width: u32, stride: usize, out: &mut Vec<u8>) {
    let start = out.len();
    out.resize(start + stride, 0);
    let row = out.get_mut(start..).unwrap_or_default();
    for pair in changes.chunks(2) {
        let from = pair.first().copied().unwrap_or(width).min(width) as usize;
        let to = pair.get(1).copied().unwrap_or(width).min(width) as usize;
        if from >= to {
            continue;
        }
        let (head, tail) = (0xFFu8 >> (from % 8), 0xFFu8 << (7 - (to - 1) % 8));
        match row.get_mut(from / 8..=(to - 1) / 8) {
            Some([one]) => *one |= head & tail,
            Some([first, within @ .., last]) => {
                *first |= head;
                within.fill(0xFF);
                *last |= tail;
            }
            _ => {}
        }
    }
}

/// A chunk's bits, most significant first.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    /// Past an EOL (eleven or more zeros, then a one) where one comes next.
    fn eol(&mut self) {
        let mut zeros = 0;
        while self.peek(1) == Some(0) {
            zeros += 1;
            self.at += 1;
        }
        if zeros >= 11 && self.peek(1) == Some(1) {
            self.at += 1;
        } else {
            self.at -= zeros;
        }
    }
}

impl BitReader for Bits<'_> {
    type Error = ();

    fn peek(&self, bits: u8) -> Option<u16> {
        let end = self.data.len() * 8;
        if bits > 16 || self.at >= end {
            return None;
        }
        let mut value = 0u32;
        for i in 0..usize::from(bits) {
            let at = self.at + i;
            let bit = self.data.get(at / 8).map_or(0, |b| (b >> (7 - at % 8)) & 1);
            value = value << 1 | u32::from(bit);
        }
        u16::try_from(value).ok()
    }

    fn consume(&mut self, bits: u8) -> Result<(), ()> {
        self.at += usize::from(bits);
        if self.at > self.data.len() * 8 {
            return Err(());
        }
        Ok(())
    }

    fn bits_to_byte_boundary(&self) -> u8 {
        u8::try_from((8 - self.at % 8) % 8).unwrap_or(0)
    }
}
