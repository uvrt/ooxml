//! Owns: the notes an `xlsx_set_cells` call writes (round 61, #9; decision
//! xlsx-cell-notes-2026-12-11): each item's `comment` -- with or without a value -- checked
//! (a plain cell address, text within a cell's limit, an author on one line, a cell named
//! once, the host's write policy), then written by [`ooxml_sheets::notes`] on the package
//! the call's values left, in the same step; the reply's `notes`: the cells added, replaced,
//! removed, already so, absent and shaped, each list cut at the host's limit and counted.
//!
//! What `xlsx_read comments=true` reads (`comment: {author, text}`) is what is written here.
//!
//! Must not: name a note's text in a reply or a refusal.

use super::super::guards::Guards;
use super::super::{Head, Prepared, Refusals};
use super::{target, Labels};
use crate::args::SetCellsComment;
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::notes::{with_notes, NoteOutcome, NoteWrite, NotesError, MAX_AUTHOR, MAX_NOTE_TEXT};
use ooxml_sheets::Cell;
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::collections::HashSet;

/// One item's note, as the call gives it.
#[derive(Debug, Clone)]
pub(super) struct NoteItem {
    pub(super) address: String,
    pub(super) text: String,
    pub(super) author: Option<String>,
}

impl NoteItem {
    pub(super) fn of(address: &str, comment: &SetCellsComment) -> NoteItem {
        NoteItem {
            address: address.to_owned(),
            text: comment.text.clone(),
            author: comment.author.clone(),
        }
    }
}

/// One sheet's notes to write: the sheet, its writes and each write's label.
type SheetNotes<'h> = (&'h SheetEntry, Vec<NoteWrite>, Vec<String>);

/// The reply's lists of cells, by outcome, in their order.
const LISTS: [&str; 6] = ["added", "replaced", "removed", "unchanged", "absent", "shaped"];

/// The notes of the call written on `prepared`'s package (the head's where the values
/// changed nothing), every refusal noted in `refusals` before anything is written: the
/// prepared edit with the notes' package, reads and reply.
pub(super) fn write_notes(
    head: &Head<'_>,
    guards: &Guards,
    items: &[NoteItem],
    limit: usize,
    mut prepared: Prepared,
    refusals: &mut Refusals,
) -> Result<Prepared, ToolError> {
    let by_sheet = checked(head, guards, items, refusals);
    if refusals.any() {
        return Ok(prepared);
    }
    let mut package = prepared.package.clone().unwrap_or_else(|| head.package.clone());
    let mut changed = false;
    let mut lists: Vec<Vec<String>> = vec![Vec::new(); LISTS.len()];
    for (sheet, writes, shown) in &by_sheet {
        let done = match with_notes(head.book, &package, sheet, writes, head.office) {
            Ok(done) => done,
            Err(NotesError::Sheets(error)) => return Err(ToolError::internal(error.to_string(), WHERE)),
            Err(error) => {
                refused(error, writes, shown, refusals);
                continue;
            }
        };
        for ((_, outcome), label) in done.outcomes.iter().zip(shown) {
            let at = match outcome {
                NoteOutcome::Added => 0,
                NoteOutcome::Replaced => 1,
                NoteOutcome::Removed => 2,
                NoteOutcome::Unchanged => 3,
                NoteOutcome::Absent => 4,
            };
            if let Some(list) = lists.get_mut(at) {
                list.push(label.clone());
            }
        }
        let mut labels = Labels::default();
        if let Some(list) = lists.get_mut(5) {
            list.extend(done.shaped.iter().map(|c| labels.of(sheet, *c)));
        }
        prepared.reads.extend(done.read);
        if let Some(next) = done.package {
            package = next;
            changed = true;
        }
    }
    if refusals.any() {
        return Ok(prepared);
    }
    if let Some(out) = prepared.out.as_object_mut() {
        out.insert("notes".into(), reply(&lists, limit));
    }
    if changed {
        prepared.package = Some(package);
        // the facts carried were made for the values' package, which the notes changed
        prepared.carried = None;
    }
    prepared.reads.sort();
    prepared.reads.dedup();
    Ok(prepared)
}

