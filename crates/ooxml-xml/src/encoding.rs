//! Owns: turning a part's bytes into UTF-8 text as libxml2 reads them -- the byte-order
//! mark, UTF-16 in either byte order (with or without a mark), and the declared encoding
//! for UTF-8, US-ASCII and ISO-8859-1 -- and the check that every character is one XML 1.0
//! allows.
//!
//! The same reading, chunk by chunk ([`Decoder`]), for a part read from a stream: sequences
//! split between chunks carried over, and the first fault reported as decoding the whole
//! part would report it (see [`Fault`]).
//!
//! Must not: parse markup beyond the XML declaration's `encoding`. Other encodings are
//! refused ([`XmlError::Encoding`]) rather than guessed.

use crate::XmlError;
use std::borrow::Cow;

/// How a part's bytes are read as text.
enum Form {
    /// UTF-8 (or US-ASCII), from this byte on (past a byte-order mark).
    Utf8(usize),
    /// UTF-16, from this byte on, its words in this order.
    Utf16(usize, fn([u8; 2]) -> u16),
    /// ISO-8859-1.
    Latin1,
    /// US-ASCII (as UTF-8, every byte checked to be ASCII).
    Ascii,
}

/// How bytes starting this way are read: from the byte-order mark, the first characters, or
/// the declaration's `encoding` (all of it needed to tell: [`form_known`]).
fn form(bytes: &[u8]) -> Result<Form, XmlError> {
    Ok(match bytes {
        [0xEF, 0xBB, 0xBF, ..] => Form::Utf8(3),
        [0xFF, 0xFE, ..] => Form::Utf16(2, u16::from_le_bytes),
        [0xFE, 0xFF, ..] => Form::Utf16(2, u16::from_be_bytes),
        [0x3C, 0x00, 0x3F, 0x00, ..] => Form::Utf16(0, u16::from_le_bytes),
        [0x00, 0x3C, 0x00, 0x3F, ..] => Form::Utf16(0, u16::from_be_bytes),
        _ => match declared_encoding(bytes).map(|e| e.to_ascii_lowercase()).as_deref() {
            None | Some("utf-8" | "utf8") => Form::Utf8(0),
            Some("us-ascii" | "ascii") => Form::Ascii,
            Some("iso-8859-1" | "latin1" | "iso_8859-1" | "latin-1") => Form::Latin1,
            Some(other) => return Err(XmlError::Encoding(format!("encoding {other:?} is not supported"))),
        },
    })
}

/// Where a part's text starts in its bytes when the text is those bytes as they are (UTF-8
/// or US-ASCII, past a byte-order mark): an offset into the text [`crate::scan`] reads is
/// then that offset past this one into the bytes. `None` for a part read in another
/// encoding, or whose start does not tell.
pub fn text_start(bytes: &[u8]) -> Option<usize> {
    match form(bytes).ok()? {
        Form::Utf8(from) => Some(from),
        Form::Ascii => Some(0),
        Form::Utf16(..) | Form::Latin1 => None,
    }
}

/// [`text_start`], for a part read as UTF-8 only (not one declared US-ASCII, whose every
/// byte is checked to be ASCII).
pub fn utf8_start(bytes: &[u8]) -> Option<usize> {
    match form(bytes).ok()? {
        Form::Utf8(from) => Some(from),
        Form::Ascii | Form::Utf16(..) | Form::Latin1 => None,
    }
}

/// The part's text as UTF-8, its byte-order mark removed.
pub(crate) fn decode(bytes: &[u8]) -> Result<Cow<'_, str>, XmlError> {
    let rest = |from: usize| bytes.get(from..).unwrap_or_default();
    match form(bytes)? {
        Form::Utf8(from) => utf8(rest(from)),
        Form::Ascii => match bytes.iter().position(|b| !b.is_ascii()) {
            Some(at) => Err(not_ascii(at)),
            None => utf8(bytes),
        },
        Form::Utf16(from, word) => utf16(rest(from), word).map(Cow::Owned),
        Form::Latin1 => Ok(Cow::Owned(bytes.iter().map(|&b| char::from(b)).collect())),
    }
}

fn not_ascii(at: usize) -> XmlError {
    XmlError::Encoding(format!("byte {at} is not US-ASCII"))
}

fn unpaired(surrogate: u16) -> XmlError {
    XmlError::Encoding(format!("unpaired UTF-16 surrogate {surrogate:#06x}"))
}

fn odd_utf16() -> XmlError {
    XmlError::Encoding("UTF-16 text of an odd number of bytes".into())
}

fn invalid_utf8_at(at: usize) -> XmlError {
    XmlError::Encoding(format!("invalid UTF-8 at byte {at}"))
}

