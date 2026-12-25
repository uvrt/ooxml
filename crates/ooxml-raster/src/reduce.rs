//! Owns: a picture over its decode budget ([`crate::budget`]) decoded at a reduced size without
//! its whole pixels ever held: a PNG read row by row and box-averaged over 2^k x 2^k blocks as
//! the rows arrive; a JPEG decoded by jpeg-decoder's scaled IDCT (1/2 to 1/8), then
//! box-averaged further where 1/8 is not enough. Pixels are premultiplied as resvg
//! premultiplies a decoded picture (tiny-skia's `premultiply_u8`), and the result is handed to
//! resvg as it is ([`usvg::DecodedImage`]).
//!
//! A picture small enough to look at ([`small`]): its colours by place, for a caller that weighs
//! what lies over it without drawing it.
//!
//! And the box averages themselves ([`Blocks`]), for a caller that streams rows of its own
//! (`ooxml-prepare`'s overviews and scaled tiles).
//!
//! Must not: decode a picture within its budget (resvg does, as always), or hold more than a
//! row of its source beside the reduced pixels (a JPEG: jpeg-decoder's scaled planes).

use crate::budget::{Format, Header, BUDGETS};
use resvg::tiny_skia::ColorU8;
use std::io::Cursor;
use usvg::DecodedImage;

/// A picture's row, as it is reduced.
#[derive(Debug, Clone, Copy)]
pub enum Row<'a> {
    /// Premultiplied RGBA pixels.
    Pixels(&'a [[u8; 4]]),
    /// One bit a pixel, the first highest; bits past the end are 0.
    Bits {
        /// The bits.
        packed: &'a [u8],
        /// What a 0 and a 1 show, premultiplied RGBA.
        colours: [[u8; 4]; 2],
    },
}

impl Row<'_> {
    /// The sums of each `step` pixels of the first `width` into `out`: channel by channel, or,
    /// for bits, how many are 1.
    fn sums(&self, width: usize, step: usize, out: &mut Vec<u32>) {
        out.clear();
        match self {
            Row::Pixels(pixels) => {
                for block in pixels.get(..width).unwrap_or(pixels).chunks(step) {
                    let mut sums = [0; 4];
                    for pixel in block {
                        for (sum, value) in sums.iter_mut().zip(pixel) {
                            *sum += u32::from(*value);
                        }
                    }
                    out.extend(sums);
                }
            }
            Row::Bits { packed, .. } if step.is_multiple_of(8) => {
                // whole bytes a block, but for the last block's end
                let ones = |bytes: &[u8]| bytes.iter().map(|b| b.count_ones()).sum::<u32>();
                let (whole, rest) = packed.split_at_checked(width / 8).unwrap_or((packed, &[]));
                out.extend(whole.chunks(step / 8).map(ones));
                if !width.is_multiple_of(8) {
                    let last = rest.first().map_or(0, |b| (b & !(0xFF >> (width % 8))).count_ones());
                    out.resize(width.div_ceil(step), 0);
                    if let Some(sum) = out.last_mut() {
                        *sum += last;
                    }
                }
            }
            Row::Bits { packed, .. } => {
                out.extend((0..width).step_by(step).map(|x| ones(packed, x, (x + step).min(width))));
            }
        }
    }
}

