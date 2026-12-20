//! Owns: a raster picture's rows as straight 8-bit RGBA, top to bottom ([`Source`]): a PNG's
//! read one at a time from the part's reader (its embedded RGB profile applied where it is
//! not sRGB's); an interlaced PNG, a GIF's first frame, a WebP and a BMP decoded whole within
//! [`BUDGETS`] first; a JPEG's from our decoder ([`JpegReader`], in passes for a progressive
//! one), a lossless one's decoded whole within them ([`crate::lossless`]); and PNG
//! written row by row ([`PngOut`]).
//!
//! Must not: hold more of a streamed PNG than its decoder's row, or decode whole any picture
//! over [`BUDGETS`] (the refusal says so and what to send instead).

use crate::jpeg::{JpegSettings, JpegWriter};
use crate::jpegdec::{JpegColour, JpegDecodeError, JpegIndex, JpegReader, Opened};
use crate::lossless::{self, LosslessFrame, LosslessRows};
use crate::tiff::TiffRows;
use crate::{PictureFormat, PrepareError, Reopen};
use ooxml_raster::budget::BUDGETS;
use ooxml_raster::icc::{RgbProfile, ToSrgb};
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom, Write};
use std::sync::{Arc, Mutex, PoisonError};

/// A reader that seeks only forward, by reading (the PNG decoder asks for `Seek` but never
/// seeks).
#[derive(Debug)]
pub(crate) struct Forward<R> {
    inner: R,
    at: u64,
}

impl<R: Read> Read for Forward<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buf)?;
        self.at += read as u64;
        Ok(read)
    }
}

impl<R: Read> Seek for Forward<R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let target = match to {
            SeekFrom::Start(at) => at,
            SeekFrom::Current(by) => self.at.checked_add_signed(by).unwrap_or(0),
            SeekFrom::End(_) => u64::MAX,
        };
        if target < self.at || target == u64::MAX {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "a part is read forward only",
            ));
        }
        let skipped = std::io::copy(&mut (&mut self.inner).take(target - self.at), &mut std::io::sink())?;
        self.at += skipped;
        Ok(self.at)
    }
}

enum Rows<P: Reopen> {
    Png {
        reader: Box<png::Reader<BufReader<Forward<P::Reader>>>>,
        colour: png::ColorType,
        srgb: Option<Box<ToSrgb>>,
    },
    Held {
        pixels: Vec<u8>,
        at: usize,
    },
    Jpeg {
        reader: Box<JpegReader<P>>,
        srgb: Option<Box<ToSrgb>>,
    },
    Lossless {
        rows: Box<LosslessRows>,
        srgb: Option<Box<ToSrgb>>,
    },
    Tiff(Box<TiffRows<P>>),
}

/// A raster picture's rows.
pub(crate) struct Source<P: Reopen> {
    rows: Rows<P>,
    /// Its full size (a JPEG's before its scale).
    pub source: (u32, u32),
    /// Its pixels across.
    pub width: u32,
    /// Its pixels down.
    pub height: u32,
    /// Whether any pixel is not opaque (a PNG: whether its colour type has alpha).
    pub alpha: bool,
    /// Whether its colours are a palette's (an indexed PNG, a GIF).
    pub palette: bool,
    /// Whether it is grey (a grey PNG).
    pub grey: bool,
    /// What was done to read it (decoded whole).
    pub notes: Vec<String>,
}

fn decode_error(format: PictureFormat, error: impl std::fmt::Display) -> PrepareError {
    PrepareError::Decode {
        format: format.name(),
        message: error.to_string(),
    }
}

/// Refused where `width` x `height` is over the longest side rendering draws, or (`whole`)
/// over the pixels a picture is decoded whole at.
pub(crate) fn within(format: PictureFormat, width: u32, height: u32, whole: bool) -> Result<(), PrepareError> {
    let pixels = u64::from(width) * u64::from(height);
    if width.max(height) > BUDGETS.side {
        return Err(PrepareError::Refused(format!(
            "this {} is {width} x {height} pixels; a side over {} pixels is not drawn by PowerPoint, so it is not prepared",
            format.name(),
            BUDGETS.side
        )));
    }
    if whole && pixels > BUDGETS.whole_pixels {
        return Err(PrepareError::Refused(format!(
            "this {} is {width} x {height} pixels ({} Mpx) and is decoded whole, which is over the {} Mpx budget; \
             a PNG (not interlaced) of it is read row by row at any size",
            format.name(),
            pixels >> 20,
            BUDGETS.whole_pixels >> 20
        )));
    }
    if width == 0 || height == 0 {
        return Err(decode_error(format, "it has no pixels"));
    }
    Ok(())
}

