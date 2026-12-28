//! Owns: `save_document` on a workbook, as xlsx-agent 0.1.43's `tools/shared.py` and
//! `edit.serialise`/`edit.verify` save one, checked before it is handed over: the version
//! written as the kind asked for (`xlsx`, `xlsm`, `xltx`: the main part's type set to it),
//! its formula cells with the values a read gives where the session's edits ask Excel to
//! calculate (`TableReading::saved`; `saved.not_calculated` says why others are not, and
//! `saved.without_value` how many hold none), its shared strings compacted as Excel saves them (`sst-compact-on-save-2026-12-05`); a
//! kind without macros refused while the workbook holds a VBA project (`vba_project`); then
//! the bytes reopened and every cell the session changed read back (`readback`).
//!
//! What is read back is the net change (decision `xlsx-save-verify-net-2026-12-06`): each
//! cell of a sheet whose value, formula or format differs between the workbook as it was
//! opened and as it is now -- added, changed or removed -- must be stored in the saved file
//! as it is now; `verified` counts them. So must every other cell of a sheet the save writes,
//! with the value the save gave it. An undone or no-op write changed nothing, so there
//! is nothing of it to verify (0.1 counted every write since the open).
//!
//! Must not: change the workbook, or name a value in a refusal.

use crate::call::BookCall;
use crate::read::list_said;
use ooxml_base::{Cancel, Limits};
use ooxml_opc::write::with_retyped;
use ooxml_opc::Package;
use ooxml_sheets::address::{format_cell, quote_sheet};
use ooxml_sheets::book::StoredCell;
use ooxml_sheets::calculated::{CalculateError, GivenValues, SavedValues, Stopped};
use ooxml_sheets::{Cell, Workbook};
use ooxml_tools::{Done, File, Refusal, ToolError, TryCall, WayOut};
use ooxml_tools_shared::SaveDocument;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The formats a workbook saves as (0.1's `SAVE_FORMATS`).
const BOOK_FORMATS: [&str; 3] = ["xlsx", "xlsm", "xltx"];
/// The extensions of Excel's kinds (0.1's `EXTENSIONS`).
const EXTENSIONS: [&str; 4] = ["xlsx", "xlsm", "xltx", "xltm"];
/// A VBA project's relationship and content type.
const REL_VBA_PROJECT: &str = "http://schemas.microsoft.com/office/2006/relationships/vbaProject";
const CT_VBA_PROJECT: &str = "application/vnd.ms-office.vbaProject";
/// The most cells a `readback` refusal lists.
const LISTED: usize = 8;
const WHERE: &str = "tools-sheets:save_document";

/// The main part's content type of the kind `format`.
fn main_type(format: &str) -> &'static str {
    match format {
        "xlsm" => "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
        "xltx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml",
        _ => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
    }
}

/// `save_document` on a workbook: the file, its name and format, given to the application,
/// with the cells read back (`saved`).
///
/// # Errors
/// 0.1's refusals: `invalid_arguments` at `format` for another kind's format, at `name` for
/// an extension the format contradicts; `refused` for a VBA project a kind cannot carry
/// (`vba_project`) and for a file that does not read back (`readback`, the cells listed);
/// `internal` where the package cannot be written or read; `timeout` when `cancel` asks.
pub fn save_document(args: &SaveDocument, call: &BookCall<'_>, cancel: &dyn Cancel) -> Result<Done, ToolError> {
    let format = args.format.name();
    checked_arguments(args, format)?;
    let head = call.book;
    let main = head.part();
    if format != "xlsm" && has_vba_project(head.package(), main) {
        return Err(refused(
            "vba_project",
            "the workbook holds a VBA project, which this kind cannot carry: save it as .xlsm (or .xltm)".into(),
            &[],
            WayOut::call(try_call(args, "xlsm", &renamed(args, "xlsm"))),
        ));
    }
    let valued = call.tables().saved().map_err(not_calculated)?;
    let written = valued.package.as_ref().unwrap_or(head.package());
    let package = with_retyped(written, main, main_type(format)).map_err(|e| internal(&e))?;
    let bytes = package.save().map_err(|e| internal(&e))?;
    cancelled(cancel)?;
    let verified = verify(call, &valued, &bytes, format)?;
    let calc = head.calculation();
    let calculation = if calc.full_calc_on_load || calc.manual {
        "invalidated"
    } else {
        "cached_unverified"
    };
    let mut saved = Map::new();
    saved.insert("verified".into(), Value::from(verified));
    saved.insert("calculation".into(), Value::from(calculation));
    let without = valued.why.cells() - valued.why.old();
    if without > 0 {
        saved.insert("without_value".into(), Value::from(without));
    }
    list_said(&mut saved, &valued.why);
    let mut data = Map::new();
    data.insert("saved".into(), Value::Object(saved));
    let mut done = Done::new(format!(
        "Saved {} ({format}, {} bytes)",
        args.name,
        grouped(bytes.len())
    ));
    done.data = Some(Value::Object(data).into());
    done.files.push(File {
        name: args.name.clone(),
        format: format.to_owned(),
        bytes,
    });
    Ok(done)
}

