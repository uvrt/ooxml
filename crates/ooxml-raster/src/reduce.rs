//! Owns: a picture over its decode budget ([`crate::budget`]) decoded at a reduced size without
//! its whole pixels ever held: a PNG read row by row and box-averaged over 2^k x 2^k blocks as
//! the rows arrive; a JPEG decoded by jpeg-decoder's scaled IDCT (1/2 to 1/8), then
//! box-averaged further where 1/8 is not enough. Pixels are premultiplied as resvg
//! premultiplies a decoded picture (tiny-skia's `premultiply_u8`), and the result is handed to
//! resvg as it is ([`usvg::DecodedImage`]).
//!
//! And the box averages themselves ([`Blocks`]), for a caller that streams rows of its own
//! (`ooxml-prepare`'s overviews and scaled tiles).
//!
//! Must not: decode a picture within its budget (resvg does, as always), or hold more than a
//! row of its source beside the reduced pixels (a JPEG: jpeg-decoder's scaled planes).

use resvg::tiny_skia::ColorU8;
use std::io::Cursor;
use usvg::DecodedImage;

/// Rows of premultiplied RGBA pixels averaged over `step` x `step` blocks as they arrive (a
/// last block over the pixels there are), each averaged row handed back as soon as it is
/// complete: exact box means, nothing held but one row of sums and one averaged row.
#[derive(Debug, Clone)]
pub struct Blocks {
    width: usize,
    step: usize,
    out_width: usize,
    sums: Vec<u32>,
    rows: usize,
    line: Vec<u8>,
}

impl Blocks {
    /// Blocks of `step` x `step` (at least 1) over rows `width` pixels wide.
    #[must_use]
    pub fn new(width: usize, step: usize) -> Blocks {
        let step = step.max(1);
        let out_width = width.div_ceil(step);
        Blocks {
            width,
            step,
            out_width,
            sums: vec![0; out_width * 4],
            rows: 0,
            line: Vec::with_capacity(out_width * 4),
        }
    }

    /// The pixels across an averaged row.
    #[must_use]
    pub fn out_width(&self) -> usize {
        self.out_width
    }

    /// One row of premultiplied pixels; the averaged row where this one completes its blocks.
    pub fn row(&mut self, pixels: impl Iterator<Item = [u8; 4]>) -> Option<&[u8]> {
        // each block's sums in turn, `step` pixels each (no division per pixel)
        let mut blocks = self.sums.as_chunks_mut::<4>().0.iter_mut();
        let (mut block, mut taken) = (blocks.next(), 0);
        for pixel in pixels.take(self.width) {
            if taken == self.step {
                (block, taken) = (blocks.next(), 0);
            }
            if let Some(sums) = block.as_mut() {
                for (sum, value) in sums.iter_mut().zip(pixel) {
                    *sum += u32::from(value);
                }
            }
            taken += 1;
        }
        self.rows += 1;
        if self.rows == self.step {
            self.flush()
        } else {
            None
        }
    }

    /// The blocks summed so far averaged (a last, shorter band of rows); `None` where no row
    /// is summed.
    pub fn flush(&mut self) -> Option<&[u8]> {
        if self.rows == 0 {
            return None;
        }
        self.line.clear();
        for (column, sums) in self.sums.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let across = self.step.min(self.width - column * self.step);
            let count = u32::try_from(across * self.rows).unwrap_or(u32::MAX);
            for sum in sums.iter_mut() {
                self.line
                    .push(u8::try_from((*sum + count / 2) / count).unwrap_or(u8::MAX));
                *sum = 0;
            }
        }
        self.rows = 0;
        Some(&self.line)
    }
}

/// [`Blocks`]' rows kept, as one reduced picture.
struct Collected {
    blocks: Blocks,
    out: Vec<u8>,
}