fn invalid_utf8(error: std::str::Utf8Error) -> XmlError {
    invalid_utf8_at(error.valid_up_to())
}

fn utf8(bytes: &[u8]) -> Result<Cow<'_, str>, XmlError> {
    std::str::from_utf8(bytes).map(Cow::Borrowed).map_err(invalid_utf8)
}

fn utf16(bytes: &[u8], word: fn([u8; 2]) -> u16) -> Result<String, XmlError> {
    let (pairs, odd) = bytes.as_chunks::<2>();
    if !odd.is_empty() {
        return Err(odd_utf16());
    }
    char::decode_utf16(pairs.iter().map(|p| word(*p)))
        .collect::<Result<String, _>>()
        .map_err(|e| unpaired(e.unpaired_surrogate()))
}

/// The `encoding` of an XML declaration at the very start of ASCII-compatible bytes.
fn declared_encoding(bytes: &[u8]) -> Option<&str> {
    let decl = bytes.strip_prefix(b"<?xml")?;
    let end = decl.windows(2).position(|w| w == b"?>")?;
    let decl = std::str::from_utf8(decl.get(..end)?).ok()?;
    let after = decl
        .split_once("encoding")?
        .1
        .trim_start()
        .strip_prefix('=')?
        .trim_start();
    let quote = after.chars().next().filter(|q| *q == '"' || *q == '\'')?;
    let value = after.get(1..)?;
    value.split(quote).next()
}

/// Whether `prefix`, the first bytes of a part (all of it when `whole`), is enough to tell
/// how the part is read: four bytes for a byte-order mark, and a declaration's end. Its
/// first `searched` bytes were asked about before and did not tell (0: none were): a
/// declaration's end is looked for from the last of them on.
pub(crate) fn form_known(prefix: &[u8], searched: usize, whole: bool) -> bool {
    const DECLARATION: &[u8] = b"<?xml";
    if whole || !prefix.starts_with(DECLARATION) {
        return whole || prefix.len() >= DECLARATION.len();
    }
    let from = searched.saturating_sub(1).max(DECLARATION.len());
    let unread = prefix.get(from..).unwrap_or_default();
    #[cfg(test)]
    SEARCHED.with(|n| n.set(n.get() + unread.len()));
    unread.windows(2).any(|w| w == b"?>")
}

#[cfg(test)]
thread_local! {
    /// Bytes [`form_known`] searched for a declaration's end (tests: each once or twice).
    pub(crate) static SEARCHED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The kinds of fault in the order decoding a whole part meets them: every byte of a US-ASCII
/// part is checked first, then a UTF-16 part's length, then the decoding, then the
/// characters; the XML is read last. The fault a whole read reports is the first of the
/// earliest kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Fault {
    /// A byte of a US-ASCII part that is not ASCII.
    NotAscii,
    /// A UTF-16 part of an odd number of bytes.
    OddUtf16,
    /// Invalid UTF-8, or an unpaired UTF-16 surrogate.
    Decoding,
    /// A character XML does not allow.
    Character,
    /// The XML (or the source the part is read from).
    Xml,
}

/// A part's bytes decoded chunk by chunk, as [`decode`] and the character check read the
/// whole part: what one chunk leaves of a sequence is carried into the next, and offsets
/// count from the part's start. The first fault of each kind is kept ([`Decoder::fault`]).
pub(crate) struct Decoder {
    form: Form,
    /// The bytes before the text (a byte-order mark) still to drop.
    skip: usize,
    /// Bytes handed in, from the part's start.
    bytes: usize,
    /// Bytes of an unfinished UTF-8 sequence or UTF-16 unit.
    carry: Vec<u8>,
    /// A UTF-16 high surrogate waiting for its low one.
    high: Option<u16>,
    /// Text made so far, in bytes (UTF-8).
    text: usize,
    fault: Option<(Fault, XmlError)>,
}

impl Decoder {
    /// A decoder for a part whose first bytes are `prefix` ([`form_known`] true of it); the
    /// prefix itself is still to be handed in.
    pub(crate) fn new(prefix: &[u8]) -> Result<Decoder, XmlError> {
        let form = form(prefix)?;
        let skip = match form {
            Form::Utf8(from) | Form::Utf16(from, _) => from,
            Form::Latin1 | Form::Ascii => 0,
        };
        Ok(Decoder {
            form,
            skip,
            bytes: 0,
            carry: Vec::new(),
            high: None,
            text: 0,
            fault: None,
        })
    }

    /// The earliest fault met so far, by kind ([`Fault`]).
    pub(crate) fn fault(&self) -> Option<&(Fault, XmlError)> {
        self.fault.as_ref()
    }

