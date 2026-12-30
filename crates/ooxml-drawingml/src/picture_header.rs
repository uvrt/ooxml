//! Owns: what a picture's header says of it -- its width and height in pixels and the
//! density it states (PNG, JPEG, GIF and BMP; ooxml-common's `imagemeta`), and whether it
//! states one at all ([`states_density`], docx-agent's `_states_density`) -- which the reads
//! report, the painter sizes a picture by (`ooxml-render`'s `natural_size_pt`), a Word
//! picture bullet is sized by, and an inserted picture's format and natural size
//! ([`image_format`], [`natural_size`], docx-agent's) are read from.
//!
//! Must not: decode pixels, or guess a size for a format it does not read.

/// The density assumed where a picture states none, pixels an inch.
const DEFAULT_DENSITY_DPI: f64 = 144.0;
const INCHES_PER_METRE: f64 = 0.0254;

fn be32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn be16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn le16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn le32(data: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// A picture's width and height in pixels from its header (PNG, JPEG, GIF, BMP), or `None`
/// for a format not read here.
pub fn image_pixel_size(data: &[u8]) -> Option<(u32, u32)> {
    pixels_and_density(data).map(|(w, h, _, _)| (w, h))
}

/// A picture's width over its height from its header; 1 for a format not read here.
#[must_use]
pub fn proportion(data: &[u8]) -> f64 {
    match image_pixel_size(data) {
        Some((width, height)) if width > 0 && height > 0 => f64::from(width) / f64::from(height),
        _ => 1.0,
    }
}

/// A picture's width and height in pixels and its density in pixels an inch (across, down)
/// from its header (PNG, JPEG, GIF, BMP); 144 where it states none. `None` for a format not
/// read here.
pub fn pixels_and_density(data: &[u8]) -> Option<(u32, u32, f64, f64)> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return png(data);
    }
    if data.starts_with(b"\xff\xd8") {
        return jpeg(data);
    }
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        let (w, h) = (le16(data, 6)?, le16(data, 8)?);
        return (w != 0 && h != 0).then_some((u32::from(w), u32::from(h), DEFAULT_DENSITY_DPI, DEFAULT_DENSITY_DPI));
    }
    if data.starts_with(b"BM") {
        return bmp(data);
    }
    None
}

fn png(data: &[u8]) -> Option<(u32, u32, f64, f64)> {
    let (mut w, mut h) = (0, 0);
    let (mut dx, mut dy) = (DEFAULT_DENSITY_DPI, DEFAULT_DENSITY_DPI);
    let mut offset = 8usize;
    while offset + 8 <= data.len() {
        let length = usize::try_from(be32(data, offset)?).ok()?;
        let tag = data.get(offset + 4..offset + 8)?;
        let end = (offset + 8).saturating_add(length).min(data.len());
        let body = data.get(offset + 8..end)?;
        if tag == b"IHDR" && body.len() >= 8 {
            w = be32(body, 0)?;
            h = be32(body, 4)?;
        } else if tag == b"pHYs" && body.len() >= 9 {
            let (px, py, unit) = (be32(body, 0)?, be32(body, 4)?, body.get(8).copied()?);
            if unit == 1 && px != 0 && py != 0 {
                dx = f64::from(px) * INCHES_PER_METRE;
                dy = f64::from(py) * INCHES_PER_METRE;
            }
        } else if tag == b"IDAT" || tag == b"IEND" {
            break;
        }
        offset = offset.checked_add(12)?.checked_add(length)?;
    }
    (w != 0 && h != 0).then_some((w, h, dx, dy))
}

const JPEG_FRAME: [u8; 13] = [
    0xC0, 0xC1, 0xC2, 0xC3, 0xC5, 0xC6, 0xC7, 0xC9, 0xCA, 0xCB, 0xCD, 0xCE, 0xCF,
];

