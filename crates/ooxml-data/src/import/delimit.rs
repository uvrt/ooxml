//! A delimited export's delimiter, found in its first bytes ([`Delimiter::Auto`]).
//!
//! - A first line `sep=X` (after a byte-order mark), as Excel writes and reads one, says
//!   it: the line is not a record.
//! - Otherwise the first [`SAMPLE`] bytes are read, cut at the last line end outside
//!   quotes (unless they are the whole export), up to [`RECORDS`] records. For each of tab,
//!   `;`, `|` and `,`, the times it occurs outside quotes in each record are counted, and
//!   the candidate is scored by two numbers ([`Score`]):
//!   - `start`: the records passed over before it (a title or a "generated on" line before
//!     the header, [`PREAMBLE`] at most), the first one with it at least once;
//!   - `misses`: the records after that with it more times than that first one (a record
//!     with extra fields). A record after it with fewer is not the table's shape under that
//!     count (it is what a title line gives): the candidate does not hold from there.
//!
//!   A candidate is viable when its count holds for at least two records (or the one record
//!   of a whole export with no misses) and its misses are few: at most one, or one in
//!   [`FEW`] of the records. Of the viable ones the lowest `start` wins, then the fewest
//!   misses, then the first of tab, `;`, `|`, `,`: a rarer byte on every line alike is the
//!   delimiter, where `,` also turns up in decimals and text.
//!
//!   `start` decides before `misses` on purpose: the header is a record of the table, and
//!   a count that holds on the header and every record but a few (a record with an extra
//!   trailing field, kept in `extra_rows`) is the table's. A count that holds only after the
//!   header is passed over is what decimal commas give (one `,` in each record of a `;`
//!   export), and reading that would drop the header as a title and join the columns.
//!   When another viable candidate is not beaten on both numbers, the call was close: it is
//!   reported ([`Found::also`]) so the caller can say which.
//!   - With none viable, the one that occurs as often as in the first record (more than
//!     none) in the most records, ties again in that order.
//!   - With none in any record: one column, split on the locale's list separator.
//!
//! Excel splits a CSV on the system's list separator, whatever is in it: this reads the
//! data instead, on purpose, as one host gets exports from several locales.
//!
//! Lines before the header that are not part of the table ([`preamble`]): a report's title,
//! a "generated on" line, blank lines. As dialect sniffers find a table's start (DuckDB's
//! `skip` detection, CleverCSV), by the records' widths, in the same sample: the table's
//! width is the most common one (less one when every record of it ends with an empty field,
//! a trailing delimiter); records before the first that could be the header -- that wide, and
//! more than half of it named -- are passed over while each is blank, has one field that is
//! not, or is narrower than the table and at most half filled. Anything else, or more than
//! [`PREAMBLE`] such records, and nothing is passed over: a header is never dropped on a
//! guess. The lines passed over are reported; an import's `skip_lines` says it instead.
use super::schema::{Delimiter, DelimiterBy};

/// The bytes read to find the delimiter.
pub(crate) const SAMPLE: usize = 64 << 10;
/// The records counted.
const RECORDS: usize = 200;
/// The candidates, in their order of precedence.
const CANDIDATES: [u8; 4] = *b"\t;|,";
/// A viable candidate misses at most one record in this many (and one in any case).
const FEW: usize = 20;
/// The records before a header that are passed over, at most.
pub(crate) const PREAMBLE: usize = 20;

/// The delimiter found, and the bytes and lines before the first record that are not part
/// of the records (a byte-order mark and a `sep=` line).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) byte: u8,
    pub(crate) by: DelimiterBy,
    pub(crate) skip: usize,
    pub(crate) lines: u64,
    /// Another candidate that split the records nearly as well: a close call.
    pub(crate) also: Option<u8>,
}

