//! Owns: `xlsx_rows_columns` (round 61): whole rows or columns of one sheet inserted,
//! deleted or moved (before another line, as Excel's Cut and Insert Cut Cells) as one step, the work done by [`ooxml_sheets::restructure`] on the head, and the
//! reply: what went where, how many formulas were rewritten and how many now hold `#REF!`
//! (their places listed to the host's list limit, those on withheld sheets counted only),
//! what went with deleted cells.
//!
//! Accepting intent (rule 1): `lines` as `C`, `C:E`, `$C:$E`, `5`, `5:7`, a sheet prefix
//! naming the call's sheet (or giving it, when `sheet` is empty), several deleted blocks in
//! one call (overlapping ones joined), `before` as `B`, `$B`, `B:B` or `7`. A move to where the
//! lines already are changes nothing (rule 3). Every refusal carries its way out (rule 2): the forms
//! `lines` takes, the sheets there are, or `describe`.
//!
//! Must not: name a cell's value or a formula's text, but for the value a delete drops from
//! a merged area's first cell (`merged_values_dropped`, round 63 R3.5: the user's ruling),
//! withheld where the model may not see the cell.

use super::guards::describe;
use super::manage_sheets::{allowed, reached, shown, Target};
use super::{BookEdit, Head, Prepared};
use crate::args::{RowsColumnsAction, XlsxRowsColumns};
use crate::call::BookCall;
use ooxml_base::pyfmt::repr_str;
use ooxml_sheets::manage::Refused;
use ooxml_sheets::restructure::{reorder, restructure, Line, Lines, Reordered, Restructured};
use ooxml_sheets::{column_index, column_letters, Area, Value as Held, Workbook, WorkbookWriter, MAX_COLUMN, MAX_ROW};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{Map, Value};

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:rows_columns";
/// The forms `lines` takes, as a refusal lists them.
const FORMS: [&str; 4] = ["C", "C:E", "5", "5:7"];
/// A block of lines as `lines` names it: its axis, first and last line.
type Block = (Line, u32, u32);
/// The most lines one `order` puts in a new order (each a move of its own).
const MAX_ORDER: u32 = 200;

/// `xlsx_rows_columns`'s handler.
pub fn xlsx_rows_columns(args: &XlsxRowsColumns, call: &BookCall<'_>) -> ToolResult {
    match run(args, call) {
        Ok(result) => result,
        Err(error) => ToolResult::failed(error),
    }
}

fn run(args: &XlsxRowsColumns, call: &BookCall<'_>) -> Result<ToolResult, ToolError> {
    let insert = args.action == RowsColumnsAction::Insert;
    let mut notes = Vec::new();
    let mut sheet = args.sheet.trim().to_owned();
    let (found, axis) = read_all(args, call, &mut sheet, &mut notes)?;
    let order = match &args.order {
        Some(order) => Some(read_order(args, call, order, &found, &sheet)?),
        None => None,
    };
    let before = if order.is_some() {
        None
    } else {
        read_before(args, call, axis, &sheet, &mut notes)?
    };
    let joined = joined(&found, &mut notes);
    if sheet.is_empty() {
        let options = WayOut::names(shown(call.book, call.regions)).unwrap_or_else(|| describe(call.doc));
        return Err(
            ToolError::refusal(Refusal::InvalidArguments, "sheet is needed: its name or #id", options).at("sheet"),
        );
    }
    let target = reached(call, &sheet)?;
    if let (Some(order), Some(&(a, b))) = (&order, joined.first()) {
        if order.iter().copied().eq(a..=b) {
            return Ok(already_there(&target, &Lines::moving(axis, a, b, a), notes));
        }
    }
    let lines = match (before, joined.first()) {
        (Some(before), Some(&(a, b))) if before == a || before == b + 1 => {
            return Ok(already_there(&target, &Lines::moving(axis, a, b, before), notes));
        }
        (Some(before), Some(&(a, b))) => Lines::moving(axis, a, b, before),
        _ => Lines::new(axis, insert, joined),
    };
    let Some(editor) = call.editor else {
        return Err(ToolError::internal("no editor for a workbook edit", WHERE));
    };
    let edited = editor.run(&Edit {
        target,
        lines,
        order,
        call,
    })?;
    let mut data = edited.out;
    let summary = data
        .as_object_mut()
        .and_then(|d| d.remove("summary"))
        .and_then(|s| s.as_str().map(str::to_owned))
        .unwrap_or_default();
    if let (false, Some(map)) = (notes.is_empty(), data.as_object_mut()) {
        map.insert("notes".into(), Value::from(notes));
    }
    let mut done = Done::new(summary);
    if edited.changed {
        done.changed.push(call.doc.to_owned());
    }
    done.data = Some(data.into());
    Ok(ToolResult::done(done))
}

