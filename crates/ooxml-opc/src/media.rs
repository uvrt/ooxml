//! Owns: what a picture part is without decoding it: its format from its signature
//! ([`ImageFormat`]) and its pixel size from its header ([`image_size`], PNG, JPEG, GIF,
//! BMP, WebP), read from bytes in memory or from a reader of which only a prefix is read
//! ([`image_size_from`]: a JPEG's segments before its frame header are read through, never
//! kept). The one home of both: ooxml-session's image checks and
//! [`StreamedPackage`](crate::StreamedPackage)'s media descriptors read them here.
//!
//! Must not: decode an image, or read past what the header needs (and the prefix bound).

use std::io::{self, Read};

/// How many bytes of a part [`StreamedPackage`](crate::StreamedPackage) inflates at most
/// to find a picture's pixel size (a JPEG's frame header can follow large metadata
/// segments; past this the size is unknown).
pub const MEDIA_PREFIX: u64 = 1 << 20;

/// The bytes that say every format here, and every size but a JPEG's.
const HEAD: usize = 44;

/// A picture format, as its first bytes say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// GIF (87a or 89a).
    Gif,
    /// Windows bitmap.
    Bmp,
    /// WebP.
    WebP,
    /// TIFF, either byte order.
    Tiff,
    /// Enhanced metafile.
    Emf,
    /// Windows metafile, placeable or not.
    Wmf,
}

impl ImageFormat {
    /// The format the bytes `head` (a part's first bytes, [`HEAD`] of them say every
    /// format) start with, or `None`.
    #[must_use]
    pub fn of(head: &[u8]) -> Option<ImageFormat> {
        Some(if head.starts_with(b"\x89PNG\r\n\x1a\n") {
            ImageFormat::Png
        } else if head.starts_with(b"\xff\xd8") {
            ImageFormat::Jpeg
        } else if matches!(head.get(..6), Some(b"GIF87a" | b"GIF89a")) {
            ImageFormat::Gif
        } else if head.starts_with(b"BM") {
            ImageFormat::Bmp
        } else if head.get(..4) == Some(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
            ImageFormat::WebP
        } else if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
            ImageFormat::Tiff
        } else if head.starts_with(&[1, 0, 0, 0]) && head.get(40..44) == Some(b" EMF") {
            ImageFormat::Emf
        } else if head.starts_with(b"\xd7\xcd\xc6\x9a")
            || (matches!(head.get(..2), Some([1 | 2, 0])) && head.get(2..4) == Some(&[9, 0]))
        {
            ImageFormat::Wmf
        } else {
            return None;
        })
    }

    /// Its lower-case name (`png`, `jpeg`, ...).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpeg",
            ImageFormat::Gif => "gif",
            ImageFormat::Bmp => "bmp",
            ImageFormat::WebP => "webp",
            ImageFormat::Tiff => "tiff",
            ImageFormat::Emf => "emf",
            ImageFormat::Wmf => "wmf",
        }
    }
}

/// An image's pixel size from its header (PNG, JPEG, GIF, BMP, WebP), or `None`.
#[must_use]
pub fn image_size(data: &[u8]) -> Option<(u64, u64)> {
    // a slice reads without error
    image_size_from(data, u64::MAX).ok().flatten()
}

/// [`image_size`] of the bytes `reader` gives, reading no more of them than the header
/// needs and at most `max_prefix` (past it, `None`), holding a few kilobytes whatever it
/// reads.
///
/// # Errors
/// The reader's.
pub fn image_size_from(reader: impl Read, max_prefix: u64) -> io::Result<Option<(u64, u64)>> {
    Ok(image_info_from(reader, max_prefix)?.pixels)
}

/// What a picture's first bytes say of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    /// Its format ([`ImageFormat::of`]).
    pub format: Option<ImageFormat>,
    /// Its width and height in pixels ([`image_size_from`]).
    pub pixels: Option<(u64, u64)>,
}

/// The format and the pixel size of the bytes `reader` gives, from one reading of their
/// prefix (as [`image_size_from`] reads it).
///
/// # Errors
/// The reader's.
pub fn image_info_from(reader: impl Read, max_prefix: u64) -> io::Result<ImageInfo> {
    let mut window = Window {
        reader,
        buf: Vec::new(),
        base: 0,
        budget: max_prefix,
    };
    let head = window.up_to(0, HEAD)?.to_vec();
    let format = ImageFormat::of(&head);
    let pixels = if head.starts_with(b"\xff\xd8") {
        jpeg_size(&mut window)?
    } else {
        header_size(&head)
    };
    Ok(ImageInfo { format, pixels })
}