impl Collected {
    fn new(width: usize, height: usize, step: usize) -> Collected {
        let blocks = Blocks::new(width, step);
        let out = Vec::with_capacity(blocks.out_width * height.div_ceil(step.max(1)) * 4);
        Collected { blocks, out }
    }

    fn row(&mut self, pixels: impl Iterator<Item = [u8; 4]>) {
        if let Some(line) = self.blocks.row(pixels) {
            self.out.extend_from_slice(line);
        }
    }

    fn finish(mut self) -> Option<DecodedImage> {
        if let Some(line) = self.blocks.flush() {
            self.out.extend_from_slice(line);
        }
        let width = u32::try_from(self.blocks.out_width).ok()?;
        let height = u32::try_from(self.out.len() / 4 / self.blocks.out_width.max(1)).ok()?;
        DecodedImage::new(width, height, self.out)
    }
}

/// A straight-alpha pixel premultiplied as tiny-skia's PNG decoder does.
#[must_use]
pub fn premultiplied(r: u8, g: u8, b: u8, a: u8) -> [u8; 4] {
    if a == u8::MAX {
        return [r, g, b, a];
    }
    let p = ColorU8::from_rgba(r, g, b, a).premultiply();
    [p.red(), p.green(), p.blue(), p.alpha()]
}

/// A PNG decoded halved `k` times, row by row (not interlaced); `None` where it cannot be.
pub(crate) fn png(data: &[u8], k: u8) -> Option<DecodedImage> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    if reader.info().interlaced {
        return None;
    }
    let (width, height) = reader.info().size();
    let (colour, _) = reader.output_color_type();
    let mut blocks = Collected::new(width as usize, height as usize, 1 << k);
    for _ in 0..height {
        let row = reader.next_row().ok()??;
        let data = row.data();
        match colour {
            png::ColorType::Rgba => blocks.row(
                data.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&[r, g, b, a]| premultiplied(r, g, b, a)),
            ),
            png::ColorType::Rgb => blocks.row(data.as_chunks::<3>().0.iter().map(|&[r, g, b]| [r, g, b, 255])),
            png::ColorType::GrayscaleAlpha => {
                blocks.row(data.as_chunks::<2>().0.iter().map(|&[g, a]| premultiplied(g, g, g, a)));
            }
            png::ColorType::Grayscale => blocks.row(data.iter().map(|g| [*g, *g, *g, 255])),
            png::ColorType::Indexed => return None,
        }
    }
    blocks.finish()
}

/// A CMYK pixel's sRGB, opaque: what its inks and key leave of white, (255 - ink)(255 - key)/255,
/// no profile. jpeg-decoder hands every CMYK JPEG's samples as inks, inverting them whether or
/// not Adobe's marker says they are stored inverted, and converts YCCK to them: as Office reads
/// them (observations/cmyk-jpeg.json, word/observations/cmyk-jpeg-word.json). Office draws them
/// through a CMYK profile: the platform's default, or one embedded; this plain conversion stands
/// in until Windows PowerPoint's default is measured (decision cmyk-jpeg-2026-12-05).
pub fn inks_to_srgb(c: u8, m: u8, y: u8, k: u8) -> [u8; 4] {
    let channel = |v: u8| u8::try_from(u16::from(255 - v) * u16::from(255 - k) / 255).unwrap_or(u8::MAX);
    [channel(c), channel(m), channel(y), 255]
}

