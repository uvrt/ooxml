//! An export's text encoding, found in its first bytes, and its bytes decoded to UTF-8 as
//! they are read: the readers after it ([`super::csv`], [`super::json`]) read UTF-8 only.
//! The content key is of the bytes as the export has them, before this.
//!
//! The encoding, as the WHATWG Encoding Standard's `decode` finds it, then current practice
//! for files with no label (the order is the tie-breakers of [`super`]: never lose data,
//! never guess silently):
//!
//! 1. **A byte-order mark**: UTF-8 (`EF BB BF`), UTF-16LE (`FF FE`) or UTF-16BE (`FE FF`). It
//!    wins over a given encoding, as WHATWG's BOM sniffing does: a mark is never wrong.
//! 2. **The given encoding** ([`super::Import::encoding`]): any WHATWG label (`latin1`,
//!    `shift_jis`, `utf-16le`, `windows-1251`, ...).
//! 3. **UTF-16 with no mark** (delimited exports only): text in the Latin range written as
//!    UTF-16 has a NUL byte in every other place (the delimiters, digits and line ends at
//!    least), which UTF-8 and the single-byte encodings never have. In the first 64 KiB, a
//!    quarter or more of the code units have a NUL high byte, and the other bytes almost none
//!    (fewer than an eighth as many).
//! 4. **UTF-8**, when the whole export is.
//! 5. **Windows-1252** (delimited exports only) when it is not: what WHATWG decodes the
//!    `latin1`, `iso-8859-1` and `ascii` labels as, and what Excel for Windows writes in
//!    Western locales; every byte is a character in it, so nothing is lost. Only an export
//!    whose bytes before its first that is not UTF-8 are all ASCII falls back; one with UTF-8
//!    characters before it mixes two encodings, and is refused with both places and the way
//!    out (the encoding to give).
//!
//! A JSON export is UTF-8 (RFC 8259) unless a mark or the import says otherwise: UTF-16 with
//! a mark is read (PowerShell 5 writes it), and it never falls back.
//!
//! Bytes that are not of a given or marked encoding are refused at their place: nothing is
//! replaced by U+FFFD. A UTF-8 mark is left in front of the text, where the readers skip it,
//! so places in a UTF-8 export are its own bytes'; in any other they are the decoded text's.

use crate::{DataError, Location};
use encoding_rs::{DecoderResult, Encoding, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Read};

/// The bytes the encoding is looked for in.
const SAMPLE: usize = 64 << 10;

/// A text encoding, as the WHATWG Encoding Standard names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextEncoding(&'static Encoding);

impl TextEncoding {
    /// The encoding of a WHATWG label (`latin1`, `utf-16le`, `shift_jis`, ...; case and white
    /// space around it ignored), or `None` for a label WHATWG does not have.
    #[must_use]
    pub fn for_label(label: &str) -> Option<Self> {
        let encoding = Encoding::for_label(label.trim().as_bytes())?;
        // `replacement` decodes every export to one U+FFFD: no data.
        (encoding != encoding_rs::REPLACEMENT).then_some(Self(encoding))
    }

    /// Its WHATWG name (`UTF-8`, `UTF-16LE`, `windows-1252`, `Shift_JIS`, ...).
    #[must_use]
    pub fn name(self) -> &'static str {
        self.0.name()
    }
}

/// How an export's encoding was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EncodingBy {
    /// Its byte-order mark.
    Bom,
    /// The import gave it.
    Given,
    /// Its bytes: UTF-16 with no mark.
    Detected,
    /// It is not UTF-8: Windows-1252.
    Fallback,
}

/// An export's encoding, and how it was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sniffed {
    pub(crate) encoding: &'static Encoding,
    pub(crate) by: Option<EncodingBy>,
}

impl Sniffed {
    /// UTF-8, as an export is unless something says otherwise.
    const UTF8: Self = Self {
        encoding: UTF_8,
        by: None,
    };

    /// The encoding's name, and how it was found, when it is not plain UTF-8.
    pub(crate) fn reported(self) -> Option<(&'static str, EncodingBy)> {
        (self.encoding != UTF_8).then_some((self.encoding.name(), self.by?))
    }
}

/// The encoding of an export that starts with `head` (all of it when shorter than the
/// sample): a mark, else `given`, else (`delimited`) UTF-16 by its NUL bytes, else UTF-8
/// (which a delimited export may still fall back from, as it is read). The mark's bytes to
/// skip: a UTF-16 mark's (a UTF-8 mark is the readers').
fn sniff(head: &[u8], given: Option<TextEncoding>, delimited: bool) -> (Sniffed, usize) {
    if let Some((encoding, len)) = Encoding::for_bom(head) {
        let skip = if encoding == UTF_8 { 0 } else { len };
        let by = (encoding != UTF_8 || given.is_some()).then_some(EncodingBy::Bom);
        return (Sniffed { encoding, by }, skip);
    }
    if let Some(TextEncoding(encoding)) = given {
        let by = Some(EncodingBy::Given);
        return (Sniffed { encoding, by }, 0);
    }
    if delimited {
        if let Some(encoding) = utf16_by_nul(head) {
            let by = Some(EncodingBy::Detected);
            return (Sniffed { encoding, by }, 0);
        }
    }
    (Sniffed::UTF8, 0)
}