impl Found {
    /// A delimiter the import gave.
    pub(crate) fn given(byte: u8) -> Self {
        Self {
            byte,
            by: DelimiterBy::Given,
            skip: 0,
            lines: 0,
            also: None,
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
        Delimiter::Pipe => Some(b'|'),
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
    let found = |byte, by| Found {
        byte,
        by,
        skip: 0,
        lines: 0,
        also: None,
    };
    let mut viable: Vec<(Score, usize)> = (0..CANDIDATES.len())
        .filter_map(|c| Some((Score::of(&counts, c)?, c)))
        .collect();
    viable.sort_unstable();
    if let Some(&(best, c)) = viable.first() {
        let also = viable
            .get(1..)
            .unwrap_or_default()
            .iter()
            .find(|(other, _)| !best.beats(*other))
            .and_then(|&(_, o)| CANDIDATES.get(o).copied());
        let byte = CANDIDATES.get(c).copied().unwrap_or(b',');
        return Found {
            also,
            ..found(byte, DelimiterBy::Detected)
        };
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

/// How well a candidate splits the sample's records ([`self`]): the records passed over
/// before its count holds, then the records after them with another count. Ordered as they
/// rank: fewer records passed over first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Score {
    start: usize,
    misses: usize,
}

impl Score {
    /// The score of the candidate `c` over `counts`, when it is viable.
    fn of(counts: &[[u32; 4]], c: usize) -> Option<Self> {
        (0..=PREAMBLE.min(counts.len())).find_map(|start| {
            let rest = counts.get(start..).unwrap_or_default();
            let first = rest.first().and_then(|r| r.get(c)).copied().unwrap_or(0);
            if first == 0 {
                return None;
            }
            let n = |r: &[u32; 4]| r.get(c).copied().unwrap_or(0);
            if rest.iter().any(|r| n(r) < first) {
                return None;
            }
            let holds = rest.iter().filter(|r| n(r) == first).count();
            let misses = rest.len() - holds;
            let viable = match misses {
                0 => start == 0 || rest.len() >= 2,
                _ => holds >= 2 && misses <= (rest.len() / FEW).max(1),
            };
            viable.then_some(Self { start, misses })
        })
    }

    /// Better on both numbers, or on one and as good on the other.
    fn beats(self, other: Self) -> bool {
        self != other && self.start <= other.start && self.misses <= other.misses
    }
}

/// The bytes and lines of `body` (the sample after any `sep=` line; all of the export when
/// `whole`) before its header, when lines that are not the table's come first ([`self`]).
pub(crate) fn preamble(body: &[u8], delimiter: u8, whole: bool) -> (usize, u64) {
    let records = shapes(body, delimiter, whole);
    let mut widths: Vec<(usize, u32)> = Vec::new();
    for r in &records {
        match widths.iter_mut().find(|(_, w)| *w == r.width) {
            Some((n, _)) => *n += 1,
            None => widths.push((1, r.width)),
        }
    }
    let Some(&(_, width)) = widths.iter().max() else {
        return (0, 0);
    };
    let trailing = records.iter().filter(|r| r.width == width).all(|r| r.last_empty);
    let width = width - u32::from(trailing && width > 1);
    if width < 2 {
        return (0, 0);
    }
    for (s, r) in records.iter().enumerate().take(PREAMBLE + 1) {
        if r.width >= width && r.filled >= 2 && r.filled * 2 > width {
            return if s == 0 { (0, 0) } else { (r.start, r.line) };
        }
        let passed = r.filled <= 1 || (r.width < width && r.filled * 2 <= width);
        if !passed {
            break;
        }
    }
    (0, 0)
}

/// The bytes and lines of the first `n` lines of `body` (each ended by `\n`, `\r\n` or
/// `\r`, quotes or not), or of all of it.
pub(crate) fn lines(body: &[u8], n: u64) -> (usize, u64) {
    let (mut at, mut lines) = (0, 0);
    while lines < n {
        let Some(end) = body
            .get(at..)
            .and_then(|rest| rest.iter().position(|&b| b == b'\n' || b == b'\r'))
        else {
            return (body.len(), lines + u64::from(at < body.len()));
        };
        at += end + 1;
        if body.get(at - 1) == Some(&b'\r') && body.get(at) == Some(&b'\n') {
            at += 1;
        }
        lines += 1;
    }
    (at, lines)
}

/// One record's shape in the sample.
struct Shape {
    /// Its first byte, and the lines before it.
    start: usize,
    line: u64,
    /// Its fields, and those that are not blank.
    width: u32,
    filled: u32,
    /// Its last field is empty.
    last_empty: bool,
}

/// The shapes of `body`'s first [`RECORDS`] records split on `delimiter`, quotes kept
/// together: complete records only, unless `body` is the whole export; empty lines skipped.
fn shapes(body: &[u8], delimiter: u8, whole: bool) -> Vec<Shape> {
    let mut out = Vec::new();
    let (mut quoted, mut line, mut after_cr) = (false, 0u64, false);
    let mut record: Option<Shape> = None;
    let mut field = false;
    for (i, &b) in body.iter().enumerate() {
        if out.len() == RECORDS {
            return out;
        }
        let cr_lf = std::mem::take(&mut after_cr) && b == b'\n';
        if cr_lf {
            continue;
        }
        let line_end = b == b'\n' || b == b'\r';
        if line_end {
            line += 1;
            after_cr = b == b'\r';
        }
        if b == b'"' {
            quoted = !quoted;
        }
        if quoted || (b != delimiter && !line_end) {
            if record.is_none() {
                record = Some(Shape {
                    start: i,
                    line: line - u64::from(line_end),
                    width: 1,
                    filled: 0,
                    last_empty: true,
                });
            }
            if !matches!(b, b' ' | b'\t' | b'"' | b'\r' | b'\n') || (quoted && b != b'"') {
                field = true;
            }
            continue;
        }
        if line_end {
            if let Some(mut r) = record.take() {
                (r.filled, r.last_empty) = (r.filled + u32::from(field), !field);
                out.push(r);
            }
            field = false;
            continue;
        }
        // A delimiter.
        let r = record.get_or_insert(Shape {
            start: i,
            line,
            width: 1,
            filled: 0,
            last_empty: true,
        });
        (r.width, r.filled) = (r.width + 1, r.filled + u32::from(field));
        field = false;
    }
    if let (true, Some(mut r)) = (whole && out.len() < RECORDS, record) {
        (r.filled, r.last_empty) = (r.filled + u32::from(field), !field);
        out.push(r);
    }
    out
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
        also: None,
    })
}

/// Per record of `body`, the times each candidate occurs outside quotes: complete records
/// only, unless `body` is the whole export; empty lines are skipped.
fn counts(body: &[u8], whole: bool) -> Vec<[u32; 4]> {
    let mut records = Vec::new();
    let (mut record, mut quoted, mut empty) = ([0u32; 4], false, true);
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
                (record, empty) = ([0; 4], true);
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

    fn counts_of(text: &str) -> Vec<[u32; 4]> {
        counts(text.as_bytes(), true)
    }

    fn detected(text: &str) -> Found {
        detect(text.as_bytes(), true, b',')
    }

    #[test]
    fn a_record_with_an_extra_field_keeps_the_header() {
        // `;` with decimal commas, one record with an extra trailing field: `;` holds for
        // the header and every record but one, `,` only once the header is passed over.
        let text = "id;amount\n1;1,5\n2;2,5\n3;3,5;x\n4;4,5\n5;5,5\n";
        let f = detected(text);
        assert_eq!((f.byte, f.also), (b';', Some(b',')));
        assert_eq!(preamble(text.as_bytes(), b';', true), (0, 0));
        // A title above it: `;` passes over one record, `,` two.
        let f = detected("Monthly totals\nid;amount\n1;1,5\n2;2,5;x\n3;3,5\n4;4,5\n");
        assert_eq!((f.byte, f.also), (b';', Some(b',')));
        // Without the extra field nothing is close.
        let f = detected("id;amount\n1;1,5\n2;2,5\n3;3,5\n");
        assert_eq!((f.byte, f.also), (b';', None));
    }

    #[test]
    fn titles_above_a_semicolon_header_are_quiet() {
        let f = detected("Stock report\nGenerated 2026-12-01\nsku;qty;price\nA1;3;1,25\nB2;4;2,50\nC3;5;3,75\n");
        assert_eq!((f.byte, f.also), (b';', None));
        assert_eq!(found("Sales, Q3\nid;amount\n1;1,5\n2;2,5\n3;3,5\n").0, b';');
    }

    #[test]
    fn pipes_and_tabs() {
        let f = detected("id|name|amount\n1|Ann|1.5\n2|Bo|2.5\n");
        assert_eq!((f.byte, f.by, f.also), (b'|', DelimiterBy::Detected, None));
        // Commas in the text of a pipe export.
        let f = detected("id|note\n1|red, blue\n2|green, blue\n3|one, two\n");
        assert_eq!((f.byte, f.also), (b'|', None));
        let f = detected("id\tnote\n1\ta;b\n2\tc, d\n3\te\n");
        assert_eq!((f.byte, f.also), (b'\t', None));
    }

    #[test]
    fn clean_comma_exports_stay_comma() {
        // A `;` in quoted text counts for nothing.
        let f = detected("id,note,amount\n1,\"a;b\",1.5\n2,\"c;d\",2.5\n3,e,3.5\n");
        assert_eq!((f.byte, f.also), (b',', None));
        // Decimal points: `;` is never viable.
        let f = detected("id,name,amount\n1,Ann,1.5\n2,Bo,22.75\n3,Cy,300\n");
        assert_eq!((f.byte, f.also), (b',', None));
        // A header and two records: the floor of misses cannot flip a clean export.
        let f = detected("a,b\n1,2\n3,4\n");
        assert_eq!((f.byte, f.also), (b',', None));
        let f = detected("a;b\n1;2\n3;4;5\n");
        assert_eq!(f.byte, b';');
    }

    #[test]
    fn few_misses_only() {
        // Two records of six with extra fields: too many misses to hold from the header.
        let counts = counts(b"a;b\n1;2\n3;4;5\n6;7;8\n9;0\n1;2\n", true);
        assert_eq!(Score::of(&counts, 1), Some(Score { start: 4, misses: 0 }));
        let counts = counts_of("a;b\n1;2\n3;4;5\n6;7\n9;0\n1;2\n");
        assert_eq!(Score::of(&counts, 1), Some(Score { start: 0, misses: 1 }));
    }

    #[test]
    fn lines_before_the_header() {
        // A title with a comma in it: `;` is consistent after it.
        assert_eq!(found("Sales, Q3\na;b\n1;2\n3;4\n").0, b';');
        let body = b"Report\r\n\r\nGenerated: today\nid,name\n1,a\n2,b\n";
        assert_eq!(preamble(body, b',', true), (27, 3));
        // Too wide, or too filled, to be a title: no lines passed over.
        assert_eq!(preamble(b"x,y,z\na,b,c,d\n1,2,3,4\n", b',', true), (0, 0));
        // A quoted line end inside a title is one record.
        assert_eq!(preamble(b"\"Report\nof units\"\nid,n\n1,2\n", b',', true), (18, 2));
        assert_eq!(lines(b"a\r\nb\rc\nd", 3), (7, 3));
        assert_eq!(lines(b"a\nb", 5), (3, 2));
    }
}