/// The pixel size every format but JPEG states in its first [`HEAD`] bytes.
fn header_size(data: &[u8]) -> Option<(u64, u64)> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") && data.get(12..16) == Some(b"IHDR") {
        return Some((u64::from(u32_at(data, 16, true)?), u64::from(u32_at(data, 20, true)?)));
    }
    if matches!(data.get(..6), Some(b"GIF87a" | b"GIF89a")) {
        return Some((u64::from(u16_at(data, 6, false)?), u64::from(u16_at(data, 8, false)?)));
    }
    if data.starts_with(b"BM") {
        let width = i32::from_le_bytes(data.get(18..22)?.try_into().ok()?);
        let height = i32::from_le_bytes(data.get(22..26)?.try_into().ok()?);
        return Some((u64::from(width.unsigned_abs()), u64::from(height.unsigned_abs())));
    }
    if data.get(..4) == Some(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        return webp_size(data);
    }
    None
}

/// A JPEG's size from its first frame header: markers walked from the start, each
/// segment before it read through.
fn jpeg_size<R: Read>(window: &mut Window<R>) -> io::Result<Option<(u64, u64)>> {
    let mut index: u64 = 2;
    // ten bytes from `index`: a marker, its length and a frame header's size
    while let Some(at) = window.get(index, 10)? {
        let at: [u8; 10] = at.try_into().unwrap_or([0; 10]);
        if at[0] != 0xFF {
            index += 1;
            continue;
        }
        let marker = at[1];
        if matches!(marker, 0xD8 | 0x01 | 0xD0..=0xD7 | 0xFF) {
            index += if marker == 0xFF { 1 } else { 2 };
            continue;
        }
        let length = u64::from(u16::from_be_bytes([at[2], at[3]]));
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let height = u16::from_be_bytes([at[5], at[6]]);
            let width = u16::from_be_bytes([at[7], at[8]]);
            return Ok(Some((u64::from(width), u64::from(height))));
        }
        index += 2 + length;
    }
    Ok(None)
}

fn webp_size(data: &[u8]) -> Option<(u64, u64)> {
    match data.get(12..16)? {
        b"VP8X" => Some((u64::from(le_at(data, 24, 3)?) + 1, u64::from(le_at(data, 27, 3)?) + 1)),
        b"VP8 " => Some((
            u64::from(u16_at(data, 26, false)? & 0x3FFF),
            u64::from(u16_at(data, 28, false)? & 0x3FFF),
        )),
        b"VP8L" => {
            let bits = le_at(data, 21, 4)?;
            Some((u64::from(bits & 0x3FFF) + 1, u64::from((bits >> 14) & 0x3FFF) + 1))
        }
        _ => None,
    }
}

fn u16_at(data: &[u8], at: usize, big: bool) -> Option<u16> {
    let b: [u8; 2] = data.get(at..at + 2)?.try_into().ok()?;
    Some(if big {
        u16::from_be_bytes(b)
    } else {
        u16::from_le_bytes(b)
    })
}

fn u32_at(data: &[u8], at: usize, big: bool) -> Option<u32> {
    let b: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
    Some(if big {
        u32::from_be_bytes(b)
    } else {
        u32::from_le_bytes(b)
    })
}

fn le_at(data: &[u8], at: usize, len: usize) -> Option<u32> {
    let bytes = data.get(at..at + len)?;
    Some(bytes.iter().rev().fold(0u32, |n, b| (n << 8) | u32::from(*b)))
}

/// Bytes dropped from the front of the window once the reading is this far past them.
const KEEP: u64 = 4096;

/// A reader read forward through a small window: bytes at an offset are asked for in
/// increasing order (never before the window), bytes skipped are read through and not
/// kept, and no more than `budget` bytes are read in all.
struct Window<R> {
    reader: R,
    /// The bytes from `base` on that were read and kept.
    buf: Vec<u8>,
    base: u64,
    /// How many more bytes may be read.
    budget: u64,
}

impl<R: Read> Window<R> {
    /// The `n` bytes at `at`, or `None` where the bytes (or the budget) end first.
    fn get(&mut self, at: u64, n: usize) -> io::Result<Option<&[u8]>> {
        let got = self.up_to(at, n)?;
        Ok((got.len() == n).then_some(got))
    }

    /// Up to `n` bytes at `at`: fewer where the bytes (or the budget) end first.
    fn up_to(&mut self, at: u64, n: usize) -> io::Result<&[u8]> {
        let end = self.base + self.buf.len() as u64;
        if at > end {
            // read through to `at`, keeping nothing
            self.buf.clear();
            self.base = end;
            let mut scratch = [0u8; 8192];
            while self.base < at {
                let want = (at - self.base).min(scratch.len() as u64);
                let got = pull(
                    &mut self.reader,
                    &mut self.budget,
                    scratch.get_mut(..want as usize).unwrap_or_default(),
                )?;
                if got == 0 {
                    return Ok(&[]);
                }
                self.base += got as u64;
            }
        } else if at >= self.base + KEEP {
            self.buf.drain(..(at - self.base) as usize);
            self.base = at;
        }
        let Some(start) = at.checked_sub(self.base).and_then(|s| usize::try_from(s).ok()) else {
            return Ok(&[]);
        };
        let need = start + n;
        while self.buf.len() < need {
            let len = self.buf.len();
            self.buf.resize(need, 0);
            let got = pull(
                &mut self.reader,
                &mut self.budget,
                self.buf.get_mut(len..).unwrap_or_default(),
            );
            let got = got.inspect_err(|_| self.buf.truncate(len))?;
            self.buf.truncate(len + got);
            if got == 0 {
                break;
            }
        }
        Ok(self.buf.get(start..need.min(self.buf.len())).unwrap_or_default())
    }
}