/// UTF-16 with no mark: a quarter or more of `head`'s code units have a NUL high byte, and
/// the other bytes are almost never NUL.
fn utf16_by_nul(head: &[u8]) -> Option<&'static Encoding> {
    let units = head.len() / 2;
    if units < 2 {
        return None;
    }
    let (mut even, mut odd) = (0usize, 0usize);
    for [first, second] in head.as_chunks::<2>().0 {
        even += usize::from(*first == 0);
        odd += usize::from(*second == 0);
    }
    let clear = |nul: usize, other: usize| nul * 4 >= units && other * 8 < nul;
    if clear(odd, even) {
        Some(UTF_16LE)
    } else if clear(even, odd) {
        Some(UTF_16BE)
    } else {
        None
    }
}

/// A decoder of a source whose first bytes were read to find its encoding.
pub(crate) type Decoded<R> = Decode<std::io::Chain<std::io::Cursor<Vec<u8>>, R>>;

/// How the bytes are being read.
enum Mode {
    /// Passed through unchecked: a JSON export with no encoding given or marked, whose
    /// reader refuses what is not UTF-8.
    Pass,
    /// UTF-8, passed through as it is checked; `fallback`: a delimited export with no
    /// encoding given, which turns to Windows-1252 at its first byte that is not UTF-8 when
    /// all before it is ASCII.
    Utf8 { fallback: bool },
    /// Decoded by `encoding_rs`.
    Decoder(Box<encoding_rs::Decoder>),
}

/// An export's bytes as UTF-8.
pub(crate) struct Decode<R> {
    src: R,
    mode: Mode,
    sniffed: Sniffed,
    /// The source's bytes read.
    raw: u64,
    /// Line ends passed on, for a refusal's place.
    lines: u64,
    /// A byte above ASCII was passed on.
    non_ascii: bool,
    /// The decoded bytes not yet given, from `at`.
    out: Vec<u8>,
    at: usize,
    /// UTF-8 mode: the start of a character the source's last chunk cut.
    carry: Vec<u8>,
    done: bool,
}

/// The bytes of `src` as UTF-8, under the encoding its first bytes, `given` or a `fixed`
/// one (the first pass's, for the second) say. JSON (`!delimited`) is not sniffed for
/// UTF-16 with no mark, and never falls back.
///
/// # Errors
/// The source cannot be read.
pub(crate) fn decode<R: BufRead>(
    src: R,
    given: Option<TextEncoding>,
    delimited: bool,
    fixed: Option<Sniffed>,
) -> Result<Decoded<R>, DataError> {
    let mut src = src;
    let mut head = Vec::with_capacity(SAMPLE);
    (&mut src)
        .take(SAMPLE as u64)
        .read_to_end(&mut head)
        .map_err(super::read_error)?;
    let (found, skip) = sniff(&head, given, delimited);
    // The second pass reads as the first found: a fallback included.
    let sniffed = match fixed {
        Some(fixed) if fixed.by == Some(EncodingBy::Fallback) => fixed,
        _ => found,
    };
    let mut head = std::io::Cursor::new(head);
    head.set_position(skip as u64);
    let mode = if sniffed.encoding != UTF_8 {
        Mode::Decoder(Box::new(sniffed.encoding.new_decoder_without_bom_handling()))
    } else if delimited || given.is_some() {
        Mode::Utf8 {
            fallback: delimited && given.is_none(),
        }
    } else {
        Mode::Pass
    };
    Ok(Decode {
        src: head.chain(src),
        mode,
        sniffed,
        raw: skip as u64,
        lines: 0,
        non_ascii: false,
        out: Vec::new(),
        at: 0,
        carry: Vec::new(),
        done: false,
    })
}

impl<R: BufRead> Decode<R> {
    /// The encoding read, as found (a fallback once it fell back).
    pub(crate) fn sniffed(&self) -> Sniffed {
        self.sniffed
    }

    /// Where the source's byte `raw` is, as a refusal places it.
    fn place(&self, raw: u64) -> Location {
        Location {
            byte: Some(raw),
            line: Some(self.lines + 1),
            ..Location::default()
        }
    }

