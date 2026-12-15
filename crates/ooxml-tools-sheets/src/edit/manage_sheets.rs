//! Owns: `xlsx_manage_sheets` as xlsx-agent 0.1.43 serves it (`tools/sheets.py`): one
//! action a call, the sheet named among those the model may see (`#id` or its name), the
//! work done by [`ooxml_sheets::manage`] on the head as one step, and the reply: the sheets
//! after, the referents rewritten and not (those on withheld sheets counted, not named), cut
//! to the host's list limit and counted.
//!
//! Accepting intent (rule 1): an `add` given only `sheet` takes it as the new name. A no-op
//! (a sheet hidden already, called its name already) is no error (rule 3): `changed: false`
//! with a `note`. Every refusal carries its way out (rule 2): the sheets there are, the call
//! again with what to fill in, or `describe`.
//!
//! Served: add, rename, clear, delete, hide, unhide, protect, unprotect. A delete or clear
//! something refers to is refused with each referent listed (those on withheld sheets
//! counted), and the call again with `force` as its way out. Protect writes Excel 365's
//! protection (round 61: `ooxml_sheets::manage::protect_sheet`); unprotect takes the password
//! that opens it, either kind of hash, or `force`, and a refusal says which way out is left.
//!
//! Must not: name a cell's value or a formula's text.

use super::guards::describe;
use super::{edit_error, BookEdit, Head, Prepared};
use crate::args::{ManageSheetsAction, ManageSheetsAllow, XlsxManageSheets};
use crate::call::BookCall;
use ooxml_base::pyfmt::repr_str;
use ooxml_sheets::book::{pick_sheet, SheetEntry};
use ooxml_sheets::manage::{
    add_sheet, clear_sheet, delete_sheet, protect_sheet, rename_sheet, set_sheet_state, unprotect_sheet, Managed,
    Referent, Refused, SheetError,
};
use ooxml_sheets::policy::{Allowed, PolicyError};
use ooxml_sheets::protection::Allowance;
use ooxml_sheets::source::Regions;
use ooxml_sheets::Workbook;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{Map, Value};

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:manage_sheets";

/// `xlsx_manage_sheets`'s handler.
pub fn xlsx_manage_sheets(args: &XlsxManageSheets, call: &BookCall<'_>) -> ToolResult<Value> {
    match run(args, call) {
        Ok(result) => result,
        Err(error) => ToolResult::failed(error),
    }
}

/// The sheet a call names, as the edit finds it again on the head.
#[derive(Debug, Clone)]
pub(super) struct Target {
    pub(super) id: Option<i64>,
    pub(super) stored: String,
    pub(super) shown: String,
}

