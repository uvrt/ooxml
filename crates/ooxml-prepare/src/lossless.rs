//! Owns: a lossless JPEG (SOF3: grey or RGB, 2 to 16 bits a sample) decoded whole by
//! jpeg-decoder, once its frame says it fits the whole-decode budget ([`LosslessFrame::check`]),
//! its rows given as straight 8-bit RGBA one at a time ([`LosslessRows`]): each sample scaled from its depth as libjpeg-turbo and Pillow show
//! it (`round(v × 255 / (2^bits − 1))`, measured: djpeg 3.1.2 writes the samples with that
//! maxval, and Pillow 13 reads them to 8 bits so; at 8 bits the samples as they are).
//!
//! Must not: start a decode its frame puts over the budget (the refusal names the bytes and
//! the limit), or read a lossless JPEG libjpeg-turbo does not ([`crate::jpegdec`] refuses
//! those by name).

use crate::{PictureFormat, PrepareError};
use ooxml_raster::budget::{BUDGETS, PIXEL_BYTES};
use std::io::{BufReader, Read};

/// The bytes a sample decoding a lossless JPEG whole takes at most, by (components, 8 bits or
/// not): peak RSS over samples measured on made-up gradients with noise through prepare and
/// tiles (jpeg-decoder 0.3.2, release build, 2026-12-19; 4000² to 8000²: grey 8-bit 7.1, grey
/// 16-bit 10.1, RGB 8-bit 9.8, RGB 16-bit 12.7), rounded up with room for jpeg-decoder's
/// vectors growing by doubling. jpeg-decoder holds 4 bytes of difference and 2 of sample while
/// it reads the scan, then the samples interleaved and the bytes it returns.
const fn sample_bytes(grey: bool, eight_bits: bool) -> u64 {
    match (grey, eight_bits) {
        (true, true) => 8,
        (true, false) => 11,
        (false, true) => 12,
        (false, false) => 14,
    }
}

/// A lossless JPEG's frame, as its header gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LosslessFrame {
    pub width: u32,
    pub height: u32,
    /// 1 (grey) or 3 (RGB).
    pub components: u8,
    /// Bits a sample, 2 to 16.
    pub precision: u8,
    /// Its embedded ICC profile.
    pub icc: Option<Vec<u8>>,
}

impl LosslessFrame {
    fn samples(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height) * u64::from(self.components)
    }

    /// The bytes decoding it whole takes at most ([`sample_bytes`]); its rows are then made
    /// one at a time from the samples jpeg-decoder returns.
    pub(crate) fn working_bytes(&self) -> u64 {
        self.samples() * sample_bytes(self.components == 1, self.precision == 8)
    }

    /// Refused where decoding it whole is over the bytes a picture is decoded whole within
    /// ([`BUDGETS`]' whole pixels, as RGBA), before anything is decoded.
    pub(crate) fn check(&self) -> Result<(), PrepareError> {
        let most = BUDGETS.whole_pixels * PIXEL_BYTES;
        let need = self.working_bytes();
        if need <= most {
            return Ok(());
        }
        Err(PrepareError::Refused(format!(
            "this lossless JPEG is {} x {} pixels, {} of {} bits a sample, and is decoded whole, which takes \
             about {} MiB, over the {} MiB budget a picture is decoded whole within; a PNG (not interlaced) \
             of it is read row by row at any size",
            self.width,
            self.height,
            if self.components == 1 { "grey" } else { "RGB" },
            self.precision,
            need.div_ceil(1 << 20),
            most >> 20
        )))
    }

    /// What the record says of how it was read.
    pub(crate) fn note(&self) -> String {
        let scaled = if self.precision == 8 {
            String::new()
        } else {
            format!(
                ", its {}-bit samples scaled to 8 bits (v × 255 / {}, as libjpeg and Pillow show them)",
                self.precision,
                (1u32 << self.precision) - 1
            )
        };
        format!(
            "this lossless JPEG was decoded whole (within the {} MiB budget) before it was reduced and tiled{scaled}",
            (BUDGETS.whole_pixels * PIXEL_BYTES) >> 20
        )
    }
}