    /// Passes `bytes` (decoded) on.
    fn emit(&mut self, bytes: &[u8]) {
        self.lines += bytes.iter().filter(|&&b| b == b'\n').count() as u64;
        self.non_ascii |= !bytes.is_ascii();
        self.out.extend_from_slice(bytes);
    }

    /// Reads the next chunk of the source into `out`; false at its end.
    fn fill(&mut self) -> Result<bool, DataError> {
        if self.done {
            return Ok(false);
        }
        let chunk = self.src.fill_buf().map_err(super::read_error)?.to_vec();
        let last = chunk.is_empty();
        match &mut self.mode {
            Mode::Pass => self.out.extend_from_slice(&chunk),
            Mode::Utf8 { .. } => self.utf8(&chunk, last)?,
            Mode::Decoder(_) => self.decode(&chunk, last)?,
        }
        self.src.consume(chunk.len());
        self.raw += chunk.len() as u64;
        self.done = last;
        Ok(true)
    }

    /// UTF-8 mode: `chunk` checked and passed on (a character it cuts kept for the next).
    fn utf8(&mut self, chunk: &[u8], last: bool) -> Result<(), DataError> {
        let mut bytes = std::mem::take(&mut self.carry);
        let carried = bytes.len() as u64;
        bytes.extend_from_slice(chunk);
        match std::str::from_utf8(&bytes) {
            Ok(_) => self.emit(&bytes),
            Err(e) if e.error_len().is_none() && !last => {
                let (valid, cut) = bytes.split_at(e.valid_up_to());
                self.emit(valid);
                self.carry = cut.to_vec();
            }
            Err(e) => {
                let (valid, rest) = bytes.split_at(e.valid_up_to());
                self.emit(valid);
                let raw = self.raw - carried + e.valid_up_to() as u64;
                let Mode::Utf8 { fallback } = self.mode else {
                    return Ok(());
                };
                if !fallback || self.non_ascii {
                    return Err(self.not_utf8(raw, fallback));
                }
                self.sniffed = Sniffed {
                    encoding: WINDOWS_1252,
                    by: Some(EncodingBy::Fallback),
                };
                self.mode = Mode::Decoder(Box::new(WINDOWS_1252.new_decoder_without_bom_handling()));
                let rest = rest.to_vec();
                self.decode(&rest, last)?;
            }
        }
        Ok(())
    }

    /// The refusal of the source's byte `raw`, the first that is not UTF-8.
    fn not_utf8(&self, raw: u64, fallback: bool) -> DataError {
        let why = if fallback {
            "this byte is not UTF-8, and UTF-8 characters come before it: the export mixes two encodings. \
             Give its encoding (windows-1252 for Western Windows exports), or save it as UTF-8"
        } else {
            "this byte is not UTF-8, the encoding given: give the export's encoding (windows-1252 for Western \
             Windows exports)"
        };
        DataError::Encoding {
            at: Box::new(self.place(raw)),
            why: why.to_owned(),
        }
    }

    /// Decoder mode: `chunk` decoded and passed on; bytes not of the encoding refused.
    fn decode(&mut self, chunk: &[u8], last: bool) -> Result<(), DataError> {
        let Mode::Decoder(decoder) = &mut self.mode else {
            return Ok(());
        };
        let (mut out, mut src, mut read) = (Vec::new(), chunk, 0usize);
        let malformed = loop {
            let room = decoder
                .max_utf8_buffer_length_without_replacement(src.len())
                .unwrap_or(src.len().saturating_mul(3))
                .max(16);
            let start = out.len();
            out.resize(start + room, 0);
            let to = out.get_mut(start..).unwrap_or_default();
            let (result, used, written) = decoder.decode_to_utf8_without_replacement(src, to, last);
            out.truncate(start + written);
            read += used;
            src = src.get(used..).unwrap_or_default();
            match result {
                DecoderResult::InputEmpty => break None,
                DecoderResult::OutputFull => {}
                DecoderResult::Malformed(bad, after) => {
                    break Some((read, usize::from(bad) + usize::from(after)));
                }
            }
        };
        self.emit(&out);
        let Some((read, back)) = malformed else { return Ok(()) };
        let why = format!(
            "these bytes are not {}: give the export's encoding, or save it as UTF-8",
            self.sniffed.encoding.name()
        );
        Err(DataError::Encoding {
            at: Box::new(self.place((self.raw + read as u64).saturating_sub(back as u64))),
            why,
        })
    }
}