/// `lines` read: each block with its axis (one axis for all), the sheet taken from a prefix
/// where `sheet` is empty.
fn read_all(
    args: &XlsxRowsColumns,
    call: &BookCall<'_>,
    sheet: &mut String,
    notes: &mut Vec<String>,
) -> Result<(Vec<Block>, Line), ToolError> {
    let insert = args.action == RowsColumnsAction::Insert;
    let mut found = Vec::new();
    for text in &args.lines {
        let (prefix, body) = split_sheet(text);
        if let Some(prefix) = prefix {
            if sheet.is_empty() {
                *sheet = prefix.clone();
                notes.push("sheet taken from lines".to_owned());
            } else if !same_sheet(call.book, &prefix, sheet) {
                return Err(bad_lines(
                    call,
                    format!("{} names another sheet than sheet", repr_str(text)),
                ));
            }
        }
        let Some((axis, a, b)) = read_lines(&body) else {
            return Err(bad_lines(
                call,
                format!("{} is no whole rows or columns", repr_str(text)),
            ));
        };
        found.push((axis, a, b));
    }
    let Some(&(axis, _, _)) = found.first() else {
        return Err(bad_lines(call, "lines names no rows or columns".into()));
    };
    if found.iter().any(|(x, _, _)| *x != axis) {
        return Err(bad_lines(
            call,
            "lines mixes rows and columns: one call does one".into(),
        ));
    }
    let moving = args.action == RowsColumnsAction::Move;
    if (insert || moving) && found.len() > 1 {
        return Err(bad_lines(
            call,
            format!(
                "{} takes one block of lines: call again for each (batch them)",
                action_name(args.action)
            ),
        ));
    }
    Ok((found, axis))
}

/// The blocks of `found`, in order, overlapping ones joined (and noted).
fn joined(found: &[(Line, u32, u32)], notes: &mut Vec<String>) -> Vec<(u32, u32)> {
    let mut blocks: Vec<(u32, u32)> = found.iter().map(|(_, a, b)| (*a, *b)).collect();
    blocks.sort_unstable();
    let mut joined: Vec<(u32, u32)> = Vec::new();
    for (a, b) in blocks {
        match joined.last_mut() {
            Some(last) if a <= last.1 + 1 => last.1 = last.1.max(b),
            _ => joined.push((a, b)),
        }
    }
    if joined.len() < found.len() {
        notes.push("overlapping lines joined".to_owned());
    }
    joined
}

/// `before`, for a move: the line, of `axis`, the lines go before (`None` for an insert or
/// delete, which take none).
fn read_before(
    args: &XlsxRowsColumns,
    call: &BookCall<'_>,
    axis: Line,
    sheet: &str,
    notes: &mut Vec<String>,
) -> Result<Option<u32>, ToolError> {
    let moving = args.action == RowsColumnsAction::Move;
    let before = args.before.as_deref().map(str::trim).filter(|b| !b.is_empty());
    Ok(match (moving, before) {
        (false, None) => None,
        (false, Some(_)) => {
            let mut arguments = call.arguments.clone();
            arguments.insert("action".into(), Value::from("move"));
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!(
                    "before is for move, not {}: leave it out, or send action move",
                    action_name(args.action)
                ),
                WayOut::call(TryCall {
                    tool: call.tool.to_owned(),
                    arguments,
                    fill: Vec::new(),
                }),
            )
            .at("before"));
        }
        (true, None) => {
            return Err(bad_before(
                call,
                "move needs before: the column or row the lines go before".into(),
            ))
        }
        (true, Some(text)) => {
            let (prefix, body) = split_sheet(text);
            if prefix.is_some_and(|p| !sheet.is_empty() && !same_sheet(call.book, &p, sheet)) {
                return Err(bad_before(
                    call,
                    format!("{} names another sheet: a move stays on its sheet", repr_str(text)),
                ));
            }
            match read_lines(&body) {
                Some((x, n, last)) if x == axis => {
                    if last > n {
                        notes.push("before taken as its first line".to_owned());
                    }
                    Some(n)
                }
                Some(_) => {
                    return Err(bad_before(
                        call,
                        format!("{} is not the same kind of line as lines", repr_str(text)),
                    ))
                }
                None => return Err(bad_before(call, format!("{} is no row or column", repr_str(text)))),
            }
        }
    })
}

