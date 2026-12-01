//! Owns: `word_insert_markdown`'s `from` naming rows (docx-agent's `_table_from`, round 44
//! X1): a new table of a dataset's or another document's table's rows -- the columns
//! `from_columns` picks, a header row of their names or of `header`'s texts (`[]`: none), the
//! dates in `date_format` where given ([`crate::sources::placed`]) -- refused when bigger than a
//! table takes ([`crate::sources::fits`]), written as a Markdown table is in the document's
//! styles (the style map's table and cell styles), tracked when tracking is on, with the
//! table's record of where its values came from kept in the same step; the reply: the blocks
//! made, the table as `table_json` gives it and `data.from` (per column, where its values came
//! from).
//!
//! Must not: resolve a source (the host does), or write the document but through one command
//! ([`InsertTable`]).

use super::insert_markdown::WordInsertMarkdown;
use crate::objects::{placed_record, table_json};
use crate::review::{edit_refusal, Editing};
use crate::sources::{fits, placed, SourceRows, MAX_COLUMNS, MAX_ROWS};
use crate::structure::common::{name_blocks, outcome, Outcome};
use ooxml_tools::{ArgEnum, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_word_edit::{InsertTable, WriteMap};
use ooxml_word_model::address::Place;
use serde_json::{json, Map, Value};

/// A new table of `rows` at `args.at` (`_table_from`).
///
/// # Errors
/// The block's refusals (a column not in the source or picked twice, header texts that do
/// not fit, a date pattern that is none or for columns without a date, a value no cell
/// takes, a block over a table's limits) and a style map the edit core cannot read.
pub(super) fn table_from(
    args: &WordInsertMarkdown,
    editing: &Editing<'_>,
    rows: &SourceRows,
    retry: &TryCall,
) -> Result<ToolResult<Value>, ToolError> {
    let locale = editing.locale.cloned().unwrap_or_default();
    let block = placed(
        rows,
        args.from_columns.as_deref(),
        args.header.as_deref(),
        args.date_format.as_deref(),
        &locale,
        retry,
    )?;
    fits(&block, MAX_ROWS, MAX_COLUMNS, None, retry)?;
    let cells = block.lines(retry)?;
    let (height, width) = block.size();
    let provenance = block.provenance(0, editing.others.merge());
    // a run of sources the application's own host's format writes, not answered yet: it
    // answers them all (every column's at once) and makes the call again
    if editing.others.merge().unanswered() {
        return Err(ooxml_tools::sources::merges_not_handed());
    }
    let pairs: Vec<(String, Option<String>)> = args
        .style_map
        .iter()
        .flatten()
        .map(|entry| (entry.element.as_str().to_owned(), Some(entry.style.clone())))
        .collect();
    let style_map = WriteMap::from_pairs(&pairs).map_err(|message| {
        ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(retry.clone())).at("style_map")
    })?;
    let command = InsertTable {
        cells,
        columns: width,
        headed: !block.header.is_empty(),
        at: Place::parse(&args.at),
        style_map,
        record: Some(placed_record(&provenance, rows.name.as_deref())),
        policy: editing.policy(),
    };
    let edited = match editing.editor.run(editing.caller, &command) {
        Ok(edited) => edited,
        Err(error) => return Ok(ToolResult::failed(edit_refusal(error, "", retry.clone()))),
    };
    let out = edited.out;
    let Some(table) = out.blocks.iter().find(|b| b.starts_with("t:")).cloned() else {
        return Err(ToolError::internal(
            "the table from rows made no table".to_owned(),
            "word:model",
        ));
    };
    // the table read on the version the call made: another caller's commit since is not this call's
    let mut data = Map::new();
    data.insert("blocks".into(), json!(out.blocks));
    let version = edited.version;
    if let Some(Value::Object(shape)) = version
        .doc()
        .docx()
        .ok()
        .and_then(|docx| table_json(&docx, &table, version.doc(), false, retry))
    {
        data.extend(shape);
    }
    data.insert("from".into(), Value::Object(provenance));
    let edit = Outcome {
        id: out.first,
        changed: out.changed,
        created: out.created,
        removed: out.removed,
        renamed: Vec::new(),
        warnings: out.warnings,
    };
    let summary = format!("Inserted a {height}x{width} table {table} from {}", rows.address);
    let mut result = outcome(&[edit], summary, Some(Value::Object(data)));
    name_blocks(&mut result, args.ref_name.as_ref(), &out.blocks);
    Ok(result)
}

/// The refusal of `from_columns`, `header` or `date_format` given without a `from`
/// (`no_source`).
///
/// # Errors
/// The first of them given.
pub(super) fn no_source(args: &WordInsertMarkdown, retry: &TryCall) -> Result<(), ToolError> {
    for (name, given) in [
        ("from_columns", args.from_columns.is_some()),
        ("header", args.header.is_some()),
        ("date_format", args.date_format.is_some()),
    ] {
        if given {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{name} is for from; give from too"),
                WayOut::call(retry.clone()),
            )
            .at(name));
        }
    }
    Ok(())
}