impl<R: BufRead> Read for Decode<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.at >= self.out.len() {
            self.out.clear();
            self.at = 0;
            if !self.fill().map_err(std::io::Error::other)? {
                return Ok(0);
            }
        }
        let pending = self.out.get(self.at..).unwrap_or_default();
        let n = pending.len().min(buf.len());
        if let (Some(to), Some(from)) = (buf.get_mut(..n), pending.get(..n)) {
            to.copy_from_slice(from);
        }
        self.at += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(bytes: &[u8], given: Option<&str>, delimited: bool) -> Result<(String, Sniffed), DataError> {
        let given = given.and_then(TextEncoding::for_label);
        let mut decode = decode(bytes, given, delimited, None)?;
        let mut out = String::new();
        decode.read_to_string(&mut out).map_err(super::super::read_error)?;
        Ok((out, decode.sniffed()))
    }

    fn utf16(text: &str, le: bool) -> Vec<u8> {
        text.encode_utf16()
            .flat_map(|u| if le { u.to_le_bytes() } else { u.to_be_bytes() })
            .collect()
    }

    #[test]
    fn marks_labels_and_nul_bytes_say_the_encoding() {
        let text = "naam;prijs\nkaas;3,50\n";
        for le in [true, false] {
            let mut marked = if le { vec![0xFF, 0xFE] } else { vec![0xFE, 0xFF] };
            marked.extend(utf16(text, le));
            let (out, sniffed) = decoded(&marked, None, true).unwrap();
            assert_eq!((out.as_str(), sniffed.by), (text, Some(EncodingBy::Bom)));
            // No mark: found by its NUL bytes; JSON is not sniffed so.
            let (out, sniffed) = decoded(&utf16(text, le), None, true).unwrap();
            assert_eq!((out.as_str(), sniffed.by), (text, Some(EncodingBy::Detected)));
            let name = if le { "UTF-16LE" } else { "UTF-16BE" };
            assert_eq!(sniffed.reported(), Some((name, EncodingBy::Detected)));
        }
        // A mark wins over the label given.
        let mut marked = vec![0xFF, 0xFE];
        marked.extend(utf16("a\n", true));
        assert_eq!(decoded(&marked, Some("latin1"), true).unwrap().0, "a\n");
        // A UTF-8 mark is left for the readers.
        let (out, sniffed) = decoded(b"\xEF\xBB\xBFa\n", None, true).unwrap();
        assert_eq!((out.as_str(), sniffed.reported()), ("\u{FEFF}a\n", None));
        let (out, sniffed) = decoded(b"caf\xE9\n", Some(" Latin1 "), false).unwrap();
        assert_eq!(out, "café\n");
        assert_eq!(sniffed.reported(), Some(("windows-1252", EncodingBy::Given)));
        assert!(TextEncoding::for_label("klingon").is_none());
        assert!(TextEncoding::for_label("replacement").is_none());
    }

    #[test]
    fn a_delimited_export_not_utf8_falls_back_to_windows_1252() {
        let (out, sniffed) = decoded(b"name,city\nJos\xE9,Li\xE8ge\n\x80 5\n", None, true).unwrap();
        assert_eq!(out, "name,city\nJosé,Liège\n€ 5\n");
        assert_eq!(sniffed.reported(), Some(("windows-1252", EncodingBy::Fallback)));
        // The second pass reads as the first fell back.
        let mut again = decode(&b"a\n\xE9\n"[..], None, true, Some(sniffed)).unwrap();
        let mut out = String::new();
        again.read_to_string(&mut out).unwrap();
        assert_eq!(out, "a\né\n");
        // UTF-8 before a byte that is not: two encodings, refused where.
        let err = decoded(b"\xC3\xA9,1\nx\xE9\n", None, true).unwrap_err().to_string();
        assert!(err.starts_with("line 2, byte 6: this byte is not UTF-8"), "{err}");
        // JSON never falls back: its bytes go to its reader, which refuses them.
        let mut json = decode(&b"{\"a\": \"\xE9\"}"[..], None, false, None).unwrap();
        let mut out = Vec::new();
        json.read_to_end(&mut out).unwrap();
        assert_eq!(
            (out.as_slice(), json.sniffed()),
            (&b"{\"a\": \"\xE9\"}"[..], Sniffed::UTF8)
        );
        let err = decoded(b"{\"a\": \"\xE9\"}", Some("utf-8"), false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("not UTF-8, the encoding given"), "{err}");
        // A given multi-byte encoding refuses what is not of it.
        let err = decoded(b"a\n\x82", Some("shift_jis"), true).unwrap_err().to_string();
        assert!(
            err.starts_with("line 2, byte 2: these bytes are not Shift_JIS"),
            "{err}"
        );
    }

    #[test]
    fn characters_cut_between_chunks_are_whole() {
        let text = "é".repeat(SAMPLE);
        let src = std::io::BufReader::with_capacity(7, text.as_bytes());
        let mut decode = decode(src, None, true, None).unwrap();
        let mut out = String::new();
        decode.read_to_string(&mut out).unwrap();
        assert_eq!(out, text);
    }
}
