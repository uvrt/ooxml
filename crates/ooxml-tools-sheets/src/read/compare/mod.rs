//! Owns: `xlsx_compare` (xlsx-agent 0.1.43's `tools/compare.py` over `compare.py`): two open
//! workbooks, `a` the older and `b` the newer, compared by table ([`diff`]): sheets, tables
//! in one only, columns, keys shared, rows without a key, rows added and removed and cells
//! changed, each table with its totals and, on the first page, its summary by column
//! ([`moved`]) and its rows added and removed by key. Paged as the other read tools are: at
//! most the host's list items a page within its characters, a text or a row's cells cut to
//! fit, `cut` saying what a page left out, `next_cursor` the next page of the same
//! comparison, made once and kept with `a`'s version for its next pages.
//!
//! With `cells`, every cell by address too ([`cells`]): its counts and ranges on the first
//! page and, with `formula_text`, each structural change and changed formula as a
//! difference.
//!
//! Must not: change a workbook; give a key or value in a summary or error.

mod cells;
mod diff;
mod moved;
mod structure;
#[cfg(test)]
mod tests;

use super::calculate;
use super::dataset::start_at;
use super::kept::Kept;
use super::page::MARGIN;
use super::size::{cursor, dumps, size};
use super::{address_error, again, TEXT_SHOWN};
use crate::args::XlsxCompare;
use crate::call::BookCall;
use diff::{Diff, TableDiff};
use ooxml_base::Cancel;
use ooxml_sheets::address::{parse_address, Address};
use ooxml_sheets::source::Uncalculated;
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// The most row positions a `duplicate_key` difference lists per workbook.
const POSITIONS_SHOWN: usize = 8;
/// The most rows added, and removed, a table's summary names by key.
const KEYS_SHOWN: usize = 10;

/// `xlsx_compare`'s handler (see the module's notes).
///
/// # Errors
/// `b` not a workbook; a table that is not a whole one; `table_b` without one table;
/// `formula_text` without `cells`; a table, column or key either workbook lacks; no key
/// column; a cursor of another comparison.
pub(crate) fn xlsx_compare(args: &XlsxCompare, call: &BookCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    let asked = call.asked();
    let (new, pairs) = checked(args, call)?;
    let cells = args.cells == Some(true);
    // A cursor belongs to one comparison: the two documents as they are, and the arguments.
    let shown_pairs = match (&pairs, &args.table_b) {
        (None, _) => Value::Null,
        (Some(p), Some(_)) => json!(p.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>()),
        (Some(p), None) => json!(p.iter().map(|(a, _)| a).collect::<Vec<_>>()),
    };
    let mut ident = String::new();
    dumps(
        &json!([
            "compare",
            call.doc,
            args.b,
            [call.version, new.version],
            shown_pairs,
            args.key,
            args.columns,
            cells,
            args.formula_text == Some(true)
        ]),
        &mut ident,
    );
    let kept = call.sources.kept(|| Ok::<_, ToolError>(Kept::<Diff>::default()))?;
    let found = match kept.get(&ident, call.settings.now) {
        Some(found) => found,
        None => {
            let asked_diff = diff::Asked {
                pairs,
                key: args.key.as_deref(),
                columns: args.columns.as_deref(),
                cells: cells.then_some(args.formula_text == Some(true)),
            };
            let found = Arc::new(diff::compare(call, &new, &asked_diff)?);
            kept.keep(ident.clone(), Arc::clone(&found), call.resting());
            found
        }
    };
    let items = items(&found);
    let total = items.len();
    let label = format!("{} and {}", call.doc, args.b);
    let start = start_at(asked, args.cursor.as_deref(), &ident, (total, 1), Some(&label))?.row;
    Ok(page(call, (&args.b, &found), &items, &ident, (start, total)))
}

/// The pairs of tables named: each `a`'s name and `b`'s (`None`: every table of one name in
/// both).
type Pairs = Option<Vec<(String, String)>>;

