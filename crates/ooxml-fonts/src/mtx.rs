//! Owns: MicroType Express (MTX) decompression -- an embedded face's compressed payload
//! turned back into a TrueType file (ooxml-common's `fonts.mtx`, itself a transliteration of
//! libEOT's decoder, the W3C member submission's reference code): LZCOMP's three streams
//! (an LZ77 with adaptive Huffman coders and an optional run-length layer) decompressed, and
//! the rearranged sfnt they hold (CTF: `glyf` in triplet-coded points, hinting in two side
//! streams, `cvt ` delta-coded) rebuilt, with `loca` and fresh checksums. The output is byte
//! for byte 0.3.10's.
//!
//! The bytes are untrusted: every read is bounds-checked and every failure is an
//! [`MtxError`], never a panic; a copy item that would write past the declared length is
//! refused (the reference code has no such check).
//!
//! Must not: read the EOT wrapper (`crate::eot`), or judge whether the face may be used.

/// Why an MTX payload could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MtxError {
    /// The payload is shorter than its 10-byte header.
    #[error("MTX payload is shorter than its header")]
    Header,
    /// A stream's start falls outside the payload.
    #[error("MTX stream offsets fall outside the payload")]
    Offsets,
    /// A compressed stream ended before its declared length.
    #[error("bit stream exhausted")]
    Exhausted,
    /// A copy item reaches before the window or past the declared length.
    #[error("copy item outside the window")]
    Copy,
    /// A rebuilt stream ended early or was sought past its end.
    #[error("CTF stream is truncated")]
    Truncated,
    /// The hinting push data is inconsistent.
    #[error("corrupt hop-code data")]
    HopCodes,
    /// A point's triplet code does not fill its bytes.
    #[error("triplet encoding does not fill its bytes")]
    Triplet,
    /// A table the rebuild needs is missing or too short.
    #[error("CTF font: {0}")]
    Table(&'static str),
    /// The data led a coder outside its own tables.
    #[error("MTX coder state is inconsistent")]
    Corrupt,
}

/// LZCOMP pre-loads this many bytes into the copy window (`2*32*96 + 4*256`).
const PRELOAD_SIZE: usize = 2 * 32 * 96 + 4 * 256;

/// The value at `i`, or [`MtxError::Corrupt`] where the data led outside the table.
fn at<T: Copy>(table: &[T], i: usize) -> Result<T, MtxError> {
    table.get(i).copied().ok_or(MtxError::Corrupt)
}

/// The place at `i`, or [`MtxError::Corrupt`] where the data led outside the table.
fn slot<T>(table: &mut [T], i: usize) -> Result<&mut T, MtxError> {
    table.get_mut(i).ok_or(MtxError::Corrupt)
}

// -- BITIO: an MSB-first bit reader -------------------------------------------------------

struct Bits<'a> {
    data: &'a [u8],
    index: usize,
    count: u32,
    buffer: u8,
}

impl Bits<'_> {
    fn bit(&mut self) -> Result<bool, MtxError> {
        if self.count == 0 {
            self.buffer = *self.data.get(self.index).ok_or(MtxError::Exhausted)?;
            self.index += 1;
            self.count = 8;
        }
        self.count -= 1;
        Ok((self.buffer >> self.count) & 1 == 1)
    }

    fn value(&mut self, bits: u32) -> Result<usize, MtxError> {
        let mut v = 0;
        for _ in 0..bits {
            v = (v << 1) | usize::from(self.bit()?);
        }
        Ok(v)
    }
}

// -- AHUFF: adaptive Huffman, decode side ---------------------------------------------------

/// A Vitter-style adaptive Huffman tree in parallel arrays: node 1 the root, a leaf's code
/// its symbol, an internal node's -1.
struct Huffman {
    range: usize,
    up: Vec<usize>,
    left: Vec<usize>,
    right: Vec<usize>,
    code: Vec<i32>,
    weight: Vec<u32>,
    symbol_index: Vec<usize>,
}

