//! Owns: a JPEG read as rows from a part read again as needed ([`JpegReader`]): a baseline
//! or extended sequential one with all its components in one scan decoded as its rows are
//! asked for; a progressive one, or a sequential one whose components come in separate scans,
//! decoded in passes over its scans ([`scan`]), each keeping the coefficients of one band of
//! MCU rows; restart markers, dequantisation, the inverse DCT at full size or scaled to 1/2,
//! 1/4 or 1/8, upsampling and colour, emitted one row of straight RGBA at a time, as
//! libjpeg-turbo's defaults do it: the accurate integer IDCT, fancy (triangle) upsampling, its
//! fixed-point YCbCr tables, and when scaled, a subsampled component decoded at a larger IDCT
//! size instead of upsampled. libjpeg's block smoothing is not done: it smooths only a
//! progressive JPEG whose scans leave a low coefficient unfinished, so such a file's rows
//! differ from its; every complete one's are the same.
//!
//! The IDCT is written from the published algorithm (C. Loeffler, A. Ligtenberg, G. Moschytz,
//! "Practical fast 1-D DCT algorithms with 11 multiplications", ICASSP 1989) in 13-bit fixed
//! point with two extra bits between passes, and the reduced 4-, 2- and 1-point outputs from
//! the same even/odd decomposition; markers, Huffman coding, progressive scans and the colour
//! transforms from ITU T.81 (Annex A, B, C, F, G) and Adobe's APP14. Integer only: the same
//! bytes everywhere.
//!
//! Must not: hold the file (it reads through a 64 KiB buffer), hold more than the component
//! rows of about two MCU rows and one output line (and, for a JPEG read in passes, the band's
//! coefficients within its pass budget and a nonzero history of 8 bytes a block), allocate from
//! a header value before checking it, or panic on any bytes. An arithmetic-coded,
//! hierarchical or 12-bit JPEG is [`JpegDecodeError::Unsupported`], its message naming which; a
//! lossless one too (prepare reads it whole instead: [`JpegReader::open_any`],
//! [`crate::lossless`]); data that ends early or is corrupt is an error naming the row reached.

mod scan;

pub use scan::MAX_HISTORY_BYTES;

use crate::lossless::LosslessFrame;
use crate::Reopen;
use ooxml_raster::reduce::inks_to_srgb;
pub(crate) use scan::JpegIndex;
use scan::{Marks, Scan, ScanMarks, Store, MAX_PASSES, MAX_SCANS};
use std::io::Read;
use std::sync::Arc;

/// The most bytes of embedded ICC profile kept (a larger one is left out).
pub const MAX_ICC_BYTES: usize = 1 << 20;

/// The coefficient bytes a pass of a JPEG read in passes keeps, by default
/// ([`JpegReader::set_pass_bytes`]).
pub const PASS_BYTES: usize = 32 << 20;

/// Why a JPEG was not read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum JpegDecodeError {
    /// A JPEG of a kind this reader does not read (arithmetic coding, lossless or
    /// hierarchical, 12-bit, an unusual sampling, a progressive one over its size); the
    /// message names which.
    #[error("{0}")]
    Unsupported(String),
    /// Bytes that are not a whole JPEG.
    #[error("{0}")]
    Corrupt(String),
    /// The reader failed.
    #[error("the picture could not be read: {0}")]
    Read(String),
}

type Result<T> = std::result::Result<T, JpegDecodeError>;

fn corrupt<T>(why: impl Into<String>) -> Result<T> {
    Err(JpegDecodeError::Corrupt(why.into()))
}

fn unsupported<T>(why: impl Into<String>) -> Result<T> {
    Err(JpegDecodeError::Unsupported(why.into()))
}

fn read_error(error: &std::io::Error) -> JpegDecodeError {
    JpegDecodeError::Read(error.to_string())
}

/// The colour model of the samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JpegColour {
    /// One grey component.
    Grey,
    /// YCbCr (JFIF).
    YCbCr,
    /// RGB stored as is.
    Rgb,
    /// CMYK (inks taken as stored inverted, as Office reads them).
    Cmyk,
    /// Adobe's YCCK.
    Ycck,
}

/// The natural index of each zig-zag position, then 16 more for a corrupt run past the end
/// (they land on the last coefficient).
const NATURAL: [usize; 80] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54,
    47, 55, 62, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63,
];

/// A Huffman table: a 9-bit lookup and the canonical codes' limits per length.
#[derive(Debug, Clone)]
struct Huffman {
    /// For each 9-bit prefix: (length << 8) | symbol, 0 where the code is longer.
    fast: [u16; 512],
    /// The largest code of each length (-1 for none), and past 16 a sentinel.
    max: [i32; 18],
    /// The symbol index of each length's first code, less that code.
    offset: [i32; 17],
    symbols: [u8; 256],
}

impl Huffman {
    fn new(counts: &[u8; 16], symbols: &[u8]) -> Result<Huffman> {
        let mut table = Huffman {
            fast: [0; 512],
            max: [-1; 18],
            offset: [0; 17],
            symbols: [0; 256],
        };
        let (dst, _) = table.symbols.split_at_mut(symbols.len().min(256));
        dst.copy_from_slice(symbols.get(..dst.len()).unwrap_or_default());
        let (mut code, mut k) = (0i32, 0i32);
        for (length, &count) in (1usize..).zip(counts) {
            let count = i32::from(count);
            if let (Some(offset), Some(max)) = (table.offset.get_mut(length), table.max.get_mut(length)) {
                *offset = k - code;
                *max = if count > 0 { code + count - 1 } else { -1 };
            }
            for _ in 0..count {
                if length <= 9 {
                    let shift = 9 - length;
                    let first = usize::try_from(code << shift).unwrap_or(usize::MAX);
                    let symbol = table
                        .symbols
                        .get(usize::try_from(k).unwrap_or(256))
                        .copied()
                        .unwrap_or(0);
                    let entry = (u16::try_from(length).unwrap_or(0) << 8) | u16::from(symbol);
                    for slot in table.fast.iter_mut().skip(first).take(1 << shift) {
                        *slot = entry;
                    }
                }
                code += 1;
                k += 1;
            }
            if code > 1 << length {
                return corrupt("a Huffman table has more codes than its lengths allow");
            }
            code <<= 1;
        }
        table.max[17] = i32::MAX;
        Ok(table)
    }
}

/// The entropy-coded bits, read through the buffer: a marker met stops the data, and zeros
/// follow it (and the end of the reader) so that running past them is seen, not read.
struct Bits<R> {
    src: R,
    /// Bytes read ahead (64 KiB), `pos..len` not yet used.
    buf: Vec<u8>,
    pos: usize,
    len: usize,
    /// Valid bits at the top.
    acc: u64,
    n: u32,
    /// Of the `n`, the last this many are padding.
    padding: u32,
    marker: Option<u8>,
    ended: bool,
    /// Bytes read from `src` so far.
    read: u64,
}

/// Where a reader of the entropy-coded bits is: the next byte's offset in the part, and the
/// bits held, so that a later read of the same part can resume there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Place {
    offset: u64,
    acc: u64,
    n: u32,
    padding: u32,
    marker: Option<u8>,
    ended: bool,
}

impl<R: Read> Bits<R> {
    /// Where it is.
    fn place(&self) -> Place {
        Place {
            offset: self.read - (self.len - self.pos) as u64,
            acc: self.acc,
            n: self.n,
            padding: self.padding,
            marker: self.marker,
            ended: self.ended,
        }
    }