fn jpeg(data: &[u8]) -> Option<(u32, u32, f64, f64)> {
    let (mut dx, mut dy) = (DEFAULT_DENSITY_DPI, DEFAULT_DENSITY_DPI);
    let mut offset = 2usize;
    while offset + 4 <= data.len() {
        if data.get(offset) != Some(&0xFF) {
            offset += 1;
            continue;
        }
        let marker = *data.get(offset + 1)?;
        if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            offset += 2;
            continue;
        }
        let length = usize::from(be16(data, offset + 2)?);
        let end = (offset + 2 + length).min(data.len());
        let body = data.get((offset + 4).min(end)..end)?;
        if marker == 0xE0 && body.starts_with(b"JFIF\x00") && body.len() >= 12 {
            let units = body.get(7).copied()?;
            let (px, py) = (be16(body, 8)?, be16(body, 10)?);
            if px != 0 && py != 0 {
                if units == 1 {
                    dx = f64::from(px);
                    dy = f64::from(py);
                } else if units == 2 {
                    dx = f64::from(px) * 2.54;
                    dy = f64::from(py) * 2.54;
                }
            }
        } else if JPEG_FRAME.contains(&marker) && body.len() >= 5 {
            let (h, w) = (be16(body, 1)?, be16(body, 3)?);
            return (w != 0 && h != 0).then_some((u32::from(w), u32::from(h), dx, dy));
        } else if marker == 0xDA {
            break;
        }
        offset += 2 + length;
    }
    None
}

fn bmp(data: &[u8]) -> Option<(u32, u32, f64, f64)> {
    if data.len() < 30 {
        return None;
    }
    let header = le32(data, 14)?;
    if header < 40 || data.len() < 54 {
        if header == 12 && data.len() >= 26 {
            let (w, h) = (le16(data, 18)?, le16(data, 20)?);
            return Some((u32::from(w), u32::from(h), DEFAULT_DENSITY_DPI, DEFAULT_DENSITY_DPI));
        }
        return None;
    }
    let (w, h) = (le32(data, 18)?, le32(data, 22)?);
    let (px, py) = (le32(data, 38)?, le32(data, 42)?);
    let dx = if px > 0 {
        f64::from(px) * INCHES_PER_METRE
    } else {
        DEFAULT_DENSITY_DPI
    };
    let dy = if py > 0 {
        f64::from(py) * INCHES_PER_METRE
    } else {
        DEFAULT_DENSITY_DPI
    };
    let (w, h) = (w.unsigned_abs(), h.unsigned_abs());
    (w != 0 && h != 0).then_some((w, h, dx, dy))
}

/// Whether the file states a density (docx-agent's `_states_density`): a PNG's `pHYs` in
/// metres (before its first `IDAT`), a JFIF header with units, any BMP.
#[must_use]
pub fn states_density(data: &[u8]) -> bool {
    if data.starts_with(b"\x89PNG") {
        let mut position = 8usize;
        while position + 8 <= data.len() {
            let Some(length) = be32(data, position).and_then(|l| usize::try_from(l).ok()) else {
                return false;
            };
            match data.get(position + 4..position + 8) {
                Some(b"pHYs") => return position + 17 <= data.len() && data.get(position + 16) == Some(&1),
                Some(b"IDAT") => return false,
                _ => {}
            }
            let Some(next) = position.checked_add(12).and_then(|p| p.checked_add(length)) else {
                return false;
            };
            position = next;
        }
        return false;
    }
    if data.starts_with(b"\xff\xd8") {
        return data.len() > 13 && data.get(6..11) == Some(b"JFIF\x00") && matches!(data.get(13), Some(1 | 2));
    }
    data.starts_with(b"BM")
}

/// A picture refused for what its header says (or does not say).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PictureRefused(pub String);

/// Word's density for a picture that states none (pixels per inch).
const WORD_DPI: f64 = 96.0;

/// A picture's extension and content type by its signature, for the formats Word inserts
/// (docx-agent's `image_format`).
///
/// # Errors
/// A refusal for any other format.
pub fn image_format(data: &[u8]) -> Result<(&'static str, &'static str), PictureRefused> {
    const FORMATS: [(&[u8], &str, &str); 5] = [
        (b"\x89PNG\r\n\x1a\n", "png", "image/png"),
        (b"\xff\xd8", "jpeg", "image/jpeg"),
        (b"GIF87a", "gif", "image/gif"),
        (b"GIF89a", "gif", "image/gif"),
        (b"BM", "bmp", "image/bmp"),
    ];
    FORMATS
        .iter()
        .find(|(signature, _, _)| data.starts_with(signature))
        .map(|(_, extension, kind)| (*extension, *kind))
        .ok_or_else(|| PictureRefused("not a PNG, JPEG, GIF or BMP picture".to_owned()))
}