fn whole_note(format: PictureFormat) -> String {
    format!(
        "this {} was decoded whole (within the {} Mpx budget) before it was reduced and tiled",
        format.name(),
        BUDGETS.whole_pixels >> 20
    )
}

impl<P: Reopen> Source<P> {
    /// The rows of the picture `part` reads, of `format` (PNG, GIF, WebP or BMP; a JPEG at
    /// full size).
    pub(crate) fn open(mut part: P, format: PictureFormat) -> Result<Source<P>, PrepareError> {
        let (width, height, pixels) = match format {
            PictureFormat::Png => return Source::png(part.open()?),
            PictureFormat::Jpeg => return Source::jpeg(part, |_, _| 1, crate::PASS_BYTES, None),
            PictureFormat::Tiff => return Source::tiff(part),
            PictureFormat::Gif => gif_frame(part.open()?)?,
            PictureFormat::Webp => webp_frame(part.open()?)?,
            _ => bmp_frame(part.open()?)?,
        };
        let alpha = pixels.as_chunks::<4>().0.iter().any(|p| p[3] != u8::MAX);
        Ok(Source {
            rows: Rows::Held { pixels, at: 0 },
            source: (width, height),
            width,
            height,
            alpha,
            palette: format == PictureFormat::Gif,
            grey: false,
            notes: vec![whole_note(format)],
        })
    }