    /// Moves forward to `place` (recorded by an earlier read of the same part).
    fn go(&mut self, place: &Place) -> Result<()> {
        let here = self.read - (self.len - self.pos) as u64;
        let Some(ahead) = place.offset.checked_sub(here) else {
            return corrupt("the part read again is not the same JPEG (its scans are elsewhere)");
        };
        self.skip(usize::try_from(ahead).unwrap_or(usize::MAX))?;
        (self.acc, self.n, self.padding, self.marker, self.ended) =
            (place.acc, place.n, place.padding, place.marker, place.ended);
        Ok(())
    }

    /// More bytes read after those left; `false` at the reader's end.
    fn refill(&mut self) -> Result<bool> {
        self.buf.copy_within(self.pos..self.len, 0);
        (self.len, self.pos) = (self.len - self.pos, 0);
        loop {
            match self.src.read(self.buf.get_mut(self.len..).unwrap_or_default()) {
                Ok(read) => {
                    self.len += read;
                    self.read += read as u64;
                    return Ok(read > 0);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(read_error(&e)),
            }
        }
    }

    fn byte(&mut self) -> Result<Option<u8>> {
        if self.pos >= self.len && !self.refill()? {
            return Ok(None);
        }
        let byte = self.buf.get(self.pos).copied();
        self.pos += 1;
        Ok(byte)
    }

    fn need(&mut self) -> Result<u8> {
        self.byte()?.map_or_else(|| corrupt("it ends inside a header"), Ok)
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes([self.need()?, self.need()?]))
    }

    fn skip(&mut self, mut len: usize) -> Result<()> {
        while len > 0 {
            if self.pos >= self.len && !self.refill()? {
                return corrupt("it ends inside a header");
            }
            let take = len.min(self.len - self.pos);
            self.pos += take;
            len -= take;
        }
        Ok(())
    }

    /// The next marker's code, past any bytes before it.
    fn marker(&mut self) -> Result<u8> {
        if let Some(marker) = self.marker.take() {
            return Ok(marker);
        }
        let mut seen_ff = false;
        while let Some(byte) = self.byte()? {
            match (seen_ff, byte) {
                (_, 0xFF) => seen_ff = true,
                (true, 0x00) | (false, _) => seen_ff = false,
                (true, code) => return Ok(code),
            }
        }
        corrupt("it ends before its image data does")
    }

    #[inline(never)]
    fn fill(&mut self) -> Result<()> {
        // the next whole bytes that fit at once, where none is 0xFF
        if self.marker.is_none() && !self.ended {
            if self.len - self.pos < 8 {
                self.refill()?;
            }
            let k = (64 - self.n) / 8;
            if let Some(&word) = self.buf.get(self.pos..self.len).and_then(|b| b.first_chunk::<8>()) {
                let word = u64::from_be_bytes(word);
                let ones = !word;
                let zero_bytes = ones.wrapping_sub(0x0101_0101_0101_0101) & !ones & 0x8080_8080_8080_8080;
                let top = !u64::MAX.checked_shr(8 * k).unwrap_or(0);
                if k > 0 && zero_bytes & top == 0 {
                    self.acc |= (word & top) >> self.n;
                    self.n += 8 * k;
                    self.pos += k as usize;
                }
            }
        }
        while self.n <= 56 {
            let mut byte = 0;
            if self.marker.is_some() || self.ended {
                self.padding += 8;
            } else {
                match self.byte()? {
                    None => {
                        self.ended = true;
                        self.padding += 8;
                    }
                    Some(0xFF) => loop {
                        match self.byte()? {
                            Some(0x00) => {
                                byte = 0xFF;
                                break;
                            }
                            Some(0xFF) => {}
                            Some(code) => {
                                self.marker = Some(code);
                                self.padding += 8;
                                break;
                            }
                            None => {
                                self.ended = true;
                                self.padding += 8;
                                break;
                            }
                        }
                    },
                    Some(b) => byte = b,
                }
            }
            self.acc |= u64::from(byte) << (56 - self.n);
            self.n += 8;
        }
        Ok(())
    }

    #[inline(always)]
    fn peek(&mut self, k: u32) -> Result<u32> {
        if self.n < k {
            self.fill()?;
        }
        Ok(u32::try_from(self.acc >> (64 - k)).unwrap_or(0))
    }

    #[inline(always)]
    fn consume(&mut self, k: u32) {
        self.acc <<= k;
        self.n -= k;
    }

    /// `s` bits as a signed value (T.81 F.2.2.1's EXTEND).
    #[inline(always)]
    fn extend(&mut self, s: u32) -> Result<i32> {
        if s == 0 {
            return Ok(0);
        }
        let v = self.peek(s)?;
        self.consume(s);
        let v = i32::try_from(v).unwrap_or(0);
        Ok(if v < 1 << (s - 1) { v - (1 << s) + 1 } else { v })
    }

    #[inline(always)]
    fn decode(&mut self, table: &Huffman) -> Result<u8> {
        let bits = self.peek(16)?;
        let fast = table.fast.get(bits as usize >> 7).copied().unwrap_or(0);
        if fast != 0 {
            self.consume(u32::from(fast >> 8));
            return Ok(fast.to_le_bytes()[0]);
        }
        for length in 10..=16u32 {
            let code = i32::try_from(bits >> (16 - length)).unwrap_or(i32::MAX);
            if code <= table.max.get(length as usize).copied().unwrap_or(-1) {
                self.consume(length);
                let at = code + table.offset.get(length as usize).copied().unwrap_or(0);
                return Ok(table
                    .symbols
                    .get(usize::try_from(at).unwrap_or(256))
                    .copied()
                    .unwrap_or(0));
            }
        }
        corrupt("its data holds a code no Huffman table has")
    }

    /// Whether padding past the data was read as data.
    fn overrun(&self) -> bool {
        self.padding > self.n
    }

    /// The next bit.
    #[inline(always)]
    fn bit(&mut self) -> Result<bool> {
        let v = self.peek(1)?;
        self.consume(1);
        Ok(v == 1)
    }

    /// The next `n` bits (0 to 16) as a number.
    #[inline(always)]
    fn bits(&mut self, n: u32) -> Result<u32> {
        if n == 0 {
            return Ok(0);
        }
        let v = self.peek(n)?;
        self.consume(n);
        Ok(v)
    }

    /// The bits held dropped: the data that follows starts at a byte (a restart marker or a
    /// scan's end).
    fn align(&mut self) {
        self.acc = 0;
        self.n = 0;
        self.padding = 0;
    }

    /// Past restart marker RST`next`, expected after `done` units.
    fn restart(&mut self, next: u8, done: usize) -> Result<()> {
        self.align();
        let marker = self.marker()?;
        if marker != 0xD0 + next {
            return corrupt(format!(
                "a restart marker is missing or out of order (RST{next} expected) after MCU {done}"
            ));
        }
        Ok(())
    }

    /// Past a scan's data not decoded, to the marker after it (restart markers skipped).
    fn skip_scan(&mut self) -> Result<()> {
        self.align();
        loop {
            let marker = self.marker()?;
            if !(0xD0..=0xD7).contains(&marker) {
                self.marker = Some(marker);
                return Ok(());
            }
        }
    }
}

impl<R: Read> Bits<R> {
    fn new(src: R) -> Bits<R> {
        Bits {
            src,
            buf: vec![0; 64 << 10],
            pos: 0,
            len: 0,
            acc: 0,
            n: 0,
            padding: 0,
            marker: None,
            ended: false,
            read: 0,
        }
    }
}