impl Huffman {
    fn new(range: usize) -> Result<Huffman, MtxError> {
        let size = 2 * range;
        let mut h = Huffman {
            range,
            up: (0..size).map(|i| if i >= 2 { i / 2 } else { 0 }).collect(),
            left: (0..size)
                .map(|i| if (1..range).contains(&i) { 2 * i } else { 0 })
                .collect(),
            right: (0..size)
                .map(|i| if (1..range).contains(&i) { 2 * i + 1 } else { 0 })
                .collect(),
            code: (0..size)
                .map(|i| {
                    if i >= range {
                        i32::try_from(i - range).unwrap_or(i32::MAX)
                    } else {
                        -1
                    }
                })
                .collect(),
            weight: (0..size).map(|i| u32::from(i >= 2)).collect(),
            symbol_index: (range..size).collect(),
        };
        h.init_weight()?;
        if 256 < range && range < 512 {
            h.update(at(&h.symbol_index, 256)?)?;
            h.update(at(&h.symbol_index, 257)?)?;
            for _ in 0..12 {
                h.update(at(&h.symbol_index, range - 3)?)?;
            }
            for _ in 0..6 {
                h.update(at(&h.symbol_index, range - 2)?)?;
            }
        } else {
            for _ in 0..2 {
                for i in 0..range {
                    h.update(at(&h.symbol_index, i)?)?;
                }
            }
        }
        Ok(h)
    }

    /// The weights of the internal nodes, bottom up (iterative: the tree is up to ten
    /// levels deep, but no recursion on untrusted shapes).
    fn init_weight(&mut self) -> Result<(), MtxError> {
        for node in (1..self.range).rev() {
            if at(&self.code, node)? < 0 {
                let sum = at(&self.weight, at(&self.left, node)?)? + at(&self.weight, at(&self.right, node)?)?;
                *slot(&mut self.weight, node)? = sum;
            }
        }
        Ok(())
    }

    fn swap(&mut self, a: usize, b: usize) -> Result<(), MtxError> {
        let (up_a, up_b) = (at(&self.up, a)?, at(&self.up, b)?);
        // every array is as long as `up`, so the swaps below stay inside them
        self.left.swap(a, b);
        self.right.swap(a, b);
        self.code.swap(a, b);
        self.weight.swap(a, b);
        *slot(&mut self.up, a)? = up_a;
        *slot(&mut self.up, b)? = up_b;
        for node in [a, b] {
            match usize::try_from(at(&self.code, node)?) {
                Ok(symbol) => *slot(&mut self.symbol_index, symbol)? = node,
                Err(_) => {
                    let (l, r) = (at(&self.left, node)?, at(&self.right, node)?);
                    *slot(&mut self.up, l)? = node;
                    *slot(&mut self.up, r)? = node;
                }
            }
        }
        Ok(())
    }

    fn update(&mut self, start: usize) -> Result<(), MtxError> {
        let mut node = start;
        while node != 1 {
            let current = at(&self.weight, node)?;
            let mut other = node.checked_sub(1).ok_or(MtxError::Corrupt)?;
            if at(&self.weight, other)? == current {
                while at(&self.weight, other)? == current {
                    other = other.checked_sub(1).ok_or(MtxError::Corrupt)?;
                }
                other += 1;
                if other > 1 {
                    self.swap(node, other)?;
                    node = other;
                }
            }
            *slot(&mut self.weight, node)? = current.saturating_add(1);
            node = at(&self.up, node)?;
        }
        let root = slot(&mut self.weight, 1)?;
        *root = root.saturating_add(1);
        Ok(())
    }

    fn read(&mut self, bits: &mut Bits<'_>) -> Result<usize, MtxError> {
        let mut node = 1;
        loop {
            node = if bits.bit()? {
                at(&self.right, node)?
            } else {
                at(&self.left, node)?
            };
            if let Ok(symbol) = usize::try_from(at(&self.code, node)?) {
                self.update(node)?;
                return Ok(symbol);
            }
        }
    }
}

// -- LZCOMP: decode side --------------------------------------------------------------------

const MAX_2BYTE_DIST: usize = 512;
const LEN_WIDTH: u32 = 3;
const DIST_WIDTH: u32 = 3;
const BIT_RANGE: u32 = LEN_WIDTH - 1;
const LEN_MIN: usize = 2;
const DIST_MIN: usize = 1;

fn preload() -> Vec<u8> {
    let mut buf = Vec::with_capacity(PRELOAD_SIZE);
    for k in 0..32u8 {
        for j in 0..96u8 {
            buf.extend([k, j]);
        }
    }
    for b in 0..=255u8 {
        buf.extend([b; 4]);
    }
    buf.truncate(PRELOAD_SIZE);
    buf
}

/// The run-length layer LZCOMP may wrap its output in: the first byte names the escape;
/// `escape N byte` is N copies of the byte, `escape 0` the escape itself.
enum RunLength {
    Initial,
    Normal,
    SeenEscape,
    NeedByte,
}

struct Output {
    out: Vec<u8>,
    state: RunLength,
    escape: u8,
    count: usize,
    run_length: bool,
}

