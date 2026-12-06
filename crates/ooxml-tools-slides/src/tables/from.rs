//! Owns: a table's cells from a source (pptx-agent 0.1's `_placed`, `_fits`,
//! `_too_few_rows` and `keep_provenance`): the rows `from` names, as the host resolved them
//! before the call -- a dataset `d:`, a run of its rows, another open document's table `t:`,
//! a workbook's saved values among them, which the host refuses where Excel would
//! recalculate them -- placed as table text by the shared rule (`ooxml_tools::sources`'
//! [`placed`]: the columns picked, the header row, each value as a category label writes it,
//! dates in `date_format`), as a [`Block`]; the refusal of a block too big for a table or
//! for the room an existing one has, in 0.1's words; and the record the frame keeps of where
//! its values came from (`UVRT_PROVENANCE`, [`ooxml_provenance::placement_record`]).
//!
//! Must not: resolve a source (the host does), or write into the deck (the tools do).

use super::{MAX_COLUMNS, MAX_ROWS};
use crate::call::DeckCall;
use ooxml_tools::sources::{first_rows, no_rows, placed};
use ooxml_tools::{Failure, Refusal, ToolError, TryCall, WayOut};
use serde_json::{Map, Value};

/// The call made again as it is: the way out of a refusal whose fix is in the call itself.
pub(super) fn again(call: &DeckCall<'_>) -> TryCall {
    TryCall {
        tool: call.tool.to_owned(),
        arguments: call.arguments.clone(),
        fill: Vec::new(),
    }
}

/// A source's rows placed as table text, for a block whose first row is at table row `top`.
#[derive(Debug, Clone)]
pub(super) struct Block {
    /// The source as the call gives it (qualified by the host: `d2/t:tasks`).
    pub given: String,
    /// The source as resolved (`d2/t:tasks`, `d:tasks/#11:#30`), which replies name.
    pub address: String,
    /// The block's rows (the header's included) and columns.
    pub size: (usize, usize),
    /// Whether it has a header row.
    pub header: bool,
    /// The rows the source gives (the header's not included).
    pub body: usize,
    /// Its text, row by row (the header first); or the refusal of a value no cell takes,
    /// which 0.1 gives only once the block is found to fit.
    texts: Result<Vec<Vec<String>>, ToolError>,
    /// The reply's `data.from`.
    pub said: Map<String, Value>,
    /// The record the frame keeps of it.
    pub record: Map<String, Value>,
}

impl Block {
    /// The block's text, row by row (the header first).
    ///
    /// # Errors
    /// A value no cell takes, naming it.
    pub fn texts(&self) -> Result<&[Vec<String>], ToolError> {
        self.texts.as_deref().map_err(Clone::clone)
    }
}

/// The rows `given` names placed as table text from table row `top`: the columns
/// `from_columns` picks (default every one), under the header `header` gives (default the
/// columns' names; `[]` none), dates in `date_format` (0.1's `_placed`).
///
/// # Errors
/// The host's refusal of the source, in its words; none for it, as an unknown dataset; the
/// shared rule's refusals of the columns, the header and the date pattern.
pub(super) fn block(
    call: &DeckCall<'_>,
    given: &str,
    (from_columns, header, date_format): (Option<&[String]>, Option<&[String]>, Option<&str>),
    top: usize,
) -> Result<Block, ToolError> {
    let retry = again(call);
    if let Some(refused) = call.sources.refused(given) {
        return Err(refused.refusal(&retry));
    }
    let Some(rows) = call.sources.named(given) else {
        return Err(no_rows(given, "from", &retry));
    };
    let locale = call.sources.locale.cloned().unwrap_or_default();
    let placed = placed(rows, from_columns, header, date_format, &locale, &retry)?;
    let said = placed.provenance(top, call.sources.merge());
    let record = ooxml_provenance::placement_record(&said, rows.name.as_deref());
    Ok(Block {
        given: given.to_owned(),
        address: rows.address.clone(),
        size: placed.size(),
        header: !placed.header.is_empty(),
        body: rows.rows.len(),
        texts: placed.texts(&retry),
        said,
        record,
    })
}

