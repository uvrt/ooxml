//! Owns: a picture's format from its first bytes ([`sniff`]), a JPEG prepared ([`jpeg`]): a
//! sequential one streamed by our decoder (its overview alone through the scaled IDCT, or
//! read at full size where it gets tiles), any other's overview through jpeg-decoder's scaled
//! IDCT; and a vector picture drawn at the overview's size ([`vector`]).
//!
//! Must not: tile a progressive JPEG or a vector picture (the record says why), or decode a
//! progressive JPEG whose coefficients are over ooxml-raster's budget.

use crate::jpegdec::sequential_size;
use crate::rows::{Encoding, Out, Source};
use crate::{
    plain, raster, step_for, wants_tiles, Allowed, Image, Kind, Options, Overview, PictureFormat, PrepareError,
    Prepared, Region,
};
use ooxml_raster::budget::{Format, Header, BUDGETS};
use ooxml_raster::icc::{RgbProfile, ToSrgb};
use ooxml_raster::reduce::inks_to_srgb;
use ooxml_raster::{rasterise, Fit, FontSet, RasterOptions};
use std::io::{BufReader, Read};

/// The most bytes of SVG read.
const SVG_BYTES: u64 = 16 << 20;

/// The formats prepared, as a refusal lists them.
const FORMATS: &str = "PNG, JPEG, GIF, WebP, BMP, EMF, WMF and SVG";

/// The format `head` (a part's first bytes) starts; refused for TIFF and anything unknown.
pub(crate) fn sniff(head: &[u8]) -> Result<PictureFormat, PrepareError> {
    let starts = |magic: &[u8]| head.starts_with(magic);
    if starts(b"\x89PNG\r\n\x1a\n") {
        return Ok(PictureFormat::Png);
    }
    if starts(b"\xff\xd8\xff") {
        return Ok(PictureFormat::Jpeg);
    }
    if starts(b"GIF87a") || starts(b"GIF89a") {
        return Ok(PictureFormat::Gif);
    }
    if starts(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        return Ok(PictureFormat::Webp);
    }
    if starts(b"BM") {
        return Ok(PictureFormat::Bmp);
    }
    if ooxml_metafile::is_metafile(head) {
        return Ok(if head.get(40..44) == Some(b" EMF") {
            PictureFormat::Emf
        } else {
            PictureFormat::Wmf
        });
    }
    let text = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let text = text.trim_ascii_start();
    if text.starts_with(b"<") && text.windows(4).any(|w| w == b"<svg") {
        return Ok(PictureFormat::Svg);
    }
    let what = if starts(b"II*\0") || starts(b"MM\0*") {
        "a TIFF"
    } else {
        "in a format not prepared"
    };
    Err(PrepareError::Refused(format!(
        "this picture is {what}; the formats prepared are {FORMATS}: convert it to PNG first"
    )))
}

fn decode_error(error: impl std::fmt::Display) -> PrepareError {
    PrepareError::Decode {
        format: "JPEG",
        message: error.to_string(),
    }
}

/// A progressive JPEG's note that it is decoded whole, or its refusal where its coefficients
/// (from the frame header where found in `head`, else `components` at full size) are over
/// the budget.
fn progressive(head: &[u8], size: (u32, u32), components: usize) -> Result<String, PrepareError> {
    let coefficients = match Header::read(head).map(|h| h.format) {
        Some(Format::Jpeg {
            coefficients: Some(bytes),
            ..
        }) => bytes,
        _ => u64::from(size.0.div_ceil(8) * 8) * u64::from(size.1.div_ceil(8) * 8) * 2 * components as u64,
    };
    if coefficients > BUDGETS.coefficient_bytes {
        return Err(PrepareError::Refused(format!(
            "this progressive JPEG's coefficients take {} MiB, over the {} MiB budget a progressive JPEG is decoded whole within; \
             a baseline JPEG or a PNG of it is prepared at any size",
            coefficients >> 20,
            BUDGETS.coefficient_bytes >> 20
        )));
    }
    Ok(format!(
        "this progressive JPEG was decoded whole (its coefficients take {} MiB, within the {} MiB budget)",
        coefficients >> 20,
        BUDGETS.coefficient_bytes >> 20
    ))
}

/// The largest of 1, 2, 4, 8 within the reduction `need`.
fn dct_scale(need: u32) -> u32 {
    [8u32, 4, 2, 1].into_iter().find(|d| *d <= need).unwrap_or(1)
}

