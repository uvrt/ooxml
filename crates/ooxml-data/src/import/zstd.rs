//! zstd-compressed exports, decoded as they are read (ruzstd: pure Rust): every frame, its
//! checksum verified; skippable frames skipped. A frame whose window is over 128 MiB is
//! refused (ruzstd's default bound), so decoding holds at most that.

use crate::{DataError, Location};
use ruzstd::decoding::errors::{FrameDecoderError, ReadFrameHeaderError};
use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};
use std::io::{BufRead, Read};

/// A zstd frame's first four bytes.
pub(crate) const MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// The decoded bytes of a zstd export.
pub(crate) struct Unzstd<R> {
    src: R,
    decoder: FrameDecoder,
    in_frame: bool,
    /// The bytes decoded so far.
    out: u64,
}

impl<R: BufRead> Unzstd<R> {
    pub(crate) fn new(src: R) -> Self {
        Self {
            src,
            decoder: FrameDecoder::new(),
            in_frame: false,
            out: 0,
        }
    }

    fn refuse(&self, why: impl std::fmt::Display) -> std::io::Error {
        let at = Location {
            byte: Some(self.out),
            ..Location::default()
        };
        let why = format!("the zstd compression is damaged ({why}): compress the export again");
        std::io::Error::other(DataError::malformed(at, why))
    }
}

impl<R: BufRead> Read for Unzstd<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            if !self.in_frame {
                if self.src.fill_buf()?.is_empty() {
                    return Ok(0);
                }
                match self.decoder.reset(&mut self.src) {
                    Ok(()) => self.in_frame = true,
                    Err(FrameDecoderError::ReadFrameHeaderError(ReadFrameHeaderError::SkipFrame {
                        length, ..
                    })) => {
                        let skipped =
                            std::io::copy(&mut (&mut self.src).take(u64::from(length)), &mut std::io::sink())?;
                        if skipped < u64::from(length) {
                            return Err(self.refuse("a skippable frame is cut short"));
                        }
                        continue;
                    }
                    Err(e) => return Err(self.refuse(e)),
                }
            }
            while self.decoder.can_collect() < buf.len() && !self.decoder.is_finished() {
                let want = buf.len() - self.decoder.can_collect();
                if let Err(e) = self
                    .decoder
                    .decode_blocks(&mut self.src, BlockDecodingStrategy::UptoBytes(want))
                {
                    return Err(self.refuse(e));
                }
            }
            let n = self.decoder.read(buf)?;
            if n > 0 {
                self.out += n as u64;
                return Ok(n);
            }
            if let Some(stored) = self.decoder.get_checksum_from_data() {
                if self.decoder.get_calculated_checksum() != Some(stored) {
                    return Err(self.refuse("a frame's checksum does not match its content"));
                }
            }
            self.in_frame = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "a,b\n1,2\n" compressed by `zstd --check` (1.5), its checksum last.
    const CHECKED: &[u8] = &[
        0x28, 0xb5, 0x2f, 0xfd, 0x04, 0x58, 0x41, 0x00, 0x00, 0x61, 0x2c, 0x62, 0x0a, 0x31, 0x2c, 0x32, 0x0a, 0x35,
        0xe7, 0xca, 0xce,
    ];

    fn decode(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
        let mut out = Vec::new();
        Unzstd::new(bytes).read_to_end(&mut out)?;
        Ok(out)
    }

    #[test]
    fn frames_and_checksums() {
        assert_eq!(decode(CHECKED).unwrap(), b"a,b\n1,2\n");
        // Two frames with a skippable frame between them.
        let mut two = CHECKED.to_vec();
        two.extend_from_slice(&[0x50, 0x2A, 0x4D, 0x18, 2, 0, 0, 0, 9, 9]);
        two.extend_from_slice(CHECKED);
        assert_eq!(decode(&two).unwrap(), b"a,b\n1,2\na,b\n1,2\n");
        let mut bad = CHECKED.to_vec();
        if let Some(last) = bad.last_mut() {
            *last ^= 1;
        }
        assert!(decode(&bad).unwrap_err().to_string().contains("checksum"));
        assert!(decode(CHECKED.get(..12).unwrap_or_default()).is_err());
    }
}