/// What one call does.
enum Act {
    Add { name: String, index: Option<usize> },
    Rename(Target, String),
    State(Target, &'static str),
    Clear(Target, bool),
    Delete(Target, bool),
    Protect(Target, Option<String>, Vec<Allowance>),
    Unprotect(Target, Option<String>, bool),
}

/// What `args` asks of `target` (none for add; `name` the new name), with a note for what it
/// ignores.
fn act_of(
    args: &XlsxManageSheets,
    call: &BookCall<'_>,
    target: Option<Target>,
    name: Option<String>,
    notes: &mut Vec<&'static str>,
) -> Result<Act, ToolError> {
    Ok(match (args.action, target) {
        (ManageSheetsAction::Add, _) => Act::Add {
            name: name.unwrap_or_default(),
            index: index_of(args.position, call)?,
        },
        (ManageSheetsAction::Rename, Some(target)) => Act::Rename(target, name.unwrap_or_default()),
        (ManageSheetsAction::Hide, Some(target)) => Act::State(target, "hidden"),
        (ManageSheetsAction::Unhide, Some(target)) => Act::State(target, "visible"),
        (ManageSheetsAction::Clear, Some(target)) => Act::Clear(target, args.force.unwrap_or(false)),
        (ManageSheetsAction::Delete, Some(target)) => Act::Delete(target, args.force.unwrap_or(false)),
        (ManageSheetsAction::Protect, Some(target)) => {
            let allowed = args.allow.as_ref().map_or_else(
                || Allowance::DEFAULT.to_vec(),
                |a| a.iter().map(|a| allowance(*a)).collect(),
            );
            Act::Protect(target, args.password.clone().filter(|s| !s.is_empty()), allowed)
        }
        (ManageSheetsAction::Unprotect, Some(target)) => {
            if args.allow.is_some() {
                notes.push("allow is protect's: ignored");
            }
            Act::Unprotect(
                target,
                args.password.clone().filter(|s| !s.is_empty()),
                args.force.unwrap_or(false),
            )
        }
        (_, None) => return Err(ToolError::internal("a sheet action without its sheet", WHERE)),
    })
}

fn run(args: &XlsxManageSheets, call: &BookCall<'_>) -> Result<ToolResult<Value>, ToolError> {
    let action = args.action;
    let verb = action_name(action);
    let given = |v: &Option<String>| v.clone().filter(|s| !s.is_empty());
    let (mut name, mut sheet) = (given(&args.name), given(&args.sheet));
    let mut notes = Vec::new();
    if action == ManageSheetsAction::Add && name.is_none() && sheet.is_some() {
        (name, sheet) = (sheet, None);
        notes.push("sheet taken as the new sheet's name");
    }
    if matches!(action, ManageSheetsAction::Add | ManageSheetsAction::Rename) && name.is_none() {
        return Err(invalid(
            call,
            format!("{verb} needs name: the sheet's new name"),
            "name",
        ));
    }
    let target = match (action, sheet) {
        (ManageSheetsAction::Add, _) => None,
        (_, None) => {
            let options = WayOut::names(shown(call.book, call.regions)).unwrap_or_else(|| again(call, "sheet"));
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{verb} needs sheet: its name or #id"),
                options,
            )
            .at("sheet"));
        }
        (_, Some(text)) => Some(reached(call, &text)?),
    };
    let act = act_of(args, call, target, name, &mut notes)?;
    let Some(editor) = call.editor else {
        return Err(ToolError::internal("no editor for a workbook edit", WHERE));
    };
    let edit = ManageSheets { act, call };
    let edited = editor.run(&edit)?;
    let mut data = edited.out;
    let summary = data
        .as_object_mut()
        .and_then(|d| d.remove("summary"))
        .and_then(|s| s.as_str().map(str::to_owned))
        .unwrap_or_default();
    let stale = data
        .as_object_mut()
        .and_then(|d| d.remove("stale"))
        .and_then(|s| s.as_u64())
        .unwrap_or(0);
    if let (false, Some(map)) = (notes.is_empty(), data.as_object_mut()) {
        map.insert("notes".into(), Value::from(notes));
    }
    if let (ManageSheetsAction::Protect, Some(map)) = (action, data.as_object_mut()) {
        let allowed: Vec<Value> = match &args.allow {
            Some(given) => given.iter().map(|a| Value::from(allow_name(*a))).collect(),
            None => vec![Value::from("select_locked"), Value::from("select_unlocked")],
        };
        map.insert("allowed".into(), Value::Array(allowed));
        map.insert("password".into(), Value::Bool(given(&args.password).is_some()));
    }
    let mut done = Done::new(summary);
    if stale > 0 {
        done.warnings.push(format!(
            "{stale} hyperlink(s) or pivot cache(s) still name the old sheet (not_rewritten): Excel leaves them so too"
        ));
    }
    if edited.changed {
        done.changed.push(call.doc.to_owned());
    }
    done.data = Some(data);
    Ok(ToolResult::done(done))
}