/// A JPEG decoded halved `k` times: jpeg-decoder's scaled IDCT for up to three halvings, box
/// averages for the rest; `None` where it cannot be (its decoded planes held within
/// `most_bytes`).
pub(crate) fn jpeg(data: &[u8], k: u8, most_bytes: usize) -> Option<DecodedImage> {
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(data));
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    let scale = 1u16 << k.min(3);
    let (width, height) = decoder
        .scale(info.width.div_ceil(scale), info.height.div_ceil(scale))
        .ok()?;
    decoder.set_max_decoding_buffer_size(most_bytes);
    let pixels = decoder.decode().ok()?;
    let format = decoder.info()?.pixel_format;
    let (width, height) = (usize::from(width), usize::from(height));
    let mut blocks = Collected::new(width, height, 1 << k.saturating_sub(3));
    let stride = width * format.pixel_bytes();
    for row in pixels.chunks_exact(stride.max(1)).take(height) {
        match format {
            jpeg_decoder::PixelFormat::L8 => blocks.row(row.iter().map(|g| [*g, *g, *g, 255])),
            jpeg_decoder::PixelFormat::L16 => blocks.row(row.as_chunks::<2>().0.iter().map(|&[g, _]| [g, g, g, 255])),
            jpeg_decoder::PixelFormat::RGB24 => {
                blocks.row(row.as_chunks::<3>().0.iter().map(|&[r, g, b]| [r, g, b, 255]))
            }
            jpeg_decoder::PixelFormat::CMYK32 => {
                blocks.row(
                    row.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|&[c, m, y, k]| inks_to_srgb(c, m, y, k)),
                );
            }
        }
    }
    blocks.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::tiny_skia::Pixmap;

    /// The probe's eight ink patches (powerpoint/probes/cmyk_pictures.py) as Adobe CMYK, YCCK and
    /// CMYK without Adobe's marker, decoded whole: each patch as Office reads it (inverted
    /// whatever the marker says), through the plain conversion.
    #[test]
    fn cmyk_and_ycck_jpegs_read_their_inks_as_office_does() {
        const INKS: [[u8; 4]; 8] = [
            [0, 0, 0, 0],
            [255, 0, 0, 0],
            [0, 255, 0, 0],
            [0, 0, 255, 0],
            [0, 0, 0, 128],
            [243, 106, 15, 0],
            [40, 80, 0, 30],
            [100, 30, 180, 60],
        ];
        let files: [(&str, &[u8]); 3] = [
            ("adobe", include_bytes!("../tests/data/cmyk-patches-adobe.jpg")),
            ("ycck", include_bytes!("../tests/data/cmyk-patches-ycck.jpg")),
            ("plain", include_bytes!("../tests/data/cmyk-patches-plain.jpg")),
        ];
        for (name, data) in files {
            let image = jpeg(data, 0, usize::MAX).unwrap_or_else(|| panic!("{name}"));
            assert_eq!((image.width(), image.height()), (256, 128), "{name}");
            for (n, [c, m, y, k]) in INKS.into_iter().enumerate() {
                let (x, row) = (n % 4 * 64 + 32, n / 4 * 64 + 32);
                let at = (row * 256 + x) * 4;
                let got = &image.data()[at..at + 4];
                // a marker-less file's samples are the inks, read inverted: ink times key
                let want = if name == "plain" {
                    let dark = |v: u8| u8::try_from(u16::from(v) * u16::from(k) / 255).unwrap_or(u8::MAX);
                    [dark(c), dark(m), dark(y), 255]
                } else {
                    inks_to_srgb(c, m, y, k)
                };
                assert!(
                    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 2),
                    "{name} patch {n}: {got:?} {want:?}"
                );
            }
        }
    }

    /// A CMYK JPEG (Adobe's, as Photoshop and Pillow write it) halved by its scaled IDCT is its
    /// colours: a blue ink block (C 243, M 106, Y 15, K 0) beside a white one, as Pillow reads them.
    #[test]
    fn a_cmyk_jpeg_level_is_its_colours() {
        let data = include_bytes!("../tests/data/cmyk-blue-white.jpg");
        let image = jpeg(data, 1, usize::MAX).unwrap_or_else(|| panic!("a level"));
        assert_eq!((image.width(), image.height()), (16, 8));
        let pixel = |x: usize, y: usize| {
            let at = (y * 16 + x) * 4;
            <[u8; 4]>::try_from(&image.data()[at..at + 4]).unwrap_or_else(|e| panic!("{e}"))
        };
        let near = |got: [u8; 4], want: [u8; 4]| got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 3);
        assert!(near(pixel(3, 4), [12, 149, 240, 255]), "{:?}", pixel(3, 4));
        assert!(near(pixel(12, 4), [255, 255, 255, 255]), "{:?}", pixel(12, 4));
    }

    fn encoded(width: u32, height: u32, colour: png::ColorType, pixels: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(colour);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap_or_else(|e| panic!("{e}"));
        writer.write_image_data(pixels).unwrap_or_else(|e| panic!("{e}"));
        writer.finish().unwrap_or_else(|e| panic!("{e}"));
        out
    }

    /// A PNG reduced row by row is the block mean of its pixels as resvg decodes them, odd
    /// edges over the pixels there are.
    #[test]
    fn a_png_reduces_to_its_block_means() {
        let (w, h) = (11u32, 7u32);
        let mut state = 0x1234_5678_u32;
        let straight: Vec<u8> = (0..w * h * 4)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state.to_le_bytes()[0]
            })
            .collect();
        let data = encoded(w, h, png::ColorType::Rgba, &straight);
        let decoded = Pixmap::decode_png(&data).unwrap_or_else(|e| panic!("{e}"));
        let reduced = png(&data, 2).unwrap_or_else(|| panic!("reduced"));
        assert_eq!((reduced.width(), reduced.height()), (3, 2));
        let source = decoded.data();
        for (oy, ox) in [(0usize, 0usize), (1, 2)] {
            let mut want = [0u32; 4];
            let mut count = 0;
            for y in oy * 4..(oy * 4 + 4).min(h as usize) {
                for x in ox * 4..(ox * 4 + 4).min(w as usize) {
                    for (k, sum) in want.iter_mut().enumerate() {
                        *sum += u32::from(source[(y * w as usize + x) * 4 + k]);
                    }
                    count += 1;
                }
            }
            let at = (oy * 3 + ox) * 4;
            let got = &reduced.data()[at..at + 4];
            let want: Vec<u8> = want.iter().map(|s| ((s + count / 2) / count) as u8).collect();
            assert_eq!(got, &want[..], "block {ox}, {oy}");
        }
    }

    /// A PNG whose header says 65,535 x 65,535 and whose body is cut off is not reduced (its
    /// rows fail), without its size ever being allocated.
    #[test]
    fn a_truncated_bomb_is_unreadable() {
        let whole = encoded(4, 4, png::ColorType::Rgba, &[7; 64]);
        let mut bomb = whole.get(..33).unwrap_or_default().to_vec();
        bomb.splice(16..24, [65_535u32.to_be_bytes(), 65_535u32.to_be_bytes()].concat());
        bomb.extend_from_slice(whole.get(33..60).unwrap_or_default());
        assert!(png(&bomb, 3).is_none());
    }

    /// An indexed PNG streams: its palette expanded row by row.
    #[test]
    fn an_indexed_png_reduces() {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 4, 2);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_palette(vec![10, 20, 30, 50, 60, 70]);
        let mut writer = encoder.write_header().unwrap_or_else(|e| panic!("{e}"));
        writer
            .write_image_data(&[0, 0, 1, 1, 0, 0, 1, 1])
            .unwrap_or_else(|e| panic!("{e}"));
        writer.finish().unwrap_or_else(|e| panic!("{e}"));
        let reduced = png(&out, 1).unwrap_or_else(|| panic!("reduced"));
        assert_eq!(reduced.data(), &[10, 20, 30, 255, 50, 60, 70, 255][..]);
    }

    /// A grey PNG reduces to grey, opaque.
    #[test]
    fn a_grey_png_reduces_opaque() {
        let data = encoded(4, 4, png::ColorType::Grayscale, &[100; 16]);
        let reduced = png(&data, 1).unwrap_or_else(|| panic!("reduced"));
        assert_eq!(reduced.data(), &[100, 100, 100, 255].repeat(4)[..]);
    }
}
