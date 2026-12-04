//! Owns: `xlsx_trace`'s handler (xlsx-agent 0.1.43's `tools/trace.py`): table rows, each
//! with the rows it rests on and why ([`tracer`]), every value in full, within a size budget
//! per reply. Rows are traced in order while their links fit, then the values of the rows
//! they name while those fit; what did not fit is listed, never cut (`left_out`, `untraced`,
//! `next`).
//!
//! What a row rests on is read from every table of the workbook ([`index`]); its keys are
//! found in text by [`finder`].
//!
//! Not ported yet, refused as not supported: a dataset's rows (`d:`, with `xlsx_derive`,
//! whose datasets they are).
//!
//! Must not: change the workbook; give cell content in a summary or an error.

mod finder;
mod index;
mod tracer;

use super::size::size;
use super::{describe, held, read_error, MIN_CHARS};
use crate::args::XlsxTrace;
use crate::call::{refusal, BookCall};
use index::TraceIndex;
use ooxml_base::Cancel;
use ooxml_sheets::address::{parse_address, Address, Row, Selection, Span, TableAddress};
use ooxml_sheets::source::read_table;
use ooxml_tools::{Done, Refusal, ToolError};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use tracer::{Trace, Tracer};

/// How far names are followed unless asked.
const DEPTH: usize = 2;
/// The most rows one call traces; the rest are `untraced`.
const MAX_TRACED: usize = 50;
/// The most addresses `left_out` and `untraced` list each; the rest are counted.
const LISTED: usize = 200;
/// Characters kept back from a reply's budget, as 0.1's read tools keep them.
const MARGIN: usize = 400;
const NEXT: &str = "left_out: read them with xlsx_read; untraced: pass them back as rows.";

/// `xlsx_trace`'s handler (see the module's notes).
///
/// # Errors
/// `invalid_arguments` for an address that names no table rows (a column, cells outside
/// every table's data rows, a table rows are not traced in); what resolving an address
/// refuses; a dataset's rows refused as not supported yet.
pub(crate) fn xlsx_trace(args: &XlsxTrace, call: &BookCall<'_>, _: &dyn Cancel) -> Result<Done<Value>, ToolError> {
    let depth = args.depth.and_then(|d| usize::try_from(d).ok()).unwrap_or(DEPTH);
    let mut tracer = Tracer {
        depth,
        index: TraceIndex::of(call)?,
        values: Map::new(),
    };
    let wanted = wanted(call, &tracer.index, &args.rows)?;
    let most = call.limits.result_chars;
    let chars = args
        .max_chars
        .and_then(|m| usize::try_from(m).ok())
        .filter(|m| *m > 0)
        .unwrap_or(most)
        .min(most);
    let budget = chars
        .max(MIN_CHARS)
        .saturating_sub(MARGIN + size(&json!({ "next": NEXT })) + 200);
    let Fitted {
        traced,
        links,
        shown,
        left_out,
        stop,
    } = fit(&mut tracer, &wanted, budget);
    let untraced: Vec<String> = stop
        .and_then(|s| wanted.get(s..))
        .map(<[String]>::to_vec)
        .unwrap_or_default();
    let mut data = Map::new();
    let traced_count = traced.len();
    data.insert("traced".into(), Value::Array(traced));
    data.insert("rows".into(), Value::Object(shown));
    for (name, listed) in [
        ("left_out", key_sets(&left_out)),
        ("untraced", key_sets(&runs(&untraced))),
    ] {
        if listed.is_empty() {
            continue;
        }
        data.insert(
            name.into(),
            listed.iter().take(LISTED).map(|a| Value::from(a.as_str())).collect(),
        );
        if listed.len() > LISTED {
            data.insert(format!("{name}_more"), Value::from(listed.len() - LISTED));
        }
    }
    if !left_out.is_empty() || !untraced.is_empty() {
        data.insert("next".into(), Value::from(NEXT));
    }
    let mut summary = format!("Traced {traced_count} of {} row(s): {links} link(s)", wanted.len());
    if !left_out.is_empty() || !untraced.is_empty() {
        summary += &format!(
            "; {} row(s) named left out, {} not traced: see next",
            left_out.len(),
            untraced.len()
        );
    }
    let mut done = Done::new(summary);
    done.data = Some(Value::Object(data));
    let cut = tracer.index.keys_cut;
    if cut > 0 {
        done.warnings.push(format!(
            "{cut} keys past the first {} were not looked for in text",
            tracer.index.keys() - cut
        ));
    }
    Ok(done)
}

