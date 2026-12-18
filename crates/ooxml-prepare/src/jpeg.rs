//! Owns: a baseline JPEG written as rows are pushed in ([`JpegWriter`]): JFIF YCbCr (or
//! grey), 4:4:4 or 4:2:0, the standard's example quantisation tables (ITU T.81 Annex K.1)
//! scaled by quality, its example Huffman tables (K.3) so that one pass streams (no optimised
//! tables), restart markers where asked. Alpha is flattened onto white; no ICC profile is
//! embedded (the rows are sRGB).
//!
//! Must not: hold more than one MCU row (8 or 16 lines of the padded width, three planes) and
//! the bytes written; depend on the platform's floating point beyond IEEE f32 additions and
//! multiplications in a fixed order (no fused multiply-add, no libm): the same rows give the
//! same bytes everywhere.

/// The longest side a JPEG frame header can say.
pub const MAX_SIDE: u32 = 65_535;

/// How the colour is sampled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sampling {
    /// One grey component (the rows' luma).
    Grey,
    /// Y, Cb and Cr at full size.
    S444,
    /// Cb and Cr at half size each way (2 x 2 means).
    S420,
}

/// How a JPEG is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JpegSettings {
    /// 1 to 100, scaling the Annex K tables as libjpeg does (50 = the tables as printed).
    pub quality: u8,
    /// The components and their sampling.
    pub sampling: Sampling,
    /// A restart marker every this many MCUs; `None` for none.
    pub restart: Option<u16>,
}

impl Default for JpegSettings {
    fn default() -> JpegSettings {
        JpegSettings {
            quality: 85,
            sampling: Sampling::S420,
            restart: None,
        }
    }
}

/// What went wrong writing a JPEG.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum JpegError {
    /// A side is 0 or over [`MAX_SIDE`].
    #[error("a JPEG is 1 to {MAX_SIDE} pixels a side, not {0} x {1}")]
    Size(u32, u32),
    /// The quality is not 1 to 100.
    #[error("quality is 1 to 100, not {0}")]
    Quality(u8),
    /// A row is not `width` RGBA pixels.
    #[error("a row is {expected} bytes ({width} RGBA pixels), not {got}")]
    Row {
        /// The bytes a row takes.
        expected: usize,
        /// Its pixels across.
        width: u32,
        /// The bytes given.
        got: usize,
    },
    /// More rows than its height, or finished before the last.
    #[error("the JPEG is {height} rows, and {pushed} were pushed")]
    Rows {
        /// Its rows.
        height: u32,
        /// The rows pushed.
        pushed: u32,
    },
}

/// Annex K.1, table K.1 (luminance), in natural order.
const LUMA_Q: [u16; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51,
    87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101,
    72, 92, 95, 98, 112, 100, 103, 99,
];

/// Annex K.1, table K.2 (chrominance), in natural order.
const CHROMA_Q: [u16; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99,
];

/// The natural index of each zig-zag position.
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54,
    47, 55, 62, 63,
];

/// Annex K.3: the codes of each length (1 to 16) and the symbols in code order.
struct Spec {
    counts: [u8; 16],
    symbols: &'static [u8],
}

const DC_LUMA: Spec = Spec {
    counts: [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0],
    symbols: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
};

const DC_CHROMA: Spec = Spec {
    counts: [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0],
    symbols: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
};

const AC_LUMA: Spec = Spec {
    counts: [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d],
    symbols: &[
        0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71,
        0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72,
        0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37,
        0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59,
        0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83,
        0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3,
        0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3,
        0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
        0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ],
};

const AC_CHROMA: Spec = Spec {
    counts: [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77],
    symbols: &[
        0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22,
        0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1,
        0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36,
        0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58,
        0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a,
        0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a,
        0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba,
        0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda,
        0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ],
};

/// cos(k pi / 16) for k = 0..=8, as decimal literals (no libm: the same on every platform).
const COS: [f64; 9] = [
    1.0,
    0.980_785_280_403_230_4,
    0.923_879_532_511_286_7,
    0.831_469_612_302_545_2,
    0.707_106_781_186_547_5,
    0.555_570_233_019_602_2,
    0.382_683_432_365_089_8,
    0.195_090_322_016_128_3,
    0.0,
];

