//! Owns: a value of a call's source written for a tool that lays its rows out itself
//! ([`WritesValues`], `ppt_tiles`): the text [`value_text`] gives and the [`record`] kept, as
//! for a reference to the value at its row's position in the whole source ([`address_of`]).
//!
//! Must not: resolve a source.

use super::address::quote;
use super::record;
use super::value::value_text;
use crate::sources::FormatMerge;
use ooxml_numfmt::Locale;
use ooxml_tools::sources::{SourceRows, ValueAt, WritesValues};
use ooxml_tools::{GivenCall, Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};

impl WritesValues for FormatMerge {
    fn written(
        &self,
        value: ValueAt<'_>,
        locale: &Locale,
        retry: &dyn GivenCall,
    ) -> Result<Option<(String, Map<String, Value>)>, ToolError> {
        let ValueAt {
            rows,
            row,
            column,
            format,
            field,
        } = value;
        let cell = rows.value(row, column);
        if cell.is_blank() {
            return Ok(None);
        }
        let how = (rows.type_of(column), format);
        let text = value_text(cell, locale, how, &rows.where_is(row, column), field, retry)?;
        let address = address_of(rows, row, column).ok_or_else(|| {
            let whole = split_whole(&rows.address).0;
            ToolError::refusal(
                Refusal::InvalidArguments,
                format!(
                    "{} names several rows by key: name them by position, {whole}/#1:#9, one key alone, or {whole} for \
                     all",
                    rows.address
                ),
                WayOut::one(json!({ "from": whole })),
            )
            .at("from")
        })?;
        let record = record(rows, row, column, &address, &text, format, self);
        Ok(Some((text, record)))
    }
}

/// The address of one value of `rows` (`row` and `column` from 0) by its row's position in
/// the whole source: `d:sales/#12/total` for row 2 of `d:sales/#10:#20`; a single row named
/// by its key keeps the key. `None` for several rows named by keys: their positions are not
/// known.
fn address_of(rows: &SourceRows, row: usize, column: usize) -> Option<String> {
    let (whole, selected) = split_whole(&rows.address);
    let selected = selected.unwrap_or("*");
    let positions = selected.strip_prefix('#').map(|p| p.split(':').next().unwrap_or(p));
    let row = match positions {
        Some(first) => format!("#{}", first.parse::<usize>().ok()? + row),
        None if selected == "*" => format!("#{}", row + 1),
        None => (rows.rows.len() == 1).then(|| selected.to_owned())?,
    };
    let name = rows.columns.get(column)?;
    // a column's own colon, quoted: else it would read as the start of a format
    let quoted = quote(name);
    let name = if name.contains(':') && quoted == *name {
        format!("'{name}'")
    } else {
        quoted
    };
    Some(format!("{whole}/{row}/{name}"))
}

/// `address`'s source and the part after it that selects its rows, as written: `d2/t:x` and
/// `#2:#9` of `d2/t:x/#2:#9/total` (a `/` in quotes parts nothing).
fn split_whole(address: &str) -> (&str, Option<&str>) {
    let from = ooxml_tools::sources::qualified(address).map_or(0, |(handle, _)| handle.len() + 1);
    let mut quoted = false;
    let mut cuts = address.char_indices().filter_map(|(at, c)| {
        quoted ^= c == '\'';
        (at >= from && c == '/' && !quoted).then_some(at)
    });
    match (cuts.next(), cuts.next()) {
        (None, _) => (address, None),
        (Some(first), next) => (
            address.get(..first).unwrap_or(address),
            address.get(first + 1..next.unwrap_or(address.len())),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_tools::sources::Cell;

    fn at(address: &str, count: usize, row: usize, column: &str) -> Option<String> {
        let rows = SourceRows {
            given: address.into(),
            address: address.into(),
            columns: vec![column.into()],
            types: None,
            rows: vec![vec![Cell::Blank]; count],
            sources: None,
            doc: None,
            name: None,
            version: None,
            stale: false,
            cache: None,
            warnings: Vec::new(),
            near: None,
        };
        address_of(&rows, row, 0)
    }

    #[test]
    fn a_value_is_named_by_its_rows_position_in_the_whole_source() {
        let named = |address, count, row, column| at(address, count, row, column).unwrap_or_default();
        assert_eq!(named("d:x", 9, 2, "a"), "d:x/#3/a");
        assert_eq!(named("d:x/#10:#20", 11, 2, "a"), "d:x/#12/a");
        assert_eq!(named("d:x/#10:", 11, 0, "a"), "d:x/#10/a");
        assert_eq!(named("d2/t:Sales/#4", 1, 0, "a b"), "d2/t:Sales/#4/a b");
        assert_eq!(named("t:'Q1/x'/*/a", 3, 1, "a"), "t:'Q1/x'/#2/a");
        assert_eq!(named("t:Sales/North/a", 1, 0, "a"), "t:Sales/North/a");
        assert_eq!(at("t:Sales/North,South", 2, 1, "a"), None);
    }

    #[test]
    fn a_columns_own_colon_or_slash_is_quoted_and_reads_back() {
        for column in ["Share:0", "In/out", "d:m", "it's: 0.0", "{x}"] {
            let address = at("d:x", 3, 0, column).unwrap_or_default();
            let (source, parts, format) = super::super::split(&address);
            assert_eq!((source.as_str(), format), ("d:x", None), "{address}");
            assert_eq!(
                parts,
                [("#1".to_owned(), false), (column.to_owned(), true)],
                "{address}"
            );
        }
    }
}
