//! Delimited text (CSV, TSV) read a record at a time, as RFC 4180 writes it.
//!
//! - A field that starts with `"` is quoted: it ends at a `"` that is not doubled, and may
//!   hold delimiters and line ends. After its closing quote only a delimiter or a line end
//!   may come; anything else is refused, at that byte.
//! - A `"` inside a field that did not start with one is part of the text (`5" screen`).
//! - A quoted field still open at the end of the export is refused, at the line it opened.
//! - Records end at `\n`, `\r\n` or `\r`. An empty line is skipped (and counted).
//! - A UTF-8 byte-order mark at the start is skipped. The bytes are UTF-8 ([`super::decode`]
//!   decodes any other encoding before); any that are not are refused, at their field.
//! - A field longer than `max_field_bytes`, a record longer than its bound
//!   ([`Limits::record_bytes`]) or of more than `max_columns` fields is refused as it is
//!   read, so no record is held past the limits. A field or record past its limit is read on
//!   to its end, keeping nothing, so the refusal gives its whole length.

use crate::{DataError, Limits, Location};
use std::io::BufRead;

/// Where a parse is inside a record.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// At a field's start.
    Start,
    Unquoted,
    Quoted,
    /// In a quoted field, just after a `"`: its end, or the first of two.
    QuoteSeen,
}

/// A delimited export, read a record at a time.
pub(crate) struct CsvReader<R> {
    src: R,
    delimiter: u8,
    /// The bytes an unquoted field ends at: the delimiter and the line ends.
    ends_field: [bool; 256],
    caps: Caps,
    max_columns: u64,
    pos: Pos,
    /// The record: its fields' bytes, and where each ends.
    buf: Vec<u8>,
    ends: Vec<usize>,
}

impl<R: BufRead> CsvReader<R> {
    pub(crate) fn new(mut src: R, delimiter: u8, header: bool, limits: &Limits) -> Result<Self, DataError> {
        let mut byte = 0;
        if src.fill_buf().map_err(super::read_error)?.starts_with(b"\xEF\xBB\xBF") {
            src.consume(3);
            byte = 3;
        }
        let mut ends_field = [false; 256];
        for b in [delimiter, b'\n', b'\r'] {
            if let Some(slot) = ends_field.get_mut(usize::from(b)) {
                *slot = true;
            }
        }
        Ok(Self {
            src,
            delimiter,
            ends_field,
            caps: Caps {
                field: limits.max_field_bytes,
                record: limits.record_bytes(),
            },
            max_columns: limits.max_columns,
            pos: Pos {
                byte,
                line: 1,
                records: 0,
                skip: u64::from(header),
                after_cr: false,
                empty_lines: 0,
                record_line: 1,
            },
            buf: Vec::new(),
            ends: Vec::new(),
        })
    }

    /// The reader of records that come after `bytes` bytes in `lines` lines which are not
    /// records (a `sep=` line): its places count them.
    pub(crate) fn after(mut self, bytes: usize, lines: u64) -> Self {
        self.pos.byte += bytes as u64;
        self.pos.line += lines;
        self.pos.record_line += lines;
        self
    }

    /// The empty lines passed over.
    pub(crate) fn empty_lines(&self) -> u64 {
        self.pos.empty_lines
    }

    /// The next record's first line and fields, or `None` at the end.
    pub(crate) fn next_record(&mut self) -> Result<Option<(u64, Vec<&str>)>, DataError> {
        if !self.read_record()? {
            return Ok(None);
        }
        self.pos.records += 1;
        let text = match std::str::from_utf8(&self.buf) {
            Ok(text) => text,
            Err(e) => {
                let column = self.ends.partition_point(|&end| end <= e.valid_up_to());
                let mut at = self.pos.here(column);
                (at.line, at.byte) = (Some(self.pos.record_line), None);
                at.record = self.pos.records.checked_sub(self.pos.skip).filter(|&r| r > 0);
                return Err(DataError::malformed(at, "this field is not UTF-8 text"));
            }
        };
        let mut start = 0;
        let fields = self
            .ends
            .iter()
            .map(|&end| {
                let field = text.get(start..end).unwrap_or_default();
                start = end;
                field
            })
            .collect();
        Ok(Some((self.pos.record_line, fields)))
    }

