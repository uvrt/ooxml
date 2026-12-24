//! Owns: a picture's format from its first bytes ([`sniff`]), a JPEG prepared by our decoder
//! ([`jpeg`]: its overview alone through the scaled IDCT, or read at full size where it gets
//! tiles; a progressive one in passes; a lossless one decoded whole), and a vector picture
//! drawn at the overview's size ([`vector`]).
//!
//! Must not: tile a vector picture (the record says why), or hide the passes a progressive
//! JPEG took (noted where over one).

use crate::rows::{Encoding, Out, Source};
use crate::{
    plain, raster, step_for, wants_tiles, Allowed, Image, Kind, Options, Overview, PictureFormat, PrepareError,
    Prepared, Region, Reopen,
};
use ooxml_raster::{rasterise, reading_options, Fit, FontSet, RasterOptions};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};

/// The most bytes of SVG read.
const SVG_BYTES: u64 = 16 << 20;

/// The formats prepared, as a refusal lists them.
const FORMATS: &str = "PNG, JPEG, GIF, WebP, BMP, TIFF, EMF, WMF and SVG";

/// The format `head` (a part's first bytes) starts; refused for anything unknown.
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
    // a TIFF, or a BigTIFF (its 64-bit offsets read the same way)
    if starts(b"II*\0") || starts(b"MM\0*") || starts(b"II+\0") || starts(b"MM\0+") {
        return Ok(PictureFormat::Tiff);
    }
    Err(PrepareError::Refused(format!(
        "this picture is in a format not prepared; the formats prepared are {FORMATS}: convert it to PNG first"
    )))
}

/// The largest of 1, 2, 4, 8 within the reduction `need`.
fn dct_scale(need: u32) -> u32 {
    [8u32, 4, 2, 1].into_iter().find(|d| *d <= need).unwrap_or(1)
}

/// The overview's size from a decode at 1/`d` of `size`, then box means.
fn overview_size(size: (u32, u32), d: u32, max_side: u32) -> (u32, u32) {
    let scaled = (size.0.div_ceil(d), size.1.div_ceil(d));
    let step = step_for(scaled, max_side);
    (scaled.0.div_ceil(step), scaled.1.div_ceil(step))
}

/// The DCT scale a JPEG of `size` is decoded at for its overview alone: the largest of 1, 2,
/// 4, 8 within the reduction it needs. One read in passes takes the coarsest scale that still
/// gives the overview that size (its scaled IDCT reads fewer coefficients, so a pass keeps more
/// rows; at 1/8 the DC alone).
fn overview_scale(size: (u32, u32), max_side: u32, in_passes: bool) -> u32 {
    let d = dct_scale(step_for(size, max_side));
    if !in_passes {
        return d;
    }
    let target = overview_size(size, d, max_side);
    [8u32, 4, 2]
        .into_iter()
        .filter(|&c| c > d)
        .find(|&c| overview_size(size, c, max_side) == target)
        .unwrap_or(d)
}

/// A JPEG prepared, by our decoder. Where it gets tiles, read at full size (each tile's
/// detail exact, and the overview the box means of the pixels the tiles show); else its
/// overview alone, decoded at 1/d by the scaled IDCT ([`overview_scale`]), then box means. A
/// JPEG read in passes (progressive) is noted with the passes made where they are over one.
pub(crate) fn jpeg<P: Reopen>(part: P, options: &Options, allowed: &Allowed) -> Result<Prepared, PrepareError> {
    let mut tiles = false;
    let choose = |size: (u32, u32), in_passes: bool| {
        tiles = wants_tiles(size, options);
        if tiles {
            1
        } else {
            overview_scale(size, options.max_side, in_passes)
        }
    };
    let mut source = Source::jpeg(part, choose, options.pass_bytes, None)?;
    let mut notes = std::mem::take(&mut source.notes);
    if let Some((passes, bytes)) = source.passes().filter(|p| p.0 > 1) {
        let again = if tiles {
            format!(", and is read {passes} times more for its tiles")
        } else {
            String::new()
        };
        notes.push(format!(
            "this JPEG comes in several scans (progressive): its coefficients take {} MiB at the size decoded, \
             over the {} MiB a pass keeps (pass_bytes), so it was read {passes} times for its overview{again}",
            bytes.div_ceil(1 << 20),
            options.pass_bytes >> 20
        ));
    }
    if tiles {
        source.notes.append(&mut notes);
        return raster(source, PictureFormat::Jpeg, options, allowed);
    }
    let scaled = (source.width, source.height);
    let size = source.source;
    let step = step_for(scaled, options.max_side);
    let kind = Kind {
        jpeg: true,
        grey: source.grey,
        ..Kind::default()
    };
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

/// An SVG's own size, and whether it links to a picture outside itself (which is not followed).
fn own_size(svg: &str) -> Result<((f64, f64), bool), usvg::Error> {
    let linked = AtomicBool::new(false);
    let mut reading = reading_options();
    reading.image_href_resolver.resolve_string = Box::new(|href, _| {
        linked.fetch_or(!href.starts_with('#'), Ordering::Relaxed);
        None
    });
    let size = usvg::Tree::from_str(svg, &reading)?.size();
    let size = (f64::from(size.width()), f64::from(size.height()));
    Ok((size, linked.load(Ordering::Relaxed)))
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
            let (size, linked) = own_size(&svg).map_err(|e| draw_error(e.to_string()))?;
            if linked {
                notes.push("a picture this SVG links to is not drawn: only pictures held in the SVG are".to_owned());
            }
            (svg, size)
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