fn action_name(action: RowsColumnsAction) -> &'static str {
    match action {
        RowsColumnsAction::Insert => "insert",
        RowsColumnsAction::Delete => "delete",
        RowsColumnsAction::Move => "move",
    }
}

/// A move to where its lines already are (before its first line, or the line after its
/// last): nothing changes (rule 3).
fn already_there(target: &Target, lines: &Lines, mut notes: Vec<String>) -> ToolResult {
    let spelled = spelled(lines);
    notes.push("the lines are already there: nothing moved".to_owned());
    let mut done = Done::new(format!("{} of {} already there", spelled.join(","), target.shown));
    done.data = Some(
        serde_json::json!({
            "action": "move",
            "sheet": target.shown,
            "lines": spelled,
            "count": 0,
            "formulas": 0,
            "ref_formulas": 0,
            "notes": notes,
        })
        .into(),
    );
    ToolResult::done(done)
}

/// A `before` refusal: the forms it takes as the way out.
fn bad_before(call: &BookCall<'_>, message: String) -> ToolError {
    let mut arguments = call.arguments.clone();
    arguments.insert("before".into(), Value::from("B"));
    ToolError::refusal(
        Refusal::InvalidArguments,
        format!("{message}; before takes C or 5, of the same kind as lines"),
        WayOut::call(TryCall {
            tool: call.tool.to_owned(),
            arguments,
            fill: vec!["before".to_owned()],
        }),
    )
    .at("before")
}

/// A `lines` entry's sheet prefix (unquoted) and the rest.
fn split_sheet(text: &str) -> (Option<String>, String) {
    match text.trim().rsplit_once('!') {
        Some((sheet, body)) => {
            let sheet = sheet
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
                .map_or_else(|| sheet.to_owned(), |s| s.replace("''", "'"));
            (Some(sheet), body.trim().to_owned())
        }
        None => (None, text.trim().to_owned()),
    }
}

fn same_sheet(book: &Workbook, a: &str, b: &str) -> bool {
    let fold = ooxml_sheets::book::fold_name;
    fold(a) == fold(b)
        || book
            .sheets()
            .iter()
            .any(|s| fold(&s.name) == fold(a) && b.strip_prefix('#').and_then(|d| d.parse().ok()) == s.id)
}

/// `C`, `C:E`, `$C:$E`, `5`, `5:7` read: the axis and the first and last line.
fn read_lines(text: &str) -> Option<(Line, u32, u32)> {
    let one = |part: &str| -> Option<(Line, u32)> {
        let part = part.trim().trim_start_matches('$');
        if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
            let n: u32 = part.parse().ok()?;
            return (1..=MAX_ROW).contains(&n).then_some((Line::Row, n));
        }
        if (1..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphabetic()) {
            let n = column_index(&part.to_ascii_uppercase()).ok()?;
            return (1..=MAX_COLUMN).contains(&n).then_some((Line::Column, n));
        }
        None
    };
    let (a, b) = match text.split_once(':') {
        Some((a, b)) => (one(a)?, one(b)?),
        None => {
            let a = one(text)?;
            (a, a)
        }
    };
    (a.0 == b.0).then(|| (a.0, a.1.min(b.1), a.1.max(b.1)))
}

/// A `lines` refusal: the forms it takes as the way out.
fn bad_lines(call: &BookCall<'_>, message: String) -> ToolError {
    let mut arguments = call.arguments.clone();
    arguments.insert("lines".into(), Value::from(FORMS[1]));
    ToolError::refusal(
        Refusal::InvalidArguments,
        format!("{message}; lines takes {}", FORMS.join(", ")),
        WayOut::call(TryCall {
            tool: call.tool.to_owned(),
            arguments,
            fill: vec!["lines".to_owned()],
        }),
    )
    .at("lines")
}

/// A line as written back (`B`, `5`).
fn one(axis: Line, n: u32) -> String {
    match axis {
        Line::Row => n.to_string(),
        Line::Column => column_letters(n).unwrap_or_default(),
    }
}

/// The lines as written back (`B:C`, `5`).
fn spelled(lines: &Lines) -> Vec<String> {
    let blocks = match lines.moved {
        Some(m) => vec![(m.first, m.last)],
        None => lines.blocks.clone(),
    };
    blocks
        .into_iter()
        .map(|(a, b)| {
            if a == b {
                one(lines.axis, a)
            } else {
                format!("{}:{}", one(lines.axis, a), one(lines.axis, b))
            }
        })
        .collect()
}