/// cos(k pi / 16) for any k. (Evaluated at compile time only: an index out of range fails
/// the build.)
#[allow(clippy::indexing_slicing)]
const fn cos16(k: usize) -> f64 {
    let k = k % 32;
    if k <= 8 {
        COS[k]
    } else if k <= 16 {
        -COS[16 - k]
    } else if k <= 24 {
        -COS[k - 16]
    } else {
        COS[32 - k]
    }
}

/// The DCT's basis: `DCT[u][x] = C(u) / 2 * cos((2x + 1) u pi / 16)`. (Compile time only.)
#[allow(clippy::indexing_slicing)]
const DCT: [[f32; 8]; 8] = {
    let mut m = [[0f32; 8]; 8];
    let mut i = 0;
    while i < 64 {
        let (u, x) = (i / 8, i % 8);
        let c = if u == 0 { COS[4] } else { 1.0 };
        #[allow(clippy::cast_possible_truncation)]
        {
            m[u][x] = (c * 0.5 * cos16((2 * x + 1) * u)) as f32;
        }
        i += 1;
    }
    m
};

/// [`DCT`] transposed: `DCT_T[x][u] = DCT[u][x]`. (Compile time only.)
#[allow(clippy::indexing_slicing)]
const DCT_T: [[f32; 8]; 8] = {
    let mut m = [[0f32; 8]; 8];
    let mut i = 0;
    while i < 64 {
        m[i % 8][i / 8] = DCT[i / 8][i % 8];
        i += 1;
    }
    m
};

/// `out[u] = sum_k weights[k] * rows[k][u]` for the 8 `u` at once (so it vectorises), each
/// summed in `k` order from 0.0: the same bits on every platform.
fn combine(weights: &[f32; 8], rows: &[[f32; 8]; 8]) -> [f32; 8] {
    let mut out = [0f32; 8];
    for (&w, row) in weights.iter().zip(rows) {
        for (o, r) in out.iter_mut().zip(row) {
            *o += w * r;
        }
    }
    out
}

/// A Huffman table's code and length per symbol.
struct Codes {
    code: [u16; 256],
    len: [u8; 256],
}

impl Codes {
    fn of(spec: &Spec) -> Codes {
        let mut codes = Codes {
            code: [0; 256],
            len: [0; 256],
        };
        let (mut code, mut k) = (0u16, 0usize);
        for (length, &count) in (1u8..).zip(&spec.counts) {
            for _ in 0..count {
                let at = spec.symbols.get(k).map_or(usize::MAX, |s| usize::from(*s));
                if let (Some(slot), Some(len)) = (codes.code.get_mut(at), codes.len.get_mut(at)) {
                    *slot = code;
                    *len = length;
                }
                code = code.wrapping_add(1);
                k += 1;
            }
            code <<= 1;
        }
        codes
    }

    /// `symbol`'s code into `bits`.
    fn put(&self, bits: &mut Bits, symbol: u8) {
        let at = usize::from(symbol);
        if let (Some(&code), Some(&len)) = (self.code.get(at), self.len.get(at)) {
            bits.put(u32::from(code), len);
        }
    }
}

/// Bits packed into bytes, a 0xFF followed by a stuffed 0.
struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn put(&mut self, value: u32, len: u8) {
        if len == 0 {
            return;
        }
        let len = u32::from(len);
        self.acc = (self.acc << len) | u64::from(value & ((1 << len) - 1));
        self.n += len;
        while self.n >= 8 {
            self.n -= 8;
            let byte = (self.acc >> self.n) as u8;
            self.out.push(byte);
            if byte == 0xFF {
                self.out.push(0);
            }
        }
        self.acc &= (1 << self.n) - 1;
    }

    /// Pads the last byte with 1 bits.
    fn align(&mut self) {
        if self.n > 0 {
            let pad = 8 - self.n;
            self.put((1 << pad) - 1, pad as u8);
        }
    }
}