/// The arguments as 0.1 checks them: a workbook's format, no `clean`, a name whose Excel
/// extension agrees with the format.
fn checked_arguments(args: &SaveDocument, format: &str) -> Result<(), ToolError> {
    if !BOOK_FORMATS.contains(&format) {
        let way_out = WayOut::names(BOOK_FORMATS).unwrap_or_else(|| WayOut::one(Value::from("xlsx")));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("a workbook saves as xlsx, xlsm or xltx, not {format}"),
            way_out,
        )
        .at("format"));
    }
    if args.clean.is_some() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "clean is for documents (docx, dotx); this file is saved as it is: leave clean out",
            WayOut::call(try_call(args, format, &args.name)),
        )
        .at("clean"));
    }
    let extension = args
        .name
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default();
    if EXTENSIONS.contains(&extension.as_str()) && extension != format {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "{} names a .{extension} but format is {format}: Excel refuses a file whose kind and extension disagree",
                args.name
            ),
            WayOut::call(try_call(args, format, &renamed(args, format))),
        )
        .at("name"));
    }
    Ok(())
}

/// Whether the package holds a VBA project: a part the workbook part relates to as one,
/// or any part of its type (0.1's `has_vba_project`).
fn has_vba_project(package: &Package, main: &str) -> bool {
    let related = package
        .relationships(main)
        .is_ok_and(|rels| rels.targets_of_type(REL_VBA_PROJECT).any(|part| package.has_part(part)));
    related
        || package.content_types().is_ok_and(|types| {
            package
                .part_names()
                .iter()
                .any(|part| types.of(part) == Some(CT_VBA_PROJECT))
        })
}

/// The saved `bytes` reopened, their kind `format`'s, and every cell of a sheet the session changed
/// or `saved` gave a value stored there as it is now, those given one with that value, asked of
/// the calculation again: how many the session changed; `readback` otherwise.
fn verify(call: &BookCall<'_>, saved: &SavedValues, bytes: &[u8], format: &str) -> Result<usize, ToolError> {
    let head = call.book;
    // (our own file: the limits are on what comes in)
    let own = Limits {
        zip: ooxml_base::ZipLimits::unbounded(),
        ..Limits::default()
    };
    let reopened = Package::open(Arc::from(bytes), &own)
        .map_err(|e| e.to_string())
        .and_then(|p| Workbook::from_package_checked(p).map_err(|e| e.to_string()))
        .map_err(|e| ToolError::internal(format!("the file saved does not open: {e}"), WHERE))?
        .with_redaction(head.redaction().cloned());
    if reopened.kind() != Some(format) {
        let kind = reopened.kind().unwrap_or("file of no Excel kind");
        return Err(refused(
            "readback",
            not_read_back(&format!("the file saved is a {kind}, not a {format}"), &[]),
            &[],
            read_back_way_out(call, None),
        ));
    }
    let Some(opened) = call.opened else { return Ok(0) };
    let verified = net_change(opened, head, call.cancel)?;
    let given = call.tables().given(saved).map_err(not_calculated)?;
    let wrong = other_cells((opened, head), &given, &reopened, call.cancel)?;
    if wrong.is_empty() {
        return Ok(verified);
    }
    let first = wrong.first().cloned();
    let left = wrong.len().saturating_sub(LISTED);
    let detail = if left > 0 {
        format!("the file was not handed over; {left} more cell(s) left out")
    } else {
        "the file was not handed over".to_owned()
    };
    let listed: Vec<&str> = wrong.iter().take(LISTED).map(String::as_str).collect();
    let message = not_read_back(&detail, &listed);
    let mut error = refused("readback", message, &listed, read_back_way_out(call, first.as_deref()));
    if left > 0 {
        error = error.with_detail("left_out", Value::from(left));
    }
    Err(error)
}

/// How many cells of the sheets hold another value, formula or format in `head` than in `opened`:
/// added, changed or removed.
fn net_change(opened: &Workbook, head: &Workbook, cancel: &dyn Cancel) -> Result<usize, ToolError> {
    let mut changed = 0;
    for (part, _) in changed_sheets(head, opened, |_| false) {
        cancelled(cancel)?;
        let (before, now) = (stored(opened, part)?, stored(head, part)?);
        let gone = before.keys().filter(|cell| !now.contains_key(cell)).count();
        changed += gone + now.iter().filter(|(cell, is)| before.get(cell) != Some(is)).count();
    }
    Ok(changed)
}

