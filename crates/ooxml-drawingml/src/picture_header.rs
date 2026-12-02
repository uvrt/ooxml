//! Owns: what a picture's header says of it -- its width and height in pixels and the
//! density it states (PNG, JPEG, GIF and BMP; ooxml-common's `imagemeta`) -- which the reads
//! report and the painter sizes a picture by (`ooxml-render`'s `natural_size_pt`).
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

#[cfg(test)]
mod tests {
    use super::{image_pixel_size, pixels_and_density};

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
