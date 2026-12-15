//! Owns: the guards a cell write meets before its value is looked at, as xlsx-agent 0.1.43's
//! `edit/cells.py` `_Check` asks them, read once per call ([`Guards`]): a protected sheet's
//! locked cells (`protected`, the sheet's unlocked cells and the way out, `edit/protection.py`),
//! a declared table's free capacity rows (`capacity_row`: a new row is started by key), and
//! the host's write policies (`not_writable`; `formulas_not_allowed` for a formula written,
//! or one written over; `bad_policy` for a policy naming what the workbook lacks).
//!
//! Measured (Excel for Mac 16.106, 2026-12-06, `excel/observations/protection-excel.json`):
//! Excel writes and clears unlocked cells of a protected sheet, formulas too, and leaves
//! locked ones as they are, whatever the protection's options; `sheet="0"` or no `sheet`
//! protects nothing.
//!
//! Must not: write a cell, or name a cell's value in a refusal.

use super::{edit_error, Head, Refusals};
use ooxml_sheets::address::quote_sheet;
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::config::WritePolicy;
use ooxml_sheets::policy::{Allowed, PolicyError};
use ooxml_sheets::write::Locked;
use ooxml_sheets::{Area, Cell, WorkbookWriter};
use ooxml_tools::{ToolError, TryCall, WayOut};
use serde_json::{Map, Value};
use std::collections::hash_map::Entry;
use std::collections::HashMap;

/// The most unlocked ranges a `protected` refusal lists (0.1's `MAX_HINTS`).
const MAX_HINTS: usize = 8;

/// What one call's guards read once: the policies resolved, the free capacity rows, the
/// cell formats' locks, each protected sheet's refusal detail.
pub(crate) struct Guards {
    allowed: Option<Allowed>,
    free: HashMap<String, Vec<Area>>,
    locks: Option<Locked>,
    hints: HashMap<String, String>,
}

impl Guards {
    /// The guards of a call on `head` under `policies` (none: the host's own writes).
    ///
    /// # Errors
    /// `bad_policy` (0.1's words) for a policy naming a sheet, table or column the
    /// workbook does not have; an unreadable workbook's.
    pub(crate) fn new(head: &Head<'_>, policies: &[WritePolicy], doc: &str) -> Result<Guards, ToolError> {
        let allowed = if policies.is_empty() {
            None
        } else {
            match Allowed::resolve(head.book, (head.regions, head.sources, head.settings), policies) {
                Ok(allowed) => Some(allowed),
                Err(PolicyError::Refused(refused)) => {
                    return Err(edit_error(
                        "bad_policy",
                        Some(refused.message),
                        &[],
                        &[],
                        0,
                        &[],
                        describe(doc),
                    ))
                }
                Err(PolicyError::Unreadable(message)) => return Err(ToolError::internal(message, WHERE)),
            }
        };
        Ok(Guards {
            allowed,
            free: free_rows(head),
            locks: None,
            hints: HashMap::new(),
        })
    }

    /// Whether `cell` of `sheet` (stored as `name`, its part `part`) may be written, by
    /// the sheet's protection (`protected`: whether it is on), the free capacity rows (but
    /// for a cell of a new row the call starts, `new_row`) and the policies (0.1's order);
    /// refused, the refusal noted (the cell named by `label`), when not.
    ///
    /// # Errors
    /// The writer's, for a sheet or cell that cannot be read.
    pub(crate) fn allows(
        &mut self,
        writer: &mut WorkbookWriter,
        (sheet, part, protected): (&SheetEntry, &str, bool),
        (cell, new_row): (Cell, bool),
        label: &dyn Fn() -> String,
        refusals: &mut Refusals,
    ) -> Result<bool, ToolError> {
        if protected && self.locked(writer, sheet, cell)? {
            let hint = self.hints.get(part).cloned();
            refusals.add("protected", &label(), hint);
            return Ok(false);
        }
        if !new_row
            && self
                .free
                .get(part)
                .is_some_and(|a| a.iter().any(|area| area.contains(cell)))
        {
            // The item's `row`, not 0.1's Python `allocate` (`keyed-way-out-row-2026-12-06`).
            refusals.add(
                "capacity_row",
                &label(),
                Some("start the row by its key: a value as t:<table>/<key>/<column> with this row as its row".into()),
            );
            return Ok(false);
        }
        if self.allowed.as_ref().is_some_and(|a| !a.allows(part, cell)) {
            refusals.add("not_writable", &label(), None);
            return Ok(false);
        }
        Ok(true)
    }