    /// Reads the next record into `buf` and `ends`; false at the end.
    fn read_record(&mut self) -> Result<bool, DataError> {
        self.buf.clear();
        self.ends.clear();
        let mut state = State::Start;
        let mut field_start = 0usize;
        let mut opened = (0, 0);
        let mut any = false;
        self.pos.record_line = self.pos.line;
        loop {
            let chunk = self.src.fill_buf().map_err(super::read_error)?;
            if chunk.is_empty() {
                return self.end_of_input(state == State::Quoted, opened, any);
            }
            let (mut used, mut done, mut over) = (0, false, None);
            while let Some(&b) = chunk.get(used) {
                let i = used;
                used = i + 1;
                if self.pos.after_cr(b) {
                    continue;
                }
                let line_end = b == b'\n' || b == b'\r';
                match state {
                    State::QuoteSeen if b == b'"' => {
                        self.buf.push(b'"');
                        state = State::Quoted;
                    }
                    State::Start | State::Unquoted | State::QuoteSeen if line_end || b == self.delimiter => {
                        self.ends.push(self.buf.len());
                        field_start = self.buf.len();
                        state = State::Start;
                        if line_end {
                            self.pos.end_line(b);
                            if !any && self.ends.len() == 1 {
                                self.ends.clear();
                                self.pos.empty_line();
                                continue;
                            }
                            done = true;
                            break;
                        }
                    }
                    State::Start if b == b'"' => {
                        state = State::Quoted;
                        opened = (self.pos.line, self.pos.byte);
                    }
                    State::Start | State::Unquoted => {
                        state = State::Unquoted;
                        let ends_field = &self.ends_field;
                        let stop = |c: u8| ends_field.get(usize::from(c)).copied().unwrap_or(true);
                        let run = take_run(chunk.get(i..).unwrap_or_default(), stop, &mut self.buf);
                        self.pos.byte += run.saturating_sub(1) as u64;
                        used = i + run.max(1);
                    }
                    State::Quoted if b == b'"' => state = State::QuoteSeen,
                    State::Quoted => {
                        // Kept as written; lines counted at their `\n`.
                        let from = self.buf.len();
                        let run = take_run(chunk.get(i..).unwrap_or_default(), |c| c == b'"', &mut self.buf);
                        let text = self.buf.get(from..).unwrap_or_default();
                        self.pos.line += text.iter().filter(|&&c| c == b'\n').count() as u64;
                        self.pos.byte += run.saturating_sub(1) as u64;
                        used = i + run.max(1);
                    }
                    State::QuoteSeen => return Err(DataError::malformed(self.pos.here(self.ends.len()), AFTER_QUOTE)),
                }
                any = true;
                self.pos.byte += 1;
                over = self.caps.over(&self.buf, field_start).map(|field| (state, field));
                if over.is_some() {
                    break;
                }
                self.pos.check_columns(self.ends.len(), self.max_columns)?;
            }
            self.pos.byte += u64::from(done);
            self.src.consume(used);
            if let Some((state, field)) = over {
                return Err(self.past_limit(state, field, opened));
            }
            if done {
                return Ok(true);
            }
        }
    }
}

impl<R: BufRead> CsvReader<R> {
    /// The refusal of the field being read (`field` bytes so far, in `state`) past
    /// `max_field_bytes`, or of its record past its bound: the field, or the record, read on
    /// to its end for its whole length. A quoted field (opened at `opened`) never closed is
    /// refused as that.
    fn past_limit(&mut self, state: State, field: u64, opened: (u64, u64)) -> DataError {
        let column = self.ends.len();
        let field_over = field > self.caps.field;
        let rest = match self.pass_rest(state, !field_over) {
            Ok(Some(rest)) => rest,
            Ok(None) => return self.unclosed(opened),
            Err(e) => return e,
        };
        if field_over {
            return self
                .pos
                .limit(column, "max_field_bytes", self.caps.field, field + rest.0);
        }
        let mut refused = self.pos.limit(
            column,
            "max_record_bytes",
            self.caps.record,
            self.buf.len() as u64 + rest.1,
        );
        if let DataError::Limit { at: Some(at), .. } = &mut refused {
            (at.column, at.byte) = (None, None);
        }
        refused
    }