/// The tab `position` names (1 the first), as a place among the sheets (0.1 takes one past
/// the end as the end).
fn index_of(position: Option<i64>, call: &BookCall<'_>) -> Result<Option<usize>, ToolError> {
    match position {
        Some(position) if position < 1 => Err(invalid(call, "position is 1 for the first tab".into(), "position")),
        Some(position) => Ok(Some(
            usize::try_from(position - 1)
                .unwrap_or(usize::MAX)
                .min(call.book.sheets().len()),
        )),
        None => Ok(None),
    }
}

fn action_name(action: ManageSheetsAction) -> &'static str {
    match action {
        ManageSheetsAction::Add => "add",
        ManageSheetsAction::Rename => "rename",
        ManageSheetsAction::Clear => "clear",
        ManageSheetsAction::Delete => "delete",
        ManageSheetsAction::Hide => "hide",
        ManageSheetsAction::Unhide => "unhide",
        ManageSheetsAction::Protect => "protect",
        ManageSheetsAction::Unprotect => "unprotect",
    }
}

/// What a protected sheet still allows, as the call names it.
fn allowance(allow: ManageSheetsAllow) -> Allowance {
    match allow {
        ManageSheetsAllow::SelectLocked => Allowance::SelectLocked,
        ManageSheetsAllow::SelectUnlocked => Allowance::SelectUnlocked,
        ManageSheetsAllow::FormatCells => Allowance::FormatCells,
        ManageSheetsAllow::FormatColumns => Allowance::FormatColumns,
        ManageSheetsAllow::FormatRows => Allowance::FormatRows,
        ManageSheetsAllow::InsertColumns => Allowance::InsertColumns,
        ManageSheetsAllow::InsertRows => Allowance::InsertRows,
        ManageSheetsAllow::InsertHyperlinks => Allowance::InsertHyperlinks,
        ManageSheetsAllow::DeleteColumns => Allowance::DeleteColumns,
        ManageSheetsAllow::DeleteRows => Allowance::DeleteRows,
        ManageSheetsAllow::Sort => Allowance::Sort,
        ManageSheetsAllow::Autofilter => Allowance::AutoFilter,
        ManageSheetsAllow::PivotTables => Allowance::PivotTables,
        ManageSheetsAllow::Objects => Allowance::Objects,
        ManageSheetsAllow::Scenarios => Allowance::Scenarios,
    }
}

/// The `allow` value that keeps the protection attribute `attribute` allowed
/// (`autoFilter`: `autofilter`), for a refusal's way out.
pub(crate) fn allow_named(attribute: &str) -> Option<&'static str> {
    ManageSheetsAllow::VALUES
        .iter()
        .filter_map(|value| ManageSheetsAllow::from_str_value(value))
        .find(|allow| allowance(*allow).attribute() == attribute)
        .map(allow_name)
}

/// An allowance's name in the call (the schema's enum value).
fn allow_name(allow: ManageSheetsAllow) -> &'static str {
    match allow {
        ManageSheetsAllow::SelectLocked => "select_locked",
        ManageSheetsAllow::SelectUnlocked => "select_unlocked",
        ManageSheetsAllow::FormatCells => "format_cells",
        ManageSheetsAllow::FormatColumns => "format_columns",
        ManageSheetsAllow::FormatRows => "format_rows",
        ManageSheetsAllow::InsertColumns => "insert_columns",
        ManageSheetsAllow::InsertRows => "insert_rows",
        ManageSheetsAllow::InsertHyperlinks => "insert_hyperlinks",
        ManageSheetsAllow::DeleteColumns => "delete_columns",
        ManageSheetsAllow::DeleteRows => "delete_rows",
        ManageSheetsAllow::Sort => "sort",
        ManageSheetsAllow::Autofilter => "autofilter",
        ManageSheetsAllow::PivotTables => "pivot_tables",
        ManageSheetsAllow::Objects => "objects",
        ManageSheetsAllow::Scenarios => "scenarios",
    }
}

/// The sheets the model may see, by the names it sees.
pub(super) fn shown(book: &Workbook, regions: &Regions) -> Vec<String> {
    shown_sheets(book, regions).map(|s| s.name.clone()).collect()
}