/// A component's tables: quantisation reciprocals (natural order), DC and AC codes.
struct Component {
    scale: [f32; 64],
    dc: Codes,
    ac: Codes,
}

/// The table of `base` at `quality`, as libjpeg scales it (baseline: 1 to 255).
fn scaled(base: &[u16; 64], quality: u8) -> [u8; 64] {
    let q = u32::from(quality.clamp(1, 100));
    let factor = if q < 50 { 5000 / q } else { 200 - 2 * q };
    base.map(|v| u8::try_from(((u32::from(v) * factor + 50) / 100).clamp(1, 255)).unwrap_or(u8::MAX))
}

/// A baseline JPEG written as rows of straight RGBA are pushed in, top to bottom.
pub struct JpegWriter {
    width: u32,
    height: u32,
    settings: JpegSettings,
    /// The MCU's side: 8, or 16 for 4:2:0.
    mcu: usize,
    /// The width padded to whole MCUs.
    padded: usize,
    /// Y, Cb, Cr (only Y for grey) of the MCU row being filled, `mcu` lines of `padded`.
    planes: Vec<Vec<u8>>,
    lines: usize,
    pushed: u32,
    luma: Component,
    chroma: Component,
    bits: Bits,
    dc: [i32; 3],
    mcus: u32,
    restarts: u8,
}

impl std::fmt::Debug for JpegWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JpegWriter")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("settings", &self.settings)
            .field("pushed", &self.pushed)
            .finish_non_exhaustive()
    }
}

fn u16_be(out: &mut Vec<u8>, v: usize) {
    out.extend_from_slice(&u16::try_from(v).unwrap_or(u16::MAX).to_be_bytes());
}