    /// A quoted field opened at `opened` that the export never closes.
    fn unclosed(&self, opened: (u64, u64)) -> DataError {
        let mut at = self.pos.here(self.ends.len());
        (at.line, at.byte) = (Some(opened.0), Some(opened.1));
        DataError::malformed(at, UNCLOSED)
    }

    /// Reads on, keeping nothing, from inside a field (in `state`) to its end and, when
    /// `whole_record`, to its record's end: the bytes of the field's text and of the record's
    /// fields passed (a doubled `"` counts once, as it is kept); `None` when the export ends
    /// inside a quoted field.
    fn pass_rest(&mut self, mut state: State, whole_record: bool) -> Result<Option<(u64, u64)>, DataError> {
        let (mut field, mut record, mut in_field) = (0u64, 0u64, true);
        loop {
            let chunk = self.src.fill_buf().map_err(super::read_error)?;
            if chunk.is_empty() {
                return Ok((state != State::Quoted).then_some((field, record)));
            }
            let (mut used, mut done) = (0, false);
            for &b in chunk {
                used += 1;
                let line_end = b == b'\n' || b == b'\r';
                let text = match state {
                    State::QuoteSeen if b == b'"' => {
                        state = State::Quoted;
                        true
                    }
                    State::Start | State::Unquoted | State::QuoteSeen if line_end || b == self.delimiter => {
                        (in_field, state) = (false, State::Start);
                        done = line_end || !whole_record;
                        false
                    }
                    State::Start if b == b'"' => {
                        state = State::Quoted;
                        false
                    }
                    // (a closing quote followed by text: refused at the field, counted on)
                    State::Start | State::Unquoted | State::QuoteSeen => {
                        state = State::Unquoted;
                        true
                    }
                    State::Quoted if b == b'"' => {
                        state = State::QuoteSeen;
                        false
                    }
                    State::Quoted => true,
                };
                record += u64::from(text);
                field += u64::from(text && in_field);
                if done {
                    break;
                }
            }
            self.src.consume(used);
            if done {
                return Ok(Some((field, record)));
            }
        }
    }

    /// The record at the end of the input: the last one's end, or none; a quoted field
    /// still `open` (since `opened`, line and byte) is refused.
    fn end_of_input(&mut self, open: bool, opened: (u64, u64), any: bool) -> Result<bool, DataError> {
        if open {
            return Err(self.unclosed(opened));
        }
        if !any {
            return Ok(false);
        }
        self.ends.push(self.buf.len());
        Ok(true)
    }
}

/// The bytes a field and a record may have: `max_field_bytes` and [`Limits::record_bytes`].
#[derive(Clone, Copy)]
struct Caps {
    field: u64,
    record: u64,
}

impl Caps {
    /// The bytes of the field being read (of `buf`, since `field_start`) when it, or its
    /// record (`buf`), is past its cap.
    fn over(self, buf: &[u8], field_start: usize) -> Option<u64> {
        let field = (buf.len() - field_start) as u64;
        (field > self.field || buf.len() as u64 > self.record).then_some(field)
    }
}

/// Why a quoted field's closing quote followed by more text is refused.
const AFTER_QUOTE: &str = "a quoted field's closing \" must be followed by the delimiter or the line's end: write a \" inside a quoted field as \"\"";

/// Why a quoted field still open at the export's end is refused.
const UNCLOSED: &str =
    "this quoted field is never closed: a field that starts with \" ends with a \" (a \" inside it is written \"\")";

/// Appends to `buf` the bytes of `rest` before the first that `stop`s; their count.
fn take_run(rest: &[u8], stop: impl Fn(u8) -> bool, buf: &mut Vec<u8>) -> usize {
    let run = rest.iter().position(|&c| stop(c)).unwrap_or(rest.len());
    buf.extend_from_slice(rest.get(..run).unwrap_or_default());
    run
}