struct Edit<'c> {
    target: Target,
    lines: Lines,
    /// A new order of `lines`' span (round 63, R3.6): the line that goes at each place.
    order: Option<Vec<u32>>,
    call: &'c BookCall<'c>,
}

impl BookEdit for Edit<'_> {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        let call = self.call;
        let book = head.book;
        let which = book
            .sheets()
            .iter()
            .position(|s| match self.target.id {
                Some(id) => s.id == Some(id),
                None => s.stored_name() == self.target.stored,
            })
            .ok_or_else(|| {
                let options = WayOut::names(shown(book, head.regions)).unwrap_or_else(|| describe(call.doc));
                ToolError::refusal(
                    Refusal::NotFound,
                    format!("no sheet {}", repr_str(&self.target.shown)),
                    options,
                )
                .at("sheet")
            })?;
        if let Some(order) = &self.order {
            let reordered = reorder(
                book,
                which,
                self.lines.axis,
                order,
                allowed(head, call)?.as_ref(),
                head.office,
            )
            .map_err(|refused| refusal(call, refused))?;
            let Some(reordered) = reordered else {
                return Ok(Prepared {
                    out: Value::Object(Map::new()),
                    package: None,
                    reads: head.package.part_names(),
                    carried: None,
                });
            };
            let mut out = reply(call, head, &self.target, &reordered.done);
            if let Some(map) = out.as_object_mut() {
                ordered(map, &self.target, self.lines.axis, order, &reordered);
            }
            return Ok(Prepared {
                out,
                package: Some(reordered.done.package),
                reads: head.package.part_names(),
                carried: None,
            });
        }
        let dropped = dropped_merge_values(head, book.sheets().get(which), &self.lines)?;
        let done = restructure(
            book,
            which,
            self.lines.clone(),
            allowed(head, call)?.as_ref(),
            head.office,
        )
        .map_err(|refused| refusal(call, refused))?;
        let mut out = reply(call, head, &self.target, &done);
        if let (false, Some(map)) = (dropped.is_empty(), out.as_object_mut()) {
            listed_dropped(map, dropped, call.limits.list_items);
        }
        Ok(Prepared {
            out,
            package: Some(done.package),
            reads: head.package.part_names(),
            carried: None,
        })
    }
}

/// `order`, for a move: each entry one line of the same kind as `lines`, together `lines`'
/// one span each once (rule 2: the refusal shows the span's lines in their order now).
fn read_order(
    args: &XlsxRowsColumns,
    call: &BookCall<'_>,
    order: &[String],
    found: &[(Line, u32, u32)],
    sheet: &str,
) -> Result<Vec<u32>, ToolError> {
    let bad = |message: String, span: Option<(Line, u32, u32)>| {
        let mut arguments = call.arguments.clone();
        arguments.remove("before");
        arguments.insert("action".into(), Value::from("move"));
        if let Some((axis, a, b)) = span {
            arguments.insert(
                "order".into(),
                Value::from((a..=b).map(|n| one(axis, n)).collect::<Vec<_>>()),
            );
        }
        ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{message}; order lists every line of lines' one span once, in the new order (C, A, B over A:C)"),
            WayOut::call(TryCall {
                tool: call.tool.to_owned(),
                arguments,
                fill: vec!["order".to_owned()],
            }),
        )
        .at("order")
    };
    let span = match found {
        [one_span] => *one_span,
        _ => return Err(bad("order takes lines as one span, as A:C".into(), None)),
    };
    if args.action != RowsColumnsAction::Move {
        return Err(bad(
            format!("order is for move, not {}", action_name(args.action)),
            Some(span),
        ));
    }
    if args.before.as_deref().is_some_and(|b| !b.trim().is_empty()) {
        return Err(bad(
            "order gives where every line goes: leave before out".into(),
            Some(span),
        ));
    }
    let (axis, a, b) = span;
    if b - a + 1 > MAX_ORDER {
        return Err(bad(format!("at most {MAX_ORDER} lines in one order"), None));
    }
    let mut out = Vec::new();
    for text in order {
        let (prefix, body) = split_sheet(text);
        if prefix.is_some_and(|p| !sheet.is_empty() && !same_sheet(call.book, &p, sheet)) {
            return Err(bad(format!("{} names another sheet", repr_str(text)), Some(span)));
        }
        match read_lines(&body) {
            Some((x, n, m)) if x == axis && n == m => out.push(n),
            _ => {
                return Err(bad(
                    format!("{} is not one line of the kind lines is", repr_str(text)),
                    Some(span),
                ))
            }
        }
    }
    let mut sorted = out.clone();
    sorted.sort_unstable();
    if !sorted.iter().copied().eq(a..=b) {
        return Err(bad("order does not hold each line of lines once".into(), Some(span)));
    }
    Ok(out)
}