/// A JPEG prepared. A sequential one (its frame and first scan headers in `head`) is streamed
/// by our decoder: where it gets tiles, read at full size (each tile's detail exact, and the
/// overview the box means of the pixels the tiles show); else its overview alone, decoded at
/// 1/d by the scaled IDCT, then box means. Any other through [`whole`].
pub(crate) fn jpeg<B: Read>(
    body: B,
    head: &[u8],
    options: &Options,
    allowed: &Allowed,
) -> Result<Prepared, PrepareError> {
    let Some(size) = sequential_size(head) else {
        return whole(body, head, options, allowed);
    };
    if wants_tiles(size, options) {
        return raster(Source::jpeg(body, 1)?, PictureFormat::Jpeg, options, allowed);
    }
    let mut source = Source::jpeg(body, dct_scale(step_for(size, options.max_side)))?;
    let scaled = (source.width, source.height);
    let step = step_for(scaled, options.max_side);
    let kind = Kind {
        jpeg: true,
        grey: source.grey,
        ..Kind::default()
    };
    let mut notes = Vec::new();
    let choice = allowed.choice(kind, scaled.0.max(scaled.1).div_ceil(step), &mut notes);
    let mut overview = Overview::new(scaled, step, choice)?;
    let mut row = Vec::new();
    while source.next(&mut row)? {
        overview.row(row.as_chunks::<4>().0.iter().copied())?;
    }
    let reduction = ((size.0 + scaled.0 / 2) / scaled.0.max(1)).max(1) * step;
    let (overview, encoding) = overview.finish(size, reduction, &mut notes)?;
    Ok(plain(PictureFormat::Jpeg, size, overview, notes, encoding))
}

/// A progressive (or otherwise not sequential) JPEG's overview: decoded whole by
/// jpeg-decoder at 1/d (d the largest of 1, 2, 4, 8 within the reduction the overview needs)
/// by its scaled IDCT, then box means; its colours through its embedded RGB profile, a CMYK or
/// YCCK one's inks through [`inks_to_srgb`].
fn whole<B: Read>(body: B, head: &[u8], options: &Options, allowed: &Allowed) -> Result<Prepared, PrepareError> {
    let mut decoder = jpeg_decoder::Decoder::new(BufReader::new(body));
    decoder.read_info().map_err(decode_error)?;
    let info = decoder.info().ok_or_else(|| decode_error("it has no frame header"))?;
    let size = (u32::from(info.width), u32::from(info.height));
    if size.0 == 0 || size.1 == 0 {
        return Err(decode_error("it has no pixels"));
    }
    let mut notes = Vec::new();
    if info.coding_process == jpeg_decoder::CodingProcess::DctProgressive {
        notes.push(progressive(head, size, info.pixel_format.pixel_bytes())?);
    }
    let need = step_for(size, options.max_side);
    let dct = dct_scale(need);
    let want = |side: u32| u16::try_from(side.div_ceil(dct)).unwrap_or(u16::MAX);
    let (width, height) = decoder.scale(want(size.0), want(size.1)).map_err(decode_error)?;
    decoder.set_max_decoding_buffer_size(usize::try_from(BUDGETS.picture_pixels * 4).unwrap_or(usize::MAX));
    let pixels = decoder.decode().map_err(decode_error)?;
    let format = decoder.info().map_or(info.pixel_format, |i| i.pixel_format);
    let srgb = (format != jpeg_decoder::PixelFormat::CMYK32)
        .then(|| decoder.icc_profile())
        .flatten()
        .and_then(|p| RgbProfile::parse(&p))
        .filter(|p| !p.is_srgb())
        .map(|p| ToSrgb::new(&p));
    let scaled = (u32::from(width), u32::from(height));
    let step = step_for(scaled, options.max_side);
    let kind = Kind {
        jpeg: true,
        grey: matches!(format, jpeg_decoder::PixelFormat::L8 | jpeg_decoder::PixelFormat::L16),
        ..Kind::default()
    };
    let choice = allowed.choice(kind, scaled.0.max(scaled.1).div_ceil(step), &mut notes);
    let mut overview = Overview::new(scaled, step, choice)?;
    let stride = (scaled.0 as usize * format.pixel_bytes()).max(1);
    let colour = |[r, g, b]: [u8; 3]| {
        let [r, g, b] = srgb.as_ref().map_or([r, g, b], |s| s.convert([r, g, b]));
        [r, g, b, 255]
    };
    for row in pixels.chunks_exact(stride).take(scaled.1 as usize) {
        match format {
            jpeg_decoder::PixelFormat::L8 => overview.row(row.iter().map(|&v| colour([v, v, v])))?,
            jpeg_decoder::PixelFormat::L16 => {
                overview.row(row.as_chunks::<2>().0.iter().map(|&[v, _]| colour([v, v, v])))?
            }
            jpeg_decoder::PixelFormat::RGB24 => {
                overview.row(row.as_chunks::<3>().0.iter().map(|&[r, g, b]| colour([r, g, b])))?
            }
            jpeg_decoder::PixelFormat::CMYK32 => {
                overview.row(
                    row.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|&[c, m, y, k]| inks_to_srgb(c, m, y, k)),
                )?;
            }
        }
    }
    drop(pixels);
    let reduction = ((size.0 + scaled.0 / 2) / scaled.0.max(1)).max(1) * step;
    let (overview, encoding) = overview.finish(size, reduction, &mut notes)?;
    if wants_tiles(size, options) {
        notes.push(format!(
            "tiles for progressive JPEG pictures come in a later release; the overview shows this one at 1/{reduction} of its size ({} x {} of {} x {} pixels)",
            overview.pixels.0, overview.pixels.1, size.0, size.1
        ));
    }
    Ok(plain(PictureFormat::Jpeg, size, overview, notes, encoding))
}