fn shown_sheets<'b>(book: &'b Workbook, regions: &'b Regions) -> impl Iterator<Item = &'b SheetEntry> {
    book.sheets().iter().filter(|s| !regions.sheet_withheld(&s.name))
}

/// The sheet `text` names among those the model may see (0.1's `_reached`).
pub(super) fn reached(call: &BookCall<'_>, text: &str) -> Result<Target, ToolError> {
    let shown: Vec<&SheetEntry> = shown_sheets(call.book, call.regions).collect();
    let stripped = text.trim_matches(ooxml_base::pystr::py_space);
    let found: Vec<&SheetEntry> = match stripped
        .strip_prefix('#')
        .filter(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
    {
        Some(digits) => {
            let id = digits.parse::<i64>().ok();
            shown.iter().copied().filter(|s| s.id.is_some() && s.id == id).collect()
        }
        None => {
            let names: Vec<&str> = shown.iter().map(|s| s.name.as_str()).collect();
            let picked: Vec<&SheetEntry> = pick_sheet(&names, text)
                .into_iter()
                .filter_map(|i| shown.get(i).copied())
                .collect();
            if picked.len() > 1 {
                let listed: Vec<String> = picked.iter().map(|s| repr_str(&s.name)).collect();
                let options =
                    WayOut::names(picked.iter().map(|s| s.name.clone())).unwrap_or_else(|| again(call, "sheet"));
                return Err(ToolError::refusal(
                    Refusal::NotFound,
                    format!(
                        "no sheet {}; {} differ from it only in their outer spaces: name one as stored",
                        repr_str(text),
                        listed.join(", ")
                    ),
                    options,
                )
                .at("sheet"));
            }
            picked
        }
    };
    let Some(sheet) = found.first() else {
        let options = WayOut::names(shown.iter().map(|s| s.name.clone())).unwrap_or_else(|| again(call, "sheet"));
        return Err(ToolError::refusal(Refusal::NotFound, format!("no sheet {}", repr_str(text)), options).at("sheet"));
    };
    Ok(Target {
        id: sheet.id,
        stored: sheet.stored_name().to_owned(),
        shown: sheet.name.clone(),
    })
}

/// The call's arguments as a way out repeats them: a password given never echoed back.
fn echoed(call: &BookCall<'_>) -> Map<String, Value> {
    let mut arguments = call.arguments.clone();
    if let Some(password) = arguments.get_mut("password") {
        *password = Value::from("");
    }
    arguments
}

/// The call again, with `field` to fill in (or left out, for `position`).
fn again(call: &BookCall<'_>, field: &str) -> WayOut {
    let mut arguments = echoed(call);
    let mut fill = Vec::new();
    if field == "position" {
        arguments.remove("position");
    } else {
        fill.push(field.to_owned());
        if field == "password"
            || !arguments
                .get(field)
                .and_then(Value::as_str)
                .is_some_and(|v| !v.is_empty())
        {
            arguments.insert(
                field.into(),
                Value::from(match field {
                    "name" => "New sheet",
                    "password" => "",
                    _ => "Sheet1",
                }),
            );
        }
    }
    WayOut::call(TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill,
    })
}

fn invalid(call: &BookCall<'_>, message: String, field: &str) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, again(call, field)).at(field)
}

/// A call's sheet operation, worked out on the head.
struct ManageSheets<'c> {
    act: Act,
    call: &'c BookCall<'c>,
}

impl ManageSheets<'_> {
    /// The parts the action reads, for the edit's conflict check.
    fn reads(&self, head: &Head<'_>) -> Vec<String> {
        let book = head.book;
        match &self.act {
            Act::Rename(..) | Act::Clear(..) | Act::Delete(..) => head.package.part_names(),
            Act::Protect(target, ..) | Act::Unprotect(target, ..) => book
                .sheets()
                .iter()
                .filter(|s| s.stored_name() == target.stored)
                .filter_map(|s| s.part.clone())
                .chain(std::iter::once(book.part().to_owned()))
                .collect(),
            _ => std::iter::once(book.part().to_owned())
                .chain(book.sheets().iter().filter_map(|s| s.part.clone()))
                .collect(),
        }
    }
}