/// What a page of the block `given` names keeps of where its cells came from, the source
/// rows `rows` on it under the header row (0.1's `placed.provenance(0, rows)` for a table
/// continued over slides): the reply's `from` and the record its frame keeps.
///
/// # Errors
/// As [`block`].
pub(super) fn page_from(
    call: &DeckCall<'_>,
    given: &str,
    (from_columns, header, date_format): (Option<&[String]>, Option<&[String]>, Option<&str>),
    rows: std::ops::Range<usize>,
) -> Result<PageFrom, ToolError> {
    let retry = again(call);
    let Some(source) = call.sources.named(given) else {
        return Err(no_rows(given, "from", &retry));
    };
    let locale = call.sources.locale.cloned().unwrap_or_default();
    let placed = placed(source, from_columns, header, date_format, &locale, &retry)?;
    let order: Vec<usize> = rows.collect();
    let said = placed.provenance_of(0, &order, call.sources.merge());
    let record = ooxml_provenance::placement_record(&said, source.name.as_deref());
    Ok(PageFrom { said, record })
}

/// A page's `from` ([`page_from`]).
#[derive(Debug, Clone)]
pub(super) struct PageFrom {
    /// The page's `data.from`.
    pub said: Map<String, Value>,
    /// The record its frame keeps.
    pub record: Map<String, Value>,
}

/// Refuse a block bigger than `max_rows` x `max_columns`, saying by how much (0.1's `_fits`):
/// a table's limits (`room` `None`: `limit`), or the room an existing table has (`refused`).
///
/// # Errors
/// The block does not fit.
pub(super) fn fits(
    block: &Block,
    (max_rows, max_columns): (usize, usize),
    room: Option<&str>,
    retry: &TryCall,
) -> Result<(), ToolError> {
    let address = &block.address;
    let (need_rows, need_columns) = block.size;
    let refused = |message: String, field: &str, most: usize, given: usize| match room {
        Some(_) => ToolError::refusal(Refusal::Refused, message, WayOut::call(retry.clone())).at(field),
        None => ToolError::failure(Failure::Limit, message)
            .with_limit(most, given)
            .at(field),
    };
    if need_rows > max_rows {
        let header = if block.header { " with the header" } else { "" };
        let fix = match room {
            Some(room) => format!("{room}, or insert_row first"),
            None => format!("a table takes at most {max_rows}: filter the source or split it across tables"),
        };
        return Err(refused(
            format!("{address} gives {need_rows} rows{header}; {fix} (nothing is cut)"),
            "from",
            max_rows,
            need_rows,
        ));
    }
    if need_columns > max_columns {
        let fix = if room.is_some() {
            format!("the table has {max_columns}")
        } else {
            format!("a table takes at most {max_columns}")
        };
        return Err(refused(
            format!("{address}: {need_columns} columns picked; {fix}: pick fewer in from_columns"),
            "from_columns",
            max_columns,
            need_columns,
        ));
    }
    Ok(())
}

/// A new table's limits, as [`fits`] reads them.
pub(super) fn table_limits() -> (usize, usize) {
    (
        usize::try_from(MAX_ROWS).unwrap_or(usize::MAX),
        usize::try_from(MAX_COLUMNS).unwrap_or(usize::MAX),
    )
}