/// A drawing written as `encoding` says.
fn encoded(raster: &ooxml_raster::Raster, encoding: Encoding) -> Result<(&'static str, Vec<u8>), PrepareError> {
    if let Encoding::Png { .. } = encoding {
        return Ok(("png", raster.png().map_err(|e| PrepareError::Encode(e.to_string()))?));
    }
    let mut out = Out::new(raster.width(), raster.height(), encoding)?;
    for row in raster
        .premultiplied()
        .chunks_exact((raster.width() as usize * 4).max(1))
    {
        out.premultiplied(row)?;
    }
    Ok((out.format(), out.finish()?))
}

/// An EMF, WMF or SVG drawn with its long side at `max_side`: no tiles.
pub(crate) fn vector<B: Read>(
    body: B,
    format: PictureFormat,
    options: &Options,
    allowed: &Allowed,
) -> Result<Prepared, PrepareError> {
    let draw_error = |message: String| PrepareError::Decode {
        format: format.name(),
        message,
    };
    let metafile = match format {
        PictureFormat::Svg => None,
        _ => Some(options.metafile.as_deref().ok_or_else(|| {
            PrepareError::Refused(format!(
                "an {} is drawn with Office's font tables, and none were given: set Options::metafile (the session's)",
                format.name()
            ))
        })?),
    };
    let most = metafile.map_or(SVG_BYTES, |m| m.limits.max_input_bytes as u64);
    let mut data = Vec::new();
    body.take(most + 1).read_to_end(&mut data)?;
    if data.len() as u64 > most {
        return Err(PrepareError::Refused(format!(
            "this {} is over the {} MiB a vector picture is read within",
            format.name(),
            most >> 20
        )));
    }
    let mut notes = Vec::new();
    let (svg, natural) = match metafile {
        Some(metafile) => {
            let drawing =
                ooxml_metafile::draw(&data, metafile).ok_or_else(|| draw_error("its records cannot be read".into()))?;
            notes.extend(drawing.warning());
            let svg = String::from_utf8(drawing.svg()).map_err(|e| draw_error(e.to_string()))?;
            (svg, (drawing.width, drawing.height))
        }
        None => {
            let text = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&data);
            let svg = String::from_utf8(text.to_vec()).map_err(|_| draw_error("it is not UTF-8 text".into()))?;
            let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).map_err(|e| draw_error(e.to_string()))?;
            (svg, (f64::from(tree.size().width()), f64::from(tree.size().height())))
        }
    };
    let fit = if natural.0 >= natural.1 {
        Fit::Width(options.max_side)
    } else {
        Fit::Height(options.max_side)
    };
    let empty = FontSet::empty();
    let fonts = options.fonts.as_deref().unwrap_or(&empty);
    let raster = rasterise(
        &svg,
        fonts,
        &RasterOptions {
            fit,
            ..RasterOptions::default()
        },
    )
    .map_err(|e| draw_error(e.to_string()))?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let source = (natural.0.round().max(1.0) as u32, natural.1.round().max(1.0) as u32);
    let pixels = (raster.width(), raster.height());
    notes.push(format!(
        "a vector picture: drawn with its long side at {} pixels; vector pictures have no tiles",
        options.max_side
    ));
    let encoding = allowed.encoding(Kind::VECTOR, pixels.0.max(pixels.1), &mut notes);
    let (format_name, data) = encoded(&raster, encoding)?;
    let overview = Image {
        format: format_name,
        data,
        pixels,
        region: Region {
            x: 0,
            y: 0,
            width: source.0,
            height: source.1,
        },
        scale: f64::from(pixels.0) / f64::from(source.0),
    };
    Ok(plain(format, source, overview, notes, encoding))
}