impl BookEdit for ManageSheets<'_> {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        let call = self.call;
        let book = head.book;
        let found = |target: &Target| -> Result<usize, ToolError> {
            book.sheets()
                .iter()
                .position(|s| match target.id {
                    Some(id) => s.id == Some(id),
                    None => s.stored_name() == target.stored,
                })
                .ok_or_else(|| {
                    let options = WayOut::names(shown(book, head.regions)).unwrap_or_else(|| again(call, "sheet"));
                    ToolError::refusal(
                        Refusal::NotFound,
                        format!("no sheet {}", repr_str(&target.shown)),
                        options,
                    )
                    .at("sheet")
                })
        };
        let allowed = || allowed(head, call);
        let (managed, verb, shown_target) = match &self.act {
            Act::Add { name, index } => (add_sheet(book, name, *index), "Added", None),
            Act::Rename(target, name) => {
                let at = found(target)?;
                (rename_sheet(book, at, name, allowed()?.as_ref()), "Renamed to", None)
            }
            Act::State(target, state) => {
                let at = found(target)?;
                let verb = if *state == "visible" { "Showed" } else { "Hid" };
                (
                    set_sheet_state(book, at, state, allowed()?.as_ref()),
                    verb,
                    Some(target.shown.clone()),
                )
            }
            Act::Clear(target, force) => {
                let at = found(target)?;
                (
                    clear_sheet(book, at, *force, allowed()?.as_ref()),
                    "Cleared",
                    Some(target.shown.clone()),
                )
            }
            Act::Delete(target, force) => {
                let at = found(target)?;
                (
                    delete_sheet(book, at, *force, allowed()?.as_ref()),
                    "Deleted",
                    Some(target.shown.clone()),
                )
            }
            Act::Protect(target, password, allows) => (
                protect_sheet(book, found(target)?, password.as_deref(), allows, allowed()?.as_ref()),
                "Protected",
                Some(target.shown.clone()),
            ),
            Act::Unprotect(target, password, force) => (
                unprotect_sheet(book, found(target)?, password.as_deref(), *force, allowed()?.as_ref()),
                "Unprotected",
                Some(target.shown.clone()),
            ),
        };
        let managed = managed.map_err(|refused| refusal(call, head, refused))?;
        let after = match &managed.package {
            Some(package) => Some(
                Workbook::from_package(package.clone())
                    .map_err(|e| ToolError::internal(e.to_string(), WHERE))?
                    .with_redaction(book.redaction().cloned()),
            ),
            None => None,
        };
        let out = reply(call, head, &managed, after.as_ref().unwrap_or(book), verb, shown_target);
        let reads = self.reads(head);
        Ok(Prepared {
            out,
            package: managed.package,
            reads,
            carried: None,
        })
    }
}

/// The host's policies resolved on the head (none: the session's role decides).
pub(super) fn allowed(head: &Head<'_>, call: &BookCall<'_>) -> Result<Option<Allowed>, ToolError> {
    if call.policies.is_empty() {
        return Ok(None);
    }
    match Allowed::resolve(head.book, (head.regions, head.sources, head.settings), call.policies) {
        Ok(allowed) => Ok(Some(allowed)),
        Err(PolicyError::Refused(refused)) => Err(edit_error(
            "bad_policy",
            Some(refused.message),
            &[],
            &[],
            0,
            &[],
            describe(call.doc),
        )
        .at("sheet")),
        Err(PolicyError::Unreadable(message)) => Err(ToolError::internal(message, WHERE)),
    }
}