/// A new order's own fields put in the reply (`order`, `moves`), and its summary.
fn ordered(data: &mut Map<String, Value>, target: &Target, axis: Line, order: &[u32], reordered: &Reordered) {
    let spelled: Vec<String> = order.iter().map(|&n| one(axis, n)).collect();
    data.remove("before");
    data.insert("action".into(), Value::from("order"));
    data.insert("order".into(), Value::from(spelled.clone()));
    data.insert("moves".into(), Value::from(reordered.moves.len()));
    let (Some(first), Some(last)) = (order.iter().min(), order.iter().max()) else {
        return;
    };
    let span = format!("{}:{}", one(axis, *first), one(axis, *last));
    data.insert("lines".into(), Value::from(vec![span.clone()]));
    data.insert("count".into(), Value::from(order.len()));
    let mut summary = format!(
        "Put {span} of {} in the order {} ({} move(s), one step); {} formula rewrite(s)",
        target.shown,
        spelled.join(","),
        reordered.moves.len(),
        reordered.done.formulas
    );
    if !reordered.done.broken.is_empty() {
        summary.push_str(&format!("; {} now hold #REF!", reordered.done.broken.len()));
    }
    data.insert("summary".into(), Value::from(summary));
}

/// A merged area whose first cell a delete takes while some of it stays: Excel drops the
/// value that cell held (measured: structure-excel.json `delete_column_B`, filter lane's
/// r63 runs `delete_row_7`, `delete_rows_6_7`), so the reply names it (round 63, R3.5).
struct Dropped {
    /// The merged area before.
    merge: Area,
    /// What is left of it (one cell: no longer merged).
    now: Area,
    /// The value, `None` where the model may not see the cell.
    value: Option<Value>,
}

/// The merged areas of the sheet a delete of `lines` leaves without their first cell's value
/// (none for an insert or a move, which keep every cell).
fn dropped_merge_values(
    head: &Head<'_>,
    entry: Option<&ooxml_sheets::book::SheetEntry>,
    lines: &Lines,
) -> Result<Vec<Dropped>, ToolError> {
    let Some(entry) = entry.filter(|_| !lines.insert && lines.moved.is_none()) else {
        return Ok(Vec::new());
    };
    let name = entry.stored_name();
    let mut writer =
        WorkbookWriter::for_edit(head.package.clone()).map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    let withheld = head.regions.withheld(&entry.name);
    let mut out = Vec::new();
    for merge in writer
        .merges(name)
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?
    {
        let (a, b) = match lines.axis {
            Line::Row => (merge.first.row, merge.last.row),
            Line::Column => (merge.first.column, merge.last.column),
        };
        let Some((new_a, new_b)) = lines.deleted(a).then(|| lines.span(a, b)).flatten() else {
            continue;
        };
        let Some(held) = writer
            .value(name, merge.first)
            .map_err(|e| ToolError::internal(e.to_string(), WHERE))?
        else {
            continue;
        };
        let mut now = merge;
        match lines.axis {
            Line::Row => (now.first.row, now.last.row) = (new_a, new_b),
            Line::Column => (now.first.column, now.last.column) = (new_a, new_b),
        }
        let hidden = withheld.iter().any(|w| w.contains(merge.first));
        let value = (!hidden).then(|| match held {
            Held::Text(text) => Value::from(text),
            Held::Number(n) | Held::Integer(n) => Value::from(n),
            Held::Bool(b) => Value::from(b),
        });
        out.push(Dropped { merge, now, value });
    }
    Ok(out)
}