impl Output {
    fn push(&mut self, value: u8) {
        if !self.run_length {
            self.out.push(value);
            return;
        }
        match self.state {
            RunLength::Normal => {
                if value == self.escape {
                    self.state = RunLength::SeenEscape;
                } else {
                    self.out.push(value);
                }
            }
            RunLength::SeenEscape => {
                if value == 0 {
                    self.out.push(self.escape);
                    self.state = RunLength::Normal;
                    self.count = 0;
                } else {
                    self.state = RunLength::NeedByte;
                    self.count = usize::from(value);
                }
            }
            RunLength::NeedByte => {
                self.out.extend(std::iter::repeat_n(value, self.count));
                self.state = RunLength::Normal;
            }
            RunLength::Initial => {
                self.escape = value;
                self.state = RunLength::Normal;
            }
        }
    }
}

/// The length and distance of the copy item `symbol` starts (`symbol - 256`: the length's
/// first code and how many distance ranges follow).
fn copy_item(
    symbol: usize,
    bits: &mut Bits<'_>,
    len_coder: &mut Huffman,
    dist_coder: &mut Huffman,
) -> Result<(usize, usize), MtxError> {
    let mask = 1usize << BIT_RANGE;
    let keep = mask - 1;
    let mut code = symbol - 256;
    let ranges = (code >> LEN_WIDTH) + 1;
    code &= (1 << LEN_WIDTH) - 1;
    let mut length: usize = 0;
    loop {
        let more = code & mask != 0;
        // past the output's length the copy is refused; saturate so a long chain of
        // continuations cannot overflow
        length = length.saturating_mul(1 << BIT_RANGE) | (code & keep);
        if !more {
            break;
        }
        code = len_coder.read(bits)?;
    }
    length = length.saturating_add(LEN_MIN);
    let mut distance: usize = 0;
    for _ in 0..ranges {
        distance = distance.saturating_mul(1 << DIST_WIDTH) | dist_coder.read(bits)?;
    }
    distance = distance.saturating_add(DIST_MIN);
    if distance >= MAX_2BYTE_DIST {
        length = length.saturating_add(1);
    }
    Ok((length, distance))
}

fn lzcomp_unpack(data: &[u8], version: u8) -> Result<Vec<u8>, MtxError> {
    let mut bits = Bits {
        data,
        index: 0,
        count: 0,
        buffer: 0,
    };
    let run_length = version != 1 && bits.bit()?;
    let mut dist_coder = Huffman::new(1 << DIST_WIDTH)?;
    let mut len_coder = Huffman::new(1 << LEN_WIDTH)?;
    let out_len = bits.value(24)?;
    let mut ranges_needed = 1u32;
    while DIST_MIN + (1usize << (DIST_WIDTH * ranges_needed)) - 1 < out_len {
        ranges_needed += 1;
    }
    let dup2 = 256 + (1usize << LEN_WIDTH) * ranges_needed as usize;
    let (dup4, dup6) = (dup2 + 1, dup2 + 2);
    let mut sym_coder = Huffman::new(dup6 + 1)?;

    let mut window = preload();
    window.resize(PRELOAD_SIZE + out_len, 0);
    let base = PRELOAD_SIZE;
    let mut output = Output {
        out: Vec::with_capacity(out_len),
        state: RunLength::Initial,
        escape: 0,
        count: 0,
        run_length,
    };
    let mut pos = 0;
    while pos < out_len {
        let symbol = sym_coder.read(&mut bits)?;
        let here = base + pos;
        let value = if symbol < 256 {
            u8::try_from(symbol).unwrap_or(0)
        } else if symbol == dup2 {
            at(&window, here - 2)?
        } else if symbol == dup4 {
            at(&window, here - 4)?
        } else if symbol == dup6 {
            at(&window, here - 6)?
        } else {
            let (length, distance) = copy_item(symbol, &mut bits, &mut len_coder, &mut dist_coder)?;
            let start = (here + 1)
                .checked_sub(distance.saturating_add(length))
                .ok_or(MtxError::Copy)?;
            if pos.saturating_add(length) > out_len {
                return Err(MtxError::Copy);
            }
            for offset in 0..length {
                let v = at(&window, start + offset)?;
                *slot(&mut window, base + pos)? = v;
                pos += 1;
                output.push(v);
            }
            continue;
        };
        *slot(&mut window, here)? = value;
        pos += 1;
        output.push(value);
    }
    Ok(output.out)
}

