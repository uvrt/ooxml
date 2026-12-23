//! Owns: a part's text read from a source a window at a time, for a [`super::Scan`] over a
//! stream ([`super::scan_read`]): the bytes decoded as they come ([`Decoder`]), what was read
//! dropped and more read on demand, the error a whole read would give where the part is at
//! fault ([`Stream::settle`]); and, as reading rules over the window, where the next item
//! ends -- so the reading core is given an item only when all of it is in the window, or
//! the part has ended, and reads it exactly as it reads a whole part.
//!
//! An item is a start or end tag (to its `>`, quoted values skipped), a comment, a processing
//! instruction, a CDATA section, a reference, the declaration or the document type -- each
//! read whole, up to a ceiling on markup that is derived from the limits ([`ceiling`]) -- or
//! a piece of a text run: a run is cut where cutting it cannot change what it reads (never
//! between a carriage return and its line feed, never inside `]]>`), so a text, which the
//! limits bound once decoded, never has to be in the window whole.
//!
//! Must not: interpret markup beyond finding where an item ends (the core reads it), or keep
//! what was read.

use super::chars::is_space;
use crate::encoding::{form_known, Decoder, Fault};
use crate::XmlError;
use ooxml_base::XmlLimits;
use std::io::{self, Read};

/// The text a stream reads ahead at a time, in bytes ([`super::scan_read`]).
pub(super) const WINDOW: usize = 1 << 20;

/// The most a single read from the source asks for.
const READ: usize = 64 << 10;

/// The longest a single item of markup may be as written: twice the text and attribute value
/// limits (a value or a CDATA section can be twice its decoded length as written, with
/// `\r\n`), and never less than the window.
pub(super) fn ceiling(limits: &XmlLimits, window: usize) -> usize {
    limits
        .max_text_len
        .saturating_add(limits.max_attribute_len)
        .saturating_mul(2)
        .max(window)
}

/// A part's text, read from its source a window at a time.
pub(super) struct Stream<'a> {
    source: Box<dyn Read + Send + 'a>,
    decoder: Decoder,
    raw: Vec<u8>,
    window: String,
    /// Where the window starts in the part's text.
    base: usize,
    eof: bool,
    /// What each refill reads at least, and the shortest piece of a text run cut.
    step: usize,
    ceiling: usize,
    /// The largest the window has been, in bytes.
    peak: usize,
    /// An error was returned as final: nothing more is read.
    settled: bool,
}

/// How far the window lets the core read: the next item is whole in it (or the part ended),
/// more must be read first, or a text run is cut here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ready {
    Now,
    More,
    Split(usize),
}

/// Where in the part the next item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Where {
    /// At the very start: the XML declaration, if any.
    Declaration,
    /// Before the root element.
    Prolog,
    /// After the root element.
    Epilog,
}

/// What readiness needs of the window.
#[derive(Debug, Clone, Copy)]
pub(super) struct Edge {
    eof: bool,
    step: usize,
    ceiling: usize,
}

impl Edge {
    /// `ready`, unless the part has ended (everything is in the window), or more is needed
    /// past the ceiling.
    fn check(self, rest: usize, ready: impl FnOnce() -> Ready) -> Result<Ready, XmlError> {
        if self.eof {
            return Ok(Ready::Now);
        }
        match ready() {
            Ready::More if rest > self.ceiling => Err(XmlError::Limit {
                what: "markup length in a streamed part",
                limit: self.ceiling,
            }),
            ready => Ok(ready),
        }
    }

    /// Whether the content item at `i` of `s` is ready; `text` when text is waiting to be
    /// handed out (markup then ends it unread).
    pub(super) fn content(self, s: &str, i: usize, text: bool) -> Result<Ready, XmlError> {
        let rest = s.as_bytes().get(i..).unwrap_or_default();
        self.check(rest.len(), || content(s, i, text, self.step))
    }

    /// Whether the item at `i` of `s` (`at` that place, whitespace before it skipped) is
    /// ready.
    pub(super) fn item(self, at: Where, s: &[u8], i: usize) -> Result<Ready, XmlError> {
        let rest = s.get(i..).unwrap_or_default();
        self.check(rest.len(), || item(at, rest))
    }
}

const CDATA: &[u8] = b"<![CDATA[";