/// A refusal as 0.1's tool layer gave it (`_refused`; an `EditError`'s for `strict`).
fn refusal(call: &BookCall<'_>, head: &Head<'_>, refused: Refused) -> ToolError {
    let error: SheetError = match refused {
        Refused::Sheet(error) => error,
        Refused::Unreadable(error) => return ToolError::internal(error.to_string(), WHERE),
    };
    let mut message = super::message_of(error.code).to_owned();
    if let Some(detail) = &error.detail {
        message = format!("{message}: {detail}");
    }
    if !error.addresses.is_empty() {
        message = format!("{message} ({})", error.addresses.join(", "));
    }
    if error.code == "sheet_exists" {
        message = "another sheet has that name, as Excel compares names (case aside)".into();
    }
    if error.code == "referred" {
        message = format!(
            "{} referent(s) refer to the sheet (details.referents). Regenerate it with action clear, then write it \
             again; or repeat with force to write #REF! into each",
            error.referents.len()
        );
    }
    if error.code == "no_sheet" {
        let options = WayOut::names(shown(head.book, head.regions)).unwrap_or_else(|| again(call, "sheet"));
        return ToolError::refusal(Refusal::NotFound, message, options)
            .at("sheet")
            .with_detail("code", Value::from(error.code));
    }
    let field = match error.code {
        "bad_sheet_name" | "sheet_exists" => "name",
        "bad_index" => "position",
        "password_needed" | "wrong_password" | "already_protected" => "password",
        _ => "sheet",
    };
    let way_out = way_out(call, head, error.code);
    let mut out = ToolError::refusal(Refusal::Refused, message, way_out)
        .at(field)
        .with_detail("code", Value::from(error.code));
    if error.code == "referred" {
        let limit = call.limits.list_items.min(MAX_LISTED);
        let listed = error.referents.get(..limit).unwrap_or(&error.referents);
        let (shown, withheld) = visible(head.book, head.regions, listed);
        out = out.with_detail("referents", Value::from(shown));
        if withheld > 0 {
            out = out.with_detail("referents_withheld", Value::from(withheld));
        }
        if error.referents.len() > listed.len() {
            out = out.with_detail("referents_cut", Value::from(error.referents.len() - listed.len()));
        }
    }
    if matches!(error.code, "strict" | "not_a_worksheet" | "protected") {
        out = out.with_detail("addresses", Value::from(error.addresses));
    }
    out
}

/// What a refusal of `code` offers as the way out (rule 2): the call again with what to fill
/// in or `force`, the sheet to show first, the sheet to add first, or `describe`.
fn way_out(call: &BookCall<'_>, head: &Head<'_>, code: &str) -> WayOut {
    match code {
        "bad_sheet_name" | "sheet_exists" => again(call, "name"),
        "bad_index" => again(call, "position"),
        "last_visible" => {
            let hidden: Vec<String> = shown_sheets(head.book, head.regions)
                .filter(|s| !s.visible())
                .map(|s| s.name.clone())
                .collect();
            match hidden.first() {
                Some(name) => {
                    let mut arguments = Map::new();
                    arguments.insert("doc".into(), Value::from(call.doc));
                    arguments.insert("action".into(), Value::from("unhide"));
                    arguments.insert("sheet".into(), Value::from(name.as_str()));
                    WayOut::call(TryCall {
                        tool: call.tool.to_owned(),
                        arguments,
                        fill: Vec::new(),
                    })
                }
                None => describe(call.doc),
            }
        }
        "password_needed" | "wrong_password" => again(call, "password"),
        "already_protected" => {
            let mut arguments = echoed(call);
            arguments.insert("action".into(), Value::from("unprotect"));
            arguments.remove("allow");
            arguments.entry("password").or_insert_with(|| Value::from(""));
            WayOut::call(TryCall {
                tool: call.tool.to_owned(),
                arguments,
                fill: vec!["password".to_owned()],
            })
        }
        "referred" | "unchecked_password" => {
            let mut arguments = echoed(call);
            arguments.insert("force".into(), Value::from(true));
            WayOut::call(TryCall {
                tool: call.tool.to_owned(),
                arguments,
                fill: Vec::new(),
            })
        }
        "last_sheet" => {
            let mut arguments = Map::new();
            arguments.insert("doc".into(), Value::from(call.doc));
            arguments.insert("action".into(), Value::from("add"));
            arguments.insert("name".into(), Value::from("New sheet"));
            WayOut::call(TryCall {
                tool: call.tool.to_owned(),
                arguments,
                fill: vec!["name".to_owned()],
            })
        }
        _ => describe(call.doc),
    }
}

