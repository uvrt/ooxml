//! Owns: a source's rows as table text, for every format that places them in a table
//! (ooxml-edit's and docx-agent's `Placed` and `placed`, pptx-agent's `_Placed` and
//! `_placed`, one rule): the columns picked by name in the order placed (default every
//! column, in the source's order), a header row above (the column names, or texts given, or
//! none), a row per source row; each value as [`super::label`] writes it, a blank as an empty
//! cell and a value no cell takes refused naming it; the block's provenance for a result
//! (`data.from`); the refusal of a date pattern for columns without a date; and the row
//! range that places fewer (`first_rows`).
//!
//! Must not: write into a document, or know a format's limits and how it words a block too
//! big for them (the format's `fits`).

use super::{date_pattern, label, what, DatePattern, SourceMerge, SourceRows};
use crate::{Refusal, ToolError, TryCall, WayOut};
use ooxml_base::pyfmt::repr_str;
use ooxml_numfmt::Locale;
use serde_json::{json, Map, Value};

/// A source's rows as table text: the header (if any), then a row per source row.
pub struct Placed<'r> {
    /// The rows.
    pub rows: &'r SourceRows,
    /// The source's columns picked, in the order placed.
    pub at: Vec<usize>,
    /// The header row's texts; empty: none.
    pub header: Vec<String>,
    locale: Locale,
    pattern: Option<DatePattern>,
}

impl Placed<'_> {
    /// The block's rows (the header's included) and columns.
    pub fn size(&self) -> (usize, usize) {
        (
            usize::from(!self.header.is_empty()) + self.rows.rows.len(),
            self.at.len(),
        )
    }

    /// The block's cells' texts, row by row (the header first); a value no cell takes
    /// refused, naming it.
    ///
    /// # Errors
    /// A value no cell takes.
    pub fn texts(&self, retry: &TryCall) -> Result<Vec<Vec<String>>, ToolError> {
        let mut out = Vec::with_capacity(self.size().0);
        if !self.header.is_empty() {
            out.push(self.header.clone());
        }
        for row in 0..self.rows.rows.len() {
            let mut line = Vec::with_capacity(self.at.len());
            for column in &self.at {
                line.push(self.text(row, *column, retry)?);
            }
            out.push(line);
        }
        Ok(out)
    }

    /// A value as cell text (`_text`): a blank is empty; anything else not a finite number,
    /// text, a logical value or a date refused, naming the cell.
    ///
    /// # Errors
    /// A value no cell takes.
    pub fn text(&self, row: usize, column: usize, retry: &TryCall) -> Result<String, ToolError> {
        let value = self.rows.value(row, column);
        if value.is_blank() {
            return Ok(String::new());
        }
        label(value, &self.locale, self.rows.type_of(column), self.pattern.as_ref()).ok_or_else(|| {
            ToolError::refusal(
                Refusal::InvalidArguments,
                format!(
                    "{} is {}: a cell takes text, a number, a logical value or a blank",
                    self.rows.where_is(row, column),
                    what(value)
                ),
                WayOut::call(retry.clone()),
            )
            .at("from")
        })
    }

    /// `data.from` for the block written with its first row at table row `top`, each
    /// column's sources written as `merge` writes a run of them.
    pub fn provenance(&self, top: usize, merge: &dyn SourceMerge) -> Map<String, Value> {
        let order: Vec<usize> = (0..self.rows.rows.len()).collect();
        self.provenance_of(top, &order, merge)
    }

    /// `data.from` for the source rows `order` (indices into its rows, in the order written)
    /// written with the block's first row at table row `top`: [`Placed::provenance`] of a part
    /// of the block, as a table continued over slides keeps each page's (0.1's
    /// `provenance(top, rows)`).
    pub fn provenance_of(&self, top: usize, order: &[usize], merge: &dyn SourceMerge) -> Map<String, Value> {
        let mut out = self.rows.describe();
        out.insert(
            "header_row".into(),
            if self.header.is_empty() {
                Value::Null
            } else {
                json!(top)
            },
        );
        out.insert("first_row".into(), json!(top + usize::from(!self.header.is_empty())));
        let columns: Vec<Value> = self
            .at
            .iter()
            .enumerate()
            .map(|(col, column)| {
                let mut entry = Map::new();
                entry.insert("col".into(), json!(col));
                entry.extend(self.rows.provenance(*column, order, merge));
                Value::Object(entry)
            })
            .collect();
        out.insert("columns".into(), Value::Array(columns));
        out
    }
}