/// One component: its sampling, tables, and the rows of it held.
#[derive(Debug)]
struct Component {
    h: usize,
    v: usize,
    quant: usize,
    dc: usize,
    ac: usize,
    /// The IDCT's output side (1, 2, 4 or 8).
    size: usize,
    /// Its samples across and down at this scale.
    width: usize,
    height: usize,
    /// Its rows' padded length (whole blocks of every MCU).
    stride: usize,
    /// Output pixels per sample, across and down.
    hr: usize,
    vr: usize,
    fancy: bool,
    /// Its rows from `first` on.
    rows: Vec<u8>,
    first: usize,
    pred: i32,
}

impl Component {
    /// A component of `frame` sampled `(h, v)` of the most `(max_h, max_v)`, laid out for
    /// output at `least`/8 of the size (`mcus_across` MCUs a row); its tables still to set.
    fn new(
        frame: &Frame,
        (h, v): (usize, usize),
        (max_h, max_v): (usize, usize),
        least: usize,
        mcus_across: usize,
    ) -> Result<Component> {
        // A subsampled component is decoded at a larger IDCT size where that avoids
        // upsampling (as libjpeg-turbo does).
        let mut size = least;
        while size < 8 && (max_h * least).is_multiple_of(h * size * 2) && (max_v * least).is_multiple_of(v * size * 2) {
            size *= 2;
        }
        let (in_h, in_v) = (h * size / least, v * size / least);
        if in_h == 0 || in_v == 0 || max_h % in_h != 0 || max_v % in_v != 0 {
            return unsupported("its components' sampling factors are not whole multiples of each other");
        }
        let (hr, vr) = (max_h / in_h, max_v / in_v);
        let width = (frame.width * h * size).div_ceil(max_h * 8);
        Ok(Component {
            h,
            v,
            quant: 0,
            dc: 0,
            ac: 0,
            size,
            width,
            height: (frame.height * v * size).div_ceil(max_v * 8),
            stride: mcus_across * h * size,
            hr,
            vr,
            fancy: least > 1 && ((hr == 2 && width > 2 && vr <= 2) || (hr == 1 && vr == 2)),
            rows: Vec::new(),
            first: 0,
            pred: 0,
        })
    }

    fn held(&self) -> usize {
        self.rows.len() / self.stride.max(1)
    }

    fn row(&self, y: usize) -> &[u8] {
        let y = y.min(self.height.saturating_sub(1)).saturating_sub(self.first);
        self.rows
            .get(y * self.stride..(y + 1) * self.stride)
            .unwrap_or_default()
    }

    /// Its samples on output row `y`, upsampled to `out` (at least `width` x `hr` long);
    /// `sums` is scratch.
    #[allow(clippy::indexing_slicing, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // the slices are cut to `n` and `2n` first; every value is 0..=255 by construction
    fn line(&self, y: usize, out: &mut [u8], sums: &mut Vec<i32>) {
        let cy = y / self.vr;
        let row = self.row(cy);
        let n = self.width.min(row.len());
        let (Some(a), Some(out)) = (row.get(..n), out.get_mut(..(n * self.hr).min(out.len()))) else {
            return;
        };
        let pairs = |out: &mut [u8], s: &[i32], first: i32, last: i32, b: (i32, i32), shift: u32| {
            out[0] = first as u8;
            out[1] = ((s[0] * 3 + s[1] + b.1) >> shift) as u8;
            for (o, s) in out[2..].as_chunks_mut::<2>().0.iter_mut().zip(s.windows(3)) {
                o[0] = ((s[1] * 3 + s[0] + b.0) >> shift) as u8;
                o[1] = ((s[1] * 3 + s[2] + b.1) >> shift) as u8;
            }
            let k = s.len();
            out[2 * k - 2] = ((s[k - 1] * 3 + s[k - 2] + b.0) >> shift) as u8;
            out[2 * k - 1] = last as u8;
        };
        match (self.hr, self.vr, self.fancy) {
            (1, 1, _) => out.copy_from_slice(a),
            (2, 1, true) => {
                sums.clear();
                sums.extend(a.iter().map(|&v| i32::from(v)));
                pairs(out, sums, sums[0], sums[n - 1], (1, 2), 2);
            }
            (hr, 2, true) => {
                let upper = y.is_multiple_of(2);
                let other = self.row(if upper { cy.saturating_sub(1) } else { cy + 1 });
                sums.clear();
                sums.extend(a.iter().zip(other).map(|(&v, &w)| i32::from(v) * 3 + i32::from(w)));
                if hr == 1 {
                    let bias = if upper { 1 } else { 2 };
                    out.iter_mut()
                        .zip(sums.iter())
                        .for_each(|(o, s)| *o = ((s + bias) >> 2) as u8);
                } else {
                    pairs(out, sums, (sums[0] * 4 + 8) >> 4, (sums[n - 1] * 4 + 7) >> 4, (8, 7), 4);
                }
            }
            (hr, _, _) => {
                for (chunk, &v) in out.chunks_mut(hr).zip(a) {
                    chunk.fill(v);
                }
            }
        }
    }
}

/// YCbCr to RGB in libjpeg's fixed point (16 fraction bits, its rounding constants, and the
/// factors 1.402, 0.34414, 0.71414 and 1.772 rounded to it).
#[inline(always)]
fn ycc_rgb(y: u8, cb: u8, cr: u8) -> [u8; 3] {
    let (y, cb, cr) = (i32::from(y), i32::from(cb) - 128, i32::from(cr) - 128);
    let clamp = |v: i32| u8::try_from(v.clamp(0, 255)).unwrap_or(0);
    [
        clamp(y + ((91_881 * cr + 32_768) >> 16)),
        clamp(y + ((-22_554 * cb + 32_768 - 46_802 * cr) >> 16)),
        clamp(y + ((116_130 * cb + 32_768) >> 16)),
    ]
}

/// A JPEG's rows, read from its part as they are needed (the part read again for each pass
/// of a JPEG read in passes).
pub struct JpegReader<P: Reopen> {
    part: P,
    bits: Bits<P::Reader>,
    headers: Headers,
    frame: Frame,
    source: (u32, u32),
    size: (u32, u32),
    colour: JpegColour,
    icc: Option<Vec<u8>>,
    components: Vec<Component>,
    /// The components in the frame's order, by their place in `components`.
    order: Vec<usize>,
    mcus: (usize, usize),
    /// MCU rows decoded, MCUs decoded, the next restart marker.
    mcu_rows: usize,
    done_mcus: u32,
    next_restart: u8,
    next_y: u32,
    lines: Vec<Vec<u8>>,
    sums: Vec<i32>,
    /// A JPEG read in passes: its coefficients, the first scan's header not yet decoded, the
    /// coefficient bytes a pass keeps, and the passes made.
    store: Option<Box<Store>>,
    pending: Option<Scan>,
    pass_bytes: usize,
    passes: u32,
    /// Where each band's data is in each scan, once the first pass has read them all.
    index: Option<Arc<JpegIndex>>,
    /// The first scan's header, to lay the components out again at another scale.
    first: Scan,
}

impl<P: Reopen> std::fmt::Debug for JpegReader<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JpegReader")
            .field("source", &self.source)
            .field("size", &self.size)
            .field("colour", &self.colour)
            .field("next_y", &self.next_y)
            .field("passes", &self.passes)
            .finish_non_exhaustive()
    }
}

/// A JPEG opened: read as rows, or lossless (decoded whole by [`crate::lossless`]).
pub(crate) enum Opened<P: Reopen> {
    Rows(Box<JpegReader<P>>),
    Lossless(P, LosslessFrame),
}

/// The frame header's fields.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Frame {
    width: usize,
    height: usize,
    /// (id, h, v, quantisation table)
    components: Vec<(u8, usize, usize, usize)>,
    progressive: bool,
}