fn u24(data: &[u8], at: usize) -> Result<usize, MtxError> {
    match data.get(at..at + 3) {
        Some(&[a, b, c]) => Ok((usize::from(a) << 16) | (usize::from(b) << 8) | usize::from(c)),
        _ => Err(MtxError::Header),
    }
}

/// The three LZCOMP streams of a payload, decompressed: the rearranged sfnt, the hinting
/// push data, the rest of the hinting code.
fn unpack_streams(data: &[u8]) -> Result<[Vec<u8>; 3], MtxError> {
    if data.len() < 10 {
        return Err(MtxError::Header);
    }
    let version = *data.first().ok_or(MtxError::Header)?;
    let (push_at, code_at) = (u24(data, 4)?, u24(data, 7)?);
    let stream = |start: usize, end: usize| -> Result<Vec<u8>, MtxError> {
        let slice = data.get(start..end).ok_or(MtxError::Offsets)?;
        lzcomp_unpack(slice, version)
    };
    Ok([
        stream(10, push_at)?,
        stream(push_at, code_at)?,
        stream(code_at, data.len())?,
    ])
}

// -- CTF: the sfnt rebuilt ------------------------------------------------------------------

/// `(byte_count, x_bits, y_bits, delta_x, delta_y, x_sign, y_sign)` by a point's flag's low
/// seven bits (the submission's triplet encoding).
fn triplets() -> Vec<(usize, u32, u32, i32, i32, i32, i32)> {
    let mut rows = Vec::with_capacity(128);
    for delta in [0, 256, 512, 768, 1024] {
        rows.push((2, 0, 8, 0, delta, 0, -1));
        rows.push((2, 0, 8, 0, delta, 0, 1));
    }
    for delta in [0, 256, 512, 768, 1024] {
        rows.push((2, 8, 0, delta, 0, -1, 0));
        rows.push((2, 8, 0, delta, 0, 1, 0));
    }
    let signs = [(-1, -1), (1, -1), (-1, 1), (1, 1)];
    for dx in [1, 17, 33, 49] {
        for dy in [1, 17, 33, 49] {
            for (sx, sy) in signs {
                rows.push((2, 4, 4, dx, dy, sx, sy));
            }
        }
    }
    for dx in [1, 257, 513] {
        for dy in [1, 257, 513] {
            for (sx, sy) in signs {
                rows.push((3, 8, 8, dx, dy, sx, sy));
            }
        }
    }
    for (sx, sy) in signs {
        rows.push((4, 12, 12, 0, 0, sx, sy));
    }
    for (sx, sy) in signs {
        rows.push((5, 16, 16, 0, 0, sx, sy));
    }
    rows
}

/// `value` wrapped to 16 bits, unsigned (0.3.10's `& 0xFFFF`).
fn u16_of(value: usize) -> u16 {
    u16::try_from(value & 0xFFFF).unwrap_or(0)
}

/// `value` wrapped to 16 bits, signed.
fn i16_of(value: i64) -> i16 {
    i16::from_be_bytes(u16::try_from(value.rem_euclid(0x1_0000)).unwrap_or(0).to_be_bytes())
}