/// A picture's natural size in points (docx-agent's `natural_size`): its pixels at the
/// density it states in whole dots an inch (as Word takes a density in pixels per metre),
/// else at 96 dpi.
///
/// # Errors
/// A refusal when its size cannot be read.
pub fn natural_size(data: &[u8]) -> Result<(f64, f64), PictureRefused> {
    let unread = || PictureRefused("the picture's size cannot be read".to_owned());
    let (width, height, mut dx, mut dy) = pixels_and_density(data).ok_or_else(unread)?;
    if width == 0 || height == 0 {
        return Err(unread());
    }
    if !states_density(data) {
        (dx, dy) = (WORD_DPI, WORD_DPI);
    }
    let whole = |d: f64| {
        let d = d.round_ties_even();
        if d == 0.0 {
            WORD_DPI
        } else {
            d
        }
    };
    Ok((
        f64::from(width) * 72.0 / whole(dx),
        f64::from(height) * 72.0 / whole(dy),
    ))
}

#[cfg(test)]
mod tests {
    use super::{image_format, image_pixel_size, pixels_and_density, states_density};

    fn png_with(phys: Option<(u32, u8)>) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8], body: &[u8]| {
            out.extend_from_slice(&u32::try_from(body.len()).unwrap_or(0).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(body);
            out.extend_from_slice(&[0, 0, 0, 0]);
        };
        let mut header = Vec::new();
        header.extend_from_slice(&40u32.to_be_bytes());
        header.extend_from_slice(&20u32.to_be_bytes());
        header.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(b"IHDR", &header);
        if let Some((per, unit)) = phys {
            let mut body = Vec::new();
            body.extend_from_slice(&per.to_be_bytes());
            body.extend_from_slice(&per.to_be_bytes());
            body.push(unit);
            chunk(b"pHYs", &body);
        }
        chunk(b"IDAT", &[]);
        out
    }

    #[test]
    fn png_density_stated_or_not() {
        let plain = png_with(None);
        assert_eq!(image_pixel_size(&plain), Some((40, 20)));
        assert!(!states_density(&plain));
        let stated = png_with(Some((11811, 1)));
        assert!(states_density(&stated));
        let (_, _, dx, _) = pixels_and_density(&stated).unwrap_or_default();
        assert!((dx - 299.9994).abs() < 1e-3);
        assert!(!states_density(&png_with(Some((11811, 0)))));
    }

    #[test]
    fn other_formats_refused() {
        assert!(image_format(b"<svg/>").is_err());
        assert_eq!(image_format(b"GIF89a....").ok(), Some(("gif", "image/gif")));
    }

    #[test]
    fn a_header_gives_the_pixels_and_the_density_stated_else_144() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend([0, 0, 0, 13]);
        png.extend(b"IHDR");
        png.extend([0, 0, 0, 3, 0, 0, 0, 2, 8, 2, 0, 0, 0]);
        png.extend([0; 4]);
        assert_eq!(pixels_and_density(&png), Some((3, 2, 144.0, 144.0)));
        png.extend([0, 0, 0, 9]);
        png.extend(b"pHYs");
        png.extend([0, 0, 0x0B, 0x13, 0, 0, 0x0B, 0x13, 1, 0, 0, 0, 0]);
        let (_, _, dx, dy) = pixels_and_density(&png).unwrap();
        assert!((dx - 72.009).abs() < 0.001 && (dy - 72.009).abs() < 0.001);
        assert_eq!(image_pixel_size(b"GIF89a\x05\x00\x07\x00"), Some((5, 7)));
        assert_eq!(image_pixel_size(b"not a picture"), None);
    }
}