/// Where a reader is: the bytes and lines read, the records returned.
struct Pos {
    byte: u64,
    line: u64,
    records: u64,
    /// The records before the first data record (a header's 1).
    skip: u64,
    /// The last line end was a `\r`: a `\n` right after it belongs to it.
    after_cr: bool,
    /// Empty lines skipped.
    empty_lines: u64,
    /// The record's first line.
    record_line: u64,
}

impl Pos {
    /// Where the parse is now, in column `column` (from 0) of the record being read.
    fn here(&self, column: usize) -> Location {
        Location {
            byte: Some(self.byte),
            line: Some(self.line),
            record: (self.records + 1).checked_sub(self.skip).filter(|&r| r > 0),
            column: Some(column + 1),
            name: None,
            table: None,
        }
    }

    /// The field being read (`ends` fields before it) against `max_columns`.
    fn check_columns(&self, ends: usize, max_columns: u64) -> Result<(), DataError> {
        if ends as u64 >= max_columns {
            return Err(self.limit(ends, "max_columns", max_columns, ends as u64 + 1));
        }
        Ok(())
    }

    /// Whether `b` is the `\n` of a `\r\n` whose `\r` ended a line (and is passed over).
    fn after_cr(&mut self, b: u8) -> bool {
        let skip = std::mem::take(&mut self.after_cr) && b == b'\n';
        self.byte += u64::from(skip);
        skip
    }

    /// An empty line, passed over.
    fn empty_line(&mut self) {
        self.empty_lines += 1;
        self.record_line = self.line;
        self.byte += 1;
    }

    fn end_line(&mut self, b: u8) {
        self.line += 1;
        self.after_cr = b == b'\r';
    }

    /// `limit` refused here; a field's at its column (its bytes are not where it began).
    fn limit(&self, column: usize, limit: &'static str, max: u64, found: u64) -> DataError {
        let mut at = self.here(column);
        if limit == "max_field_bytes" {
            at.byte = None;
        }
        DataError::Limit {
            limit,
            max,
            found,
            at: Some(Box::new(at)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &[u8]) -> Result<Vec<Vec<String>>, DataError> {
        let mut reader = CsvReader::new(text, b',', true, &Limits::default())?;
        let mut out = Vec::new();
        while let Some((_, fields)) = reader.next_record()? {
            out.push(fields.iter().map(|f| (*f).to_owned()).collect());
        }
        Ok(out)
    }

    #[test]
    fn records() {
        let rows = read(b"\xEF\xBB\xBFa,b\r\n1,\"x,\"\"y\"\"\r\nz\"\n\n5\" screen,\r3,4").unwrap();
        assert_eq!(
            rows,
            [
                vec!["a", "b"],
                vec!["1", "x,\"y\"\r\nz"],
                vec!["5\" screen", ""],
                vec!["3", "4"]
            ]
        );
        assert_eq!(read(b"a\n\"\"\n").unwrap(), [vec!["a"], vec![""]]);
        assert!(read(b"").unwrap().is_empty());
    }

    #[test]
    fn refusals_say_where() {
        let err = read(b"a,b\n1,\"x\"y\n").unwrap_err().to_string();
        assert!(err.starts_with("line 2, record 1, column 2, byte 9"), "{err}");
        let err = read(b"a,b\n1,2\n3,\"open\nmore").unwrap_err().to_string();
        assert!(err.starts_with("line 3, record 2, column 2, byte 10"), "{err}");
        let err = read(b"a,b\n1,\xFF\n").unwrap_err().to_string();
        assert!(err.starts_with("line 2, record 1, column 2:"), "{err}");
        let limits = Limits {
            max_field_bytes: 3,
            ..Limits::default()
        };
        let mut reader = CsvReader::new(&b"a\nabcd\n"[..], b',', true, &limits).unwrap();
        reader.next_record().unwrap();
        let err = reader.next_record().unwrap_err();
        assert!(
            matches!(
                err,
                DataError::Limit {
                    limit: "max_field_bytes",
                    found: 4,
                    at: Some(_),
                    ..
                }
            ),
            "{err}"
        );
    }
}
