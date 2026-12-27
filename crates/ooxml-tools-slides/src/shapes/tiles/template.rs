//! Owns: `ppt_tiles`' text: the call's `text` read once against a source's columns
//! ([`Template::read`]: `{column}`, `{column:0.0}`, `\{` a brace), and one row's text from it
//! with where each value is ([`Template::fill`]). A value the host wrote for a reference
//! (`{{d:...}}`) is every shape's, its text never read as a column; braces doubled stay text.
//!
//! Must not: write a value (the session's [`WritesValues`] does), or say one in a refusal.

use ooxml_numfmt::Locale;
use ooxml_tools::sources::{SourceRows, ValueAt, WritesValues};
use ooxml_tools::written::Written;
use ooxml_tools::{GivenCall, Refusal, ToolError, WayOut};
use serde_json::{Map, Value};

/// The argument, for refusals and the values the host wrote into it.
const FIELD: &str = "text";

enum Piece {
    Text(String),
    /// A column of the source, and its value's format.
    Column(usize, Option<String>),
    /// A value the host wrote.
    Value(Box<Written>),
}

/// The text of every shape, its columns found.
pub(super) struct Template {
    pieces: Vec<Piece>,
    /// Columns written in doubled braces, which stay text.
    pub doubled: Vec<String>,
}

/// One shape's text: `\n` between paragraphs, each value and where it starts, in characters.
pub(super) struct TileText {
    pub text: String,
    pub values: Vec<(usize, Written)>,
    /// Whether every column it names is blank in its row.
    pub blank: bool,
}

impl Template {
    /// `text` read against `rows`' columns.
    ///
    /// # Errors
    /// A column the source does not have (`not_found`, listing those it has); a `{` never
    /// closed; no column at all.
    pub(super) fn read(
        text: &str,
        written: &[Written],
        rows: &SourceRows,
        retry: &dyn GivenCall,
    ) -> Result<Template, ToolError> {
        let chars: Vec<char> = text.chars().collect();
        let spans: Vec<&Written> = written.iter().filter(|w| w.field == FIELD && w.end > w.start).collect();
        let mut out = Template {
            pieces: Vec::new(),
            doubled: Vec::new(),
        };
        let mut at = 0;
        while let Some(&c) = chars.get(at) {
            let next = chars.get(at + 1).copied();
            if let Some(value) = spans.iter().find(|w| w.start == at) {
                out.pieces.push(Piece::Value(Box::new((*value).clone())));
                at = value.end;
            } else if c == '\\' && matches!(next, Some('{' | '}')) {
                out.push(next.unwrap_or(c));
                at += 2;
            } else if c == '{' && next == Some('{') {
                // (the host wrote every reference: what is left in doubled braces is text)
                let end = closings(&chars, at + 2).find(|k| chars.get(k + 1) == Some(&'}'));
                let end = end.map_or(at + 2, |k| k + 2);
                let inside: String = chars
                    .get(at + 2..end.saturating_sub(2).max(at + 2))
                    .unwrap_or_default()
                    .iter()
                    .collect();
                if column_of(rows, inside.trim(), retry).is_some() {
                    out.doubled.push(inside.trim().to_owned());
                }
                let spanned = spans.iter().any(|w| w.start > at && w.start < end);
                let end = if spanned { at + 2 } else { end };
                chars.get(at..end).unwrap_or_default().iter().for_each(|c| out.push(*c));
                at = end;
            } else if c == '{' {
                let (piece, end) = column(&chars, at, rows, retry)?;
                out.pieces.push(piece);
                at = end;
            } else {
                out.push(c);
                at += 1;
            }
        }
        if out.pieces.iter().any(|p| matches!(p, Piece::Column(..))) {
            return Ok(out);
        }
        Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "text names no column of {}: write {{column}} where its value goes",
                rows.address
            ),
            WayOut::names(rows.columns.iter().map(|c| format!("{{{c}}}"))).unwrap_or_else(|| retry.way_out()),
        )
        .at(FIELD))
    }

    fn push(&mut self, c: char) {
        match self.pieces.last_mut() {
            Some(Piece::Text(text)) => text.push(c),
            _ => self.pieces.push(Piece::Text(c.to_string())),
        }
    }

    /// The text of the shape of `rows`' row `row`; a blank value writes nothing.
    ///
    /// # Errors
    /// A value a reference to it would not write ([`WritesValues::written`]).
    pub(super) fn fill(
        &self,
        writer: &dyn WritesValues,
        (rows, row): (&SourceRows, usize),
        locale: &Locale,
        retry: &dyn GivenCall,
    ) -> Result<TileText, ToolError> {
        let mut out = TileText {
            text: String::new(),
            values: Vec::new(),
            blank: true,
        };
        for piece in &self.pieces {
            let value = match piece {
                Piece::Text(text) => {
                    out.text.push_str(text);
                    continue;
                }
                Piece::Value(value) => (**value).clone(),
                Piece::Column(column, format) => {
                    let value = ValueAt {
                        rows,
                        row,
                        column: *column,
                        format: format.as_deref(),
                        field: FIELD,
                    };
                    let Some((text, record)) = writer.written(value, locale, retry)? else {
                        continue;
                    };
                    out.blank = false;
                    Written {
                        field: FIELD.to_owned(),
                        start: 0,
                        end: 0,
                        text,
                        record,
                        brief: Map::new(),
                        markdown: None,
                        note: None,
                    }
                }
            };
            let start = out.text.chars().count();
            let value = one_paragraph(value);
            out.text.push_str(&value.text);
            out.values.push((start, value));
        }
        Ok(out)
    }
}