fn decode_error(message: impl std::fmt::Display) -> PrepareError {
    PrepareError::Decode {
        format: PictureFormat::Jpeg.name(),
        message: message.to_string(),
    }
}

/// A lossless JPEG's samples as jpeg-decoder returns them, given as rows of straight 8-bit
/// RGBA (scaled one row at a time: the samples are all that is held).
pub(crate) struct LosslessRows {
    samples: Vec<u8>,
    /// Bytes a pixel: components × (2 where wide, else 1).
    pixel_bytes: usize,
    wide: bool,
    width: usize,
    /// Each value of the depth at 8 bits.
    scaled: Vec<u8>,
    at: usize,
}

impl LosslessRows {
    /// The next row as straight RGBA into `out`; `false` after the last.
    pub(crate) fn next(&mut self, out: &mut Vec<u8>) -> bool {
        let across = self.width * self.pixel_bytes;
        let Some(row) = self.samples.get(self.at..self.at + across) else {
            return false;
        };
        self.at += across;
        out.clear();
        let to8 = |v: u16| self.scaled.get(usize::from(v)).copied().unwrap_or(u8::MAX);
        let wide = |a: u8, b: u8| to8(u16::from_ne_bytes([a, b]));
        match (self.pixel_bytes, self.wide) {
            (1, _) => out.extend(row.iter().flat_map(|&v| [v, v, v, u8::MAX])),
            (3, false) => out.extend(row.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, u8::MAX])),
            (2, _) => out.extend(row.as_chunks::<2>().0.iter().flat_map(|&[a, b]| {
                let v = wide(a, b);
                [v, v, v, u8::MAX]
            })),
            _ => out.extend(
                row.as_chunks::<6>()
                    .0
                    .iter()
                    .flat_map(|&[r0, r1, g0, g1, b0, b1]| [wide(r0, r1), wide(g0, g1), wide(b0, b1), u8::MAX]),
            ),
        }
        true
    }
}

/// The lossless JPEG `reader` reads (from its start), of `frame`, decoded whole
/// ([`LosslessFrame::check`] first), its rows to be given at 8 bits.
pub(crate) fn decode(reader: impl Read, frame: &LosslessFrame) -> Result<LosslessRows, PrepareError> {
    frame.check()?;
    let count = usize::try_from(frame.samples()).map_err(|_| decode_error("it is too large"))?;
    let mut decoder = jpeg_decoder::Decoder::new(BufReader::new(reader));
    decoder.set_max_decoding_buffer_size(count);
    let samples = decoder.decode().map_err(decode_error)?;
    let info = decoder.info().ok_or_else(|| decode_error("it has no frame"))?;
    // jpeg-decoder gives 2 bytes a sample (native order) at any depth but 8
    let wide = frame.precision != 8;
    let size = (u32::from(info.width), u32::from(info.height));
    if size != (frame.width, frame.height) || samples.len() != count * if wide { 2 } else { 1 } {
        return Err(decode_error("its decoded samples do not match its frame"));
    }
    // each value of the depth scaled to 8 bits, rounded half up; a value past the depth
    // (corrupt data, taken modulo 2^16 by the decoder) as the largest
    let largest = (1u32 << frame.precision) - 1;
    let scaled = if wide {
        (0..=largest)
            .map(|v| u8::try_from((v * 255 + largest / 2) / largest).unwrap_or(u8::MAX))
            .collect()
    } else {
        Vec::new()
    };
    Ok(LosslessRows {
        samples,
        pixel_bytes: usize::from(frame.components) * if wide { 2 } else { 1 },
        wide,
        width: frame.width as usize,
        scaled,
        at: 0,
    })
}