/// The source's rows and the columns picked (`placed`); refusals name the argument.
///
/// # Errors
/// No column picked, one not in the source or picked twice, header texts that do not fit,
/// a date pattern that is none or for columns without a date.
pub fn placed<'r>(
    rows: &'r SourceRows,
    from_columns: Option<&[String]>,
    header: Option<&[String]>,
    date_format: Option<&str>,
    locale: &Locale,
    retry: &TryCall,
) -> Result<Placed<'r>, ToolError> {
    let invalid = |message: String, field: &str| {
        ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(retry.clone())).at(field)
    };
    let names: Vec<String> = from_columns.map_or_else(|| rows.columns.clone(), <[String]>::to_vec);
    if names.is_empty() {
        return Err(invalid(
            "from_columns names no column; leave it out for every column".to_owned(),
            "from_columns",
        ));
    }
    let at = names
        .iter()
        .enumerate()
        .map(|(i, name)| rows.column(name, &format!("from_columns[{i}]"), retry))
        .collect::<Result<Vec<usize>, ToolError>>()?;
    if at.iter().enumerate().any(|(k, c)| at.iter().take(k).any(|d| d == c)) {
        return Err(invalid("a column is named twice".to_owned(), "from_columns"));
    }
    let header: Vec<String> = match header {
        None => at
            .iter()
            .map(|c| rows.columns.get(*c).cloned().unwrap_or_default())
            .collect(),
        Some(given) if !given.is_empty() && given.len() != at.len() => {
            return Err(invalid(
                format!(
                    "{} header texts for {} columns; [] for no header row",
                    given.len(),
                    at.len()
                ),
                "header",
            ))
        }
        Some(given) => given.to_vec(),
    };
    let pattern = match date_format {
        None => None,
        Some(given) => {
            let pattern = date_pattern(given, locale, "date_format")?;
            let dated = at.iter().any(|column| {
                (0..rows.rows.len())
                    .any(|row| super::date_value(rows.value(row, *column), rows.type_of(*column)).is_some())
            });
            if !dated {
                return Err(no_dates(rows, &at, retry));
            }
            Some(pattern)
        }
    };
    Ok(Placed {
        rows,
        at,
        header,
        locale: locale.clone(),
        pattern,
    })
}

/// The refusal of a `date_format` for columns that hold no date (`no_dates`).
fn no_dates(rows: &SourceRows, columns: &[usize], retry: &TryCall) -> ToolError {
    let names = columns
        .iter()
        .take(5)
        .map(|c| repr_str(rows.columns.get(*c).map_or("", String::as_str)))
        .collect::<Vec<_>>()
        .join(", ");
    ToolError::refusal(
        Refusal::InvalidArguments,
        format!(
            "date_format is for dates, and no value of {}'s column{} {names} is one (a Python date, or a column \
             labelled date or datetime); leave date_format out",
            rows.address,
            if columns.len() > 1 { "s" } else { "" }
        ),
        WayOut::call(retry.clone()),
    )
    .at("date_format")
}

/// The first `count` rows of a source as a row range (`first_rows`): `t:sales/#1:#9` of
/// `t:sales`, `d:x/#10:#14` of `d:x/#10:`, `d:x/#1` for one row; `None` for a source that is
/// no whole dataset or table nor a row range, or `count` under 1.
pub fn first_rows(address: &str, count: i64) -> Option<String> {
    if count < 1 {
        return None;
    }
    let address = address.trim();
    // `(dN/)?x:name`, the name without `/`, `[` or `]`; then `/#first:`, `/#first:#last`
    // or `/#first:last`
    let qualifier = address
        .split_once('/')
        .filter(|(d, _)| d.len() > 1 && d.starts_with('d') && d[1..].bytes().all(|c| c.is_ascii_digit()))
        .map_or(0, |(d, _)| d.len() + 1);
    let unqualified = &address[qualifier..];
    let (name_part, range) = match unqualified.split_once('/') {
        Some((name, range)) => (name, Some(range)),
        None => (unqualified, None),
    };
    let base = &address[..qualifier + name_part.len()];
    let mut chars = name_part.chars();
    let (Some(letter), Some(':')) = (chars.next(), chars.next()) else {
        return None;
    };
    let name = chars.as_str();
    if !letter.is_ascii_lowercase() || name.is_empty() || name.contains(['[', ']']) {
        return None;
    }
    let number = |t: &str| t.starts_with(|c: char| ('1'..='9').contains(&c)) && t.bytes().all(|c| c.is_ascii_digit());
    let first: i64 = match range {
        None => 1,
        Some(range) => {
            let (first, last) = range.strip_prefix('#')?.split_once(':')?;
            if !number(first) || !(last.is_empty() || number(last.strip_prefix('#').unwrap_or(last))) {
                return None;
            }
            first.parse().ok()?
        }
    };
    let last = first + count - 1;
    Some(if last == first {
        format!("{base}/#{first}")
    } else {
        format!("{base}/#{first}:#{last}")
    })
}

/// Python's `f"{n:,}"`.
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (k, c) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