/// Whether `rest` is too short to tell whether it starts with `marker`.
fn short_of(rest: &[u8], marker: &[u8]) -> bool {
    rest.len() < marker.len() && marker.starts_with(rest)
}

/// Whether `pattern` occurs in `rest` from `from` on.
fn has(rest: &[u8], from: usize, pattern: &[u8]) -> Ready {
    let found = rest
        .get(from..)
        .is_some_and(|tail| tail.windows(pattern.len()).any(|w| w == pattern));
    if found {
        Ready::Now
    } else {
        Ready::More
    }
}

/// Whether markup from `from` ends in `rest`, quoted values skipped: at `>`, or at a `<` or
/// `[` outside quotes (where the core stops with an error, or a document type's subset is
/// refused). With `pi_end`, the end is `?>` instead of `>` (the declaration).
fn markup_end(rest: &[u8], from: usize, pi_end: bool) -> Ready {
    let mut i = from;
    loop {
        match rest.get(i) {
            None => return Ready::More,
            Some(b'>') if !pi_end => return Ready::Now,
            Some(b'?') if pi_end && rest.get(i + 1) == Some(&b'>') => return Ready::Now,
            Some(b'<' | b'[') => return Ready::Now,
            Some(&q @ (b'"' | b'\'')) => match rest.get(i + 1..).and_then(|t| t.iter().position(|&c| c == q)) {
                Some(at) => i += at + 2,
                None => return Ready::More,
            },
            Some(_) => i += 1,
        }
    }
}

/// The content item at `i` of `s`.
fn content(s: &str, i: usize, text: bool, step: usize) -> Ready {
    let rest = s.as_bytes().get(i..).unwrap_or_default();
    match rest {
        [] | [b'<'] => Ready::More,
        [b'<', b'/', ..] if !text => markup_end(rest, 2, false),
        [b'<', b'!', ..] if short_of(rest, b"<!--") || short_of(rest, CDATA) => Ready::More,
        [b'<', b'!', ..] if rest.starts_with(b"<!--") && !text => has(rest, 4, b"-->"),
        [b'<', b'!', ..] if rest.starts_with(CDATA) => has(rest, CDATA.len(), b"]]>"),
        [b'<', b'?', ..] if !text => has(rest, 2, b"?>"),
        [b'<', b'/' | b'!' | b'?', ..] => Ready::Now,
        [b'<', ..] if !text => markup_end(rest, 1, false),
        [b'<', ..] => Ready::Now,
        [b'&', ..] => has(rest, 1, b";"),
        _ if rest.iter().any(|&b| b == b'<' || b == b'&') => Ready::Now,
        _ if rest.len() < step.max(3) => Ready::More,
        _ => split(s, i),
    }
}

/// Where a text run from `i` to the window's end may be cut: as late as possible, on a
/// character boundary, not between `\r` and `\n`, and not inside `]]>` (which the run's own
/// check must see whole); two bytes kept back to see past the cut.
fn split(s: &str, i: usize) -> Ready {
    let b = s.as_bytes();
    let at = |k: usize| b.get(k).copied();
    let mut k = s.len().saturating_sub(2);
    while k > i {
        let crlf = at(k - 1) == Some(b'\r') && at(k) == Some(b'\n');
        let cdata_end = |from: usize| b.get(from..from + 3) == Some(b"]]>".as_slice());
        let in_cdata_end = cdata_end(k - 1) || (k >= i + 2 && cdata_end(k - 2));
        if s.is_char_boundary(k) && !crlf && !in_cdata_end {
            return Ready::Split(k);
        }
        k -= 1;
    }
    Ready::More
}

/// The item at the start of `rest`, outside the root element.
fn item(at: Where, rest: &[u8]) -> Ready {
    if rest.is_empty() {
        return Ready::More;
    }
    match at {
        Where::Declaration => match rest.get(5) {
            _ if short_of(rest, b"<?xml") => Ready::More,
            None if rest.starts_with(b"<?xml") => Ready::More,
            Some(&b) if rest.starts_with(b"<?xml") && is_space(b) => markup_end(rest, 5, true),
            _ => Ready::Now,
        },
        Where::Prolog if short_of(rest, b"<!DOCTYPE") => Ready::More,
        Where::Prolog if rest.starts_with(b"<!DOCTYPE") => markup_end(rest, 9, false),
        Where::Prolog | Where::Epilog => {
            if short_of(rest, b"<!--") || short_of(rest, b"<?") {
                Ready::More
            } else if rest.starts_with(b"<!--") {
                has(rest, 4, b"-->")
            } else if rest.starts_with(b"<?") {
                has(rest, 2, b"?>")
            } else {
                Ready::Now
            }
        }
    }
}