/// What of a trace fits a reply.
struct Fitted {
    /// Each row traced, as the reply gives it, and how many links they have.
    traced: Vec<Value>,
    links: usize,
    /// The values of the rows shown, by address.
    shown: Map<String, Value>,
    /// The rows named whose values did not fit.
    left_out: Vec<String>,
    /// Where tracing stopped, the rest untraced.
    stop: Option<usize>,
}

/// The rows of `wanted` traced in order while their links and values fit `budget`, then the
/// values of the rows they name while those fit (0.1's loop).
fn fit(tracer: &mut Tracer, wanted: &[String], budget: usize) -> Fitted {
    let mut traced: Vec<Value> = Vec::new();
    let mut links = 0;
    let mut shown = Map::new();
    let mut named: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut used = 0;
    let mut stop = None;
    for (index, address) in wanted.iter().enumerate() {
        if index >= MAX_TRACED {
            stop = Some(index);
            break;
        }
        let found: Trace = tracer.trace_row(address);
        let mut entry = Map::new();
        entry.insert("row".into(), Value::from(found.row.as_str()));
        entry.insert("links".into(), found.links.iter().map(tracer::Link::as_value).collect());
        if found.more > 0 {
            entry.insert("more".into(), Value::from(found.more));
        }
        let entry = Value::Object(entry);
        let own = tracer.values.get(&found.row).cloned().unwrap_or_else(|| json!({}));
        let row_size = if shown.contains_key(&found.row) {
            0
        } else {
            size(&json!({ found.row.as_str(): own.clone() }))
        };
        let cost = size(&entry) + 1 + row_size;
        if !traced.is_empty() && used + cost > budget {
            stop = Some(index);
            break;
        }
        traced.push(entry);
        links += found.links.len() + found.more;
        shown.entry(found.row.clone()).or_insert(own);
        used += cost;
        for link in &found.links {
            if seen.insert(link.row.clone()) {
                named.push(link.row.clone());
            }
        }
    }
    let mut left_out: Vec<String> = Vec::new();
    for address in named {
        if shown.contains_key(&address) {
            continue;
        }
        let values = tracer.values.get(&address).cloned().unwrap_or_else(|| json!({}));
        let cost = size(&json!({ address.as_str(): values.clone() })) + 1;
        if used + cost > budget {
            left_out.push(address);
            continue;
        }
        shown.insert(address, values);
        used += cost;
    }
    Fitted {
        traced,
        links,
        shown,
        left_out,
        stop,
    }
}

/// Each row asked for, in order, as the address of its row in the index.
fn wanted(call: &BookCall<'_>, index: &TraceIndex, rows: &[String]) -> Result<Vec<String>, ToolError> {
    let mut out = Vec::new();
    for given in rows {
        if given.starts_with("d:") {
            return Err(refusal("xlsx_trace of a dataset"));
        }
        out.extend(table_rows(call, index, given)?);
    }
    Ok(out)
}

/// A refusal of an address that names no rows.
fn not_rows(call: &BookCall<'_>, message: String) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, describe(call)).with_detail("code", Value::from("not_rows"))
}

/// The addresses of the table rows `given` names -- a table, rows by key or position, a key
/// set, a row range, or a sheet's cells inside one table -- in order.
fn table_rows(call: &BookCall<'_>, index: &TraceIndex, given: &str) -> Result<Vec<String>, ToolError> {
    let target = parse_address(given).map_err(super::address_error)?;
    let table = match &target {
        Address::Range(range) => {
            // a sheet not found is refused as such (0.1's `rows_holding` asks for it)
            if range.span() == Span::Cells {
                call.regions
                    .sheet_of(call.book, range.sheet())
                    .map_err(|e| read_error(call, e))?;
            }
            match held(call, &target) {
                Some((_, rows)) => rows,
                None => {
                    return Err(not_rows(
                        call,
                        format!("{given} lies in no one table's data rows: name a table's rows (t:Items/I-4)"),
                    ))
                }
            }
        }
        Address::Table(table) => table.clone(),
        other => {
            return Err(not_rows(
                call,
                format!("{other} names no rows: name a table's (t:Items/I-4) or a dataset's (d:by_owner/#2)"),
            ))
        }
    };
    let cells = read_table(call.book, call.regions, &table, None, (call.settings, call.sources))
        .map_err(|e| read_error(call, e))?;
    let selected = &cells.selected;
    if matches!(selected.kind, "column" | "value") && selected.column.is_some() && table.selection().row().is_none() {
        return Err(not_rows(
            call,
            format!(
                "{} is a column: name rows (the table, a key, a key set or #2:#9)",
                selected.address
            ),
        ));
    }
    let whole = cells.region.whole_text();
    selected
        .positions
        .iter()
        .map(|position| match index.at(&whole, *position) {
            Some(row) => Ok(row.address.clone()),
            None => Err(not_rows(
                call,
                format!("{whole} is not a table rows are traced in: an Excel table or a declared one"),
            )),
        })
        .collect()
}