    fn png(reader: P::Reader) -> Result<Source<P>, PrepareError> {
        let format = PictureFormat::Png;
        let mut decoder = png::Decoder::new(BufReader::new(Forward { inner: reader, at: 0 }));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|e| decode_error(format, e))?;
        let (width, height) = reader.info().size();
        let interlaced = reader.info().interlaced;
        within(format, width, height, interlaced)?;
        let srgb = reader
            .info()
            .icc_profile
            .as_deref()
            .and_then(RgbProfile::parse)
            .filter(|p| !p.is_srgb())
            .map(|p| Box::new(ToSrgb::new(&p)));
        let (colour, _) = reader.output_color_type();
        let alpha = matches!(colour, png::ColorType::Rgba | png::ColorType::GrayscaleAlpha);
        let palette = reader.info().color_type == png::ColorType::Indexed;
        let grey = srgb.is_none() && matches!(colour, png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha);
        if interlaced {
            let size = reader
                .output_buffer_size()
                .ok_or_else(|| decode_error(format, "it is too large"))?;
            let mut frame = vec![0; size];
            reader.next_frame(&mut frame).map_err(|e| decode_error(format, e))?;
            let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
            let mut row = Vec::new();
            for line in frame.chunks_exact((size / height as usize).max(1)) {
                convert(colour, srgb.as_deref(), width, line, &mut row);
                pixels.extend_from_slice(&row);
            }
            return Ok(Source {
                rows: Rows::Held { pixels, at: 0 },
                source: (width, height),
                width,
                height,
                alpha,
                palette,
                grey,
                notes: vec![whole_note(format)],
            });
        }
        Ok(Source {
            source: (width, height),
            rows: Rows::Png {
                reader: Box::new(reader),
                colour,
                srgb,
            },
            width,
            height,
            alpha,
            palette,
            grey,
            notes: Vec::new(),
        })
    }

    /// A JPEG's rows at 1/`denominator(size, read in passes)` of its size (1, 2, 4 or 8), a pass keeping
    /// `pass_bytes` of coefficients where it is read in passes, its embedded RGB profile
    /// applied where it is not sRGB's (a CMYK one's is not). A lossless one is decoded whole
    /// at full size ([`Source::lossless`]). One the reader does not read is refused, saying
    /// what to send instead.
    pub(crate) fn jpeg(
        part: P,
        denominator: impl FnOnce((u32, u32), bool) -> u32,
        pass_bytes: usize,
        index: Option<Arc<JpegIndex>>,
    ) -> Result<Source<P>, PrepareError> {
        let format = PictureFormat::Jpeg;
        let refused = |e| match e {
            JpegDecodeError::Unsupported(why) => PrepareError::Refused(format!(
                "this JPEG is not read: {why}; convert it to a baseline JPEG or a PNG first"
            )),
            e => decode_error(format, e),
        };
        let mut reader = match JpegReader::open_any(part, 1).map_err(refused)? {
            Opened::Rows(reader) => reader,
            Opened::Lossless(part, frame) => return Source::lossless(part, &frame, denominator),
        };
        reader.set_pass_bytes(pass_bytes);
        if let Some(index) = index {
            reader.use_index(index);
        }
        let source = reader.source_size();
        within(format, source.0, source.1, false)?;
        let d = denominator(source, reader.coefficient_bytes() > 0);
        if d != 1 {
            reader.set_scale(d).map_err(refused)?;
        }
        let colour = reader.colour();
        let srgb = (!matches!(colour, JpegColour::Cmyk | JpegColour::Ycck))
            .then(|| reader.icc())
            .flatten()
            .and_then(RgbProfile::parse)
            .filter(|p| !p.is_srgb())
            .map(|p| Box::new(ToSrgb::new(&p)));
        let (width, height) = reader.size();
        Ok(Source {
            source,
            grey: colour == JpegColour::Grey && srgb.is_none(),
            rows: Rows::Jpeg { reader, srgb },
            width,
            height,
            alpha: false,
            palette: false,
            notes: Vec::new(),
        })
    }

    /// A lossless JPEG of `frame`, decoded whole at full size within [`BUDGETS`] (each checked
    /// before anything is decoded); `denominator` is told its size (it is not scaled).
    fn lossless(
        mut part: P,
        frame: &LosslessFrame,
        denominator: impl FnOnce((u32, u32), bool) -> u32,
    ) -> Result<Source<P>, PrepareError> {
        let size = (frame.width, frame.height);
        within(PictureFormat::Jpeg, size.0, size.1, true)?;
        frame.check()?;
        denominator(size, false);
        let rows = lossless::decode(part.open()?, frame)?;
        let srgb = (frame.components == 3)
            .then_some(frame.icc.as_deref())
            .flatten()
            .and_then(RgbProfile::parse)
            .filter(|p| !p.is_srgb())
            .map(|p| Box::new(ToSrgb::new(&p)));
        Ok(Source {
            rows: Rows::Lossless {
                rows: Box::new(rows),
                srgb,
            },
            source: size,
            width: size.0,
            height: size.1,
            alpha: false,
            palette: false,
            grey: frame.components == 1,
            notes: vec![frame.note()],
        })
    }

    /// A TIFF's first page, read band by band ([`crate::tiff`]).
    fn tiff(part: P) -> Result<Source<P>, PrepareError> {
        let mut rows = TiffRows::open(part)?;
        let (width, height) = rows.size();
        Ok(Source {
            source: (width, height),
            width,
            height,
            alpha: rows.alpha,
            palette: rows.palette,
            grey: rows.grey,
            notes: std::mem::take(&mut rows.notes),
            rows: Rows::Tiff(Box::new(rows)),
        })
    }

    /// A JPEG read in passes: the reads of the part a whole read of its rows takes, and its
    /// coefficients' bytes at its scale.
    pub(crate) fn passes(&self) -> Option<(u32, usize)> {
        match &self.rows {
            Rows::Jpeg { reader, .. } if reader.coefficient_bytes() > 0 => {
                Some((reader.passes(), reader.coefficient_bytes()))
            }
            _ => None,
        }
    }

    /// A JPEG read in passes: where each band's data is in each scan, as its first pass
    /// recorded it.
    pub(crate) fn index(&self) -> Option<Arc<JpegIndex>> {
        match &self.rows {
            Rows::Jpeg { reader, .. } => reader.index(),
            _ => None,
        }
    }

    /// The next row, straight RGBA, into `out`; `false` after the last.
    pub(crate) fn next(&mut self, out: &mut Vec<u8>) -> Result<bool, PrepareError> {
        let across = self.width as usize * 4;
        match &mut self.rows {
            Rows::Held { pixels, at } => {
                let Some(row) = pixels.get(*at..*at + across) else {
                    return Ok(false);
                };
                out.clear();
                out.extend_from_slice(row);
                *at += across;
                Ok(true)
            }
            Rows::Png { reader, colour, srgb } => {
                let Some(row) = reader.next_row().map_err(|e| decode_error(PictureFormat::Png, e))? else {
                    return Ok(false);
                };
                convert(*colour, srgb.as_deref(), self.width, row.data(), out);
                Ok(true)
            }
            Rows::Jpeg { reader, srgb } => {
                if !reader.next_row(out).map_err(|e| decode_error(PictureFormat::Jpeg, e))? {
                    return Ok(false);
                }
                to_srgb(srgb.as_deref(), out);
                Ok(true)
            }
            Rows::Lossless { rows, srgb } => {
                if !rows.next(out) {
                    return Ok(false);
                }
                to_srgb(srgb.as_deref(), out);
                Ok(true)
            }
            Rows::Tiff(rows) => rows.next(out),
        }
    }
}