/// A big-endian reader over one decompressed stream.
struct In<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> In<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], MtxError> {
        let end = self.pos.checked_add(count).ok_or(MtxError::Truncated)?;
        let bytes = self.data.get(self.pos..end).ok_or(MtxError::Truncated)?;
        self.pos = end;
        Ok(bytes)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], MtxError> {
        self.take(N)?.try_into().map_err(|_| MtxError::Truncated)
    }
    fn u8(&mut self) -> Result<u8, MtxError> {
        Ok(u8::from_be_bytes(self.array()?))
    }
    fn peek(&self) -> Result<u8, MtxError> {
        self.data.get(self.pos).copied().ok_or(MtxError::Truncated)
    }
    fn u16(&mut self) -> Result<u16, MtxError> {
        Ok(u16::from_be_bytes(self.array()?))
    }
    fn s16(&mut self) -> Result<i16, MtxError> {
        Ok(i16::from_be_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32, MtxError> {
        Ok(u32::from_be_bytes(self.array()?))
    }
    /// Moves on `count` bytes unchecked, as 0.3.10 does over a directory entry it skips (a
    /// later read past the end fails).
    fn skip(&mut self, count: usize) {
        self.pos = self.pos.saturating_add(count);
    }
    fn seek(&mut self, pos: usize) -> Result<(), MtxError> {
        if pos > self.data.len() {
            return Err(MtxError::Truncated);
        }
        self.pos = pos;
        Ok(())
    }
    fn read255ushort(&mut self) -> Result<usize, MtxError> {
        Ok(match self.u8()? {
            253 => usize::from(self.u16()?),
            255 => 253 + usize::from(self.u8()?),
            254 => 506 + usize::from(self.u8()?),
            code => usize::from(code),
        })
    }
    fn read255short(&mut self) -> Result<i32, MtxError> {
        let mut code = self.u8()?;
        if code == 253 {
            return Ok(i32::from(self.s16()?));
        }
        let mut sign = 1;
        if code == 250 {
            sign = -1;
            code = self.u8()?;
        }
        let value = match code {
            255 => 250 + i32::from(self.u8()?),
            254 => 500 + i32::from(self.u8()?),
            c => i32::from(c),
        };
        Ok(value * sign)
    }
}

/// A growable big-endian sink that seeks back to patch a length or a box.
#[derive(Default)]
struct Out {
    buf: Vec<u8>,
    pos: usize,
}

impl Out {
    fn raw(&mut self, data: &[u8]) {
        let end = self.pos + data.len();
        if end > self.buf.len() {
            self.buf.resize(end, 0);
        }
        if let Some(place) = self.buf.get_mut(self.pos..end) {
            place.copy_from_slice(data);
        }
        self.pos = end;
    }
    fn u8(&mut self, v: u8) {
        self.raw(&[v]);
    }
    fn u16(&mut self, v: u16) {
        self.raw(&v.to_be_bytes());
    }
    fn s16(&mut self, v: i16) {
        self.raw(&v.to_be_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.raw(&v.to_be_bytes());
    }
    fn skip(&mut self, count: usize) {
        self.pos += count;
        if self.pos > self.buf.len() {
            self.buf.resize(self.pos, 0);
        }
    }
}

const NPUSHB: u8 = 0x40;
const NPUSHW: u8 = 0x41;
const PUSHB: u8 = 0xB0;
const PUSHW: u8 = 0xB8;

/// Push values batched into TrueType push instructions as they arrive.
#[derive(Default)]
struct Pushes {
    word: bool,
    count: usize,
    data: Vec<i32>,
}

impl Pushes {
    fn dump(&mut self, out: &mut Out) {
        if self.count == 0 {
            return;
        }
        let n = u8::try_from(self.count).unwrap_or(u8::MAX);
        if self.count < 8 {
            out.u8((if self.word { PUSHW } else { PUSHB }) | (n - 1));
        } else {
            out.u8(if self.word { NPUSHW } else { NPUSHB });
            out.u8(n);
        }
        let from = self.data.len() - self.count;
        for &v in self.data.get(from..).unwrap_or_default() {
            if self.word {
                out.s16(i16_of(i64::from(v)));
            } else {
                out.u8(u8::try_from(v.rem_euclid(256)).unwrap_or(0));
            }
        }
    }

    fn put(&mut self, out: &mut Out, value: i32) {
        let word = !(0..256).contains(&value);
        if word != self.word || self.count == 255 {
            self.dump(out);
            self.word = word;
            self.count = 0;
        }
        self.data.push(value);
        self.count += 1;
    }
}

/// MTX hop codes turned back into TrueType push instructions.
fn push_instructions(src: &mut In<'_>, out: &mut Out, push_count: usize) -> Result<(), MtxError> {
    let mut remaining = push_count;
    let mut p = Pushes::default();
    while remaining > 0 {
        let code = src.peek()?;
        let previous = |p: &Pushes| p.data.len().checked_sub(2).and_then(|i| p.data.get(i).copied());
        if code == 0xFB {
            let prev = previous(&p).filter(|_| remaining >= 3).ok_or(MtxError::HopCodes)?;
            remaining -= 3;
            src.u8()?;
            p.put(out, prev);
            let v = src.read255short()?;
            p.put(out, v);
            p.put(out, prev);
        } else if code == 0xFC {
            let prev = previous(&p).filter(|_| remaining >= 5).ok_or(MtxError::HopCodes)?;
            remaining -= 5;
            src.u8()?;
            p.put(out, prev);
            let v = src.read255short()?;
            p.put(out, v);
            p.put(out, prev);
            let v = src.read255short()?;
            p.put(out, v);
            p.put(out, prev);
        } else {
            let v = src.read255short()?;
            p.put(out, v);
            remaining -= 1;
        }
    }
    p.dump(out);
    Ok(())
}

const ON_CURVE: u8 = 0x01;
const X_SHORT: u8 = 0x02;
const Y_SHORT: u8 = 0x04;
const X_SAME: u8 = 0x10;
const Y_SAME: u8 = 0x20;

fn point_flags(x: i16, y: i16, on_curve: bool, first: bool) -> u8 {
    let mut flags = if on_curve { ON_CURVE } else { 0 };
    if !first && x == 0 {
        flags |= X_SAME;
    } else if (-255..0).contains(&x) {
        flags |= X_SHORT;
    } else if (0..256).contains(&x) {
        flags |= X_SHORT | X_SAME;
    }
    if !first && y == 0 {
        flags |= Y_SAME;
    } else if (-255..0).contains(&y) {
        flags |= Y_SHORT;
    } else if (0..256).contains(&y) {
        flags |= Y_SHORT | Y_SAME;
    }
    flags
}

fn read_bits(data: &[u8], start: u32, count: u32) -> i32 {
    let mut value = 0;
    for i in 0..count {
        let bit = (start + i) as usize;
        let byte = data.get(bit >> 3).copied().unwrap_or(0);
        value = (value << 1) | i32::from((byte >> (7 - (bit & 7))) & 1);
    }
    value
}

/// The three streams being read.
struct Streams<'a> {
    main: In<'a>,
    push: In<'a>,
    code: In<'a>,
    triplets: Vec<(usize, u32, u32, i32, i32, i32, i32)>,
}

impl Streams<'_> {
    fn simple_glyph(&mut self, out: &mut Out, n_contours: i16, stated: Option<[i16; 4]>) -> Result<(), MtxError> {
        if n_contours == 0 {
            return Ok(());
        }
        out.s16(n_contours);
        let bbox_at = out.pos;
        let [mut x_min, mut y_min, mut x_max, mut y_max] = stated.unwrap_or([0x7FFF, 0x7FFF, -0x8000, -0x8000]);
        if let Some(b) = stated {
            for v in b {
                out.s16(v);
            }
        } else {
            out.skip(8);
        }
        let mut total: usize = 0;
        for i in 0..usize::try_from(n_contours).unwrap_or(0) {
            if i == 0 {
                total = 1;
            }
            total += self.main.read255ushort()?;
            out.s16(i16_of(i64::try_from(total).unwrap_or(0) - 1));
        }
        let flags = self.main.take(total)?;
        let mut xs = Vec::with_capacity(total);
        let mut ys = Vec::with_capacity(total);
        let (mut cx, mut cy) = (0i16, 0i16);
        for &flag in flags {
            let (bytes, x_bits, y_bits, dx0, dy0, sx, sy) = at(&self.triplets, usize::from(flag & 0x7F))?;
            let extra = bytes - 1;
            if (x_bits + y_bits) as usize != extra * 8 {
                return Err(MtxError::Triplet);
            }
            let coords = self.main.take(extra)?;
            let dx = read_bits(coords, 0, x_bits);
            let dy = read_bits(coords, x_bits, y_bits);
            let x = i16_of(i64::from(sx) * i64::from(dx + dx0));
            let y = i16_of(i64::from(sy) * i64::from(dy + dy0));
            xs.push(x);
            ys.push(y);
            cx = i16_of(i64::from(cx) + i64::from(x));
            cy = i16_of(i64::from(cy) + i64::from(y));
            x_min = x_min.min(cx);
            x_max = x_max.max(cx);
            y_min = y_min.min(cy);
            y_max = y_max.max(cy);
        }
        let size_at = out.pos;
        out.skip(2);
        let pushes = self.main.read255ushort()?;
        push_instructions(&mut self.push, out, pushes)?;
        let length = self.main.read255ushort()?;
        out.raw(self.code.take(length)?);
        let code_size = out.pos - (size_at + 2);
        for (i, ((&x, &y), &flag)) in xs.iter().zip(&ys).zip(flags).enumerate() {
            out.u8(point_flags(x, y, flag & 0x80 == 0, i == 0));
        }
        for coords in [&xs, &ys] {
            for (i, &v) in coords.iter().enumerate() {
                if i == 0 || v != 0 {
                    let v = if (-255..0).contains(&v) { -v } else { v };
                    match u8::try_from(v) {
                        Ok(b) => out.u8(b),
                        Err(_) => out.s16(v),
                    }
                }
            }
        }
        let end = out.pos;
        out.pos = size_at;
        out.u16(u16_of(code_size));
        out.pos = end;
        if stated.is_none() {
            out.pos = bbox_at;
            for v in [x_min, y_min, x_max, y_max] {
                out.s16(v);
            }
            out.pos = end;
        }
        Ok(())
    }

    fn composite_glyph(&mut self, out: &mut Out) -> Result<(), MtxError> {
        out.s16(-1);
        for _ in 0..4 {
            let v = self.main.s16()?;
            out.s16(v);
        }
        let mut flags;
        loop {
            flags = self.main.u16()?;
            out.u16(flags);
            out.raw(self.main.take(2)?);
            out.raw(self.main.take(if flags & 0x0001 != 0 { 4 } else { 2 })?);
            let transform = if flags & 0x0080 != 0 {
                8
            } else if flags & 0x0040 != 0 {
                4
            } else if flags & 0x0008 != 0 {
                2
            } else {
                0
            };
            out.raw(self.main.take(transform)?);
            if flags & 0x0020 == 0 {
                break;
            }
        }
        if flags & 0x0100 != 0 {
            let count_at = out.pos;
            out.skip(2);
            let pushes = self.main.read255ushort()?;
            push_instructions(&mut self.push, out, pushes)?;
            let length = self.main.read255ushort()?;
            out.raw(self.code.take(length)?);
            let count = out.pos - (count_at + 2);
            if count > 0 {
                let end = out.pos;
                out.pos = count_at;
                out.u16(u16_of(count));
                out.pos = end;
            }
        }
        Ok(())
    }

    fn glyph(&mut self, out: &mut Out) -> Result<(), MtxError> {
        let n = self.main.s16()?;
        if n < 0 {
            return self.composite_glyph(out);
        }
        if n == 0x7FFF {
            let n = self.main.s16()?;
            let b = [self.main.s16()?, self.main.s16()?, self.main.s16()?, self.main.s16()?];
            return self.simple_glyph(out, n, Some(b));
        }
        self.simple_glyph(out, n, None)
    }
}