/// The call's notes checked, grouped by sheet; each problem noted in `refusals`.
fn checked<'h>(
    head: &'h Head<'_>,
    guards: &Guards,
    items: &[NoteItem],
    refusals: &mut Refusals,
) -> Vec<SheetNotes<'h>> {
    let mut by_sheet: Vec<SheetNotes<'h>> = Vec::new();
    let mut seen: HashSet<(String, Cell)> = HashSet::new();
    let mut labels = Labels::default();
    for item in items {
        let Some((sheet, cell)) = target(head, &item.address, refusals) else {
            continue;
        };
        let label = labels.of(sheet, cell);
        let Some(part) = sheet
            .part
            .clone()
            .filter(|_| sheet.kind.as_deref() == Some("worksheet"))
        else {
            refusals.add("not_a_worksheet", &label, None);
            continue;
        };
        if !seen.insert((part.clone(), cell)) {
            refusals.add("duplicate_cell", &label, Some("a cell's comment is given twice".into()));
            continue;
        }
        if item.text.chars().count() > MAX_NOTE_TEXT {
            refusals.add(
                "text_too_long",
                &label,
                Some("a note holds at most 32,767 characters".into()),
            );
            continue;
        }
        if item
            .author
            .as_deref()
            .is_some_and(|a| a.chars().count() > MAX_AUTHOR || a.contains(['\n', '\r']))
        {
            let why = "a comment's author is text of at most 255 characters on one line";
            refusals.add("bad_value", &label, Some(why.into()));
            continue;
        }
        if !guards.writable(&part, cell) {
            refusals.add("not_writable", &label, None);
            continue;
        }
        let write = NoteWrite {
            cell,
            text: (!item.text.is_empty()).then(|| item.text.clone()),
            author: item.author.clone(),
        };
        match by_sheet.iter_mut().find(|(s, _, _)| s.part == sheet.part) {
            Some((_, writes, shown)) => {
                writes.push(write);
                shown.push(label);
            }
            None => by_sheet.push((sheet, vec![write], vec![label])),
        }
    }
    by_sheet
}

/// A sheet's notes refused: each threaded comment's cell, or the sheet.
fn refused(error: NotesError, writes: &[NoteWrite], shown: &[String], refusals: &mut Refusals) {
    let first = shown.first().cloned().unwrap_or_default();
    match error {
        NotesError::Threaded(cells) => {
            for cell in cells {
                let why = "reply to the threaded comment or delete it in Excel; a note is not written over one";
                refusals.add("threaded_comment", &shown_of(writes, shown, cell), Some(why.into()));
            }
        }
        NotesError::Protected => refusals.add(
            "protected",
            &first,
            Some(
                "the sheet is protected with its objects (sheetProtection objects), notes among them: a note is \
                 written once the sheet is unprotected or protected allowing objects"
                    .into(),
            ),
        ),
        NotesError::Drawing(why) => refusals.add("not_measured", &first, Some(why)),
        NotesError::Sheets(error) => refusals.add("not_measured", &first, Some(error.to_string())),
    }
}

/// The reply's `notes`: each list of cells not empty, cut at `limit` and counted.
fn reply(lists: &[Vec<String>], limit: usize) -> Value {
    let mut reply = Map::new();
    for (name, found) in LISTS.iter().zip(lists) {
        if found.is_empty() {
            continue;
        }
        reply.insert(
            (*name).into(),
            Value::from(found.iter().take(limit).cloned().collect::<Vec<_>>()),
        );
        if found.len() > limit {
            reply.insert(format!("{name}_cut"), Value::from(found.len() - limit));
        }
    }
    Value::Object(reply)
}

/// The label a write of `cell` was given.
fn shown_of(writes: &[NoteWrite], shown: &[String], cell: Cell) -> String {
    writes
        .iter()
        .position(|w| w.cell == cell)
        .and_then(|at| shown.get(at).cloned())
        .unwrap_or_default()
}

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:set_cells:notes";
