//! Owns: Word's side of a source's rows placed as a table (docx-agent's `tools/table_data.py`;
//! the rows as text are `ooxml_tools::sources`' [`Placed`], one rule for every format): a
//! cell's text as its lines -- split at line breaks, characters XML cannot hold as U+FFFD
//! ([`block_lines`]); Word's limits; and the refusal of a block bigger than a table or the
//! room it has (`fits`), with the row range that places fewer.
//!
//! Must not: write into the document.

use ooxml_tools::sources::{first_rows, thousands, Placed};
use ooxml_tools::{Failure, Refusal, ToolError, TryCall, WayOut};

/// The most cells one call places.
pub(crate) const MAX_CELLS: usize = 5000;
/// Rows a table from data takes at most, the header included (Word's).
pub(crate) const MAX_ROWS: usize = 4096;
/// Columns a table takes at most (Word's).
pub(crate) const MAX_COLUMNS: usize = ooxml_word_model::docx::tables::TABLE_COLUMNS_MAX;

/// The block's cells, row by row (the header first), each as its lines; a value no cell
/// takes refused, naming it.
///
/// # Errors
/// A value no cell takes.
pub(crate) fn block_lines(block: &Placed<'_>, retry: &TryCall) -> Result<Vec<Vec<Vec<String>>>, ToolError> {
    Ok(block
        .texts(retry)?
        .iter()
        .map(|row| row.iter().map(|text| lines(text)).collect())
        .collect())
}

/// A cell's text as its lines (`_lines`): split at `\r\n`, `\r`, `\n` and `\v`; characters
/// XML cannot hold as U+FFFD.
fn lines(text: &str) -> Vec<String> {
    let clean = |line: &str| -> String {
        line.chars()
            .map(|c| match c {
                '\u{0}'..='\u{8}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => '\u{fffd}',
                other => other,
            })
            .collect()
    };
    let mut out = Vec::new();
    let mut rest = text;
    loop {
        match rest.find(['\r', '\n', '\u{b}']) {
            Some(k) => {
                out.push(clean(&rest[..k]));
                let skip = if rest[k..].starts_with("\r\n") { 2 } else { 1 };
                rest = &rest[k + skip..];
            }
            None => {
                out.push(clean(rest));
                return out;
            }
        }
    }
}

/// Refuse a block bigger than `max_rows` x `max_columns`, saying by how much (`fits`): a
/// table's limits (`room` `None`: `limit`), or the room an existing table has (`refused`).
///
/// # Errors
/// The block does not fit.
pub(crate) fn fits(
    block: &Placed<'_>,
    max_rows: usize,
    max_columns: usize,
    room: Option<&str>,
    retry: &TryCall,
) -> Result<(), ToolError> {
    let address = &block.rows.address;
    let (need_rows, need_columns) = block.size();
    let header = !block.header.is_empty();
    // (`limit`: the most a table takes and what the source gives, a limit refusal's details)
    let error = |message: String, field: &str, options: Vec<String>, (most, given): (usize, usize)| -> ToolError {
        let way_out = WayOut::names(options).unwrap_or_else(|| WayOut::call(retry.clone()));
        match room {
            Some(_) => ToolError::refusal(Refusal::Refused, message, way_out).at(field),
            None => ToolError::failure(Failure::Limit, message)
                .with_limit(most, given)
                .at(field)
                .with_way_out(way_out),
        }
    };
    if need_rows > max_rows {
        let fewer = first_rows(address, i64::try_from(max_rows).unwrap_or(i64::MAX) - i64::from(header));
        let fix = match room {
            Some(room) => format!("{room}, or insert_row first"),
            None => format!(
                "a table takes at most {}: filter the source or split it across tables",
                thousands(max_rows)
            ),
        } + &fewer
            .as_ref()
            .map_or_else(String::new, |f| format!(", or place fewer with {f}"));
        return Err(error(
            format!(
                "{address} gives {} rows{}; {fix} (nothing is cut)",
                thousands(need_rows),
                if header { " with the header" } else { "" }
            ),
            "from",
            fewer.into_iter().collect(),
            (max_rows, need_rows),
        ));
    }
    if need_columns > max_columns {
        let fix = if room.is_some() {
            format!("the table has {max_columns}")
        } else {
            format!("a table takes at most {max_columns}")
        };
        return Err(error(
            format!("{address}: {need_columns} columns picked; {fix}: pick fewer in from_columns"),
            "from_columns",
            Vec::new(),
            (max_columns, need_columns),
        ));
    }
    if need_rows * need_columns > MAX_CELLS {
        return Err(ToolError::failure(
            Failure::Limit,
            format!(
                "{address} gives {}x{need_columns} = {} cells; at most {} in one call: filter the source or pick \
                 fewer columns (nothing is cut)",
                thousands(need_rows),
                thousands(need_rows * need_columns),
                thousands(MAX_CELLS)
            ),
        )
        .with_limit(MAX_CELLS, need_rows * need_columns)
        .at("from"));
    }
    Ok(())
}
