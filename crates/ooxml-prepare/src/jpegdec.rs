//! Owns: a baseline JPEG read as rows from a reader ([`JpegReader`]): sequential Huffman
//! decoding of one interleaved scan (or one grey component), restart markers, dequantisation,
//! the inverse DCT at full size or scaled to 1/2, 1/4 or 1/8, upsampling and colour, emitted
//! one row of straight RGBA at a time, as libjpeg-turbo's defaults do it: the accurate
//! integer IDCT, fancy (triangle) upsampling, its fixed-point YCbCr tables, and when scaled,
//! a subsampled component decoded at a larger IDCT size instead of upsampled.
//!
//! The IDCT is written from the published algorithm (C. Loeffler, A. Ligtenberg, G. Moschytz,
//! "Practical fast 1-D DCT algorithms with 11 multiplications", ICASSP 1989) in 13-bit fixed
//! point with two extra bits between passes, and the reduced 4-, 2- and 1-point outputs from
//! the same even/odd decomposition; markers, Huffman coding and the colour transforms from
//! ITU T.81 (Annex A, B, C, F) and Adobe's APP14. Integer only: the same bytes everywhere.
//!
//! Must not: hold the file (it reads through a 64 KiB buffer), hold more than the component
//! rows of about two MCU rows and one output line, allocate from a header value before checking
//! it, or panic on any bytes. A progressive, multi-scan, arithmetic-coded, lossless or 12-bit
//! JPEG is [`JpegDecodeError::Unsupported`]; data that ends early or is corrupt is an error
//! naming the row reached.

use ooxml_raster::reduce::inks_to_srgb;
use std::io::Read;

/// The most bytes of embedded ICC profile kept (a larger one is left out).
pub const MAX_ICC_BYTES: usize = 1 << 20;

/// Why a JPEG was not read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum JpegDecodeError {
    /// A JPEG of a kind this reader does not stream (progressive, multi-scan, arithmetic
    /// coding, lossless, 12-bit, an unusual sampling).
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

/// Whether `head` (a part's first bytes) holds the frame header of a baseline or extended
/// sequential Huffman JPEG of 8 bits and a first scan with all its components: its size
/// where it does.
#[must_use]
pub fn sequential_size(head: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    let mut frame = None;
    while at + 4 <= head.len() {
        if head.get(at) != Some(&0xFF) {
            return None;
        }
        let marker = *head.get(at + 1)?;
        if marker == 0xFF {
            at += 1;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([*head.get(at + 2)?, *head.get(at + 3)?]));
        let body = head.get(at + 4..at + 2 + len)?;
        match marker {
            0xC0 | 0xC1 => {
                let (&precision, size) = body.split_first()?;
                let height = u16::from_be_bytes([*size.first()?, *size.get(1)?]);
                let width = u16::from_be_bytes([*size.get(2)?, *size.get(3)?]);
                frame = (precision == 8).then_some((u32::from(width), u32::from(height), *size.get(4)?));
                frame?;
            }
            0xC2 | 0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return None,
            0xDA => {
                let (width, height, components) = frame?;
                return (body.first() == Some(&components)).then_some((width, height));
            }
            _ => {}
        }
        at += 2 + len;
    }
    None
}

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
}