    /// Note a fault: kept when it comes before every fault met so far.
    pub(crate) fn note(&mut self, kind: Fault, error: XmlError) {
        if self.fault.as_ref().is_none_or(|(k, _)| kind < *k) {
            self.fault = Some((kind, error));
        }
    }

    fn noted(&self, kind: Fault) -> bool {
        self.fault.as_ref().is_some_and(|(k, _)| *k <= kind)
    }

    /// Decode the next chunk onto `out` (whole characters only), checking them.
    pub(crate) fn push(&mut self, chunk: &[u8], out: &mut String) {
        let start = self.bytes;
        self.bytes += chunk.len();
        let skip = self.skip.min(chunk.len());
        self.skip -= skip;
        let chunk = chunk.get(skip..).unwrap_or_default();
        let text_start = out.len();
        match self.form {
            Form::Ascii => {
                if let Some(at) = chunk.iter().position(|b| !b.is_ascii()) {
                    self.note(Fault::NotAscii, not_ascii(start + at));
                }
                self.utf8(chunk, start, out);
            }
            Form::Utf8(from) => self.utf8(chunk, (start + skip).saturating_sub(from), out),
            Form::Utf16(_, word) => self.utf16(chunk, word, out),
            Form::Latin1 => out.extend(chunk.iter().map(|&b| char::from(b))),
        }
        let made = out.get(text_start..).unwrap_or_default();
        if !self.noted(Fault::Character) {
            if let Some(at) = first_invalid_char(made) {
                self.note(
                    Fault::Character,
                    XmlError::Syntax {
                        offset: self.text + at,
                        message: "a character XML does not allow",
                    },
                );
            }
        }
        self.text += made.len();
    }

    /// The part ended: what is left unfinished is a fault.
    pub(crate) fn finish(&mut self) {
        match self.form {
            Form::Utf16(..) if self.carry.len() % 2 == 1 => self.note(Fault::OddUtf16, odd_utf16()),
            Form::Utf16(..) => {
                if let Some(high) = self.high.take() {
                    self.note(Fault::Decoding, unpaired(high));
                }
            }
            _ if !self.carry.is_empty() => {
                let at = self.text_bytes_before_carry();
                self.note(Fault::Decoding, invalid_utf8_at(at));
            }
            _ => {}
        }
    }

    /// Where an unfinished UTF-8 sequence starts, in the bytes after the byte-order mark.
    fn text_bytes_before_carry(&self) -> usize {
        let from = match self.form {
            Form::Utf8(from) => from,
            _ => 0,
        };
        self.bytes.saturating_sub(from + self.carry.len())
    }

    /// UTF-8 bytes from `at` (counted after the byte-order mark) onto `out`.
    fn utf8(&mut self, mut chunk: &[u8], mut at: usize, out: &mut String) {
        if self.noted(Fault::Decoding) {
            return;
        }
        // finish a sequence the last chunk began
        while !self.carry.is_empty() {
            let Some((&b, rest)) = chunk.split_first() else {
                return;
            };
            self.carry.push(b);
            chunk = rest;
            at += 1;
            match std::str::from_utf8(&self.carry) {
                Ok(c) => {
                    out.push_str(c);
                    self.carry.clear();
                }
                Err(e) if e.error_len().is_none() => {}
                Err(_) => {
                    let start = at - self.carry.len();
                    self.carry.clear();
                    self.note(Fault::Decoding, invalid_utf8_at(start));
                    return;
                }
            }
        }
        match std::str::from_utf8(chunk) {
            Ok(text) => out.push_str(text),
            Err(e) => {
                let valid = e.valid_up_to();
                out.push_str(std::str::from_utf8(chunk.get(..valid).unwrap_or_default()).unwrap_or_default());
                match e.error_len() {
                    None => self.carry.extend_from_slice(chunk.get(valid..).unwrap_or_default()),
                    Some(_) => self.note(Fault::Decoding, invalid_utf8_at(at + valid)),
                }
            }
        }
    }

    /// UTF-16 bytes onto `out`.
    fn utf16(&mut self, chunk: &[u8], word: fn([u8; 2]) -> u16, out: &mut String) {
        let mut chunk = chunk;
        let mut units = Vec::with_capacity(chunk.len() / 2 + 1);
        if let (Some(&first), Some((&second, rest))) = (self.carry.first(), chunk.split_first()) {
            units.push(word([first, second]));
            self.carry.clear();
            chunk = rest;
        }
        let (pairs, odd) = chunk.as_chunks::<2>();
        units.extend(pairs.iter().map(|p| word(*p)));
        self.carry.extend_from_slice(odd);
        if self.noted(Fault::Decoding) {
            return;
        }
        for unit in units {
            let c = match (self.high.take(), unit) {
                (None, 0xD800..=0xDBFF) => {
                    self.high = Some(unit);
                    continue;
                }
                (Some(high), 0xDC00..=0xDFFF) => char::decode_utf16([high, unit]).next().and_then(Result::ok),
                (Some(high), _) => {
                    self.note(Fault::Decoding, unpaired(high));
                    return;
                }
                (None, 0xDC00..=0xDFFF) => {
                    self.note(Fault::Decoding, unpaired(unit));
                    return;
                }
                (None, _) => char::from_u32(u32::from(unit)),
            };
            out.extend(c);
        }
    }
}