/// The part opened afresh, read past its start-of-image marker.
fn fresh<P: Reopen>(part: &mut P) -> Result<Bits<P::Reader>> {
    let mut bits = Bits::new(part.open().map_err(|e| read_error(&e))?);
    if bits.need()? != 0xFF || bits.need()? != 0xD8 {
        return corrupt("it is not a JPEG (no start-of-image marker)");
    }
    Ok(bits)
}

/// A scan's header (`len` bytes), its components found in `frame`.
fn read_scan<R: Read>(bits: &mut Bits<R>, len: usize, frame: &Frame) -> Result<Scan> {
    let count = usize::from(bits.need()?);
    if !(1..=4).contains(&count) || len != 4 + 2 * count {
        return corrupt("its scan header's length is wrong");
    }
    let mut components = Vec::with_capacity(count);
    for _ in 0..count {
        let (id, tables) = (bits.need()?, bits.need()?);
        let Some(at) = frame.components.iter().position(|c| c.0 == id) else {
            return corrupt("its scan names a component its frame does not have");
        };
        if components.iter().any(|&(c, _)| c == at) {
            return corrupt("its scan names a component twice");
        }
        components.push((at, tables));
    }
    let (ss, se, a) = (bits.need()?, bits.need()?, bits.need()?);
    Ok(Scan {
        components,
        ss: usize::from(ss),
        se: usize::from(se),
        ah: u32::from(a >> 4),
        al: u32::from(a & 15),
    })
}

impl<P: Reopen> JpegReader<P> {
    /// Opens `part` and reads its headers up to its first scan, to give rows at
    /// 1/`denominator` of its size (1, 2, 4 or 8; any other is taken as 1). A JPEG whose image
    /// comes in several scans is read in passes, `part` opened again for each after the first.
    ///
    /// # Errors
    /// [`JpegDecodeError`]: not a JPEG, one not read, a corrupt header, the part's.
    pub fn open(part: P, denominator: u32) -> Result<JpegReader<P>> {
        match JpegReader::open_any(part, denominator)? {
            Opened::Rows(reader) => Ok(*reader),
            Opened::Lossless(..) => unsupported("it is a lossless JPEG, which is decoded whole, not read as rows"),
        }
    }

    /// As [`JpegReader::open`], but a lossless JPEG (whose colour and depth are read) is
    /// handed back with its frame, for [`crate::lossless`] to decode whole.
    pub(crate) fn open_any(mut part: P, denominator: u32) -> Result<Opened<P>> {
        let mut bits = fresh(&mut part)?;
        let mut headers = Headers::default();
        let Some(len) = headers.until_scan(&mut bits)? else {
            return corrupt("it ends before its image data");
        };
        if let Some(lossless) = headers.lossless.take() {
            return Ok(Opened::Lossless(part, lossless.finish(&mut headers)?));
        }
        let Some(frame) = headers.frame.take() else {
            return corrupt("its scan comes before its frame header");
        };
        let scan = read_scan(&mut bits, len, &frame)?;
        let mut reader = JpegReader {
            part,
            bits,
            colour: colour_of(&frame, headers.jfif, headers.adobe)?,
            icc: (!headers.icc.is_empty()).then(|| std::mem::take(&mut headers.icc)),
            headers,
            frame,
            source: (0, 0),
            size: (0, 0),
            components: Vec::new(),
            order: Vec::new(),
            mcus: (0, 0),
            mcu_rows: 0,
            done_mcus: 0,
            next_restart: 0,
            next_y: 0,
            lines: Vec::new(),
            sums: Vec::new(),
            store: None,
            pending: None,
            pass_bytes: PASS_BYTES,
            passes: 0,
            index: None,
            first: scan.clone(),
        };
        reader.lay_out(scan, denominator)?;
        Ok(Opened::Rows(Box::new(reader)))
    }

    /// Gives rows at 1/`denominator` of its size instead (1, 2, 4 or 8; any other is taken
    /// as 1); before the first row only.
    ///
    /// # Errors
    /// [`JpegDecodeError::Unsupported`] after the first row, or at a sampling the scale cannot
    /// lay out.
    pub fn set_scale(&mut self, denominator: u32) -> Result<()> {
        if self.next_y > 0 || self.mcu_rows > 0 {
            return unsupported("its scale is set before its first row only");
        }
        self.components.clear();
        self.store = None;
        self.lay_out(self.first.clone(), denominator)
    }

    /// Lays out the components at the scale: in the first scan's order where it holds all of
    /// them sequentially (decoded as the rows are asked for), else in the frame's order with a
    /// coefficient store (read in passes).
    fn lay_out(&mut self, scan: Scan, denominator: u32) -> Result<()> {
        let frame = &self.frame;
        let streamed = !frame.progressive && scan.components.len() == frame.components.len();
        if streamed && (scan.ss != 0 || scan.se != 63 || scan.ah != 0 || scan.al != 0) {
            return corrupt("its scan is not a sequential one (spectral selection or approximation)");
        }
        let grey = frame.components.len() == 1;
        let max_h = if grey {
            1
        } else {
            frame.components.iter().map(|c| c.1).max().unwrap_or(1)
        };
        let max_v = if grey {
            1
        } else {
            frame.components.iter().map(|c| c.2).max().unwrap_or(1)
        };
        let least = match denominator {
            2 => 4,
            4 => 2,
            8 => 1,
            _ => 8,
        };
        let (width, height) = (frame.width, frame.height);
        self.source = (u32::try_from(width).unwrap_or(0), u32::try_from(height).unwrap_or(0));
        self.size = (
            u32::try_from((width * least).div_ceil(8)).unwrap_or(0),
            u32::try_from((height * least).div_ceil(8)).unwrap_or(0),
        );
        self.mcus = (width.div_ceil(8 * max_h), height.div_ceil(8 * max_v));
        let chosen: Vec<(usize, u8)> = if streamed {
            scan.components.clone()
        } else {
            (0..frame.components.len()).map(|c| (c, 0)).collect()
        };
        for &(at, tables) in &chosen {
            if streamed && (!self.headers.defined(0, tables >> 4) || !self.headers.defined(1, tables & 15)) {
                return corrupt("its scan uses a Huffman table it does not define");
            }
            let Some(&(_, h, v, quant)) = frame.components.get(at) else {
                return corrupt("its scan names a component its frame does not have");
            };
            let sampling = if grey { (1, 1) } else { (h, v) };
            let component = Component::new(frame, sampling, (max_h, max_v), least, self.mcus.0)?;
            self.components.push(Component {
                quant,
                dc: usize::from(tables >> 4),
                ac: usize::from(tables & 15),
                ..component
            });
        }
        // Colour works on the frame's order; the scan's order decodes.
        let mut by_frame: Vec<(usize, usize)> = chosen.iter().map(|c| c.0).zip(0..).collect();
        by_frame.sort_unstable();
        self.order = by_frame.iter().map(|&(_, scan)| scan).collect();
        if !streamed {
            let sizes: Vec<usize> = self.components.iter().map(|c| c.size).collect();
            self.store = Some(Box::new(Store::new(frame, self.mcus, (max_h, max_v), &sizes)?));
            self.pending = Some(scan);
        }
        let out = self.size.0 as usize;
        self.lines = vec![vec![0; out + 16]; chosen.len()];
        Ok(())
    }

    /// Sets the coefficient bytes a pass keeps (before the first row: the bands are laid out
    /// by the first pass; at least one MCU row's, and enough that a read takes at most 64
    /// passes): fewer bytes, more passes.
    pub fn set_pass_bytes(&mut self, bytes: usize) {
        self.pass_bytes = bytes;
    }

    /// Where each band's data is in each scan, as a read of this part recorded it (its first
    /// pass): kept for a later read of the same part, so that its first pass too decodes only
    /// its band.
    pub(crate) fn index(&self) -> Option<Arc<JpegIndex>> {
        self.index.clone()
    }