/// A row of straight RGBA converted to sRGB through `srgb` where given.
pub(crate) fn to_srgb(srgb: Option<&ToSrgb>, out: &mut [u8]) {
    if let Some(srgb) = srgb {
        for pixel in out.as_chunks_mut::<4>().0 {
            let [r, g, b] = srgb.convert([pixel[0], pixel[1], pixel[2]]);
            pixel[..3].copy_from_slice(&[r, g, b]);
        }
    }
}

/// A GIF's first frame on its screen, straight RGBA.
fn gif_frame(reader: impl Read) -> Result<(u32, u32, Vec<u8>), PrepareError> {
    let format = PictureFormat::Gif;
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    if let Some(most) = std::num::NonZeroU64::new(BUDGETS.whole_pixels * 4) {
        options.set_memory_limit(gif::MemoryLimit::Bytes(most));
    }
    let mut decoder = options.read_info(reader).map_err(|e| decode_error(format, e))?;
    let (width, height) = (u32::from(decoder.width()), u32::from(decoder.height()));
    within(format, width, height, true)?;
    let mut canvas = vec![0u8; width as usize * height as usize * 4];
    if let Some(frame) = decoder.read_next_frame().map_err(|e| decode_error(format, e))? {
        let across = usize::from(frame.width) * 4;
        for (y, line) in frame.buffer.chunks_exact(across.max(1)).enumerate() {
            let at = ((usize::from(frame.top) + y) * width as usize + usize::from(frame.left)) * 4;
            if let Some(target) = canvas.get_mut(at..at + across) {
                target.copy_from_slice(line);
            }
        }
    }
    Ok((width, height, canvas))
}

/// A WebP decoded whole (its compressed bytes held: the decoder seeks), straight RGBA.
fn webp_frame(mut reader: impl Read) -> Result<(u32, u32, Vec<u8>), PrepareError> {
    let format = PictureFormat::Webp;
    let mut data = Vec::new();
    reader.read_to_end(&mut data)?;
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(data)).map_err(|e| decode_error(format, e))?;
    let (width, height) = decoder.dimensions();
    within(format, width, height, true)?;
    let size = decoder
        .output_buffer_size()
        .ok_or_else(|| decode_error(format, "its size is too large"))?;
    let mut pixels = vec![0; size];
    decoder.read_image(&mut pixels).map_err(|e| decode_error(format, e))?;
    if !decoder.has_alpha() {
        pixels = pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect();
    }
    Ok((width, height, pixels))
}

/// An uncompressed BMP decoded whole (its bytes held: ooxml-metafile's DIB reader takes a
/// slice), straight RGBA.
fn bmp_frame(mut reader: impl Read) -> Result<(u32, u32, Vec<u8>), PrepareError> {
    let format = PictureFormat::Bmp;
    let mut data = Vec::new();
    reader.read_to_end(&mut data)?;
    let number = |at: usize| Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let (Some(width), Some(height), Some(offset)) = (number(18), number(22), number(10)) else {
        return Err(decode_error(format, "its header is cut short"));
    };
    within(format, width.unsigned_abs(), height.unsigned_abs(), true)?;
    let offset = usize::try_from(offset).unwrap_or(usize::MAX);
    let decoded = data
        .get(14..offset)
        .zip(data.get(offset..))
        .and_then(|(header, pixels)| ooxml_metafile::dib::decode(header, pixels))
        .ok_or_else(|| {
            decode_error(
                format,
                "only uncompressed BMPs are read (a run-length encoded one is not); send it as PNG",
            )
        })?;
    let mut pixels = decoded.rgba;
    if !decoded.has_alpha {
        pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = u8::MAX);
    }
    Ok((decoded.width, decoded.height, pixels))
}