/// `cvt `, stored as deltas in a variable-length code, undone.
fn unpack_cvt(src: &mut In<'_>, offset: usize) -> Result<Vec<u8>, MtxError> {
    src.seek(offset)?;
    let count = src.u16()?;
    let mut out = Out::default();
    let mut value: i64 = 0;
    for _ in 0..count {
        let code = src.u8()?;
        let delta = if code >= 248 {
            238 * (i64::from(code) - 247) + i64::from(src.u8()?)
        } else if code >= 239 {
            -(238 * (i64::from(code) - 239) + i64::from(src.u8()?))
        } else if code == 238 {
            i64::from(src.s16()?)
        } else {
            i64::from(code)
        };
        value = i64::from(i16_of(value + delta));
        out.s16(i16_of(value));
    }
    Ok(out.buf)
}

struct Table {
    tag: [u8; 4],
    offset: usize,
    size: usize,
    buf: Vec<u8>,
}

fn find(tables: &[Table], tag: &[u8; 4]) -> Option<usize> {
    tables.iter().position(|t| &t.tag == tag)
}

/// The table directory and every table but `glyf` and `loca` (rebuilt from the glyphs).
fn read_tables(main: &mut In<'_>) -> Result<Vec<Table>, MtxError> {
    main.u32()?;
    let num_tables = main.u16()?;
    main.take(6)?;
    let mut tables = Vec::new();
    for _ in 0..num_tables {
        let tag: [u8; 4] = main.array()?;
        if &tag == b"hdmx" || &tag == b"VDMX" {
            main.skip(12);
            continue;
        }
        main.skip(4);
        let offset = main.u32()? as usize;
        let size = main.u32()? as usize;
        tables.push(Table {
            tag,
            offset,
            size,
            buf: Vec::new(),
        });
    }
    for table in &mut tables {
        match &table.tag {
            b"loca" | b"glyf" => {}
            b"cvt " => table.buf = unpack_cvt(main, table.offset)?,
            tag => {
                main.seek(table.offset)?;
                let mut buf = main.take(table.size)?.to_vec();
                if tag == b"head" {
                    // checkSumAdjustment, written afresh
                    buf.get_mut(8..12)
                        .ok_or(MtxError::Table("malformed head table"))?
                        .fill(0);
                    if buf.len() < 54 {
                        return Err(MtxError::Table("malformed head table"));
                    }
                }
                table.buf = buf;
            }
        }
    }
    Ok(tables)
}