    /// Reads with `index` (from an earlier read of the same part): its bands, and each pass
    /// decoding only its band. Before the first row.
    pub(crate) fn use_index(&mut self, index: Arc<JpegIndex>) {
        if self.store.is_some() && self.passes == 0 {
            self.index = Some(index);
        }
    }

    /// The MCU rows a pass keeps: the index's, else within the pass budget, at least one and
    /// at most [`MAX_PASSES`] passes' worth.
    fn band_rows(&self) -> usize {
        if let Some(index) = &self.index {
            return index.band_rows;
        }
        self.store.as_ref().map_or(self.mcus.1, |s| {
            (self.pass_bytes / s.row_bytes().max(1))
                .max(self.mcus.1.div_ceil(MAX_PASSES))
                .max(1)
        })
    }

    /// The reads of the part a whole read of the rows takes at the pass budget: 1 for a JPEG
    /// whose components come in one sequential scan.
    #[must_use]
    pub fn passes(&self) -> u32 {
        u32::try_from(self.mcus.1.div_ceil(self.band_rows()).max(1)).unwrap_or(u32::MAX)
    }

    /// The bytes of coefficients the whole picture takes at this scale where it is read in
    /// passes (0 where it is not).
    #[must_use]
    pub fn coefficient_bytes(&self) -> usize {
        self.store.as_ref().map_or(0, |s| s.row_bytes() * self.mcus.1)
    }

    /// The bytes of its index (where each band's data is in each scan).
    fn index_bytes(&self) -> usize {
        self.index.as_ref().map_or(0, |i| i.bytes())
    }

    /// Its size in pixels at the scale asked.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Its full size in pixels.
    #[must_use]
    pub fn source_size(&self) -> (u32, u32) {
        self.source
    }

    /// Its colour model.
    #[must_use]
    pub fn colour(&self) -> JpegColour {
        self.colour
    }

    /// Its embedded ICC profile, where it has one within [`MAX_ICC_BYTES`].
    #[must_use]
    pub fn icc(&self) -> Option<&[u8]> {
        self.icc.as_deref()
    }

    /// The bytes it holds of pixels: component rows, the output's lines, and a JPEG read in
    /// passes' band of coefficients and nonzero history.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.components.iter().map(|c| c.rows.capacity()).sum::<usize>()
            + self.lines.iter().map(Vec::capacity).sum::<usize>()
            + self.store.as_ref().map_or(0, |s| s.held_bytes())
            + self.index_bytes()
    }

    /// Whether output row `y`'s samples, and those beside it, are all decoded.
    fn ready(&self, y: usize) -> bool {
        self.components.iter().all(|c| {
            let need = (y / c.vr + 1).min(c.height.saturating_sub(1));
            need < c.first + c.held()
        })
    }

    /// The next row, straight RGBA, into `out`; `false` after the last.
    ///
    /// # Errors
    /// [`JpegDecodeError`] where the data is corrupt or ends early.
    pub fn next_row(&mut self, out: &mut Vec<u8>) -> Result<bool> {
        if self.next_y >= self.size.1 {
            return Ok(false);
        }
        let y = self.next_y as usize;
        while !self.ready(y) {
            if self.mcu_rows >= self.mcus.1 {
                return corrupt("its rows cannot be completed");
            }
            self.mcu_row()?;
        }
        let width = self.size.0 as usize;
        for (c, line) in self.components.iter().zip(&mut self.lines) {
            c.line(y, line, &mut self.sums);
        }
        out.clear();
        out.reserve(width * 4);
        let mut planes = self
            .order
            .iter()
            .filter_map(|&i| self.lines.get(i))
            .map(|l| l.get(..width).unwrap_or_default());
        match (self.colour, planes.next(), planes.next(), planes.next(), planes.next()) {
            (JpegColour::Grey, Some(g), ..) => out.extend(g.iter().flat_map(|&v| [v, v, v, 255])),
            (JpegColour::Rgb, Some(r), Some(g), Some(b), _) => {
                out.extend(r.iter().zip(g).zip(b).flat_map(|((&r, &g), &b)| [r, g, b, 255]));
            }
            (JpegColour::YCbCr, Some(l), Some(cb), Some(cr), _) => {
                out.resize(width * 4, 255);
                for (o, ((&l, &cb), &cr)) in out.as_chunks_mut::<4>().0.iter_mut().zip(l.iter().zip(cb).zip(cr)) {
                    let [r, g, b] = ycc_rgb(l, cb, cr);
                    *o = [r, g, b, 255];
                }
            }
            // The inks are the stored samples inverted (as Adobe writes them, and as Office
            // reads every CMYK JPEG); YCCK's colour part gives them directly.
            (JpegColour::Cmyk, Some(c), Some(m), Some(ye), Some(k)) => {
                for (((&c, &m), &ye), &k) in c.iter().zip(m).zip(ye).zip(k) {
                    out.extend_from_slice(&inks_to_srgb(255 - c, 255 - m, 255 - ye, 255 - k));
                }
            }
            (JpegColour::Ycck, Some(l), Some(cb), Some(cr), Some(k)) => {
                for (((&l, &cb), &cr), &k) in l.iter().zip(cb).zip(cr).zip(k) {
                    let [c, m, ye] = ycc_rgb(l, cb, cr);
                    out.extend_from_slice(&inks_to_srgb(c, m, ye, 255 - k));
                }
            }
            _ => return corrupt("its components do not match its colour model"),
        }
        self.next_y += 1;
        Ok(true)
    }

    /// Decodes the next MCU row into the components' rows, first dropping the rows no
    /// longer needed (from the coefficients held, read in another pass where they are not).
    fn mcu_row(&mut self) -> Result<()> {
        let y = self.next_y as usize;
        for c in &mut self.components {
            let keep = (y / c.vr).saturating_sub(1).max(c.first);
            let drop = (keep - c.first).min(c.held());
            c.rows.drain(..drop * c.stride);
            c.first += drop;
            c.rows.resize(c.rows.len() + c.v * c.size * c.stride, 0);
        }
        if self.store.is_some() {
            return self.stored_row();
        }
        let mut coefficients = [0i16; 64];
        for mx in 0..self.mcus.0 {
            if self.headers.restart > 0 && self.done_mcus > 0 && self.done_mcus.is_multiple_of(self.headers.restart) {
                self.bits.restart(self.next_restart, self.done_mcus as usize)?;
                self.next_restart = (self.next_restart + 1) & 7;
                for c in &mut self.components {
                    c.pred = 0;
                }
            }
            for scan in 0..self.components.len() {
                let Some(c) = self.components.get(scan) else { continue };
                let (h, v, size, stride) = (c.h, c.v, c.size, c.stride);
                let base = (c.held() - v * size) * stride;
                for by in 0..v {
                    for bx in 0..h {
                        self.block(scan, &mut coefficients)?;
                        let Some(c) = self.components.get_mut(scan) else {
                            continue;
                        };
                        let quant = self.headers.quant.get(c.quant).unwrap_or(&[0; 64]);
                        let at = base + by * size * stride + (mx * h + bx) * size;
                        let out = c.rows.get_mut(at..).unwrap_or_default();
                        idct(&coefficients, quant, size, out, stride);
                    }
                }
            }
            self.done_mcus = self.done_mcus.wrapping_add(1);
            if self.bits.overrun() {
                let rows = (self.mcu_rows * 8 * self.components.iter().map(|c| c.v).max().unwrap_or(1))
                    .min(self.source.1 as usize);
                return corrupt(format!(
                    "its data ends early: it stops in its rows {rows} to {} of {}",
                    rows + 16,
                    self.source.1
                ));
            }
        }
        self.mcu_rows += 1;
        Ok(())
    }

    /// The next MCU row from the coefficients held (a pass read first where its band does
    /// not hold it).
    fn stored_row(&mut self) -> Result<()> {
        if !self.store.as_ref().is_some_and(|s| s.band.contains(&self.mcu_rows)) {
            self.pass()?;
        }
        let Some(store) = self.store.as_deref() else {
            return Ok(());
        };
        let mut coefficients = [0i16; 64];
        for (c, plane) in self.components.iter_mut().zip(&store.planes) {
            let (h, v, size, stride) = (c.h, c.v, c.size, c.stride);
            let base = (c.held() - v * size) * stride;
            let quant = plane.quant.unwrap_or([0; 64]);
            for by in 0..v {
                for col in 0..self.mcus.0 * h {
                    plane.block(&store.band, self.mcu_rows * v + by, col, &mut coefficients);
                    let at = base + by * size * stride + col * size;
                    idct(
                        &coefficients,
                        &quant,
                        size,
                        c.rows.get_mut(at..).unwrap_or_default(),
                        stride,
                    );
                }
            }
        }
        self.mcu_rows += 1;
        Ok(())
    }

    /// Reads every scan, keeping the coefficients of the band from the next MCU row on: the
    /// first pass from the reader opened, each other from the part opened again. Without an
    /// index, every block of every scan is decoded and the index recorded; with one, only the
    /// band's data in each scan.
    fn pass(&mut self) -> Result<()> {
        let band_rows = self.band_rows();
        let band = self.mcu_rows / band_rows;
        let mut scan = match self.pending.take() {
            Some(scan) => scan,
            None => {
                self.bits = fresh(&mut self.part)?;
                self.headers = Headers::default();
                let Some(len) = self.headers.until_scan(&mut self.bits)? else {
                    return corrupt("it ends before its image data");
                };
                if self.headers.frame.take().as_ref() != Some(&self.frame) {
                    return corrupt("the part read again is not the same JPEG (its frame header differs)");
                }
                read_scan(&mut self.bits, len, &self.frame)?
            }
        };
        self.passes += 1;
        let Some(store) = self.store.as_deref_mut() else {
            return Ok(());
        };
        store.begin(band, band_rows);
        let index = self.index.clone();
        let mut recorded = index.is_none().then(|| JpegIndex {
            band_rows,
            scans: Vec::new(),
        });
        for n in 1.. {
            if n > MAX_SCANS {
                return unsupported(format!("it has over {MAX_SCANS} scans"));
            }
            let h = &self.headers;
            let marks = match (&mut recorded, &index) {
                (Some(recorded), _) => {
                    recorded.scans.push(ScanMarks::default());
                    match recorded.scans.last_mut() {
                        Some(marks) => Marks::Record(marks),
                        None => continue,
                    }
                }
                (None, Some(index)) => match index.scans.get(n - 1) {
                    Some(marks) => Marks::Band(marks, band),
                    None => return corrupt("the part read again is not the same JPEG (it has more scans)"),
                },
                (None, None) => return Ok(()),
            };
            store.read(&mut self.bits, &scan, n, &h.tables, &h.quant, h.restart, marks)?;
            self.bits.align();
            let Some(len) = self.headers.until_scan(&mut self.bits)? else {
                break;
            };
            scan = read_scan(&mut self.bits, len, &self.frame)?;
        }
        if let Some(recorded) = recorded {
            self.index = Some(Arc::new(recorded));
        }
        Ok(())
    }

    /// One block of component `scan`'s coefficients (zig-zag undone, not dequantised).
    #[inline(always)]
    fn block(&mut self, scan: usize, out: &mut [i16; 64]) -> Result<()> {
        *out = [0; 64];
        let Some(c) = self.components.get_mut(scan) else {
            return Ok(());
        };
        let (Some(dc), Some(ac)) = (
            self.headers.tables[0].get(c.dc).and_then(Option::as_deref),
            self.headers.tables[1].get(c.ac).and_then(Option::as_deref),
        ) else {
            return corrupt("its scan uses a Huffman table it does not define");
        };
        let s = u32::from(self.bits.decode(dc)?);
        if s > 16 {
            return corrupt("its data holds a DC difference over 16 bits");
        }
        c.pred = c.pred.wrapping_add(self.bits.extend(s)?);
        #[allow(clippy::cast_possible_truncation)]
        {
            out[0] = c.pred as i16;
        }
        let mut k = 1;
        while k < 64 {
            let rs = self.bits.decode(ac)?;
            let (r, s) = (usize::from(rs >> 4), u32::from(rs & 15));
            if s == 0 {
                if r != 15 {
                    break;
                }
                k += 16;
                continue;
            }
            k += r;
            #[allow(clippy::cast_possible_truncation)]
            let value = self.bits.extend(s)? as i16;
            if let Some(slot) = NATURAL.get(k).and_then(|&n| out.get_mut(n)) {
                *slot = value;
            }
            k += 1;
        }
        Ok(())
    }
}