impl JpegWriter {
    /// A writer of a `width` x `height` JPEG; its headers written.
    ///
    /// # Errors
    /// [`JpegError::Size`] and [`JpegError::Quality`].
    pub fn new(width: u32, height: u32, settings: JpegSettings) -> Result<JpegWriter, JpegError> {
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(JpegError::Size(width, height));
        }
        if !(1..=100).contains(&settings.quality) {
            return Err(JpegError::Quality(settings.quality));
        }
        let mcu = if settings.sampling == Sampling::S420 { 16 } else { 8 };
        let padded = (width as usize).div_ceil(mcu) * mcu;
        let planes = if settings.sampling == Sampling::Grey { 1 } else { 3 };
        let (luma_q, chroma_q) = (scaled(&LUMA_Q, settings.quality), scaled(&CHROMA_Q, settings.quality));
        let component = |q: &[u8; 64], dc: &Spec, ac: &Spec| Component {
            scale: q.map(|v| 1.0 / f32::from(v)),
            dc: Codes::of(dc),
            ac: Codes::of(ac),
        };
        let mut writer = JpegWriter {
            width,
            height,
            settings,
            mcu,
            padded,
            planes: vec![vec![0; mcu * padded]; planes],
            lines: 0,
            pushed: 0,
            luma: component(&luma_q, &DC_LUMA, &AC_LUMA),
            chroma: component(&chroma_q, &DC_CHROMA, &AC_CHROMA),
            bits: Bits {
                out: Vec::new(),
                acc: 0,
                n: 0,
            },
            dc: [0; 3],
            mcus: 0,
            restarts: 0,
        };
        writer.headers(&luma_q, &chroma_q);
        Ok(writer)
    }

    fn headers(&mut self, luma_q: &[u8; 64], chroma_q: &[u8; 64]) {
        let grey = self.settings.sampling == Sampling::Grey;
        let out = &mut self.bits.out;
        out.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 16]);
        out.extend_from_slice(b"JFIF\0\x01\x01\x00\x00\x01\x00\x01\x00\x00");
        let tables: &[&[u8; 64]] = if grey { &[luma_q] } else { &[luma_q, chroma_q] };
        out.extend_from_slice(&[0xFF, 0xDB]);
        u16_be(out, 2 + 65 * tables.len());
        for (id, table) in (0u8..).zip(tables) {
            out.push(id);
            out.extend(ZIGZAG.iter().filter_map(|&i| table.get(i)));
        }
        let components: &[(u8, u8, u8)] = match self.settings.sampling {
            Sampling::Grey => &[(1, 0x11, 0)],
            Sampling::S444 => &[(1, 0x11, 0), (2, 0x11, 1), (3, 0x11, 1)],
            Sampling::S420 => &[(1, 0x22, 0), (2, 0x11, 1), (3, 0x11, 1)],
        };
        out.extend_from_slice(&[0xFF, 0xC0]);
        u16_be(out, 8 + 3 * components.len());
        out.push(8);
        u16_be(out, self.height as usize);
        u16_be(out, self.width as usize);
        out.push(u8::try_from(components.len()).unwrap_or(3));
        for &(id, sampling, table) in components {
            out.extend_from_slice(&[id, sampling, table]);
        }
        let specs: &[(u8, &Spec)] = if grey {
            &[(0x00, &DC_LUMA), (0x10, &AC_LUMA)]
        } else {
            &[
                (0x00, &DC_LUMA),
                (0x10, &AC_LUMA),
                (0x01, &DC_CHROMA),
                (0x11, &AC_CHROMA),
            ]
        };
        out.extend_from_slice(&[0xFF, 0xC4]);
        u16_be(out, 2 + specs.iter().map(|(_, s)| 17 + s.symbols.len()).sum::<usize>());
        for (class, spec) in specs {
            out.push(*class);
            out.extend_from_slice(&spec.counts);
            out.extend_from_slice(spec.symbols);
        }
        if let Some(interval) = self.settings.restart.filter(|r| *r > 0) {
            out.extend_from_slice(&[0xFF, 0xDD, 0, 4]);
            out.extend_from_slice(&interval.to_be_bytes());
        }
        out.extend_from_slice(&[0xFF, 0xDA]);
        u16_be(out, 6 + 2 * components.len());
        out.push(u8::try_from(components.len()).unwrap_or(3));
        for &(id, _, table) in components {
            out.extend_from_slice(&[id, table * 0x11]);
        }
        out.extend_from_slice(&[0, 63, 0]);
    }

    /// The bytes it holds besides the output: the MCU row's planes.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.planes.iter().map(Vec::capacity).sum()
    }

    /// The bytes written so far.
    #[must_use]
    pub fn written(&self) -> usize {
        self.bits.out.len()
    }

    /// One row of `width` straight RGBA pixels (alpha flattened onto white).
    ///
    /// # Errors
    /// [`JpegError::Row`] for a row of another length, [`JpegError::Rows`] past the last row.
    pub fn push(&mut self, rgba: &[u8]) -> Result<(), JpegError> {
        let width = self.width as usize;
        if rgba.len() != width * 4 {
            return Err(JpegError::Row {
                expected: width * 4,
                width: self.width,
                got: rgba.len(),
            });
        }
        if self.pushed >= self.height {
            return Err(JpegError::Rows {
                height: self.height,
                pushed: self.pushed + 1,
            });
        }
        let (line, padded) = (self.lines, self.padded);
        let range = line * padded..(line + 1) * padded;
        let pixels = rgba.as_chunks::<4>().0.iter().map(|&[r, g, b, a]| {
            let [r, g, b] = [r, g, b].map(|c| i32::from(on_white(c, a)));
            (r, g, b)
        });
        if let [y_plane, cb_plane, cr_plane] = self.planes.as_mut_slice() {
            let (Some(yl), Some(cbl), Some(crl)) = (
                y_plane.get_mut(range.clone()),
                cb_plane.get_mut(range.clone()),
                cr_plane.get_mut(range),
            ) else {
                return Ok(());
            };
            for (((y, cb), cr), (r, g, b)) in yl.iter_mut().zip(cbl.iter_mut()).zip(crl.iter_mut()).zip(pixels) {
                *y = luma(r, g, b);
                *cb = clamp((-11_059 * r - 21_709 * g + 32_768 * b + (128 << 16) + 32_767) >> 16);
                *cr = clamp((32_768 * r - 27_439 * g - 5_329 * b + (128 << 16) + 32_767) >> 16);
            }
        } else if let Some(yl) = self.planes.first_mut().and_then(|p| p.get_mut(range)) {
            for (y, (r, g, b)) in yl.iter_mut().zip(pixels) {
                *y = luma(r, g, b);
            }
        }
        for plane in &mut self.planes {
            let Some(line) = plane.get_mut(line * padded..(line + 1) * padded) else {
                continue;
            };
            if let Some((head, tail)) = line.split_at_mut_checked(width) {
                if let Some(&last) = head.last() {
                    tail.fill(last);
                }
            }
        }
        self.lines += 1;
        self.pushed += 1;
        if self.lines == self.mcu || self.pushed == self.height {
            for plane in &mut self.planes {
                let last = (self.lines - 1) * self.padded;
                for line in self.lines..self.mcu {
                    plane.copy_within(last..last + self.padded, line * self.padded);
                }
            }
            self.mcu_row();
            self.lines = 0;
        }
        Ok(())
    }

    /// The JPEG's bytes.
    ///
    /// # Errors
    /// [`JpegError::Rows`] before its last row.
    pub fn finish(mut self) -> Result<Vec<u8>, JpegError> {
        if self.pushed != self.height {
            return Err(JpegError::Rows {
                height: self.height,
                pushed: self.pushed,
            });
        }
        self.bits.align();
        self.bits.out.extend_from_slice(&[0xFF, 0xD9]);
        Ok(self.bits.out)
    }

    fn mcu_row(&mut self) {
        let across = self.padded / self.mcu;
        let interval = self.settings.restart.filter(|r| *r > 0).map(u32::from);
        for m in 0..across {
            if let Some(interval) = interval {
                if self.mcus > 0 && self.mcus.is_multiple_of(interval) {
                    self.bits.align();
                    self.bits.out.extend_from_slice(&[0xFF, 0xD0 + self.restarts]);
                    self.restarts = (self.restarts + 1) % 8;
                    self.dc = [0; 3];
                }
            }
            self.mcus = self.mcus.wrapping_add(1);
            let x0 = m * self.mcu;
            match self.settings.sampling {
                Sampling::Grey | Sampling::S444 => {
                    for c in 0..self.planes.len() {
                        let block = self.load(c, x0, 0, false);
                        self.encode(c, &block);
                    }
                }
                Sampling::S420 => {
                    for (dx, dy) in [(0, 0), (8, 0), (0, 8), (8, 8)] {
                        let block = self.load(0, x0 + dx, dy, false);
                        self.encode(0, &block);
                    }
                    for c in 1..3 {
                        let block = self.load(c, x0, 0, true);
                        self.encode(c, &block);
                    }
                }
            }
        }
    }

    /// The 8 x 8 block of plane `c` at (`x0`, `y0`), level-shifted; `halved`: 2 x 2 means of
    /// the 16 x 16 there.
    fn load(&self, c: usize, x0: usize, y0: usize, halved: bool) -> [[f32; 8]; 8] {
        let mut block = [[0f32; 8]; 8];
        let plane = self.planes.get(c).map_or(&[][..], Vec::as_slice);
        let line = |y: usize| plane.get(y * self.padded + x0..).unwrap_or_default();
        for (y, out) in block.iter_mut().enumerate() {
            if halved {
                let (top, bottom) = (line(2 * y).as_chunks::<2>().0, line(2 * y + 1).as_chunks::<2>().0);
                for (bias, ((o, &[a, b]), &[c, d])) in
                    [1u16, 2].into_iter().cycle().zip(out.iter_mut().zip(top).zip(bottom))
                {
                    // libjpeg's alternating bias, so the means do not drift up
                    let sum = u16::from(a) + u16::from(b) + u16::from(c) + u16::from(d);
                    *o = f32::from((sum + bias) / 4) - 128.0;
                }
            } else {
                for (o, &v) in out.iter_mut().zip(line(y0 + y)) {
                    *o = f32::from(v) - 128.0;
                }
            }
        }
        block
    }

    fn encode(&mut self, c: usize, block: &[[f32; 8]; 8]) {
        // rows: t[y][u] = sum_x f[y][x] DCT[u][x]; then F[v][u] = sum_y DCT[v][y] t[y][u]
        let t = block.map(|line| combine(&line, &DCT_T));
        let table = if c == 0 { &self.luma } else { &self.chroma };
        let mut q = [0i32; 64];
        let levels = DCT.iter().flat_map(|basis| combine(basis, &t));
        for ((level, coefficient), scale) in q.iter_mut().zip(levels).zip(&table.scale) {
            #[allow(clippy::cast_possible_truncation)]
            let rounded = (coefficient * scale).round() as i32;
            *level = rounded.clamp(-1023, 1023);
        }
        let Some(dc) = self.dc.get_mut(c) else {
            return;
        };
        let diff = q[0] - *dc;
        *dc = q[0];
        let (size, bits) = magnitude(diff);
        table.dc.put(&mut self.bits, size);
        self.bits.put(bits, size);
        let mut run = 0u8;
        for level in ZIGZAG.iter().skip(1).map(|&i| q.get(i).copied().unwrap_or(0)) {
            if level == 0 {
                run += 1;
                continue;
            }
            while run > 15 {
                table.ac.put(&mut self.bits, 0xF0);
                run -= 16;
            }
            let (size, bits) = magnitude(level);
            table.ac.put(&mut self.bits, (run << 4) | size);
            self.bits.put(bits, size);
            run = 0;
        }
        if run > 0 {
            table.ac.put(&mut self.bits, 0);
        }
    }
}