const ONES: u64 = 0x0101_0101_0101_0101;
const HIGHS: u64 = 0x8080_8080_8080_8080;

/// Whether any byte of `word` is below `n` (n <= 128).
pub(crate) fn any_below(word: u64, n: u8) -> bool {
    word.wrapping_sub(ONES * u64::from(n)) & !word & HIGHS != 0
}

/// Whether any byte of `word` is `b`.
pub(crate) fn any_is(word: u64, b: u8) -> bool {
    let y = word ^ (ONES * u64::from(b));
    y.wrapping_sub(ONES) & !y & HIGHS != 0
}

/// The offset of the first character XML 1.0 does not allow: a control character other than
/// tab, line feed and carriage return, or U+FFFE / U+FFFF. Eight bytes at a time where none
/// can be one.
pub(crate) fn first_invalid_char(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let (words, _) = bytes.as_chunks::<8>();
    let mut i = 0;
    for w in words {
        let word = u64::from_le_bytes(*w);
        if any_below(word, 0x20) || any_is(word, 0xEF) {
            if let Some(at) = first_invalid_byte(bytes, i, i + 8) {
                return Some(at);
            }
        }
        i += 8;
    }
    first_invalid_byte(bytes, i, bytes.len())
}

fn first_invalid_byte(bytes: &[u8], from: usize, to: usize) -> Option<usize> {
    (from..to).find(|&i| match bytes.get(i) {
        Some(&b) if b < 0x20 => !matches!(b, b'\t' | b'\n' | b'\r'),
        // U+FFFE and U+FFFF are EF BF BE and EF BF BF
        Some(0xEF) => bytes.get(i + 1) == Some(&0xBF) && matches!(bytes.get(i + 2), Some(0xBE | 0xBF)),
        _ => false,
    })
}

/// The offset in `bytes` of the first `a` or `b` (or the length).
pub(crate) fn find_either(bytes: &[u8], a: u8, b: u8) -> usize {
    let (words, _) = bytes.as_chunks::<8>();
    let mut i = 0;
    for w in words {
        let word = u64::from_le_bytes(*w);
        if any_is(word, a) || any_is(word, b) {
            break;
        }
        i += 8;
    }
    bytes
        .get(i..)
        .and_then(|rest| rest.iter().position(|&c| c == a || c == b))
        .map_or(bytes.len(), |k| i + k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_what_libxml2_reads() {
        assert_eq!(decode(b"\xEF\xBB\xBF<a/>").unwrap(), "<a/>");
        let le: Vec<u8> = "\u{feff}<a>\u{e9}</a>"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode(&le).unwrap(), "<a>\u{e9}</a>");
        let be: Vec<u8> = "<?xml version='1.0'?><a/>"
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect();
        assert_eq!(decode(&be).unwrap(), "<?xml version='1.0'?><a/>");
        assert_eq!(
            decode(b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>\xe9</a>").unwrap(),
            "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>\u{e9}</a>"
        );
        assert!(decode(b"<?xml version=\"1.0\" encoding=\"US-ASCII\"?><a>\xc3</a>").is_err());
        assert!(decode(b"<?xml version=\"1.0\" encoding=\"windows-1252\"?><a/>").is_err());
        assert!(decode(b"<a>\xff</a>").is_err());
    }

    #[test]
    fn finds_characters_xml_does_not_allow() {
        assert_eq!(first_invalid_char("<a>\t\r\n</a>"), None);
        assert_eq!(first_invalid_char("<a>\u{1}</a>"), Some(3));
        assert_eq!(first_invalid_char("<a>\u{fffe}</a>"), Some(3));
        assert_eq!(first_invalid_char("<a>\u{85}\u{fffd}</a>"), None);
        let long = format!("{}\u{1}", "x".repeat(37));
        assert_eq!(first_invalid_char(&long), Some(37));
        assert_eq!(first_invalid_char(&"\u{fffd}".repeat(20)), None);
        assert_eq!(find_either(b"0123456789abcdef&<", b'<', b'&'), 16);
        assert_eq!(find_either(b"abc", b'<', b'&'), 3);
    }
}