/// The ones among the bits `from..to` of `packed`.
fn ones(packed: &[u8], from: usize, to: usize) -> u32 {
    let (first, last) = (from / 8, to / 8);
    let byte = |i: usize| packed.get(i).copied().unwrap_or(0);
    let (head, tail) = (0xFFu8 >> (from % 8), !(0xFFu8 >> (to % 8)));
    if first == last {
        return (byte(first) & head & tail).count_ones();
    }
    (byte(first) & head).count_ones()
        + (first + 1..last).map(|i| byte(i).count_ones()).sum::<u32>()
        + (byte(last) & tail).count_ones()
}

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
    /// A row's own sums ([`Blocks::rows`]).
    across: Vec<u32>,
    /// The two colours where the rows are bits: `sums` then counts each block's ones.
    colours: Option<[[u8; 4]; 2]>,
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
            across: Vec::new(),
            colours: None,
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

    /// `row` as `times` equal rows: each averaged row they complete goes to `each`, with how many
    /// equal ones follow each other. The row's pixels are read once, whatever `times` is. A
    /// picture's rows are all pixels or all bits of the same two colours.
    ///
    /// # Errors
    /// `each`'s.
    pub fn rows<E>(
        &mut self,
        row: Row<'_>,
        mut times: usize,
        mut each: impl FnMut(&[u8], usize) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut across = std::mem::take(&mut self.across);
        row.sums(self.width, self.step, &mut across);
        self.colours = match row {
            Row::Bits { colours, .. } => Some(colours),
            Row::Pixels(_) => None,
        };
        while times > 0 {
            // the first rows end a block begun before; the whole blocks after them are equal
            let whole = if self.rows == 0 { (times / self.step).max(1) } else { 1 };
            let taken = times.min(self.step - self.rows);
            let weight = u32::try_from(taken).unwrap_or(u32::MAX);
            for (sum, value) in self.sums.iter_mut().zip(&across) {
                *sum += value * weight;
            }
            self.rows += taken;
            times -= taken * whole;
            if self.rows == self.step {
                if let Some(line) = self.flush() {
                    each(line, whole)?;
                }
            }
        }
        self.across = across;
        Ok(())
    }

    /// The blocks summed so far averaged (a last, shorter band of rows); `None` where no row
    /// is summed.
    pub fn flush(&mut self) -> Option<&[u8]> {
        if self.rows == 0 {
            return None;
        }
        self.line.clear();
        if let Some(colours) = self.colours {
            self.mixed(colours);
            self.rows = 0;
            return Some(&self.line);
        }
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

    /// The blocks' ones averaged as the two `colours` into `line`.
    fn mixed(&mut self, colours: [[u8; 4]; 2]) {
        let mean = |ones: u32, count: usize| -> [u8; 4] {
            let (ones, count) = (u64::from(ones), count as u64);
            let mut mean = colours[1];
            for (one, zero) in mean.iter_mut().zip(colours[0]) {
                let sum = count.saturating_sub(ones) * u64::from(zero) + ones * u64::from(*one);
                *one = u8::try_from((sum + count / 2) / count).unwrap_or(u8::MAX);
            }
            mean
        };
        // a block's few possible means made once, where there are fewer than blocks
        let count = self.step * self.rows;
        let means: Vec<[u8; 4]> = if count < self.out_width {
            (0..=count)
                .map(|ones| mean(u32::try_from(ones).unwrap_or(u32::MAX), count))
                .collect()
        } else {
            Vec::new()
        };
        for (column, sum) in self.sums.iter_mut().take(self.out_width).enumerate() {
            let across = self.step.min(self.width - column * self.step);
            let known = means.get(*sum as usize).filter(|_| across == self.step);
            self.line
                .extend(known.copied().unwrap_or_else(|| mean(*sum, across * self.rows)));
            *sum = 0;
        }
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

/// The longest side of a [`small`] picture, pixels.
pub const SMALL_SIDE: u32 = 512;

/// The bytes a [`small`] JPEG's decode may hold: a progressive one's coefficients, or its scaled
/// planes (64 MiB: a progressive 4:2:0 picture of 22 Mpx).
const SMALL_DECODE_BYTES: u64 = 64 * 1024 * 1024;

/// A picture decoded at a small size: its colours by place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmallPicture {
    width: usize,
    height: usize,
    /// Premultiplied RGBA.
    pixels: Vec<u8>,
}

impl SmallPicture {
    /// The bytes it holds.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.pixels.len()
    }

    /// The premultiplied pixel at `(u, v)`, fractions of its width and height; `None` outside it.
    #[must_use]
    pub fn at(&self, u: f64, v: f64) -> Option<[u8; 4]> {
        if !((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)) {
            return None;
        }
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "fractions of a side of at most 512 pixels"
        )]
        let along = |f: f64, side: usize| ((f * side as f64) as usize).min(side - 1);
        let at = along(v, self.height) * self.width + along(u, self.width);
        self.pixels.as_chunks::<4>().0.get(at).copied()
    }
}