/// One read from the source, retried when interrupted.
fn read_some(source: &mut (dyn Read + Send + '_), buf: &mut [u8]) -> Result<usize, XmlError> {
    loop {
        match source.read(buf) {
            Ok(n) => return Ok(n),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => {
                return Err(XmlError::Read {
                    kind: e.kind(),
                    message: e.to_string(),
                })
            }
        }
    }
}

impl<'a> Stream<'a> {
    /// A stream over `source`, its encoding told from its first bytes and its first window
    /// read.
    pub(super) fn open(
        mut source: Box<dyn Read + Send + 'a>,
        step: usize,
        ceiling: usize,
    ) -> Result<Stream<'a>, XmlError> {
        let step = step.max(1);
        let mut raw = vec![0; step.min(READ)];
        let mut prefix = Vec::new();
        let mut searched = 0;
        let mut eof = false;
        while !form_known(&prefix, searched, eof) {
            if prefix.len() > ceiling {
                // a declaration without its end: markup past the ceiling
                return Err(XmlError::Limit {
                    what: "markup length in a streamed part",
                    limit: ceiling,
                });
            }
            searched = prefix.len();
            let n = read_some(&mut *source, &mut raw)?;
            match raw.get(..n) {
                Some(read) if n > 0 => prefix.extend_from_slice(read),
                _ => eof = true,
            }
        }
        let mut stream = Stream {
            source,
            decoder: Decoder::new(&prefix)?,
            raw,
            window: String::new(),
            base: 0,
            eof: false,
            step,
            ceiling,
            peak: 0,
            settled: false,
        };
        stream.decoder.push(&prefix, &mut stream.window);
        if eof {
            stream.decoder.finish();
            stream.eof = true;
        }
        let mut i = 0;
        stream.fill(&mut i, 0)?;
        Ok(stream)
    }

    /// The window, and what readiness needs to know of it.
    pub(super) fn view(&self) -> (&str, Edge) {
        (
            &self.window,
            Edge {
                eof: self.eof,
                step: self.step,
                ceiling: self.ceiling,
            },
        )
    }

    /// Where the window starts in the part's text.
    pub(super) fn base(&self) -> usize {
        self.base
    }

    /// The largest the window has been, in bytes.
    pub(super) fn peak(&self) -> usize {
        self.peak
    }

    /// Drop the window up to `i` (the position, made 0) and read more: at least a step, and
    /// at least as much as is left (so an item that needs more doubles what it is given).
    pub(super) fn refill(&mut self, i: &mut usize) -> Result<(), XmlError> {
        let want = self.step.max(self.window.len() - (*i).min(self.window.len()));
        self.fill(i, want)
    }

    fn fill(&mut self, i: &mut usize, want: usize) -> Result<(), XmlError> {
        let read = (*i).min(self.window.len());
        self.window.drain(..read);
        self.base += read;
        *i -= read;
        let target = self.window.len() + want.max(1);
        while self.window.len() < target && !self.eof && self.decoder.fault().is_none() {
            let n = read_some(&mut *self.source, &mut self.raw).inspect_err(|_| self.settled = true)?;
            match self.raw.get(..n) {
                Some(chunk) if n > 0 => self.decoder.push(chunk, &mut self.window),
                _ => {
                    self.decoder.finish();
                    self.eof = true;
                }
            }
        }
        self.peak = self.peak.max(self.window.capacity());
        match self.decoder.fault() {
            Some(_) => Err(self.settle()),
            None => Ok(()),
        }
    }

    /// The error reading the whole part gives, `error` (an offset into the part's text) met
    /// by the core: an earlier kind of fault in the rest of the part, if there is one
    /// ([`Fault`]), else `error`.
    pub(super) fn settle_with(&mut self, error: XmlError) -> XmlError {
        if self.settled {
            return error;
        }
        self.decoder.note(Fault::Xml, error);
        self.settle()
    }

    /// Read the rest of the part to find the earliest fault, as reading it whole would.
    fn settle(&mut self) -> XmlError {
        self.settled = true;
        let mut scratch = String::new();
        while !self.eof && !matches!(self.decoder.fault(), Some((Fault::NotAscii, _))) {
            match read_some(&mut *self.source, &mut self.raw) {
                Err(error) => return error,
                Ok(n) => match self.raw.get(..n) {
                    Some(chunk) if n > 0 => {
                        scratch.clear();
                        self.decoder.push(chunk, &mut scratch);
                    }
                    _ => {
                        self.decoder.finish();
                        self.eof = true;
                    }
                },
            }
        }
        match self.decoder.fault() {
            Some((_, error)) => error.clone(),
            None => XmlError::Syntax {
                offset: self.base,
                message: "premature end of data",
            },
        }
    }

    /// The offset of a `]]>` in the rest of a text run from `i` (a run cut, whose text
    /// exceeded its limit: the run's own check comes first), reading on as far as the run
    /// goes.
    pub(super) fn cdata_end_in_run(&mut self, i: &mut usize) -> Result<Option<usize>, XmlError> {
        loop {
            let rest = self.window.as_bytes().get(*i..).unwrap_or_default();
            let end = rest.iter().position(|&b| b == b'<' || b == b'&');
            let run = rest.get(..end.unwrap_or(rest.len())).unwrap_or_default();
            if let Some(at) = super::text::cdata_end(run) {
                return Ok(Some(self.base + *i + at));
            }
            if end.is_some() || self.eof {
                return Ok(None);
            }
            // keep the last two bytes, which may begin a `]]>`
            let keep = rest.len().min(2);
            *i = self.window.len() - keep;
            while !self.window.is_char_boundary(*i) {
                *i -= 1;
            }
            self.fill(i, self.step)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_end_where_the_core_stops() {
        let content = |s: &str, text| content(s, 0, text, 4096);
        assert_eq!(content("<a b='>' c=\"<\">", false), Ready::Now);
        assert_eq!(content("<a b='>' c=\"<", false), Ready::More);
        assert_eq!(content("<a b <", false), Ready::Now);
        assert_eq!(content("</a  ", false), Ready::More);
        assert_eq!(content("</a  ", true), Ready::Now);
        assert_eq!(content("<!-", false), Ready::More);
        assert_eq!(content("<!-- x -", false), Ready::More);
        assert_eq!(content("<!-- x -->", false), Ready::Now);
        assert_eq!(content("<![CDA", true), Ready::More);
        assert_eq!(content("<![CDATA[x]]", true), Ready::More);
        assert_eq!(content("<!x", false), Ready::Now);
        assert_eq!(content("&#00000", true), Ready::More);
        assert_eq!(content("text <", false), Ready::Now);
        assert_eq!(content("text", false), Ready::More);
        assert_eq!(item(Where::Declaration, b"<?xml version='?>'"), Ready::More);
        assert_eq!(item(Where::Declaration, b"<?xml version='?>' ?>"), Ready::Now);
        assert_eq!(item(Where::Declaration, b"<?xm"), Ready::More);
        assert_eq!(item(Where::Prolog, b"<!DOCTYPE a SYSTEM 'x>"), Ready::More);
        assert_eq!(item(Where::Prolog, b"<!DOCTYPE a ["), Ready::Now);
        assert_eq!(item(Where::Epilog, b"<?p"), Ready::More);
        assert_eq!(item(Where::Epilog, b"x"), Ready::Now);
    }

    #[test]
    fn a_run_is_cut_where_cutting_changes_nothing() {
        assert_eq!(split("abcdef", 0), Ready::Split(4));
        assert_eq!(split("abc\r\nf", 0), Ready::Split(3));
        assert_eq!(split("ab]]>ef", 0), Ready::Split(5));
        assert_eq!(split("ab]]>e", 0), Ready::Split(2));
        assert_eq!(split("a\u{e9}\u{e9}", 0), Ready::Split(3));
        assert_eq!(split("ab", 0), Ready::More);
    }
}
