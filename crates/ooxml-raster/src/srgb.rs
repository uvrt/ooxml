//! Owns: a drawing's embedded pictures converted to sRGB through the ICC profile they carry
//! before it is rasterised ([`SrgbPictures`]), as pptx2svg 0.3.10's `iccimages.srgb_images`
//! hands resvg its slides: resvg reads a picture's samples as sRGB whatever profile it
//! carries, and PowerPoint converts them (measured: pptx2svg's `make_exposed_probe`). Each
//! `data:image/png|jpeg|jpg;base64,…` picture whose profile is a matrix/TRC one other than
//! sRGB ([`crate::icc`]) is decoded, converted and embedded again as an untagged PNG:
//! - a PNG: 8-bit truecolour with or without alpha, unfiltered here (16-bit and interlaced
//!   ones are left alone); a palette PNG has only its palette converted, its other chunks
//!   kept but its colour tags (`iCCP`, `gAMA`, `cHRM`, `sRGB`) dropped;
//! - a JPEG: an RGB one, decoded by zune-jpeg (0.3.10 decoded it with Pillow, whose samples
//!   may differ by a level).
//!
//! Must not: change a picture it cannot convert, or the drawing's markup otherwise; be used
//! by a caller that wants pictures drawn as resvg reads them (Word's pages are drawn so).

use crate::icc::{embedded_profile, RgbProfile, ToSrgb};
use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::Mutex;

/// How many converted pictures are kept (a deck repeats its pictures across slides).
const KEPT: usize = 64;

/// Pictures converted to sRGB, the conversions of the last [`KEPT`] kept.
#[derive(Debug, Default)]
pub struct SrgbPictures {
    /// By the picture's base64 text: its converted base64 text, `None` where it is kept as is.
    kept: Mutex<HashMap<String, Option<String>>>,
}

impl SrgbPictures {
    /// `svg` with every embedded picture that carries a non-sRGB matrix/TRC profile replaced
    /// by the same picture converted to sRGB; `svg` itself where none does.
    pub fn convert<'s>(&self, svg: &'s str) -> Cow<'s, str> {
        if !svg.contains("base64,") {
            return Cow::Borrowed(svg);
        }
        let mut out = String::new();
        let mut copied = 0;
        let mut from = 0;
        while let Some(found) = svg.get(from..).and_then(|rest| rest.find("data:image/")) {
            let start = from + found;
            let after = start + "data:image/".len();
            let Some(rest) = svg.get(after..) else { break };
            let Some(kind) = ["png;base64,", "jpeg;base64,", "jpg;base64,"]
                .into_iter()
                .find(|k| rest.starts_with(k))
            else {
                from = after;
                continue;
            };
            let text_start = after + kind.len();
            let tail = svg.get(text_start..).unwrap_or_default();
            let length = tail
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
                .count();
            from = text_start + length;
            if length == 0 {
                continue;
            }
            let encoded = tail.get(..length).unwrap_or_default();
            if let Some(converted) = self.converted(encoded) {
                out.push_str(svg.get(copied..start).unwrap_or_default());
                out.push_str("data:image/png;base64,");
                out.push_str(&converted);
                copied = from;
            }
        }
        if copied == 0 {
            return Cow::Borrowed(svg);
        }
        out.push_str(svg.get(copied..).unwrap_or_default());
        Cow::Owned(out)
    }

    fn converted(&self, encoded: &str) -> Option<String> {
        if let Some(found) = self.kept.lock().ok().and_then(|kept| kept.get(encoded).cloned()) {
            return found;
        }
        let made = decode_base64(encoded).and_then(|data| srgb_picture(&data)).map(|png| {
            let mut text = String::new();
            encode_base64(&png, &mut text);
            text
        });
        if let Ok(mut kept) = self.kept.lock() {
            if kept.len() >= KEPT {
                kept.clear();
            }
            kept.insert(encoded.to_owned(), made.clone());
        }
        made
    }
}

/// `data` converted to sRGB as a PNG; `None` where there is nothing to convert or it cannot
/// be converted here.
#[must_use]
pub fn srgb_picture(data: &[u8]) -> Option<Vec<u8>> {
    let profile = RgbProfile::parse(&embedded_profile(data)?)?;
    if profile.is_srgb() {
        return None;
    }
    let to = ToSrgb::new(&profile);
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(data, &to)
    } else if data.starts_with(b"\xff\xd8") {
        jpeg(data, &to)
    } else {
        None
    }
}