/// The other workbook and the pairs of tables named (`None`: every table of one name in
/// both), the arguments checked as 0.1 checked them, in its order.
fn checked<'a>(args: &XlsxCompare, call: &BookCall<'a>) -> Result<(BookCall<'a>, Pairs), ToolError> {
    let asked = call.asked();
    let new = call.named(&args.b).map_err(|kind| {
        ToolError::refusal(
            Refusal::InvalidArguments,
            format!("xlsx_compare compares two workbooks; {} is a {kind} document", args.b),
            WayOut::one(Value::from("open_document")),
        )
        .at("b")
    })?;
    let tables = args.tables.as_deref().unwrap_or_default();
    for name in tables {
        whole(call, name, "tables")?;
    }
    if let Some(table_b) = &args.table_b {
        if tables.len() != 1 {
            return Err(again(
                asked,
                Refusal::InvalidArguments,
                "table_b is b's name for the one table in tables",
                "table_b",
            ));
        }
        whole(call, table_b, "table_b")?;
    }
    let cells = args.cells == Some(true);
    if args.formula_text == Some(true) && !cells {
        return Err(again(
            asked,
            Refusal::InvalidArguments,
            "formula_text lists the formulas of the cell compare: give cells too",
            "formula_text",
        ));
    }
    let pairs = match (tables, &args.table_b) {
        ([], _) => None,
        ([first], Some(second)) => Some(vec![(first.clone(), second.clone())]),
        _ => {
            let mut unique: Vec<(String, String)> = Vec::new();
            for name in tables {
                if !unique.iter().any(|(n, _)| n == name) {
                    unique.push((name.clone(), name.clone()));
                }
            }
            Some(unique)
        }
    };
    Ok((new, pairs))
}

/// A table or region named whole (`t:Products`), else refused at `field`.
fn whole(call: &BookCall<'_>, name: &str, field: &str) -> Result<(), ToolError> {
    match parse_address(name).map_err(address_error)? {
        Address::Table(address) if address.selection().is_whole() => Ok(()),
        _ => Err(again(
            call.asked(),
            Refusal::InvalidArguments,
            "xlsx_compare takes tables or regions (t:Products); name columns in columns",
            field,
        )),
    }
}