/// A channel of a straight pixel of alpha `a` over white.
fn on_white(c: u8, a: u8) -> u8 {
    if a == u8::MAX {
        return c;
    }
    let (c, a) = (u32::from(c), u32::from(a));
    u8::try_from((c * a + 255 * (255 - a) + 127) / 255).unwrap_or(u8::MAX)
}

/// JFIF's luma of a pixel.
fn luma(r: i32, g: i32, b: i32) -> u8 {
    clamp((19_595 * r + 38_470 * g + 7_471 * b + 32_768) >> 16)
}

fn clamp(v: i32) -> u8 {
    u8::try_from(v.clamp(0, 255)).unwrap_or(u8::MAX)
}

/// A value's size category and its bits (a negative one as its ones' complement).
fn magnitude(v: i32) -> (u8, u32) {
    let size = u8::try_from(32 - v.unsigned_abs().leading_zeros()).unwrap_or(0);
    let bits = if v < 0 {
        (v - 1).cast_unsigned()
    } else {
        v.cast_unsigned()
    };
    (size, bits & ((1u32 << size) - 1))
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn annex_k_tables_are_whole() {
        for spec in [&DC_LUMA, &DC_CHROMA, &AC_LUMA, &AC_CHROMA] {
            assert_eq!(
                spec.counts.iter().map(|&c| usize::from(c)).sum::<usize>(),
                spec.symbols.len()
            );
        }
        let mut seen = [false; 64];
        ZIGZAG.iter().for_each(|&i| seen[i] = true);
        assert!(seen.iter().all(|s| *s));
    }

    #[test]
    fn magnitudes() {
        assert_eq!(magnitude(0), (0, 0));
        assert_eq!(magnitude(1), (1, 1));
        assert_eq!(magnitude(-1), (1, 0));
        assert_eq!(magnitude(-3), (2, 0));
        assert_eq!(magnitude(5), (3, 5));
        assert_eq!(magnitude(-1023), (10, 0));
    }

    #[test]
    fn quality_scaling() {
        assert_eq!(scaled(&LUMA_Q, 50), LUMA_Q.map(|v| v as u8));
        assert_eq!(scaled(&LUMA_Q, 100), [1; 64]);
        assert_eq!(scaled(&LUMA_Q, 1)[0], 255);
        assert_eq!(scaled(&LUMA_Q, 85)[0], 5);
    }
}