/// The refusal of `rows` fewer than the block needs (0.1's `_too_few_rows`): the source's
/// first rows that fit as a row range (offered where the source can take one), or
/// `continue`.
pub(super) fn too_few_rows(block: &Block, rows: usize, retry: &TryCall) -> ToolError {
    let header = usize::from(block.header);
    let count = i64::try_from(rows.saturating_sub(header).max(1)).unwrap_or(1);
    let fewer = first_rows(&block.given, count);
    let example = fewer
        .clone()
        .unwrap_or_else(|| "a row range, t:<table>/#1:#9".to_owned());
    let message = format!(
        "rows is {rows}, but from has {} rows{}: place fewer with {example}, continue: true to go on over the \
         next slides, or leave rows out (nothing is cut)",
        block.body,
        if block.header { " and a header" } else { "" }
    );
    let way_out = WayOut::names(fewer).unwrap_or_else(|| WayOut::call(retry.clone()));
    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("rows")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use ooxml_tools::{ErrorCode, Refusal};
    use serde_json::json;

    /// A block of `rows` x `columns` (the header's row included where `header`) from `given`.
    fn block_of(given: &str, (rows, columns): (usize, usize), header: bool) -> Block {
        Block {
            given: given.to_owned(),
            address: given.to_owned(),
            size: (rows, columns),
            header,
            body: rows - usize::from(header),
            texts: Ok(Vec::new()),
            said: Map::new(),
            record: Map::new(),
        }
    }

    fn retry() -> TryCall {
        TryCall {
            tool: "ppt_add_table".to_owned(),
            arguments: json!({"doc": "d1", "from": "d:big"}).as_object().cloned().unwrap(),
            fill: Vec::new(),
        }
    }

    /// Rule 4: a source over a new table's limits is a limit failure saying the most and
    /// what was given, at the argument to change; nothing is cut.
    #[test]
    fn a_source_over_a_tables_limits_is_a_limit_saying_the_most_and_the_given() {
        let (most_rows, most_columns) = table_limits();
        let tall = fits(
            &block_of("d:big", (most_rows + 1, 2), true),
            table_limits(),
            None,
            &retry(),
        )
        .unwrap_err();
        assert_eq!(tall.code(), ErrorCode::Failure(Failure::Limit));
        assert_eq!(tall.field(), Some("from"));
        assert!(tall.message().contains("(nothing is cut)"), "{}", tall.message());
        let json = tall.to_json();
        assert_eq!(json["details"]["limit"], json!(most_rows), "{json}");
        assert_eq!(json["details"]["given"], json!(most_rows + 1), "{json}");
        let wide = fits(
            &block_of("d:wide", (2, most_columns + 1), true),
            table_limits(),
            None,
            &retry(),
        )
        .unwrap_err();
        assert_eq!(wide.field(), Some("from_columns"));
        assert!(fits(
            &block_of("d:ok", (most_rows, most_columns), true),
            table_limits(),
            None,
            &retry()
        )
        .is_ok());
    }

    /// Rule 2: a block too big for an existing table's room is refused carrying the call to
    /// make again once the room is made.
    #[test]
    fn a_block_too_big_for_a_tables_room_is_refused_with_the_call_again() {
        let error = fits(
            &block_of("d:scores", (4, 2), true),
            (3, 2),
            Some("the table has 3 rows from row 0"),
            &retry(),
        )
        .unwrap_err();
        assert_eq!(error.code(), ErrorCode::Refusal(Refusal::Refused));
        assert_eq!(
            error.way_out().and_then(WayOut::try_call).map(|c| c.tool.as_str()),
            Some("ppt_add_table")
        );
        assert!(
            error.message().ends_with("or insert_row first (nothing is cut)"),
            "{}",
            error.message()
        );
    }

    /// Rule 2: too few rows for a source offers its first rows that fit as a row range, and
    /// the call again where the source takes none.
    #[test]
    fn too_few_rows_offers_the_sources_first_rows_that_fit() {
        let error = too_few_rows(&block_of("d2/t:tasks", (31, 2), true), 10, &retry());
        assert_eq!(error.field(), Some("rows"));
        assert_eq!(
            error.way_out().map(WayOut::valid_options),
            Some(&[json!("d2/t:tasks/#1:#9")][..])
        );
        let ranged = too_few_rows(&block_of("d:x/#3", (2, 2), true), 1, &retry());
        let way_out = ranged.way_out().unwrap();
        assert!(way_out.valid_options().is_empty() && way_out.try_call().is_some());
    }
}