/// One page of the comparison from difference `start` (0.1's handler after `_diff`).
fn page(
    call: &BookCall<'_>,
    (b, diff): (&str, &Diff),
    items: &[Item<'_>],
    ident: &str,
    (start, total): (usize, usize),
) -> Done {
    let (chars, limit) = (call.limits.result_chars, call.limits.list_items);
    let totals = diff.totals();
    let mut data = Map::new();
    data.insert("a".into(), Value::from(call.doc));
    data.insert("b".into(), Value::from(b));
    let mut shown: Vec<Map<String, Value>> = diff.tables.iter().take(limit).map(table_json).collect();
    let unsummed = if start == 0 {
        summaries(&mut shown, &diff.tables, chars / 2, limit)
    } else {
        0
    };
    data.insert("tables".into(), shown.into_iter().map(Value::Object).collect());
    data.insert("totals".into(), counts(&totals));
    let not_said = uncalculated(&mut data, diff, start == 0, chars);
    data.insert("differences".into(), Value::Array(Vec::new()));
    let mut room = data.clone();
    room.insert(
        "cut".into(),
        json!({"differences": 1_000_000_000_u64, "chars": true, "text": 1_000_000, "tables": 100_000,
               "summaries": 100_000, "not_calculated": 1_000_000_000_u64}),
    );
    let big = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    let budget = big(chars)
        - big(MARGIN)
        - big(size(&Value::Object(room)))
        - big(summary((call.doc, b), diff, &totals, (1, total, total), true)
            .chars()
            .count());
    let (mut used, mut texts, mut index, mut full) = (0_i64, 0_usize, start, false);
    let mut differences = Vec::new();
    while index < total && differences.len() < limit {
        let Some(item) = items.get(index) else { break };
        let (mut shaped, mut cut) = item.shape(TEXT_SHOWN, None);
        let mut taken = big(size(&shaped)) + 1;
        if used + taken > budget {
            if !differences.is_empty() {
                full = true;
                break;
            }
            (shaped, cut) = fit(item, budget - used);
            taken = big(size(&shaped)) + 1;
        }
        differences.push(shaped);
        used += taken;
        texts += cut;
        index += 1;
    }
    data.insert("differences".into(), Value::Array(differences));
    let mut cut = Map::new();
    let mut next_cursor = None;
    if index < total {
        cut.insert("differences".into(), Value::from(total - index));
        if full {
            cut.insert("chars".into(), Value::Bool(true));
        }
        next_cursor = Some(cursor(ident, index, 0));
    }
    if texts > 0 {
        cut.insert("text".into(), Value::from(texts));
    }
    if diff.tables.len() > limit {
        cut.insert("tables".into(), Value::from(diff.tables.len() - limit));
    }
    if unsummed > 0 {
        cut.insert("summaries".into(), Value::from(unsummed));
    }
    calculate::cut(&mut cut, not_said);
    if !cut.is_empty() {
        data.insert("cut".into(), Value::Object(cut));
    }
    let more = next_cursor.is_some();
    let mut done = Done::new(summary((call.doc, b), diff, &totals, (start + 1, index, total), more));
    done.data = Some(Value::Object(data).into());
    done.total = Some(u64::try_from(total).unwrap_or(u64::MAX));
    done.next_cursor = next_cursor;
    done
}

/// `data` given the cell compare on the `first` page and why cells are not calculated, those of
/// the cell compare in it (a table's may be the same); how many cells it does not say it of.
fn uncalculated(data: &mut Map<String, Value>, diff: &Diff, first: bool, chars: usize) -> usize {
    let mut not_said = 0;
    if let Some(cells) = diff.cells.as_ref().filter(|_| first) {
        let mut shown = cells.json();
        not_said += by_side(&mut shown, (&cells.uncalculated.0, &cells.uncalculated.1), chars / 2);
        data.insert("cells".into(), Value::Object(shown));
    }
    let (mut a, mut b) = (Uncalculated::default(), Uncalculated::default());
    for table in &diff.tables {
        a.add(&table.uncalculated.0);
        b.add(&table.uncalculated.1);
    }
    not_said + by_side(data, (&a, &b), chars)
}

/// `data` given `not_calculated`, each workbook's by `a` and `b`, for a reply of `chars`
/// characters; how many cells it does not say it of.
fn by_side(data: &mut Map<String, Value>, (a, b): (&Uncalculated, &Uncalculated), chars: usize) -> usize {
    let (mut both, mut not_said) = (Map::new(), 0);
    for (side, all) in [("a", a), ("b", b)] {
        let mut said = Map::new();
        not_said += calculate::say(&mut said, all, chars / 2);
        both.extend(said.remove("not_calculated").map(|listed| (side.to_owned(), listed)));
    }
    if !both.is_empty() {
        data.insert("not_calculated".into(), Value::Object(both));
    }
    not_said
}

fn counts(counts: &[(&'static str, usize)]) -> Value {
    Value::Object(counts.iter().map(|(k, n)| ((*k).to_owned(), Value::from(*n))).collect())
}

/// A table compared, as the result lists it.
fn table_json(table: &TableDiff) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("a".into(), Value::from(table.a.as_str()));
    if table.b != table.a {
        out.insert("b".into(), Value::from(table.b.as_str()));
    }
    out.insert("range_a".into(), Value::from(table.range_a.as_str()));
    out.insert("range_b".into(), Value::from(table.range_b.as_str()));
    out.insert("key".into(), Value::from(table.key.as_str()));
    if let Some(label) = &table.label {
        out.insert("label".into(), Value::from(label.as_str()));
    }
    if table.formula_key {
        out.insert("formula_key".into(), Value::Bool(true));
    }
    out.insert("rows".into(), json!([table.rows.0, table.rows.1]));
    out.insert("paired".into(), Value::from(table.paired));
    out.insert("unchanged".into(), Value::from(table.unchanged));
    for (name, n) in [("not_compared", table.not_compared), ("old_values", table.old_values)] {
        if n > 0 {
            out.insert(name.into(), Value::from(n));
        }
    }
    let totals = table.totals();
    if !totals.is_empty() {
        out.insert("totals".into(), counts(&totals));
    }
    out
}

/// A table's summary for the first page: its columns' changes counted (`limit` columns at
/// most, the rest counted in `more_columns`) and its rows added and removed by key
/// ([`KEYS_SHOWN`] each, the rest counted); empty for a table without such changes.
fn summary_of(table: &TableDiff, limit: usize) -> Map<String, Value> {
    let mut out = Map::new();
    let columns = moved::by_column(table);
    if !columns.is_empty() {
        let shown: Map<String, Value> = columns
            .iter()
            .take(limit)
            .map(|c| (c.column.clone(), c.json()))
            .collect();
        out.insert("columns".into(), Value::Object(shown));
        if columns.len() > limit {
            out.insert("more_columns".into(), Value::from(columns.len() - limit));
        }
    }
    for (name, rows) in [("added", &table.added), ("removed", &table.removed)] {
        if !rows.is_empty() {
            out.insert(
                name.into(),
                rows.iter()
                    .take(KEYS_SHOWN)
                    .map(|r| Value::from(r.at.as_str()))
                    .collect(),
            );
            if rows.len() > KEYS_SHOWN {
                out.insert(format!("more_{name}"), Value::from(rows.len() - KEYS_SHOWN));
            }
        }
    }
    out
}

/// Each shown table's summary added to it while they fit `room` characters together; how
/// many tables with one were left without it.
fn summaries(shown: &mut [Map<String, Value>], tables: &[TableDiff], room: usize, limit: usize) -> usize {
    let (mut used, mut left) = (0, 0);
    for (out, table) in shown.iter_mut().zip(tables) {
        let summary = summary_of(table, limit);
        if summary.is_empty() {
            continue;
        }
        let taken = size(&Value::Object(summary.clone()));
        if left > 0 || used + taken > room {
            left += 1;
            continue;
        }
        out.extend(summary);
        used += taken;
    }
    left
}

/// A page's one line: the tables compared, the differences by kind, which of how many, and
/// whether there are more.
fn summary(
    (a, b): (&str, &str),
    diff: &Diff,
    totals: &[(&'static str, usize)],
    (first, last, total): (usize, usize, usize),
    more: bool,
) -> String {
    let mut text = format!("{a} and {b}: {} tables compared", diff.tables.len());
    if let Some(cells) = &diff.cells {
        text += &format!(", cells of {} sheets", cells.sheets.len());
        if let Some(outside) = cells.outside_count() {
            text += &format!(" ({outside} outside the write policy)");
        }
    }
    let in_tables: usize = diff.tables.iter().map(|t| t.not_compared).sum();
    // a cell may be in both
    let not_compared = in_tables.max(diff.cells.as_ref().map_or(0, |c| c.not_compared));
    if not_compared > 0 {
        text += &format!("; {not_compared} cells not compared (no value)");
    }
    if totals.is_empty() {
        return text + "; no differences" + if not_compared > 0 { " among the others" } else { "" };
    }
    let counted: Vec<String> = totals
        .iter()
        .map(|(name, n)| format!("{n} {}", name.replace('_', " ")))
        .collect();
    let text = format!("{text}; {}", counted.join(", "));
    if total == 0 {
        return text;
    }
    let text = format!("{text}; differences {first}-{last} of {total}");
    if more {
        text + "; more with next_cursor"
    } else {
        text
    }
}

/// One difference, shaped when its page is made.
enum Item<'d> {
    Sheet(&'d diff::SheetChange),
    TableAdded(&'d str),
    TableRemoved(&'d str),
    Column(&'d str, &'d diff::ColumnChange),
    Duplicate(&'d str, &'d diff::DuplicateKey),
    Unkeyed(&'d str, &'static str, &'d diff::Unkeyed),
    Row(&'d str, &'d diff::RowChange),
    Cell(&'d str, &'d diff::CellChange),
    Formula(&'d cells::CellEdit),
    Structure(&'d structure::StructureChange),
}

/// The differences in order: sheets, tables in one workbook only, then each table's columns,
/// shared keys, rows without a key, rows added and removed, and cells changed; with the
/// formulas' text, each cell of the cell compare that has one.
fn items(diff: &Diff) -> Vec<Item<'_>> {
    let mut out: Vec<Item<'_>> = diff.sheets.iter().map(Item::Sheet).collect();
    out.extend(diff.tables_added.iter().map(|t| Item::TableAdded(t)));
    out.extend(diff.tables_removed.iter().map(|t| Item::TableRemoved(t)));
    for table in &diff.tables {
        let at = table.a.as_str();
        out.extend(table.columns.iter().map(|c| Item::Column(at, c)));
        out.extend(table.duplicates.iter().map(|d| Item::Duplicate(at, d)));
        for (side, count) in [("a", &table.unkeyed.0), ("b", &table.unkeyed.1)] {
            if count.count > 0 {
                out.push(Item::Unkeyed(at, side, count));
            }
        }
        out.extend(table.added.iter().chain(&table.removed).map(|r| Item::Row(at, r)));
        out.extend(table.changed.iter().map(|c| Item::Cell(at, c)));
    }
    if let Some(cells) = diff.cells.as_ref().filter(|c| c.formula_text) {
        let with_text = cells
            .structure
            .iter()
            .filter(|c| !c.a.is_empty() || !c.b.is_empty() || c.withheld);
        out.extend(with_text.map(Item::Structure));
        let with_text = cells
            .edits
            .iter()
            .filter(|e| e.a.is_some() || e.b.is_some() || e.withheld);
        out.extend(with_text.map(Item::Formula));
    }
    out
}

/// `text` cut at `cap` characters, and whether it was.
fn cut_text(text: &str, cap: usize) -> (String, usize) {
    if text.chars().count() > cap {
        (text.chars().take(cap).collect(), 1)
    } else {
        (text.to_owned(), 0)
    }
}

/// A cell as read, its text cut at `cap` characters with its `length`.
fn cell_value(cell: &Map<String, Value>, cap: usize) -> (Value, usize) {
    let mut out = cell.clone();
    if let Some(Value::String(text)) = out.get("v") {
        let length = text.chars().count();
        if length > cap {
            let cut: String = text.chars().take(cap).collect();
            out.insert("v".into(), Value::from(cut));
            out.insert("length".into(), Value::from(length));
            return (Value::Object(out), 1);
        }
    }
    (Value::Object(out), 0)
}

/// A difference's place: its address by key (`at`), or, for a key longer than `cap`, its
/// table, its key cut and its length (and its column).
fn named(
    out: &mut Map<String, Value>,
    (table, key, at): (&str, &str, &str),
    cap: usize,
    column: Option<&str>,
) -> usize {
    let length = key.chars().count();
    if length <= cap {
        out.insert("at".into(), Value::from(at));
        return 0;
    }
    out.insert("table".into(), Value::from(table));
    out.insert("key".into(), Value::from(cut_text(key, cap).0));
    out.insert("key_length".into(), Value::from(length));
    if let Some(column) = column {
        out.insert("column".into(), Value::from(column));
    }
    1
}

impl Item<'_> {
    /// The difference as data, its text cut at `cap` characters and a row's cells at `cells`
    /// (`None`: all), and how many texts were cut.
    fn shape(&self, cap: usize, cells: Option<usize>) -> (Value, usize) {
        let mut out = Map::new();
        let mut cut = 0;
        let put = |out: &mut Map<String, Value>, name: &str, text: Option<&String>| {
            if let Some(text) = text {
                out.insert(name.into(), Value::from(text.as_str()));
            }
        };
        match self {
            Item::Sheet(change) => {
                out.insert("sheet".into(), Value::from(change.change));
                if let Some(id) = change.id {
                    out.insert("id".into(), Value::from(id));
                }
                put(&mut out, "a", change.a.as_ref());
                put(&mut out, "b", change.b.as_ref());
            }
            Item::TableAdded(name) => {
                out.insert("table".into(), Value::from("added"));
                out.insert("b".into(), Value::from(*name));
            }
            Item::TableRemoved(name) => {
                out.insert("table".into(), Value::from("removed"));
                out.insert("a".into(), Value::from(*name));
            }
            Item::Column(table, change) => {
                out.insert("table".into(), Value::from(*table));
                out.insert("column".into(), Value::from(change.change));
                put(&mut out, "a", change.a.as_ref());
                put(&mut out, "b", change.b.as_ref());
            }
            Item::Duplicate(table, duplicate) => {
                out.insert("table".into(), Value::from(*table));
                cut += shaped_duplicate(&mut out, duplicate, cap);
            }
            Item::Unkeyed(table, side, count) => {
                out.insert("table".into(), Value::from(*table));
                out.insert("unkeyed".into(), Value::from(*side));
                out.insert("count".into(), Value::from(count.count));
                out.insert(
                    "first".into(),
                    count.first.iter().map(|a| Value::from(a.as_str())).collect(),
                );
            }
            Item::Row(table, row) => {
                out.insert("row".into(), Value::from(row.change));
                cut += named(&mut out, (table, &row.key, &row.at), cap, None);
                put(&mut out, "label", row.label.as_ref());
                let shown = cells.map_or(row.cells.len(), |n| n.min(row.cells.len()));
                let mut values = Vec::with_capacity(shown);
                for cell in row.cells.iter().take(shown) {
                    let (value, n) = cell_value(cell, cap);
                    values.push(value);
                    cut += n;
                }
                out.insert("cells".into(), Value::Array(values));
                if shown < row.cells.len() {
                    out.insert("more_cells".into(), Value::from(row.cells.len() - shown));
                }
            }
            Item::Cell(table, change) => {
                out.insert("cell".into(), Value::from(change.change));
                cut += named(&mut out, (table, &change.key, &change.at), cap, Some(&change.column));
                put(&mut out, "label", change.label.as_ref());
                for (side, cell) in [("a", &change.a), ("b", &change.b)] {
                    let (value, n) = cell_value(cell, cap);
                    out.insert(side.into(), value);
                    cut += n;
                }
            }
            Item::Formula(edit) => cut += shaped_formula(&mut out, edit, cap),
            Item::Structure(change) => cut += shaped_structure(&mut out, change, cap),
        }
        (Value::Object(out), cut)
    }
}

/// A cell of the cell compare with its formulas: its kind, address, and each side's formula
/// cut at `cap` characters with its length; how many were cut.
fn shaped_formula(out: &mut Map<String, Value>, edit: &cells::CellEdit, cap: usize) -> usize {
    out.insert("formula".into(), Value::from(edit.kind));
    out.insert("at".into(), Value::from(edit.address()));
    if edit.withheld {
        out.insert("withheld".into(), Value::Bool(true));
    }
    let mut cut = 0;
    for (side, text) in [("a", &edit.a), ("b", &edit.b)] {
        let Some(text) = text else { continue };
        let (shown, n) = cut_text(text, cap);
        out.insert(side.into(), Value::from(shown));
        if n > 0 {
            out.insert(format!("{side}_length"), Value::from(text.chars().count()));
        }
        cut += n;
    }
    cut
}

/// A structural change with its formulas: its kind, where, and each side's formulas, each cut
/// at `cap` characters; how many were cut.
fn shaped_structure(out: &mut Map<String, Value>, change: &structure::StructureChange, cap: usize) -> usize {
    out.insert("structure".into(), Value::from(change.kind.as_str()));
    out.insert("at".into(), Value::from(change.address()));
    if change.withheld {
        out.insert("withheld".into(), Value::Bool(true));
    }
    let mut cut = 0;
    for (side, texts) in [("a", &change.a), ("b", &change.b)] {
        if texts.is_empty() {
            continue;
        }
        let shown: Vec<Value> = texts
            .iter()
            .map(|t| {
                let (kept, n) = cut_text(t, cap);
                cut += n;
                Value::from(kept)
            })
            .collect();
        out.insert(side.into(), Value::Array(shown));
    }
    cut
}

/// A shared key's difference: the key cut at `cap` characters with its length, and each
/// workbook's rows by position ([`POSITIONS_SHOWN`] each, the rest counted); whether the
/// key was cut.
fn shaped_duplicate(out: &mut Map<String, Value>, duplicate: &diff::DuplicateKey, cap: usize) -> usize {
    let (key, n) = cut_text(&duplicate.key, cap);
    out.insert("duplicate_key".into(), Value::from(key));
    if n > 0 {
        out.insert("key_length".into(), Value::from(duplicate.key.chars().count()));
    }
    for (side, rows) in [("a", &duplicate.a), ("b", &duplicate.b)] {
        let shown: Vec<Value> = rows
            .iter()
            .take(POSITIONS_SHOWN)
            .map(|r| Value::from(r.as_str()))
            .collect();
        out.insert(side.into(), Value::Array(shown));
        if rows.len() > POSITIONS_SHOWN {
            out.insert(format!("more_{side}"), Value::from(rows.len() - POSITIONS_SHOWN));
        }
    }
    n
}

/// A page's first difference, too big for the page as it is: its text cut, then a row's
/// cells, until it fits `room` characters.
fn fit(item: &Item<'_>, room: i64) -> (Value, usize) {
    let fits = |shaped: &Value| i64::try_from(size(shaped)).unwrap_or(i64::MAX) < room;
    let mut cap = TEXT_SHOWN;
    let (mut shaped, mut cut) = item.shape(cap, None);
    while !fits(&shaped) && cap > 0 {
        cap = if cap > 64 { cap / 2 } else { 0 };
        (shaped, cut) = item.shape(cap, None);
    }
    let mut cells = shaped.get("cells").and_then(Value::as_array).map_or(0, Vec::len);
    while !fits(&shaped) && cells > 0 {
        cells /= 2;
        (shaped, cut) = item.shape(cap, Some(cells));
    }
    (shaped, cut)
}
