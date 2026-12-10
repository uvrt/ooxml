//! Owns: `xlsx_rows_columns` (round 61): whole rows or columns of one sheet inserted or
//! deleted as one step, the work done by [`ooxml_sheets::restructure`] on the head, and the
//! reply: what went where, how many formulas were rewritten and how many now hold `#REF!`
//! (their places listed to the host's list limit, those on withheld sheets counted only),
//! what went with deleted cells.
//!
//! Accepting intent (rule 1): `lines` as `C`, `C:E`, `$C:$E`, `5`, `5:7`, a sheet prefix
//! naming the call's sheet (or giving it, when `sheet` is empty), several deleted blocks in
//! one call (overlapping ones joined). Every refusal carries its way out (rule 2): the forms
//! `lines` takes, the sheets there are, or `describe`.
//!
//! Must not: name a cell's value or a formula's text.

use super::guards::describe;
use super::manage_sheets::{allowed, reached, shown, Target};
use super::{BookEdit, Head, Prepared};
use crate::args::{RowsColumnsAction, XlsxRowsColumns};
use crate::call::BookCall;
use ooxml_base::pyfmt::repr_str;
use ooxml_sheets::manage::Refused;
use ooxml_sheets::restructure::{restructure, Line, Lines, Restructured};
use ooxml_sheets::{column_index, column_letters, Workbook, MAX_COLUMN, MAX_ROW};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{Map, Value};

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:rows_columns";
/// The forms `lines` takes, as a refusal lists them.
const FORMS: [&str; 4] = ["C", "C:E", "5", "5:7"];

/// `xlsx_rows_columns`'s handler.
pub fn xlsx_rows_columns(args: &XlsxRowsColumns, call: &BookCall<'_>) -> ToolResult<Value> {
    match run(args, call) {
        Ok(result) => result,
        Err(error) => ToolResult::failed(error),
    }
}

fn run(args: &XlsxRowsColumns, call: &BookCall<'_>) -> Result<ToolResult<Value>, ToolError> {
    let insert = args.action == RowsColumnsAction::Insert;
    let mut notes = Vec::new();
    let mut sheet = args.sheet.trim().to_owned();
    let mut found = Vec::new();
    for text in &args.lines {
        let (prefix, body) = split_sheet(text);
        if let Some(prefix) = prefix {
            if sheet.is_empty() {
                sheet = prefix.clone();
                notes.push("sheet taken from lines".to_owned());
            } else if !same_sheet(call.book, &prefix, &sheet) {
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
    if insert && found.len() > 1 {
        return Err(bad_lines(
            call,
            "insert takes one block of lines: call again for each".into(),
        ));
    }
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
    if sheet.is_empty() {
        let options = WayOut::names(shown(call.book, call.regions)).unwrap_or_else(|| describe(call.doc));
        return Err(
            ToolError::refusal(Refusal::InvalidArguments, "sheet is needed: its name or #id", options).at("sheet"),
        );
    }
    let target = reached(call, &sheet)?;
    let lines = Lines::new(axis, insert, joined);
    let Some(editor) = call.editor else {
        return Err(ToolError::internal("no editor for a workbook edit", WHERE));
    };
    let edited = editor.run(&Edit { target, lines, call })?;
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
    done.data = Some(data);
    Ok(ToolResult::done(done))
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

/// The lines as written back (`B:C`, `5`).
fn spelled(lines: &Lines) -> Vec<String> {
    lines
        .blocks
        .iter()
        .map(|&(a, b)| {
            let one = |n: u32| match lines.axis {
                Line::Row => n.to_string(),
                Line::Column => column_letters(n).unwrap_or_default(),
            };
            if a == b {
                one(a)
            } else {
                format!("{}:{}", one(a), one(b))
            }
        })
        .collect()
}

struct Edit<'c> {
    target: Target,
    lines: Lines,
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
        let done = restructure(book, which, self.lines.clone(), allowed(head, call)?.as_ref())
            .map_err(|refused| refusal(call, refused))?;
        let out = reply(call, head, &self.target, &done);
        Ok(Prepared {
            out,
            package: Some(done.package),
            reads: head.package.part_names(),
            carried: None,
        })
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
    let kind = match (done.lines.axis, done.lines.count()) {
        (Line::Row, 1) => "row",
        (Line::Row, _) => "rows",
        (Line::Column, 1) => "column",
        (Line::Column, _) => "columns",
    };
    let verb = if done.lines.insert { "Inserted" } else { "Deleted" };
    let lines = spelled(&done.lines);
    let mut data = Map::new();
    data.insert(
        "action".into(),
        Value::from(if done.lines.insert { "insert" } else { "delete" }),
    );
    data.insert("sheet".into(), Value::from(target.shown.as_str()));
    data.insert("lines".into(), Value::from(lines.clone()));
    data.insert("count".into(), Value::from(done.lines.count()));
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
    let mut summary = format!(
        "{verb} {kind} {} of {}; {} formula(s) rewritten",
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