/// `data`, a PNG or JPEG, decoded with its long side at most [`SMALL_SIDE`], never holding its
/// whole pixels; `None` where its header says it is another format, interlaced, empty or over a
/// drawing's budget for one picture ([`BUDGETS`]), where its decode would hold more than
/// 64 MiB, or where it does not decode. Nothing is decoded, nor memory taken, before the header
/// is judged; a progressive JPEG whose bytes cannot hold a bit for each block its header
/// declares is refused there too.
#[must_use]
pub fn small(data: &[u8]) -> Option<SmallPicture> {
    let header = Header::read(data)?;
    let longest = header.width.max(header.height);
    if header.width == 0 || header.height == 0 || longest > BUDGETS.side || header.pixels() > BUDGETS.picture_pixels {
        return None;
    }
    let mut halvings = 0u8;
    while longest.div_ceil(1 << halvings) > SMALL_SIDE {
        halvings += 1;
    }
    let decoded = match header.format {
        Format::Png { interlaced: false } => png(data, halvings)?,
        Format::Jpeg { coefficients, .. } => {
            // a block is 128 bytes of coefficients, and its DC scan holds at least a bit of it
            let blocks = coefficients.unwrap_or(0) / 128;
            if coefficients.is_some_and(|c| c > SMALL_DECODE_BYTES) || blocks / 8 > data.len() as u64 {
                return None;
            }
            jpeg(data, halvings, usize::try_from(SMALL_DECODE_BYTES).ok()?)?
        }
        _ => return None,
    };
    Some(SmallPicture {
        width: decoded.width() as usize,
        height: decoded.height() as usize,
        pixels: decoded.data().to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::tiny_skia::Pixmap;

    /// Runs of equal rows, as pixels and as bits, average to what the rows one by one do.
    #[test]
    fn runs_and_bits_average_as_single_rows() {
        let colours = [[255, 250, 3, 255], [10, 0, 60, 255]];
        for (width, step) in [
            (1, 1),
            (37, 1),
            (37, 2),
            (100, 3),
            (100, 8),
            (99, 16),
            (1003, 24),
            (40, 64),
        ] {
            let mut by_row = Blocks::new(width, step);
            let (mut runs, mut bits) = (by_row.clone(), by_row.clone());
            let (mut want, mut got, mut packed_got) = (Vec::new(), Vec::new(), Vec::new());
            for (i, times) in [5usize, 1, 1, 70, 3, 16, 128, 2].into_iter().enumerate() {
                // the bits past the width are set: they are no pixels
                let mut packed: Vec<u8> = (0..width.div_ceil(8)).map(|b| (b * b * 89 + i * 37) as u8).collect();
                if let Some(last) = packed.last_mut().filter(|_| width % 8 != 0) {
                    *last |= 0xFF >> (width % 8);
                }
                let row: Vec<_> = (0..width)
                    .map(|x| colours[usize::from(packed[x / 8] >> (7 - x % 8) & 1)])
                    .collect();
                for _ in 0..times {
                    want.extend(by_row.row(row.iter().copied()).unwrap_or_default());
                }
                let keep = |to: &mut Vec<u8>, line: &[u8], times| {
                    (0..times).for_each(|_| to.extend(line));
                    Ok::<(), ()>(())
                };
                runs.rows(Row::Pixels(&row), times, |line, n| keep(&mut got, line, n))
                    .unwrap();
                let packed = &packed;
                bits.rows(Row::Bits { packed, colours }, times, |line, n| {
                    keep(&mut packed_got, line, n)
                })
                .unwrap();
            }
            want.extend(by_row.flush().unwrap_or_default());
            got.extend(runs.flush().unwrap_or_default());
            packed_got.extend(bits.flush().unwrap_or_default());
            assert!(got == want, "runs, {width} by {step}");
            assert!(packed_got == want, "bits, {width} by {step}");
        }
    }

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

    /// A picture is made small by whole halvings to 512 pixels a side at most, each of its
    /// pixels where it was.
    #[test]
    fn a_small_picture_keeps_its_colours_in_their_places() {
        let (w, h) = (1200u32, 90u32);
        let halves: Vec<u8> = (0..w * h).map(|k| if k % w < w / 2 { 240 } else { 16 }).collect();
        let picture = small(&encoded(w, h, png::ColorType::Grayscale, &halves)).unwrap_or_else(|| panic!("small"));
        assert_eq!((picture.width, picture.height), (300, 23));
        assert_eq!(picture.bytes(), 300 * 23 * 4);
        assert_eq!(picture.at(0.1, 0.5), Some([240, 240, 240, 255]));
        assert_eq!(picture.at(0.9, 0.999), Some([16, 16, 16, 255]));
        assert_eq!((picture.at(1.0, 0.5), picture.at(0.5, -0.01)), (None, None));
        // a JPEG, by its scaled IDCT: blue ink beside white
        let jpeg = small(include_bytes!("../tests/data/cmyk-blue-white.jpg")).unwrap_or_else(|| panic!("small"));
        assert!(jpeg.at(0.9, 0.5).is_some_and(|p| p.iter().all(|v| *v > 250)));
        assert!(jpeg.at(0.2, 0.5).is_some_and(|p| p[0] < 40));
    }

    /// A header that lies, or a picture past the limits, is refused before anything is decoded.
    #[test]
    fn a_picture_past_the_limits_or_with_a_lying_header_is_not_made_small() {
        let good = encoded(8, 8, png::ColorType::Grayscale, &[128; 64]);
        assert!(small(&good).is_some());
        let sized = |width: u32, height: u32| {
            let mut data = good.clone();
            data[16..20].copy_from_slice(&width.to_be_bytes());
            data[20..24].copy_from_slice(&height.to_be_bytes());
            data
        };
        // over 64 Mpx, a side over 65,535, no pixels, and a size its body does not have
        for (width, height) in [(8193, 8193), (70_000, 8), (0, 8), (8, 0), (8000, 8000)] {
            assert!(small(&sized(width, height)).is_none(), "{width} x {height}");
        }
        assert!(small(&good[..40]).is_none());
        // a progressive JPEG header of 5,000 x 5,000 (SOF2, three components) and no scans: its
        // blocks need more bytes than there are
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xc2, 0, 17, 8, 0x13, 0x88, 0x13, 0x88, 3];
        jpeg.extend([1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1, 0xff, 0xd9]);
        assert!(matches!(
            Header::read(&jpeg),
            Some(Header {
                format: Format::Jpeg {
                    coefficients: Some(c),
                    ..
                },
                ..
            }) if c > SMALL_DECODE_BYTES
        ));
        assert!(small(&jpeg).is_none());
        jpeg[7..11].copy_from_slice(&[0x07, 0xd0, 0x07, 0xd0]);
        assert!(small(&jpeg).is_none());
        for data in [&b"GIF89a\x08\0\x08\0"[..], b"<svg/>", b"", b"\xff\xd8"] {
            assert!(small(data).is_none());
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