fn jpeg(data: &[u8], to: &ToSrgb) -> Option<Vec<u8>> {
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(data));
    decoder.decode_headers().ok()?;
    // Pillow's "RGB" mode: a colour JPEG, not a grey or a CMYK one
    if !matches!(decoder.input_colorspace()?, ColorSpace::YCbCr | ColorSpace::RGB) {
        return None;
    }
    let pixels = decoder.decode().ok()?;
    let (width, height) = decoder.dimensions()?;
    if decoder.output_colorspace()? != ColorSpace::RGB {
        return None;
    }
    encode_png(
        u32::try_from(width).ok()?,
        u32::try_from(height).ok()?,
        &to.convert_pixels(&pixels, 3),
        3,
    )
}

/// A PNG's chunks, `(tag, body)`, in order.
fn chunks(data: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut out = Vec::new();
    let mut at = 8;
    while at + 8 <= data.len() {
        let Some(length) = data
            .get(at..at + 4)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map(|b| u32::from_be_bytes(b) as usize)
        else {
            break;
        };
        let (Some(tag), body) = (
            data.get(at + 4..at + 8),
            data.get(at + 8..(at + 8 + length).min(data.len())),
        ) else {
            break;
        };
        out.push((tag, body.unwrap_or_default()));
        at += 12 + length;
    }
    out
}

fn png(data: &[u8], to: &ToSrgb) -> Option<Vec<u8>> {
    let all = chunks(data);
    let header = all
        .iter()
        .find(|(t, b)| *t == b"IHDR" && b.len() >= 13)
        .map(|(_, b)| *b)?;
    let word = |at: usize| {
        header
            .get(at..at + 4)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map(u32::from_be_bytes)
    };
    let (width, height) = (word(0)?, word(4)?);
    let (depth, colour, interlace) = (*header.get(8)?, *header.get(9)?, *header.get(12)?);
    if colour == 3 {
        // a palette picture: only its colours need converting, the rest is kept
        let palette = all.iter().find(|(t, _)| *t == b"PLTE").map(|(_, b)| *b)?;
        let converted = to.convert_pixels(palette.get(..palette.len() / 3 * 3)?, 3);
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        for (tag, body) in &all {
            match *tag {
                b"iCCP" | b"gAMA" | b"cHRM" | b"sRGB" => {}
                b"PLTE" => chunk(&mut out, tag, &converted),
                _ => chunk(&mut out, tag, body),
            }
        }
        return Some(out);
    }
    let channels = match colour {
        2 => 3,
        6 => 4,
        _ => return None,
    };
    if depth != 8 || interlace != 0 {
        return None;
    }
    let compressed: Vec<u8> = all
        .iter()
        .filter(|(t, _)| *t == b"IDAT")
        .flat_map(|(_, b)| b.iter().copied())
        .collect();
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(compressed.as_slice())
        .read_to_end(&mut raw)
        .ok()?;
    let pixels = unfilter(&raw, width as usize, height as usize, channels)?;
    // a truecolour tRNS keys one exact colour, which the conversion moves: it is dropped
    // with the other ancillary chunks, and that colour draws opaque
    encode_png(width, height, &to.convert_pixels(&pixels, channels), channels)
}

fn unfilter(raw: &[u8], width: usize, height: usize, channels: usize) -> Option<Vec<u8>> {
    let stride = width * channels;
    if raw.len() < height * (stride + 1) {
        return None;
    }
    let mut out = vec![0u8; height * stride];
    let mut previous = vec![0u8; stride];
    for row in 0..height {
        let start = row * (stride + 1);
        let kind = *raw.get(start)?;
        let mut line = raw.get(start + 1..start + 1 + stride)?.to_vec();
        for i in 0..stride {
            let back = |of: &[u8]| i.checked_sub(channels).and_then(|j| of.get(j)).copied().unwrap_or(0);
            let (left, up, up_left) = (back(&line), previous.get(i).copied().unwrap_or(0), back(&previous));
            let add = match kind {
                0 => 0,
                1 => left,
                2 => up,
                #[allow(clippy::cast_possible_truncation)]
                3 => ((u16::from(left) + u16::from(up)) >> 1) as u8,
                4 => {
                    let (a, b, c) = (i16::from(left), i16::from(up), i16::from(up_left));
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    if pa <= pb && pa <= pc {
                        left
                    } else if pb <= pc {
                        up
                    } else {
                        up_left
                    }
                }
                _ => return None,
            };
            if let Some(value) = line.get_mut(i) {
                *value = value.wrapping_add(add);
            }
        }
        out.get_mut(row * stride..(row + 1) * stride)?.copy_from_slice(&line);
        previous = line;
    }
    Some(out)
}