/// What the header segments before a scan say.
struct Headers {
    frame: Option<Frame>,
    lossless: Option<Lossless>,
    jfif: bool,
    adobe: Option<u8>,
    icc: Vec<u8>,
    icc_over: bool,
    quant: [[u16; 64]; 4],
    tables: [[Option<Box<Huffman>>; 4]; 2],
    restart: u32,
}

impl Default for Headers {
    fn default() -> Headers {
        Headers {
            frame: None,
            lossless: None,
            jfif: false,
            adobe: None,
            icc: Vec::new(),
            icc_over: false,
            quant: [[0; 64]; 4],
            tables: Default::default(),
            restart: 0,
        }
    }
}

impl Headers {
    /// Reads segments up to the next scan: its header's length, or `None` at the image's end.
    fn until_scan<R: Read>(&mut self, bits: &mut Bits<R>) -> Result<Option<usize>> {
        loop {
            let marker = bits.marker()?;
            if marker == 0xD8 || (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
                continue;
            }
            if marker == 0xD9 {
                return Ok(None);
            }
            let len = usize::from(bits.u16()?);
            let Some(left) = len.checked_sub(2) else {
                return corrupt("a header segment has a length under 2");
            };
            if marker == 0xDA {
                return Ok(Some(left));
            }
            let left = self.segment(bits, marker, left)?;
            bits.skip(left)?;
        }
    }

    /// Whether Huffman table `id` of `class` (0 DC, 1 AC) is defined.
    fn defined(&self, class: usize, id: u8) -> bool {
        self.tables
            .get(class)
            .and_then(|t| t.get(usize::from(id)))
            .is_some_and(Option::is_some)
    }