/// Whether `loca` is short, and how many glyphs there are (`head` and `maxp`).
fn glyph_layout(tables: &[Table]) -> Result<(bool, u16), MtxError> {
    let table = |tag: &[u8; 4], missing: &'static str| {
        find(tables, tag)
            .and_then(|i| tables.get(i))
            .map(|t| t.buf.as_slice())
            .ok_or(MtxError::Table(missing))
    };
    let head = table(b"head", "no head table")?;
    let maxp = table(b"maxp", "no maxp table")?;
    table(b"hmtx", "no hmtx table")?;
    match (head.get(50..52), maxp.get(4..6)) {
        (Some(&[a, b]), Some(&[c, d])) if head.len() >= 54 => {
            Ok((i16::from_be_bytes([a, b]) == 0, u16::from_be_bytes([c, d])))
        }
        _ => Err(MtxError::Table("head or maxp table is too short to read")),
    }
}

fn parse_ctf(streams: &[Vec<u8>; 3]) -> Result<Vec<u8>, MtxError> {
    let [main, push, code] = streams;
    let mut s = Streams {
        main: In { data: main, pos: 0 },
        push: In { data: push, pos: 0 },
        code: In { data: code, pos: 0 },
        triplets: triplets(),
    };
    let mut tables = read_tables(&mut s.main)?;
    let (short, glyphs) = glyph_layout(&tables)?;
    let Some(glyf) = find(&tables, b"glyf") else {
        return Ok(dump_sfnt(&tables));
    };
    let loca = find(&tables, b"loca").unwrap_or_else(|| {
        tables.push(Table {
            tag: *b"loca",
            offset: 0,
            size: 0,
            buf: Vec::new(),
        });
        tables.len() - 1
    });
    s.main.seek(tables.get(glyf).map_or(0, |t| t.offset))?;
    let mut glyf_out = Out::default();
    let mut loca_out = Out::default();
    if short {
        loca_out.u16(0);
    } else {
        loca_out.u32(0);
    }
    for _ in 0..glyphs {
        s.glyph(&mut glyf_out)?;
        if glyf_out.pos % 2 == 1 {
            glyf_out.u8(0);
        }
        if short {
            loca_out.u16(u16_of(glyf_out.pos / 2));
        } else {
            loca_out.u32(u32::try_from(glyf_out.pos).unwrap_or(u32::MAX));
        }
    }
    slot(&mut tables, glyf)?.buf = glyf_out.buf;
    slot(&mut tables, loca)?.buf = loca_out.buf;
    Ok(dump_sfnt(&tables))
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0u8; 4];
        for (w, b) in word.iter_mut().zip(chunk) {
            *w = *b;
        }
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// The tables written back out as a TrueType file, with fresh checksums.
fn dump_sfnt(tables: &[Table]) -> Vec<u8> {
    let count = tables.len();
    let (mut largest, mut selector, mut remaining) = (1usize, 0u16, count);
    while remaining > 1 {
        largest *= 2;
        selector += 1;
        remaining /= 2;
    }
    let search_range = largest * 16;
    let mut out = Out::default();
    out.u32(0x0001_0000);
    out.u16(u16::try_from(count).unwrap_or(u16::MAX));
    out.u16(u16::try_from(search_range).unwrap_or(u16::MAX));
    out.u16(selector);
    out.u16(u16::try_from((count * 16).wrapping_sub(search_range)).unwrap_or(0));
    let directory_at = out.pos;
    out.skip(16 * count);
    let mut total = 0u32;
    let mut head_offset = 0;
    let mut entries = Vec::with_capacity(count);
    for table in tables {
        let at = out.pos;
        if &table.tag == b"head" {
            head_offset = at;
        }
        let sum = checksum(&table.buf);
        out.raw(&table.buf);
        out.skip((4 - table.buf.len() % 4) % 4);
        total = total.wrapping_add(sum);
        entries.push((table.tag, sum, at, table.buf.len()));
    }
    out.pos = directory_at;
    for (tag, sum, at, size) in entries {
        out.raw(&tag);
        out.u32(sum);
        out.u32(u32::try_from(at).unwrap_or(u32::MAX));
        out.u32(u32::try_from(size).unwrap_or(u32::MAX));
    }
    total = total.wrapping_add(checksum(out.buf.get(..out.pos).unwrap_or_default()));
    out.pos = head_offset + 8;
    out.u32(0xB1B0_AFBA_u32.wrapping_sub(total));
    out.buf
}

/// An MTX payload decompressed into a TrueType file.
///
/// # Errors
/// [`MtxError`] for a payload this cannot decode.
pub fn decode_mtx(data: &[u8]) -> Result<Vec<u8>, MtxError> {
    parse_ctf(&unpack_streams(data)?)
}