/// `merged_values_dropped` (up to `limit`, the rest counted) put in the reply's data, with
/// a note.
fn listed_dropped(data: &mut Map<String, Value>, dropped: Vec<Dropped>, limit: usize) {
    let total = dropped.len();
    let items: Vec<Value> = dropped
        .into_iter()
        .take(limit)
        .map(|d| {
            let mut item = Map::new();
            let text = |a: Area| a.reference().unwrap_or_default();
            item.insert("merge".into(), Value::from(text(d.merge)));
            item.insert("now".into(), Value::from(text(d.now)));
            item.insert(
                "cell".into(),
                Value::from(d.merge.first.reference().unwrap_or_default()),
            );
            match d.value {
                Some(value) => item.insert("value".into(), value),
                None => item.insert("value_withheld".into(), Value::from(true)),
            };
            Value::Object(item)
        })
        .collect();
    data.insert("merged_values_dropped".into(), Value::from(items));
    if total > limit {
        data.insert("merged_values_dropped_cut".into(), Value::from(total - limit));
    }
    let note = "a merged area lost its first cell, and with it its value, as Excel drops it (measured): \
                write the value into what is left (now) if it should stay";
    match data.get_mut("notes") {
        Some(Value::Array(notes)) => notes.push(Value::from(note)),
        _ => {
            data.insert("notes".into(), Value::from(vec![note]));
        }
    }
}

/// A restructure's refusal, its code in the details and `describe` as the way out (the
/// sheet's shape: its tables, merges and formulas' places).
fn refusal(call: &BookCall<'_>, refused: Refused) -> ToolError {
    let error = match refused {
        Refused::Sheet(error) => error,
        Refused::Unreadable(error) => return ToolError::internal(error.to_string(), WHERE),
    };
    let mut message = error.detail.clone().unwrap_or_else(|| error.code.to_owned());
    if !error.addresses.is_empty() {
        message = format!("{message} ({})", error.addresses.join(", "));
    }
    ToolError::refusal(Refusal::Refused, message, describe(call.doc))
        .at("lines")
        .with_detail("code", Value::from(error.code))
}

/// The reply's data, with the summary for the handler.
fn reply(call: &BookCall<'_>, head: &Head<'_>, target: &Target, done: &Restructured) -> Value {
    let limit = call.limits.list_items;
    let count = done.lines.moved.map_or(done.lines.count(), |m| m.last - m.first + 1);
    let kind = match (done.lines.axis, count) {
        (Line::Row, 1) => "row",
        (Line::Row, _) => "rows",
        (Line::Column, 1) => "column",
        (Line::Column, _) => "columns",
    };
    let (verb, action) = match (done.lines.moved, done.lines.insert) {
        (Some(_), _) => ("Moved", "move"),
        (None, true) => ("Inserted", "insert"),
        (None, false) => ("Deleted", "delete"),
    };
    let lines = spelled(&done.lines);
    let mut data = Map::new();
    data.insert("action".into(), Value::from(action));
    data.insert("sheet".into(), Value::from(target.shown.as_str()));
    data.insert("lines".into(), Value::from(lines.clone()));
    let before = done.lines.moved.map(|m| one(done.lines.axis, m.before));
    if let Some(before) = &before {
        data.insert("before".into(), Value::from(before.as_str()));
    }
    data.insert("count".into(), Value::from(count));
    data.insert("formulas".into(), Value::from(done.formulas));
    data.insert("ref_formulas".into(), Value::from(done.broken.len()));
    let (mut listed, mut withheld) = (Vec::new(), 0);
    for place in &done.broken {
        let sheet = place
            .rsplit_once('!')
            .map(|(s, _)| s.trim_matches('\'').replace("''", "'"))
            .unwrap_or_default();
        if !sheet.is_empty() && head.regions.sheet_withheld(&sheet) {
            withheld += 1;
        } else if listed.len() < limit {
            listed.push(Value::from(head.book.redacted(place).into_owned()));
        }
    }
    let cut = done.broken.len() - withheld - listed.len();
    if !listed.is_empty() {
        data.insert("ref_places".into(), Value::from(listed));
    }
    if cut > 0 {
        data.insert("ref_places_cut".into(), Value::from(cut));
    }
    if withheld > 0 {
        data.insert("ref_places_withheld".into(), Value::from(withheld));
    }
    if !done.removed.is_empty() {
        let removed: Map<String, Value> = done
            .removed
            .iter()
            .map(|(k, v)| ((*k).to_owned(), Value::from(*v)))
            .collect();
        data.insert("removed".into(), Value::Object(removed));
    }
    data.insert("calculation".into(), Value::from("invalidated"));
    let to = before.map(|b| format!(" before {b}")).unwrap_or_default();
    let mut summary = format!(
        "{verb} {kind} {}{to} of {}; {} formula(s) rewritten",
        lines.join(","),
        target.shown,
        done.formulas
    );
    if !done.broken.is_empty() {
        summary.push_str(&format!("; {} now hold #REF!", done.broken.len()));
    }
    data.insert("summary".into(), Value::from(summary));
    Value::Object(data)
}