/// Packed RGB (`channels` 3) or RGBA (4) as an untagged 8-bit PNG, every row unfiltered.
fn encode_png(width: u32, height: u32, pixels: &[u8], channels: usize) -> Option<Vec<u8>> {
    let stride = width as usize * channels;
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    for row in pixels.chunks_exact(stride).take(height as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
    z.write_all(&raw).ok()?;
    let idat = z.finish().ok()?;
    let mut header = Vec::with_capacity(13);
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([8, if channels == 4 { 6 } else { 2 }, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    Some(out)
}

fn chunk(out: &mut Vec<u8>, tag: &[u8], body: &[u8]) {
    out.extend(u32::try_from(body.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(body);
    let mut crc = flate2::Crc::new();
    crc.update(tag);
    crc.update(body);
    out.extend(crc.sum().to_be_bytes());
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode_base64(bytes: &[u8], out: &mut String) {
    for chunk in bytes.chunks(3) {
        let b = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let n = (b(0) << 16) | (b(1) << 8) | b(2);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(
                    ALPHABET.get(((n >> shift) & 63) as usize).copied().unwrap_or(b'A'),
                ));
            } else {
                out.push('=');
            }
        }
    }
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes().filter(|b| *b != b'=') {
        let value = u32::try_from(ALPHABET.iter().position(|a| *a == c)?).ok()?;
        acc = (acc << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            #[allow(clippy::cast_possible_truncation)]
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icc::tests::{profile, ADOBE};

    /// A 2 x 1 RGB PNG of `pixels` carrying `icc` (iCCP), its rows filtered `Sub`.
    fn tagged_png(pixels: [[u8; 3]; 2], icc: &[u8]) -> Vec<u8> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
        z.write_all(icc).unwrap_or_default();
        let mut iccp = b"test\0\0".to_vec();
        iccp.extend(z.finish().unwrap_or_default());
        let [a, b] = pixels;
        let row = [
            1,
            a[0],
            a[1],
            a[2],
            b[0].wrapping_sub(a[0]),
            b[1].wrapping_sub(a[1]),
            b[2].wrapping_sub(a[2]),
        ];
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
        z.write_all(&row).unwrap_or_default();
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        chunk(&mut out, b"IHDR", &[0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
        chunk(&mut out, b"iCCP", &iccp);
        chunk(&mut out, b"IDAT", &z.finish().unwrap_or_default());
        chunk(&mut out, b"IEND", &[]);
        out
    }

    /// An Adobe RGB PNG in a drawing is embedded again converted, untagged; a picture
    /// without a profile, and the rest of the drawing, are left as they are.
    #[test]
    fn a_tagged_picture_is_converted_and_the_rest_kept() {
        let png = tagged_png([[0, 255, 0], [128, 128, 128]], &profile(ADOBE, 563.0 / 256.0));
        let mut text = String::new();
        encode_base64(&png, &mut text);
        assert_eq!(decode_base64(&text).as_deref(), Some(png.as_slice()));
        let svg = format!(
            "<svg><image href=\"data:image/png;base64,{text}\"/><image href=\"data:image/png;base64,AAAA\"/></svg>"
        );
        let pictures = SrgbPictures::default();
        let out = pictures.convert(&svg);
        assert_ne!(out, svg);
        assert!(out.ends_with("<image href=\"data:image/png;base64,AAAA\"/></svg>"));
        let start = out.find("base64,").unwrap_or(0) + 7;
        let end = start + out.get(start..).and_then(|r| r.find('"')).unwrap_or(0);
        let converted = decode_base64(out.get(start..end).unwrap_or_default()).unwrap_or_default();
        assert!(embedded_profile(&converted).is_none(), "untagged");
        let all = chunks(&converted);
        let idat: Vec<u8> = all
            .iter()
            .filter(|(t, _)| *t == b"IDAT")
            .flat_map(|(_, b)| b.to_vec())
            .collect();
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(idat.as_slice())
            .read_to_end(&mut raw)
            .unwrap_or_default();
        let to = ToSrgb::new(&RgbProfile::parse(&profile(ADOBE, 563.0 / 256.0)).unwrap_or_else(|| panic!("profile")));
        let mut want = vec![0];
        want.extend(to.convert([0, 255, 0]));
        want.extend(to.convert([128, 128, 128]));
        assert_eq!(raw, want);
        assert_eq!(pictures.convert("<svg/>"), "<svg/>");
    }
}