/// Most referents 0.1 keeps in a refusal (its `MAX_LISTED`).
const MAX_LISTED: usize = 50;

/// The reply's data (0.1's `SheetChange.as_dict` and what its tool layer adds), with the
/// summary and the count of stale referents for the handler.
fn reply(
    call: &BookCall<'_>,
    head: &Head<'_>,
    managed: &Managed,
    after: &Workbook,
    verb: &str,
    shown_target: Option<String>,
) -> Value {
    let change = &managed.change;
    let limit = call.limits.list_items;
    let mut data = Map::new();
    data.insert("action".into(), Value::from(change.action));
    data.insert(
        "sheet".into(),
        Value::from(shown_target.unwrap_or_else(|| change.sheet.clone())),
    );
    data.insert("id".into(), change.id.map_or(Value::Null, Value::from));
    data.insert("changed".into(), Value::from(change.changed));
    data.insert("sheets".into(), Value::from(shown(after, head.regions)));
    for (key, found) in [
        ("rewritten", &change.rewritten),
        ("not_rewritten", &change.not_rewritten),
    ] {
        if found.is_empty() {
            continue;
        }
        let (listed, withheld) = visible(after, head.regions, found.get(..limit).unwrap_or(found));
        data.insert(key.into(), Value::from(listed));
        if found.len() > limit {
            data.insert(format!("{key}_cut"), Value::from(found.len() - limit));
        }
        if withheld > 0 {
            data.insert(format!("{key}_withheld"), Value::from(withheld));
        }
    }
    if !change.removed.is_empty() {
        data.insert(
            "removed".into(),
            Value::from(change.removed.get(..limit).unwrap_or(&change.removed).to_vec()),
        );
        if change.removed.len() > limit {
            data.insert("removed_cut".into(), Value::from(change.removed.len() - limit));
        }
    }
    if change.cells > 0 {
        data.insert("cells".into(), Value::from(change.cells));
    }
    if let Some(note) = &change.note {
        data.insert("note".into(), Value::from(note.as_str()));
    }
    let summary = if change.changed {
        let mut text = format!("{verb} {}", change.sheet);
        if !change.rewritten.is_empty() {
            text.push_str(&format!("; {} referent(s) rewritten", change.rewritten.len()));
        }
        if change.cells > 0 {
            text.push_str(&format!("; {} cell(s) removed", change.cells));
        }
        text
    } else {
        format!("Nothing to do: {}", change.note.as_deref().unwrap_or_default())
    };
    data.insert("summary".into(), Value::from(summary));
    data.insert("stale".into(), Value::from(change.not_rewritten.len()));
    Value::Object(data)
}

/// The referents on sheets the model may see, redacted as it sees them; how many are on
/// withheld ones (0.1's `_visible`).
fn visible(book: &Workbook, regions: &Regions, listed: &[Referent]) -> (Vec<Value>, usize) {
    let mut out = Vec::new();
    let mut withheld = 0;
    for referent in listed {
        let address = referent.address.as_str();
        let sheet = address
            .rsplit_once('!')
            .map(|(s, _)| s.trim_matches('\'').replace("''", "'"))
            .unwrap_or_default();
        if !sheet.is_empty() && regions.sheet_withheld(&sheet) {
            withheld += 1;
            continue;
        }
        let mut one = Map::new();
        one.insert("kind".into(), Value::from(referent.kind));
        one.insert("a".into(), Value::from(book.redacted(address).into_owned()));
        out.push(Value::Object(one));
    }
    (out, withheld)
}