/// One PNG row in its output colour type `colour` as straight RGBA in `out`, converted to sRGB
/// through `srgb` where given.
fn convert(colour: png::ColorType, srgb: Option<&ToSrgb>, width: u32, line: &[u8], out: &mut Vec<u8>) {
    out.clear();
    match colour {
        png::ColorType::Rgba => out.extend_from_slice(line),
        png::ColorType::Rgb => out.extend(line.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255])),
        png::ColorType::GrayscaleAlpha => out.extend(line.as_chunks::<2>().0.iter().flat_map(|&[v, a]| [v, v, v, a])),
        png::ColorType::Grayscale | png::ColorType::Indexed => out.extend(line.iter().flat_map(|&v| [v, v, v, 255])),
    }
    out.truncate(width as usize * 4);
    if let Some(srgb) = srgb {
        for pixel in out.as_chunks_mut::<4>().0 {
            let [r, g, b, _] = *pixel;
            let [r, g, b] = srgb.convert([r, g, b]);
            pixel[0] = r;
            pixel[1] = g;
            pixel[2] = b;
        }
    }
}

/// Bytes written into a buffer shared with its owner (the PNG stream writer owns its writer).
#[derive(Debug, Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A straight pixel of a premultiplied one (tiny-skia's rounding).
pub(crate) fn demultiplied([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    if a == u8::MAX || a == 0 {
        return [r, g, b, a].map(|c| if a == 0 { 0 } else { c });
    }
    let channel = |c: u8| u8::try_from((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).unwrap_or(u8::MAX);
    [channel(r), channel(g), channel(b), a]
}

/// How an image is written: PNG (RGBA where `alpha`, else RGB) or JPEG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    Png { alpha: bool },
    Jpeg(JpegSettings),
}

/// An image written row by row, as its [`Encoding`] says.
pub(crate) enum Out {
    Png(Box<PngOut>),
    Jpeg(Box<JpegWriter>),
}

impl Out {
    pub(crate) fn new(width: u32, height: u32, encoding: Encoding) -> Result<Out, PrepareError> {
        Ok(match encoding {
            Encoding::Png { alpha } => Out::Png(Box::new(PngOut::new(width, height, alpha)?)),
            Encoding::Jpeg(settings) => Out::Jpeg(Box::new(
                JpegWriter::new(width, height, settings).map_err(encode_error)?,
            )),
        })
    }

    /// Its format's name.
    pub(crate) fn format(&self) -> &'static str {
        match self {
            Out::Png(_) => "png",
            Out::Jpeg(_) => "jpeg",
        }
    }

    /// One row of straight RGBA pixels.
    pub(crate) fn straight(&mut self, rgba: &[u8]) -> Result<(), PrepareError> {
        match self {
            Out::Png(out) => out.straight(rgba),
            Out::Jpeg(out) => out.push(rgba).map_err(encode_error),
        }
    }

    /// One row of premultiplied RGBA pixels.
    pub(crate) fn premultiplied(&mut self, rgba: &[u8]) -> Result<(), PrepareError> {
        let straight: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|p| demultiplied(*p)).collect();
        self.straight(&straight)
    }

    pub(crate) fn finish(self) -> Result<Vec<u8>, PrepareError> {
        match self {
            Out::Png(out) => out.finish(),
            Out::Jpeg(out) => out.finish().map_err(encode_error),
        }
    }
}

/// A PNG written row by row: RGBA where the picture has alpha, else RGB.
pub(crate) struct PngOut {
    writer: png::StreamWriter<'static, Sink>,
    data: Sink,
    alpha: bool,
    line: Vec<u8>,
}

fn encode_error(error: impl std::fmt::Display) -> PrepareError {
    PrepareError::Encode(error.to_string())
}

impl PngOut {
    pub(crate) fn new(width: u32, height: u32, alpha: bool) -> Result<PngOut, PrepareError> {
        let data = Sink::default();
        let mut encoder = png::Encoder::new(data.clone(), width, height);
        encoder.set_color(if alpha {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        encoder.set_depth(png::BitDepth::Eight);
        let writer = encoder.write_header().map_err(encode_error)?;
        Ok(PngOut {
            writer: writer.into_stream_writer().map_err(encode_error)?,
            data,
            alpha,
            line: Vec::new(),
        })
    }

    /// One row of straight RGBA pixels.
    pub(crate) fn straight(&mut self, rgba: &[u8]) -> Result<(), PrepareError> {
        if self.alpha {
            return self.writer.write_all(rgba).map_err(encode_error);
        }
        self.line.clear();
        self.line
            .extend(rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [r, g, b]));
        self.writer.write_all(&self.line).map_err(encode_error)
    }

    pub(crate) fn finish(self) -> Result<Vec<u8>, PrepareError> {
        self.writer.finish().map_err(encode_error)?;
        Ok(std::mem::take(
            &mut *self.data.0.lock().unwrap_or_else(PoisonError::into_inner),
        ))
    }
}