/// `addresses` as `xlsx_read` reads them: rows by key of one table as one key set
/// (`t:Items/{I-1,I-3}`), in the order first met; any other address as it is.
fn key_sets(addresses: &[String]) -> Vec<String> {
    enum Item {
        Kept(String),
        Keyed(TableAddress, Vec<String>),
    }
    let mut items: Vec<Item> = Vec::new();
    for text in addresses {
        let keyed = match parse_address(text) {
            Ok(Address::Table(address)) => match (address.selection().row(), address.selection().column()) {
                (Some(Row::Key(key)), None) if !key.contains([',', '{', '}']) => Some((address.clone(), key.clone())),
                _ => None,
            },
            _ => None,
        };
        let Some((address, key)) = keyed else {
            items.push(Item::Kept(text.clone()));
            continue;
        };
        let Ok(whole) = TableAddress::new(address.base().clone(), Selection::default()) else {
            items.push(Item::Kept(text.clone()));
            continue;
        };
        let held = items.iter_mut().find_map(|item| match item {
            Item::Keyed(w, keys) if w.to_string() == whole.to_string() => Some(keys),
            _ => None,
        });
        match held {
            Some(keys) => keys.push(key),
            None => items.push(Item::Keyed(whole, vec![key])),
        }
    }
    items
        .into_iter()
        .map(|item| match item {
            Item::Kept(text) => text,
            Item::Keyed(whole, keys) => {
                let row = match <[String; 1]>::try_from(keys) {
                    Ok([one]) => Row::Key(one),
                    Err(keys) => Row::Keys(keys),
                };
                Selection::new(Some(row), None)
                    .and_then(|s| TableAddress::new(whole.base().clone(), s))
                    .map_or_else(|_| whole.to_string(), |a| a.to_string())
            }
        })
        .collect()
}

/// Rows by position that run on as one row range (`t:Items/#3:#9`); any other address as
/// it is.
fn runs(addresses: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut run: Option<(TableAddress, u32, u32)> = None;
    let flush = |run: &mut Option<(TableAddress, u32, u32)>, out: &mut Vec<String>| {
        let Some((whole, first, last)) = run.take() else { return };
        let row = if first == last {
            Row::Position(first)
        } else {
            Row::Range {
                first,
                last: Some(last),
            }
        };
        let text = Selection::new(Some(row), None)
            .and_then(|s| TableAddress::new(whole.base().clone(), s))
            .map_or_else(|_| whole.to_string(), |a| a.to_string());
        out.push(text);
    };
    for text in addresses {
        let position = match parse_address(text) {
            Ok(Address::Table(address)) => match address.selection().row() {
                Some(Row::Position(p)) => {
                    let column = address.selection().column().cloned();
                    Selection::new(None, column)
                        .and_then(|s| TableAddress::new(address.base().clone(), s))
                        .ok()
                        .map(|whole| (whole, *p))
                }
                _ => None,
            },
            _ => None,
        };
        match position {
            Some((whole, p)) => {
                if let Some((w, _, last)) = run.as_mut() {
                    if *w == whole && *last + 1 == p {
                        *last = p;
                        continue;
                    }
                }
                flush(&mut run, &mut out);
                run = Some((whole, p, p));
            }
            None => {
                flush(&mut run, &mut out);
                out.push(text.clone());
            }
        }
    }
    flush(&mut run, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::{key_sets, runs};

    fn texts(items: &[&str]) -> Vec<String> {
        items.iter().map(|t| (*t).to_owned()).collect()
    }

    #[test]
    fn rows_by_key_of_one_table_are_one_key_set() {
        let given = texts(&[
            "t:Parts/P-2",
            "t:tickets/T-1",
            "t:Parts/P-3",
            "t:Crews/#1",
            "t:tickets/T-2",
        ]);
        assert_eq!(
            key_sets(&given),
            texts(&["t:Parts/{P-2,P-3}", "t:tickets/{T-1,T-2}", "t:Crews/#1"])
        );
        assert_eq!(key_sets(&texts(&["t:Parts/P-2"])), texts(&["t:Parts/P-2"]));
    }

    #[test]
    fn rows_by_position_that_run_on_are_one_range() {
        let given = texts(&["t:Items/#3", "t:Items/#4", "t:Items/#5", "t:Items/#7", "t:Other/#8"]);
        assert_eq!(runs(&given), texts(&["t:Items/#3:#5", "t:Items/#7", "t:Other/#8"]));
    }
}