/// `value` with its own new lines line breaks (`\v`): a value never starts a paragraph, which
/// would shift the format of the lines after it.
fn one_paragraph(mut value: Written) -> Written {
    if value.text.contains(['\n', '\r']) {
        value.text = value.text.replace("\r\n", "\u{b}").replace(['\n', '\r'], "\u{b}");
        value.record.insert("text".into(), Value::from(value.text.as_str()));
    }
    value
}

/// The places of `}` in `chars` from `from`.
fn closings(chars: &[char], from: usize) -> impl Iterator<Item = usize> + '_ {
    (from..chars.len()).filter(|k| chars.get(*k) == Some(&'}'))
}

/// The column `{...}` at `at` names, and where it ends: to the first `}` that closes a
/// column's name (a name may hold a brace itself).
fn column(chars: &[char], at: usize, rows: &SourceRows, retry: &dyn GivenCall) -> Result<(Piece, usize), ToolError> {
    let inside = |end: usize| chars.get(at + 1..end).unwrap_or_default().iter().collect::<String>();
    for end in closings(chars, at + 1) {
        if let Some((column, format)) = column_of(rows, &inside(end), retry) {
            return Ok((Piece::Column(column, format), end + 1));
        }
    }
    match closings(chars, at + 1).next() {
        Some(end) => {
            let error = rows.column(&inside(end), FIELD, retry).err();
            let error = error.unwrap_or_else(|| ToolError::internal("a column found is not", "tools-slides:tiles"));
            let message = format!("{} (\\{{ writes a brace)", error.message());
            Err(error.with_message(message))
        }
        None => Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "text has a {{ at character {} that no }} closes: \\{{ writes a brace",
                at + 1
            ),
            retry.way_out(),
        )
        .at(FIELD)),
    }
}

/// The column `inside` names, whole or before a `:` and its format; the whole name first, so
/// a column's own `:` is its name's.
fn column_of(rows: &SourceRows, inside: &str, retry: &dyn GivenCall) -> Option<(usize, Option<String>)> {
    if let Ok(column) = rows.column(inside, FIELD, retry) {
        return Some((column, None));
    }
    inside.rmatch_indices(':').find_map(|(at, _)| {
        let column = rows.column(inside.get(..at)?, FIELD, retry).ok()?;
        Some((column, Some(inside.get(at + 1..)?.to_owned())))
    })
}