impl<R: Read> Bits<R> {
    /// More bytes read after those left; `false` at the reader's end.
    fn refill(&mut self) -> Result<bool> {
        self.buf.copy_within(self.pos..self.len, 0);
        (self.len, self.pos) = (self.len - self.pos, 0);
        loop {
            match self.src.read(self.buf.get_mut(self.len..).unwrap_or_default()) {
                Ok(read) => {
                    self.len += read;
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
            if let Some(&word) = self.buf.get(self.pos..).and_then(|b| b.first_chunk::<8>()) {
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

/// A baseline JPEG's rows, read from `R` as they are needed.
pub struct JpegReader<R: Read> {
    bits: Bits<R>,
    source: (u32, u32),
    size: (u32, u32),
    colour: JpegColour,
    icc: Option<Vec<u8>>,
    components: Vec<Component>,
    /// The scan's components, in its order.
    order: Vec<usize>,
    quant: [[u16; 64]; 4],
    /// DC and AC tables by id.
    tables: [[Option<Box<Huffman>>; 4]; 2],
    restart: u32,
    mcus: (usize, usize),
    /// MCU rows decoded, MCUs decoded, the next restart marker.
    mcu_rows: usize,
    done_mcus: u32,
    next_restart: u8,
    next_y: u32,
    lines: Vec<Vec<u8>>,
    sums: Vec<i32>,
}

impl<R: Read> std::fmt::Debug for JpegReader<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JpegReader")
            .field("source", &self.source)
            .field("size", &self.size)
            .field("colour", &self.colour)
            .field("next_y", &self.next_y)
            .finish_non_exhaustive()
    }
}

/// The frame header's fields.
struct Frame {
    width: usize,
    height: usize,
    /// (id, h, v, quantisation table)
    components: Vec<(u8, usize, usize, usize)>,
}

impl<R: Read> JpegReader<R> {
    /// Reads `reader`'s headers up to its scan, to give rows at 1/`denominator` of its size
    /// (1, 2, 4 or 8; any other is taken as 1).
    ///
    /// # Errors
    /// [`JpegDecodeError`]: not a JPEG, one not streamed, a corrupt header, the reader's.
    pub fn open(reader: R, denominator: u32) -> Result<JpegReader<R>> {
        let mut bits = Bits {
            src: reader,
            buf: vec![0; 64 << 10],
            pos: 0,
            len: 0,
            acc: 0,
            n: 0,
            padding: 0,
            marker: None,
            ended: false,
        };
        if bits.need()? != 0xFF || bits.need()? != 0xD8 {
            return corrupt("it is not a JPEG (no start-of-image marker)");
        }
        let mut headers = Headers {
            frame: None,
            jfif: false,
            adobe: None,
            icc: Vec::new(),
            icc_over: false,
            quant: [[0; 64]; 4],
            tables: Default::default(),
            restart: 0,
        };
        loop {
            let marker = bits.marker()?;
            if marker == 0xD8 || (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
                continue;
            }
            if marker == 0xD9 {
                return corrupt("it ends before its image data");
            }
            let len = usize::from(bits.u16()?);
            let Some(left) = len.checked_sub(2) else {
                return corrupt("a header segment has a length under 2");
            };
            if marker != 0xDA {
                let left = headers.segment(&mut bits, marker, left)?;
                bits.skip(left)?;
                continue;
            }
            let Some(frame) = headers.frame.take() else {
                return corrupt("its scan comes before its frame header");
            };
            let mut reader = JpegReader {
                bits,
                source: (0, 0),
                size: (0, 0),
                colour: colour_of(&frame, headers.jfif, headers.adobe)?,
                icc: (!headers.icc.is_empty()).then_some(headers.icc),
                components: Vec::new(),
                order: Vec::new(),
                quant: headers.quant,
                tables: headers.tables,
                restart: headers.restart,
                mcus: (0, 0),
                mcu_rows: 0,
                done_mcus: 0,
                next_restart: 0,
                next_y: 0,
                lines: Vec::new(),
                sums: Vec::new(),
            };
            reader.scan(&frame, left, denominator)?;
            return Ok(reader);
        }
    }

    /// Reads the scan header (`len` bytes) and lays out the components at the scale.
    fn scan(&mut self, frame: &Frame, len: usize, denominator: u32) -> Result<()> {
        let count = usize::from(self.bits.need()?);
        if count != frame.components.len() {
            return unsupported("its components come in separate scans (a multi-scan JPEG)");
        }
        if len != 4 + 2 * count {
            return corrupt("its scan header's length is wrong");
        }
        let mut chosen = Vec::with_capacity(count);
        for _ in 0..count {
            let (id, tables) = (self.bits.need()?, self.bits.need()?);
            let Some(at) = frame.components.iter().position(|c| c.0 == id) else {
                return corrupt("its scan names a component its frame does not have");
            };
            chosen.push((at, tables));
        }
        let (ss, se, a) = (self.bits.need()?, self.bits.need()?, self.bits.need()?);
        if ss != 0 || se != 63 || a != 0 {
            return unsupported("its scan is not a sequential one (spectral selection or approximation)");
        }
        let grey = count == 1;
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
        let defined = |class: usize, id: u8| {
            self.tables
                .get(class)
                .and_then(|t| t.get(usize::from(id)))
                .is_some_and(Option::is_some)
        };
        for &(at, tables) in &chosen {
            if !defined(0, tables >> 4) || !defined(1, tables & 15) {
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
        let out = self.size.0 as usize;
        self.lines = vec![vec![0; out + 16]; count];
        Ok(())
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

    /// The bytes it holds of pixels: component rows and the output's lines.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.components.iter().map(|c| c.rows.capacity()).sum::<usize>()
            + self.lines.iter().map(Vec::capacity).sum::<usize>()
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
    /// longer needed.
    fn mcu_row(&mut self) -> Result<()> {
        let y = self.next_y as usize;
        for c in &mut self.components {
            let keep = (y / c.vr).saturating_sub(1).max(c.first);
            let drop = (keep - c.first).min(c.held());
            c.rows.drain(..drop * c.stride);
            c.first += drop;
            c.rows.resize(c.rows.len() + c.v * c.size * c.stride, 0);
        }
        let mut coefficients = [0i16; 64];
        for mx in 0..self.mcus.0 {
            if self.restart > 0 && self.done_mcus > 0 && self.done_mcus.is_multiple_of(self.restart) {
                self.restart_marker()?;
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
                        let quant = self.quant.get(c.quant).unwrap_or(&[0; 64]);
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

    fn restart_marker(&mut self) -> Result<()> {
        self.bits.acc = 0;
        self.bits.n = 0;
        self.bits.padding = 0;
        let marker = self.bits.marker()?;
        if marker != 0xD0 + self.next_restart {
            return corrupt(format!(
                "a restart marker is missing or out of order (RST{} expected) after MCU {}",
                self.next_restart, self.done_mcus
            ));
        }
        self.next_restart = (self.next_restart + 1) & 7;
        for c in &mut self.components {
            c.pred = 0;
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
            self.tables[0].get(c.dc).and_then(Option::as_deref),
            self.tables[1].get(c.ac).and_then(Option::as_deref),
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

/// What the header segments before the scan say.
struct Headers {
    frame: Option<Frame>,
    jfif: bool,
    adobe: Option<u8>,
    icc: Vec<u8>,
    icc_over: bool,
    quant: [[u16; 64]; 4],
    tables: [[Option<Box<Huffman>>; 4]; 2],
    restart: u32,
}

impl Headers {
    /// Reads the segment of `marker` (`left` bytes) as far as it is used; the bytes left.
    fn segment<R: Read>(&mut self, bits: &mut Bits<R>, marker: u8, mut left: usize) -> Result<usize> {
        match marker {
            0xC0 | 0xC1 => {
                if self.frame.is_some() {
                    return corrupt("it has two frame headers");
                }
                self.frame = Some(read_frame(bits, left)?);
                return Ok(0);
            }
            0xC2 => return unsupported("it is a progressive JPEG"),
            0xC3 | 0xC5..=0xC7 | 0xCB | 0xCD..=0xCF => return unsupported("it is a lossless or hierarchical JPEG"),
            0xC9 | 0xCA => return unsupported("it is an arithmetic-coded JPEG"),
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

fn read_frame<R: Read>(bits: &mut Bits<R>, len: usize) -> Result<Frame> {
    let precision = bits.need()?;
    let (height, width, count) = (bits.u16()?, bits.u16()?, bits.need()?);
    if precision != 8 {
        return unsupported(format!("it has {precision}-bit samples (only 8-bit ones are streamed)"));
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
    })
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