/// The cells that `reopened` does not store as they are to be saved, their addresses in sheet then
/// cell order: those of the sheets `head` holds otherwise than `opened`, or with cells `given` a
/// value, each as `head` stores it but for that value.
fn other_cells(
    (opened, head): (&Workbook, &Workbook),
    given: &GivenValues,
    reopened: &Workbook,
    cancel: &dyn Cancel,
) -> Result<Vec<String>, ToolError> {
    let mut wrong = Vec::new();
    let none = Vec::new();
    let values = |part: &str| given.iter().find(|(own, _)| own == part).map_or(&none, |(_, v)| v);
    for (part, name) in changed_sheets(head, opened, |part| !values(part).is_empty()) {
        cancelled(cancel)?;
        let (mut now, mut back) = (stored(head, part)?, stored(reopened, part)?);
        let mut other = BTreeSet::new();
        for (cell, value) in values(part) {
            // its formula and its format as they were, its value as given
            let is = match (now.remove(cell), back.remove(cell)) {
                (Some(now), Some(back)) => now.formula == back.formula && now.style == back.style && back.stores(value),
                _ => false,
            };
            if !is {
                other.insert(*cell);
            }
        }
        if now != back {
            let cells = now.keys().chain(back.keys());
            other.extend(cells.filter(|c| now.get(c) != back.get(c)));
        }
        let label = quote_sheet(name).unwrap_or_else(|_| name.to_owned());
        wrong.extend(other.into_iter().map(|cell| format_cell(&label, cell.row, cell.column)));
    }
    Ok(wrong)
}

/// The parts of the sheets of `now` and of `before` that differ between them, and those `also` names,
/// each once, with the sheet's name.
fn changed_sheets<'b>(now: &'b Workbook, before: &'b Workbook, also: impl Fn(&str) -> bool) -> Vec<(&'b str, &'b str)> {
    let changed: BTreeSet<String> = now.package().changed_parts(before.package()).into_iter().collect();
    let mut seen = BTreeSet::new();
    let sheets = now.sheets().iter().chain(before.sheets());
    sheets
        .filter_map(|sheet| Some((sheet.part.as_deref()?, sheet.name.as_str())))
        .filter(|(part, _)| (changed.contains(*part) || also(part)) && seen.insert(*part))
        .collect()
}

fn stored(book: &Workbook, part: &str) -> Result<BTreeMap<Cell, StoredCell>, ToolError> {
    book.stored_cells(part).map_err(|e| internal(&e))
}

/// A save refused by `code`, `message` saying why (0.1's `EditError` as its
/// `save_document` made it `refused`).
fn refused(code: &str, message: String, addresses: &[&str], way_out: WayOut) -> ToolError {
    ToolError::refusal(Refusal::Refused, message, way_out)
        .with_detail("code", Value::from(code))
        .with_detail("addresses", Value::from(addresses.to_vec()))
}

/// 0.1's `readback` message: why, and the cells listed.
fn not_read_back(detail: &str, addresses: &[&str]) -> String {
    let message = format!("a cell did not read back as written: {detail}");
    if addresses.is_empty() {
        message
    } else {
        format!("{message} ({})", addresses.join(", "))
    }
}

/// A `readback` refusal's way out: the read of the first cell that did not read back, else
/// of the workbook.
fn read_back_way_out(call: &BookCall<'_>, first: Option<&str>) -> WayOut {
    let mut arguments = Map::new();
    arguments.insert("doc".into(), Value::from(call.doc));
    arguments.insert("target".into(), Value::from(first.unwrap_or("describe")));
    WayOut::call(TryCall {
        tool: "xlsx_read".into(),
        arguments,
        fill: Vec::new(),
    })
}

/// The call saving `args`' workbook as `name` in `format`.
fn try_call(args: &SaveDocument, format: &str, name: &str) -> TryCall {
    let mut arguments = Map::new();
    arguments.insert("doc".into(), Value::from(args.doc.as_str()));
    arguments.insert("name".into(), Value::from(name));
    arguments.insert("format".into(), Value::from(format));
    TryCall {
        tool: "save_document".to_owned(),
        arguments,
        fill: Vec::new(),
    }
}

/// `args`' name with the extension `extension` in place of the one it has.
fn renamed(args: &SaveDocument, extension: &str) -> String {
    let stem = args.name.rsplit_once('.').map_or(args.name.as_str(), |(stem, _)| stem);
    format!("{stem}.{extension}")
}

fn cancelled(cancel: &dyn Cancel) -> Result<(), ToolError> {
    cancel.check().map_err(|_| stopped())
}

fn not_calculated(error: CalculateError) -> ToolError {
    match error {
        CalculateError::Stopped(Stopped::Cancelled) => stopped(),
        error => internal(&error),
    }
}

fn stopped() -> ToolError {
    ToolError::failure(
        ooxml_tools::Failure::Timeout,
        "save_document stopped before it finished (the call was cancelled or ran past its deadline); nothing was \
         handed over",
    )
}

fn internal(error: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(error.to_string(), WHERE)
}

/// `n` with its thousands grouped by commas (Python's `f"{n:,}"`).
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (k, digit) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests;