    /// Whether these guards let every cell of the sheet part `part` be written, its
    /// protection aside: no free capacity row there and no policy.
    pub(crate) fn guards_nothing(&self, part: &str) -> bool {
        self.allowed.is_none() && self.free.get(part).is_none_or(Vec::is_empty)
    }

    /// Whether the policies let `cell` of the sheet part `part` be written (0.1's
    /// `Allowed.allows`; without a policy, every cell).
    pub(crate) fn writable(&self, part: &str, cell: Cell) -> bool {
        !matches!(&self.allowed, Some(allowed) if !allowed.allows(part, cell))
    }

    /// Whether the policies let a value be written where `formula` (a formula written) and
    /// `over` (the cell holds one) say; refused, noted, when not.
    pub(crate) fn formulas(
        &self,
        formula: bool,
        over: bool,
        label: &dyn Fn() -> String,
        refusals: &mut Refusals,
    ) -> bool {
        let Some(allowed) = &self.allowed else { return true };
        if !allowed.formulas && formula {
            refusals.add("formulas_not_allowed", &label(), None);
            return false;
        }
        if !allowed.replace_formulas && over {
            refusals.add(
                "formulas_not_allowed",
                &label(),
                Some("the cell holds one, and the policy writes over none".into()),
            );
            return false;
        }
        true
    }

    /// Whether `cell` of the protected `sheet` is locked, its refusal detail kept the first
    /// time one is.
    fn locked(&mut self, writer: &mut WorkbookWriter, sheet: &SheetEntry, cell: Cell) -> Result<bool, ToolError> {
        let name = sheet.stored_name();
        if self.locks.is_none() {
            self.locks = Some(writer.locks().map_err(internal)?);
        }
        let Some(locks) = &self.locks else { return Ok(true) };
        if !writer.locked(name, cell, locks).map_err(internal)? {
            return Ok(false);
        }
        let part = sheet.part.clone().unwrap_or_default();
        if let Entry::Vacant(vacant) = self.hints.entry(part) {
            let label = quote_sheet(&sheet.name).unwrap_or_else(|_| sheet.name.clone());
            let (shown, more) = writer.unlocked(name, locks, &label, MAX_HINTS).map_err(internal)?;
            vacant.insert(protected_detail(&label, &shown, more));
        }
        Ok(true)
    }
}

/// A locked cell's refusal detail (0.1's `protection.refusal`): why, the sheet's unlocked
/// cells, and the way out (`protected-way-out-2026-12-06`: 0.1 named `wb.unprotect_sheet`;
/// since round 61 `xlsx_manage_sheets` unprotects).
fn protected_detail(label: &str, shown: &[String], more: bool) -> String {
    let place = if shown.is_empty() {
        "; it has no unlocked cells".to_owned()
    } else {
        format!(
            "; its unlocked cells: {}{}",
            shown.join(", "),
            if more { " and more" } else { "" }
        )
    };
    format!(
        "the cell is locked (sheet {label}'s sheetProtection): only unlocked cells are written{place}. Write \
         the unlocked cells; a locked cell is written once the sheet is unprotected (xlsx_manage_sheets action \
         unprotect, with its password) or the cell unlocked"
    )
}

/// The free capacity rows of every declared table with a capacity, by sheet part (0.1's
/// `keys.free_rows`): the cells an address may not name.
fn free_rows(head: &Head<'_>) -> HashMap<String, Vec<Area>> {
    let mut out: HashMap<String, Vec<Area>> = HashMap::new();
    for region in head.regions.declared() {
        let Some(room) = region.capacity_rows() else { continue };
        if room.last >= room.end {
            continue;
        }
        let Some(part) = head
            .book
            .sheets()
            .iter()
            .find(|s| s.name == room.sheet)
            .and_then(|s| s.part.clone())
        else {
            continue;
        };
        out.entry(part).or_default().push(Area {
            first: Cell {
                row: room.last + 1,
                column: room.left,
            },
            last: Cell {
                row: room.end,
                column: room.right,
            },
        });
    }
    out
}

/// `bad_policy`'s way out: what the session may write (`describe`'s `writable`); a sheet
/// operation's where 0.1 offered none.
pub(crate) fn describe(doc: &str) -> WayOut {
    let mut arguments = Map::new();
    arguments.insert("doc".into(), Value::from(doc));
    WayOut::call(TryCall {
        tool: "describe".into(),
        arguments,
        fill: Vec::new(),
    })
}

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:guards";

fn internal(error: ooxml_sheets::SheetsError) -> ToolError {
    ToolError::internal(error.to_string(), WHERE)
}