    /// Reads the segment of `marker` (`left` bytes) as far as it is used; the bytes left.
    fn segment<R: Read>(&mut self, bits: &mut Bits<R>, marker: u8, mut left: usize) -> Result<usize> {
        match marker {
            0xC0..=0xC3 => {
                if self.frame.is_some() || self.lossless.is_some() {
                    return corrupt("it has two frame headers");
                }
                if marker == 0xC3 {
                    self.lossless = Some(read_lossless(bits, left)?);
                } else {
                    self.frame = Some(read_frame(bits, left, marker == 0xC2)?);
                }
                return Ok(0);
            }
            0xDC => return unsupported("its height is given after its data (a DNL marker)"),
            0xC5..=0xC7 | 0xCD..=0xCF => return unsupported("it is a hierarchical JPEG"),
            0xC9..=0xCB => return unsupported("it is an arithmetic-coded JPEG"),
            0xC4 => left = self.huffman_tables(bits, left)?,
            0xDB => {
                while left >= 65 {
                    let pq = bits.need()?;
                    let wide = pq >> 4 == 1;
                    let table = self.quant.get_mut(usize::from(pq & 15));
                    let (Some(table), false) = (table, pq >> 4 > 1 || (wide && left < 129)) else {
                        return corrupt("a quantisation table header is not valid");
                    };
                    for &natural in NATURAL.iter().take(64) {
                        let v = if wide { bits.u16()? } else { u16::from(bits.need()?) };
                        if let Some(slot) = table.get_mut(natural) {
                            *slot = v;
                        }
                    }
                    left -= if wide { 129 } else { 65 };
                }
            }
            0xDD if left >= 2 => {
                self.restart = u32::from(bits.u16()?);
                left -= 2;
            }
            0xE0 | 0xE2 | 0xEE => {
                let mut data = [0u8; 14];
                let take = left.min(14);
                for d in data.iter_mut().take(take) {
                    *d = bits.need()?;
                }
                left -= take;
                match marker {
                    0xE0 => self.jfif |= data.starts_with(b"JFIF\0"),
                    0xEE if take >= 12 && data.starts_with(b"Adobe") => self.adobe = data.get(11).copied(),
                    0xE2 if take == 14 && data.starts_with(b"ICC_PROFILE\0") => {
                        if self.icc.len() + left <= MAX_ICC_BYTES && !self.icc_over {
                            for _ in 0..left {
                                self.icc.push(bits.need()?);
                            }
                            left = 0;
                        } else {
                            self.icc_over = true;
                            self.icc.clear();
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(left)
    }

    /// A DHT segment's tables (`left` bytes); the bytes left.
    fn huffman_tables<R: Read>(&mut self, bits: &mut Bits<R>, mut left: usize) -> Result<usize> {
        while left >= 17 {
            let class_id = bits.need()?;
            let mut counts = [0u8; 16];
            for c in &mut counts {
                *c = bits.need()?;
            }
            let total: usize = counts.iter().map(|&c| usize::from(c)).sum();
            if total > 256 || total + 17 > left || class_id >> 4 > 1 || class_id & 15 > 3 {
                return corrupt("a Huffman table header is not valid");
            }
            let mut symbols = [0u8; 256];
            for s in symbols.iter_mut().take(total) {
                *s = bits.need()?;
            }
            let table = Huffman::new(&counts, symbols.get(..total).unwrap_or_default())?;
            let (class, id) = (usize::from(class_id >> 4), usize::from(class_id & 15));
            if let Some(slot) = self.tables.get_mut(class).and_then(|t| t.get_mut(id)) {
                *slot = Some(Box::new(table));
            }
            left -= 17 + total;
        }
        Ok(left)
    }
}

fn read_frame<R: Read>(bits: &mut Bits<R>, len: usize, progressive: bool) -> Result<Frame> {
    let precision = bits.need()?;
    let (height, width, count) = (bits.u16()?, bits.u16()?, bits.need()?);
    if precision != 8 {
        return unsupported(format!(
            "it is a {precision}-bit JPEG (8-bit ones are read, and lossless ones of any depth)"
        ));
    }
    if height == 0 {
        return unsupported("its height is given after its data (a DNL marker)");
    }
    if width == 0 {
        return corrupt("its width is 0");
    }
    if !matches!(count, 1 | 3 | 4) || len != 6 + 3 * usize::from(count) {
        return unsupported(format!("it has {count} components (1, 3 or 4 are read)"));
    }
    let mut components = Vec::with_capacity(4);
    for _ in 0..count {
        let (id, hv, quant) = (bits.need()?, bits.need()?, bits.need()?);
        let (h, v) = (usize::from(hv >> 4), usize::from(hv & 15));
        if !(1..=4).contains(&h) || !(1..=4).contains(&v) || quant > 3 {
            return corrupt("a component's sampling factors or table are not valid");
        }
        components.push((id, h, v, usize::from(quant)));
    }
    if count > 1 && components.iter().map(|c| c.1 * c.2).sum::<usize>() > 10 {
        return corrupt("its MCU has over 10 blocks");
    }
    Ok(Frame {
        width: usize::from(width),
        height: usize::from(height),
        components,
        progressive,
    })
}

/// A lossless frame header's fields: sample bits, sides, component ids.
struct Lossless {
    precision: u8,
    width: u16,
    height: u16,
    ids: Vec<u8>,
}

/// A lossless (SOF3) frame header of `len` bytes. One libjpeg-turbo does not read either is
/// refused here: a depth outside 2 to 16 bits, a count of components other than 1, 3 or 4,
/// subsampled components.
fn read_lossless<R: Read>(bits: &mut Bits<R>, len: usize) -> Result<Lossless> {
    let precision = bits.need()?;
    let (height, width, count) = (bits.u16()?, bits.u16()?, bits.need()?);
    if !(2..=16).contains(&precision) {
        return unsupported(format!(
            "it is a lossless JPEG of {precision}-bit samples (2 to 16 bits are read)"
        ));
    }
    if height == 0 {
        return unsupported("its height is given after its data (a DNL marker)");
    }
    if width == 0 {
        return corrupt("its width is 0");
    }
    if !matches!(count, 1 | 3 | 4) || len != 6 + 3 * usize::from(count) {
        return unsupported(format!("it is a lossless JPEG of {count} components (1 or 3 are read)"));
    }
    let mut ids = Vec::with_capacity(4);
    for _ in 0..count {
        let (id, hv, _quant) = (bits.need()?, bits.need()?, bits.need()?);
        if hv != 0x11 {
            return unsupported("it is a lossless JPEG with subsampled components");
        }
        ids.push(id);
    }
    Ok(Lossless {
        precision,
        width,
        height,
        ids,
    })
}

impl Lossless {
    /// Its frame, its colour as libjpeg-turbo decides it for a lossless JPEG (measured with
    /// djpeg 3.1.2 and Pillow): one component grey; three RGB as stored, unless a JFIF marker
    /// or an Adobe transform other than 0 says YCbCr, which libjpeg-turbo does not read
    /// ("Unsupported color conversion request") and is refused; four (CMYK) refused.
    fn finish(self, headers: &mut Headers) -> Result<LosslessFrame> {
        let count = self.ids.len();
        if count == 4 {
            return unsupported("it is a lossless JPEG of four components (CMYK)");
        }
        if count == 3 && (headers.jfif || headers.adobe.is_some_and(|t| t != 0)) {
            return unsupported(
                "it is a lossless JPEG whose JFIF or Adobe marker says YCbCr, which libjpeg does not read either",
            );
        }
        Ok(LosslessFrame {
            width: u32::from(self.width),
            height: u32::from(self.height),
            components: if count == 1 { 1 } else { 3 },
            precision: self.precision,
            icc: (!headers.icc.is_empty()).then(|| std::mem::take(&mut headers.icc)),
        })
    }
}

/// The colour model, as libjpeg decides it: JFIF is YCbCr; Adobe's transform says; else
/// component ids R, G, B are RGB; four components are CMYK.
fn colour_of(frame: &Frame, jfif: bool, adobe: Option<u8>) -> Result<JpegColour> {
    Ok(match frame.components.len() {
        1 => JpegColour::Grey,
        3 if jfif => JpegColour::YCbCr,
        3 => match adobe {
            Some(0) => JpegColour::Rgb,
            Some(_) => JpegColour::YCbCr,
            None if frame.components.iter().map(|c| c.0).eq(*b"RGB") => JpegColour::Rgb,
            None => JpegColour::YCbCr,
        },
        4 => match adobe {
            Some(0) | None => JpegColour::Cmyk,
            Some(_) => JpegColour::Ycck,
        },
        n => return unsupported(format!("it has {n} components")),
    })
}

/// The IDCT's fixed-point constants: round(x * 2^13).
const F0_211: i64 = 1730;
const F0_298: i64 = 2446;
const F0_390: i64 = 3196;
const F0_509: i64 = 4176;
const F0_541: i64 = 4433;
const F0_601: i64 = 4926;
const F0_720: i64 = 5906;
const F0_765: i64 = 6270;
const F0_850: i64 = 6967;
const F0_899: i64 = 7373;
const F1_061: i64 = 8697;
const F1_175: i64 = 9633;
const F1_272: i64 = 10426;
const F1_451: i64 = 11893;
const F1_501: i64 = 12299;
const F1_847: i64 = 15137;
const F1_961: i64 = 16069;
const F2_053: i64 = 16819;
const F2_172: i64 = 17799;
const F2_562: i64 = 20995;
const F3_072: i64 = 25172;
const F3_624: i64 = 29692;

/// Fraction bits of the constants, and the extra bits kept between the passes.
const CONST: u32 = 13;
const PASS1: u32 = 2;

#[inline(always)]
fn descale(x: i64, n: u32) -> i64 {
    (x + (1 << (n - 1))) >> n
}

/// The pass's integer kept as the 32 bits the work array holds.
#[allow(clippy::cast_possible_truncation)]
#[inline(always)]
fn work(x: i64) -> i64 {
    i64::from(x as i32)
}

/// A centred sample to 0..=255, as a 10-bit wrap-around table limits it (values far out of
/// range, from corrupt data, wrap as they do in libjpeg).
#[inline(always)]
fn sample(v: i64) -> u8 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    LIMIT.get((v & 1023) as usize).copied().unwrap_or(0)
}

/// [`sample`]'s table: index `m` (a value's low 10 bits) to its sample.
#[allow(clippy::indexing_slicing)] // m < 1024
const LIMIT: [u8; 1024] = {
    let mut table = [0u8; 1024];
    let mut m = 0;
    while m < 1024 {
        #[allow(clippy::cast_possible_truncation)]
        {
            table[m] = if m < 128 {
                (m + 128) as u8
            } else if m < 512 {
                255
            } else if m < 896 {
                0
            } else {
                (m - 896) as u8
            };
        }
        m += 1;
    }
    table
};

/// The 8-point inverse of `c` (coefficients 0 to 7); the outputs before descaling.
#[inline(always)]
fn idct8_1d([e0, o1, e2, o3, e4, o5, e6, o7]: [i64; 8]) -> [i64; 8] {
    let z1 = (e2 + e6) * F0_541;
    let tmp2 = z1 - e6 * F1_847;
    let tmp3 = z1 + e2 * F0_765;
    let tmp0 = (e0 + e4) << CONST;
    let tmp1 = (e0 - e4) << CONST;
    let (t10, t13, t11, t12) = (tmp0 + tmp3, tmp0 - tmp3, tmp1 + tmp2, tmp1 - tmp2);
    let (z1, z2, z3, z4) = (o7 + o1, o5 + o3, o7 + o3, o5 + o1);
    let z5 = (z3 + z4) * F1_175;
    let (z1, z2) = (-z1 * F0_899, -z2 * F2_562);
    let (z3, z4) = (-z3 * F1_961 + z5, -z4 * F0_390 + z5);
    let a = o7 * F0_298 + z1 + z3;
    let b = o5 * F2_053 + z2 + z4;
    let c = o3 * F3_072 + z2 + z3;
    let d = o1 * F1_501 + z1 + z4;
    [t10 + d, t11 + c, t12 + b, t13 + a, t13 - a, t12 - b, t11 - c, t10 - d]
}

/// The 4-point reduced inverse (coefficient 4 unused); outputs before descaling.
#[inline(always)]
fn idct4_1d([e0, o1, e2, o3, _, o5, e6, o7]: [i64; 8]) -> [i64; 4] {
    let tmp0 = e0 << (CONST + 1);
    let tmp2 = e2 * F1_847 - e6 * F0_765;
    let (t10, t12) = (tmp0 + tmp2, tmp0 - tmp2);
    let a = -o7 * F0_211 + o5 * F1_451 - o3 * F2_172 + o1 * F1_061;
    let b = -o7 * F0_509 - o5 * F0_601 + o3 * F0_899 + o1 * F2_562;
    [t10 + b, t12 + a, t12 - a, t10 - b]
}

/// The 2-point reduced inverse (even coefficients past 0 unused); outputs before descaling.
#[inline(always)]
fn idct2_1d([e0, o1, _, o3, _, o5, _, o7]: [i64; 8]) -> [i64; 2] {
    let t10 = e0 << (CONST + 2);
    let a = -o7 * F0_720 + o5 * F0_850 - o3 * F1_272 + o1 * F3_624;
    [t10 + a, t10 - a]
}

/// One block's samples (`size` x `size`, rows `stride` apart in `out`) from its coefficients
/// (natural order) and quantisation table.
#[allow(clippy::indexing_slicing)] // fixed-size arrays, indices below 64
fn idct(coefficients: &[i16; 64], quant: &[u16; 64], size: usize, out: &mut [u8], stride: usize) {
    let q: [i64; 64] = std::array::from_fn(|i| i64::from(coefficients[i]) * i64::from(quant[i]));
    match size {
        8 => idct_n::<8>(&q, out, stride, idct8_1d),
        4 => idct_n::<4>(&q, out, stride, idct4_1d),
        2 => idct_n::<2>(&q, out, stride, idct2_1d),
        _ => {
            if let Some(o) = out.first_mut() {
                *o = sample(descale(q[0], 3));
            }
        }
    }
}

/// The `N`-point output of the inverse (`N` = 8, 4 or 2) through `inverse`: columns, then
/// rows. A vector whose inputs past 0 that `inverse` reads (all but 4 for 4 points, the odd
/// ones for 2) are zero is its first times the descale's factor, as the full sum gives.
#[allow(clippy::indexing_slicing)] // fixed-size arrays, indices below 64 by the loops' bounds
#[inline(always)]
fn idct_n<const N: usize>(q: &[i64; 64], out: &mut [u8], stride: usize, inverse: fn([i64; 8]) -> [i64; N]) {
    let shift = match N {
        8 => 0,
        4 => 1,
        _ => 2,
    };
    let flat = |v: &[i64; 8]| {
        v[1] == 0
            && v[3] == 0
            && v[5] == 0
            && v[7] == 0
            && (N == 2 || (v[2] == 0 && v[6] == 0 && (N == 4 || v[4] == 0)))
    };
    let mut ws = [[0i64; 8]; N];
    for x in 0..8 {
        if (N == 4 && x == 4) || (N == 2 && x % 2 == 0 && x != 0) {
            continue;
        }
        let column = [
            q[x],
            q[8 + x],
            q[16 + x],
            q[24 + x],
            q[32 + x],
            q[40 + x],
            q[48 + x],
            q[56 + x],
        ];
        if flat(&column) {
            let dc = work(column[0] << PASS1);
            ws.iter_mut().for_each(|row| row[x] = dc);
            continue;
        }
        for (row, v) in ws.iter_mut().zip(inverse(column)) {
            row[x] = work(descale(v, CONST - PASS1 + shift));
        }
    }
    for (y, row) in ws.iter().enumerate() {
        let Some(line) = out.get_mut(y * stride..y * stride + N) else {
            return;
        };
        if flat(row) {
            line.fill(sample(descale(row[0], PASS1 + 3)));
            continue;
        }
        for (o, v) in line.iter_mut().zip(inverse(*row)) {
            *o = sample(descale(v, CONST + PASS1 + 3 + shift));
        }
    }
}
