//! A delimited export's delimiter, found in its first bytes ([`Delimiter::Auto`]).
//!
//! - A first line `sep=X` (after a byte-order mark), as Excel writes and reads one, says
//!   it: the line is not a record.
//! - Otherwise the first [`SAMPLE`] bytes are read, cut at the last line end outside
//!   quotes (unless they are the whole export), up to [`RECORDS`] records. For each of `,`,
//!   `;` and tab, the times it occurs outside quotes in each record are counted.
//!   - A candidate is consistent when every record has it the same number of times, more
//!     than none. Of the consistent ones the first of tab, `;`, `,` is taken: a rarer byte
//!     on every line alike is the delimiter, where `,` also turns up in decimals and text.
//!   - With none consistent, the one that occurs as often as in the first record (more than
//!     none) in the most records, ties again in that order.
//!   - With none in any record: one column, split on the locale's list separator.
//!
//! Excel splits a CSV on the system's list separator, whatever is in it: this reads the
//! data instead, on purpose, as one host gets exports from several locales.

use super::schema::{Delimiter, DelimiterBy};

/// The bytes read to find the delimiter.
pub(crate) const SAMPLE: usize = 64 << 10;
/// The records counted.
const RECORDS: usize = 200;
/// The candidates, in their order of precedence.
const CANDIDATES: [u8; 3] = *b"\t;,";

/// The delimiter found, and the bytes and lines before the first record that are not part
/// of the records (a byte-order mark and a `sep=` line).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) byte: u8,
    pub(crate) by: DelimiterBy,
    pub(crate) skip: usize,
    pub(crate) lines: u64,
}

impl Found {
    /// A delimiter the import gave.
    pub(crate) fn given(byte: u8) -> Self {
        Self {
            byte,
            by: DelimiterBy::Given,
            skip: 0,
            lines: 0,
        }
    }
}

/// The byte of a given delimiter, or `None` for [`Delimiter::Auto`].
pub(crate) fn byte(delimiter: Delimiter) -> Option<u8> {
    match delimiter {
        Delimiter::Auto => None,
        Delimiter::Comma => Some(b','),
        Delimiter::Semicolon => Some(b';'),
        Delimiter::Tab => Some(b'\t'),
    }
}

/// The delimiter of an export that starts with `sample` (all of it, when `whole`), or
/// `list` (the locale's list separator) when no candidate is in it.
pub(crate) fn detect(sample: &[u8], whole: bool, list: u8) -> Found {
    let bom = if sample.starts_with(b"\xEF\xBB\xBF") { 3 } else { 0 };
    let body = sample.get(bom..).unwrap_or_default();
    if let Some(found) = sep_line(body, bom) {
        return found;
    }
    let counts = counts(body, whole);
    let consistent = |c: usize| {
        let first = counts.first().and_then(|r| r.get(c)).copied().unwrap_or(0);
        first > 0 && counts.iter().all(|r| r.get(c) == Some(&first))
    };
    let found = |byte, by| Found {
        byte,
        by,
        skip: 0,
        lines: 0,
    };
    if let Some(c) = (0..CANDIDATES.len()).find(|&c| consistent(c)) {
        return found(CANDIDATES.get(c).copied().unwrap_or(b','), DelimiterBy::Detected);
    }
    let alike = |c: usize| {
        let first = counts.first().and_then(|r| r.get(c)).copied().unwrap_or(0);
        if first == 0 {
            return 0;
        }
        counts.iter().filter(|r| r.get(c) == Some(&first)).count()
    };
    let mut best = (0, None);
    for c in 0..CANDIDATES.len() {
        let n = alike(c);
        if n > best.0 {
            best = (n, Some(c));
        }
    }
    match best.1.and_then(|c| CANDIDATES.get(c)) {
        Some(&byte) => found(byte, DelimiterBy::Detected),
        None => found(list, DelimiterBy::SingleColumn),
    }
}

/// A first line `sep=X`, ended by a line end or the export's end.
fn sep_line(body: &[u8], bom: usize) -> Option<Found> {
    let rest = body.get(..4).filter(|p| p.eq_ignore_ascii_case(b"sep="))?;
    let byte = *body.get(rest.len())?;
    if matches!(byte, b'"' | b'\r' | b'\n') {
        return None;
    }
    let end = match body.get(5..) {
        Some([b'\r', b'\n', ..]) => 2,
        Some([b'\r' | b'\n', ..]) => 1,
        Some([]) | None => 0,
        Some(_) => return None,
    };
    Some(Found {
        byte,
        by: DelimiterBy::SepLine,
        skip: bom + 5 + end,
        lines: 1,
    })
}

/// Per record of `body`, the times each candidate occurs outside quotes: complete records
/// only, unless `body` is the whole export; empty lines are skipped.
fn counts(body: &[u8], whole: bool) -> Vec<[u32; 3]> {
    let mut records = Vec::new();
    let (mut record, mut quoted, mut empty) = ([0u32; 3], false, true);
    for &b in body {
        if records.len() == RECORDS {
            return records;
        }
        match b {
            b'"' => quoted = !quoted,
            b'\n' | b'\r' if !quoted => {
                if !empty {
                    records.push(record);
                }
                (record, empty) = ([0; 3], true);
                continue;
            }
            _ if !quoted => {
                if let Some(c) = CANDIDATES.iter().position(|&d| d == b) {
                    if let Some(n) = record.get_mut(c) {
                        *n += 1;
                    }
                }
            }
            _ => {}
        }
        empty = false;
    }
    if whole && !empty && records.len() < RECORDS {
        records.push(record);
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> (u8, DelimiterBy) {
        let f = detect(text.as_bytes(), true, b',');
        (f.byte, f.by)
    }

    #[test]
    fn delimiters() {
        assert_eq!(found("a,b\n1,2\n"), (b',', DelimiterBy::Detected));
        assert_eq!(found("a;b\n1,5;2,5\n"), (b';', DelimiterBy::Detected));
        // Both alike in every record: `;` before `,`.
        assert_eq!(found("1,5;2,5\n3,5;4,5"), (b';', DelimiterBy::Detected));
        assert_eq!(found("a\tb\n1\t2"), (b'\t', DelimiterBy::Detected));
        // Quoted delimiters are not counted.
        assert_eq!(found("a,b\n\"x;y\",2\n\"p;q\",3\n"), (b',', DelimiterBy::Detected));
        // None consistent: the one alike with the first record most often.
        assert_eq!(found("a;b;c\n1;2;3\nx;y\n4;5;6,7\n"), (b';', DelimiterBy::Detected));
        assert_eq!(found("one\ntwo\n"), (b',', DelimiterBy::SingleColumn));
        let f = detect(b"\xEF\xBB\xBFsep=;\r\na;b\n", true, b',');
        assert_eq!((f.byte, f.by, f.skip, f.lines), (b';', DelimiterBy::SepLine, 10, 1));
        // A record cut by the sample's end is not counted.
        let f = detect(b"a;b\n1;2\n3;4;5", false, b',');
        assert_eq!((f.byte, f.by), (b';', DelimiterBy::Detected));
    }
}