/// One read from `reader` into `buf`, within `budget` (less what it read): 0 at the end of
/// the bytes or the budget.
fn pull(reader: &mut impl Read, budget: &mut u64, buf: &mut [u8]) -> io::Result<usize> {
    let want = usize::try_from(*budget).unwrap_or(usize::MAX).min(buf.len());
    let Some(part) = buf.get_mut(..want).filter(|p| !p.is_empty()) else {
        return Ok(0);
    };
    loop {
        match reader.read(part) {
            Ok(got) => {
                *budget -= got as u64;
                return Ok(got);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts the bytes read from it.
    struct Counting<'a>(&'a [u8], u64);

    impl Read for Counting<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let got = self.0.read(buf)?;
            self.1 += got as u64;
            Ok(got)
        }
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend([8, 6, 0, 0, 0]);
        b
    }

    /// A JPEG with a metadata segment of `app` bytes before its frame header.
    fn jpeg(w: u16, h: u16, app: usize) -> Vec<u8> {
        let mut b = vec![0xFF, 0xD8];
        let mut left = app;
        while left > 0 {
            let n = left.min(65_000);
            b.extend([0xFF, 0xE1]);
            b.extend(((n + 2) as u16).to_be_bytes());
            b.extend(std::iter::repeat_n(0x5A, n));
            left -= n;
        }
        b.extend([0xFF, 0xC0, 0, 17, 8]);
        b.extend(h.to_be_bytes());
        b.extend(w.to_be_bytes());
        b.extend([3, 1, 0x22, 0]);
        b
    }

    fn sized(mut head: Vec<u8>, total: usize) -> Vec<u8> {
        head.resize(total, 0x33);
        head
    }

    #[test]
    fn sizes_from_a_prefix_only() {
        let gif = b"GIF89a\x07\0\x05\0".to_vec();
        let mut bmp = b"BM".to_vec();
        bmp.resize(18, 0);
        bmp.extend(12i32.to_le_bytes());
        bmp.extend((-9i32).to_le_bytes());
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
        webp.resize(24, 0);
        webp.extend([99, 0, 0, 49, 0, 0]);
        let cases = [
            (png(640, 480), (640, 480), ImageFormat::Png),
            (gif, (7, 5), ImageFormat::Gif),
            (bmp, (12, 9), ImageFormat::Bmp),
            (webp, (100, 50), ImageFormat::WebP),
            (jpeg(300, 200, 0), (300, 200), ImageFormat::Jpeg),
        ];
        for (head, size, format) in cases {
            let data = sized(head, 4 << 20);
            assert_eq!(ImageFormat::of(&data), Some(format));
            assert_eq!(image_size(&data), Some(size), "{format:?}");
            let mut counting = Counting(&data, 0);
            assert_eq!(image_size_from(&mut counting, MEDIA_PREFIX).unwrap(), Some(size));
            assert!(counting.1 <= 64, "{format:?} read {} bytes", counting.1);
        }
        // a JPEG's metadata is read through, never kept, and bounded by the prefix
        let data = sized(jpeg(30, 20, 300_000), 3 << 20);
        let mut counting = Counting(&data, 0);
        assert_eq!(image_size_from(&mut counting, MEDIA_PREFIX).unwrap(), Some((30, 20)));
        assert!(counting.1 < 301_000, "read {}", counting.1);
        let mut counting = Counting(&data, 0);
        assert_eq!(image_size_from(&mut counting, 100_000).unwrap(), None);
        assert_eq!(counting.1, 100_000);
    }

    #[test]
    fn formats_without_sizes_and_short_headers() {
        let mut emf = vec![1, 0, 0, 0];
        emf.resize(40, 0);
        emf.extend(b" EMF");
        assert_eq!(ImageFormat::of(&emf), Some(ImageFormat::Emf));
        assert_eq!(ImageFormat::of(b"\xd7\xcd\xc6\x9a\0\0"), Some(ImageFormat::Wmf));
        assert_eq!(ImageFormat::of(b"\x01\0\x09\0\0\x03"), Some(ImageFormat::Wmf));
        assert_eq!(ImageFormat::of(b"MM\0*"), Some(ImageFormat::Tiff));
        assert_eq!(ImageFormat::of(b"<svg"), None);
        assert_eq!(image_size(&emf), None);
        assert_eq!(image_size(&png(1, 1)[..20]), None);
        assert_eq!(image_size(b"\xff\xd8\xff\xe0"), None);
        assert_eq!(image_size(b""), None);
    }
}
