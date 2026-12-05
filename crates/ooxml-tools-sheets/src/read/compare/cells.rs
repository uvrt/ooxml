//! Owns: every cell compared by address, formulas by their text (xlsx-agent 0.1.43's
//! `integrity.compare_cells`, `xlsx_compare`'s `cells`): over every sheet both workbooks have
//! (by id, else by name), each cell that differs, by kind ([`KINDS`]): a formula changed --
//! compared as normalised, a shared member as its expanded text --, become a value, a value
//! become a formula, a formula removed or added, a value changed, a cached value changed
//! under the same formula. A cell hidden from the model is not compared. With `formula_text`,
//! each side's formula, unless a redaction matches it or it reaches a hidden cell
//! (`withheld`). Against `a`'s write policies, the changes they do not allow ([`CellsDiff`]'s
//! `outside`). Structural changes are listed apart ([`super::structure`]). Listed bounded
//! ([`CellsDiff::json`]): counts, each kind's cells as capped ranges, the first structural
//! changes.
//!
//! Must not: change a workbook; give a formula's text but on a change, when asked.

use super::super::read_error;
use super::structure::{names, sheet_structure, structure_counts, withheld, StructureChange};
use crate::call::BookCall;
use crate::ranges::{by_sheet, capped, MAX_RANGES};
use crate::refusals::config_refused;
use ooxml_base::pystr::casefold;
use ooxml_sheets::address::format_cell;
use ooxml_sheets::address::format_sheet;
use ooxml_sheets::cells::{stored_sheet, Stored, StoredCell};
use ooxml_sheets::formula::{normalise, shift};
use ooxml_sheets::policy::{Allowed, PolicyError};
use ooxml_sheets::source::SourceError;
use ooxml_sheets::Cell;
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap};

/// Every kind of change a cell can show, in the order they are counted.
const KINDS: [&str; 7] = [
    "formula_changed",
    "formula_to_literal",
    "literal_to_formula",
    "formula_removed",
    "formula_added",
    "value_changed",
    "cache_changed",
];
/// The kinds that write a formula, and those that replace one.
const FORMULA_WRITTEN: [&str; 3] = ["formula_changed", "literal_to_formula", "formula_added"];
const FORMULA_REPLACED: [&str; 3] = ["formula_changed", "formula_to_literal", "formula_removed"];
/// The sheet types that hold cells.
const CELL_SHEETS: [&str; 3] = ["worksheet", "macrosheet", "dialogsheet"];

/// One cell that differs: its sheet as an address writes it (`b`'s name), row, column, kind
/// and, when asked, each side's formula (`None`: none, or withheld).
#[derive(Debug)]
pub(super) struct CellEdit {
    pub(super) sheet: String,
    pub(super) row: u32,
    pub(super) column: u32,
    pub(super) kind: &'static str,
    pub(super) a: Option<String>,
    pub(super) b: Option<String>,
    pub(super) withheld: bool,
}

impl CellEdit {
    pub(super) fn address(&self) -> String {
        format_cell(&self.sheet, self.row, self.column)
    }
}

/// Every shared sheet's cells compared (see the module's notes).
#[derive(Debug)]
pub(super) struct CellsDiff {
    /// The sheets compared, as `b` names them.
    pub(super) sheets: Vec<String>,
    /// The cells that differ, sheet by sheet, in row then column order.
    pub(super) edits: Vec<CellEdit>,
    /// Those `a`'s policies do not allow, by place in `edits` (`None`: no policy).
    pub(super) outside: Option<Vec<usize>>,
    /// With a policy, the sheets added, removed or renamed.
    pub(super) sheets_outside: usize,
    /// Whether the edits carry their formulas.
    pub(super) formula_text: bool,
    /// The structural changes: names, then each sheet's merges, validations and conditional
    /// formats.
    pub(super) structure: Vec<StructureChange>,
}

impl CellsDiff {
    /// The changes counted by kind, in [`KINDS`] order (zeros left out).
    pub(super) fn counts<'e>(&self, edits: impl Iterator<Item = &'e CellEdit>) -> Vec<(&'static str, usize)> {
        let mut found: HashMap<&str, usize> = HashMap::new();
        for edit in edits {
            *found.entry(edit.kind).or_default() += 1;
        }
        KINDS.iter().filter_map(|k| found.get(k).map(|n| (*k, *n))).collect()
    }

    /// The changes outside the policy.
    fn outside_edits(&self) -> impl Iterator<Item = &CellEdit> {
        self.outside.iter().flatten().filter_map(|at| self.edits.get(*at))
    }

    /// Counts, each kind's cells as capped ranges, and what is outside the policy (0.1's
    /// `CellsDiff.as_dict`): addresses and kinds only.
    pub(super) fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("sheets".into(), Value::from(self.sheets.len()));
        out.insert("counts".into(), counts_json(&self.counts(self.edits.iter())));
        by_kind(self, &self.edits.iter().collect::<Vec<_>>(), &mut out);
        if !self.structure.is_empty() {
            let mut shown = Map::new();
            shown.insert("counts".into(), counts_json(&structure_counts(&self.structure)));
            let changes = self.structure.iter().take(MAX_RANGES).map(StructureChange::json);
            shown.insert("changes".into(), changes.collect());
            if self.structure.len() > MAX_RANGES {
                shown.insert("cut".into(), Value::from(self.structure.len() - MAX_RANGES));
            }
            out.insert("structure".into(), Value::Object(shown));
        }
        if let Some(outside) = &self.outside {
            let mut shown = Map::new();
            shown.insert("count".into(), Value::from(outside.len()));
            if !outside.is_empty() {
                shown.insert("counts".into(), counts_json(&self.counts(self.outside_edits())));
                let (ranges, cut, _) = capped(&by_sheet(
                    self.outside_edits().map(|e| (e.sheet.as_str(), e.row, e.column)),
                ));
                shown.insert("cells".into(), ranges_json(ranges));
                if cut > 0 {
                    shown.insert("cut".into(), Value::from(cut));
                }
            }
            if self.sheets_outside > 0 {
                shown.insert("sheets".into(), Value::from(self.sheets_outside));
            }
            if !self.structure.is_empty() {
                shown.insert("structure".into(), Value::from(self.structure.len()));
            }
            out.insert("outside".into(), Value::Object(shown));
        }
        Value::Object(out)
    }

    /// How many changes are outside the policy, the sheets' and the structure's with them.
    pub(super) fn outside_count(&self) -> Option<usize> {
        self.outside
            .as_ref()
            .map(|o| o.len() + self.structure.len() + self.sheets_outside)
    }

    /// Every cell change and structural change counted by kind (zeros left out).
    pub(super) fn totals(&self) -> Vec<(&'static str, usize)> {
        let mut out = self.counts(self.edits.iter());
        out.extend(structure_counts(&self.structure));
        out
    }
}

fn counts_json(counts: &[(&'static str, usize)]) -> Value {
    Value::Object(counts.iter().map(|(k, n)| ((*k).to_owned(), Value::from(*n))).collect())
}

fn ranges_json(ranges: Vec<(String, Vec<String>)>) -> Value {
    Value::Object(ranges.into_iter().map(|(s, r)| (s, Value::from(r))).collect())
}

/// Each kind's cells as capped ranges (`cells`), and the ranges cut by kind (`cut`).
fn by_kind(diff: &CellsDiff, edits: &[&CellEdit], out: &mut Map<String, Value>) {
    let (mut cells, mut cuts) = (Map::new(), Map::new());
    for (kind, _) in diff.counts(edits.iter().copied()) {
        let of_kind = edits.iter().filter(|e| e.kind == kind);
        let (ranges, cut, _) = capped(&by_sheet(of_kind.map(|e| (e.sheet.as_str(), e.row, e.column))));
        cells.insert(kind.to_owned(), ranges_json(ranges));
        if cut > 0 {
            cuts.insert(kind.to_owned(), Value::from(cut));
        }
    }
    if !cells.is_empty() {
        out.insert("cells".into(), Value::Object(cells));
    }
    if !cuts.is_empty() {
        out.insert("cut".into(), Value::Object(cuts));
    }
}

/// `a` (the older) against `b` (the newer), cell by cell (see the module's notes);
/// `sheet_changes` the sheets added, removed or renamed.
pub(super) fn compare_cells(
    a: &BookCall<'_>,
    b: &BookCall<'_>,
    formula_text: bool,
    sheet_changes: usize,
) -> Result<CellsDiff, ToolError> {
    let allowed = if a.policies.is_empty() {
        None
    } else {
        Some(
            Allowed::resolve(a.book, (a.regions, a.sources, a.settings), a.policies).map_err(|error| match error {
                PolicyError::Refused(refused) => config_refused(&refused),
                PolicyError::Unreadable(message) => ToolError::internal(message, "xlsx_compare"),
            })?,
        )
    };
    let earlier: HashMap<_, _> = a
        .book
        .sheets()
        .iter()
        .filter(|s| holds_cells(a, s))
        .map(|s| (ident(s), s))
        .collect();
    let mut diff = CellsDiff {
        sheets: Vec::new(),
        edits: Vec::new(),
        outside: None,
        sheets_outside: 0,
        formula_text,
        structure: Vec::new(),
    };
    let mut parts: HashMap<String, String> = HashMap::new();
    for sheet in b.book.sheets().iter().filter(|s| holds_cells(b, s)) {
        let Some(other) = earlier.get(&ident(sheet)) else {
            continue;
        };
        let name = format_sheet(Some(&sheet.name), sheet.id.and_then(|i| u32::try_from(i).ok())).unwrap_or_default();
        diff.sheets.push(name.clone());
        parts.insert(name.clone(), other.part.clone().unwrap_or_default());
        compare_sheet((a, other), (b, sheet), &name, &mut diff)?;
    }
    let mut structure = names(a, b, formula_text)?;
    structure.append(&mut diff.structure);
    diff.structure = structure;
    if let Some(allowed) = allowed {
        let outside = diff.edits.iter().enumerate().filter(|(_, e)| {
            let part = parts.get(&e.sheet).map_or("", String::as_str);
            is_outside(e, &allowed, part)
        });
        diff.outside = Some(outside.map(|(at, _)| at).collect());
        diff.sheets_outside = sheet_changes;
    }
    Ok(diff)
}

/// A sheet that holds cells, and is not withheld from the model.
fn holds_cells(call: &BookCall<'_>, sheet: &ooxml_sheets::book::SheetEntry) -> bool {
    sheet.part.is_some()
        && sheet.kind.as_deref().is_some_and(|k| CELL_SHEETS.contains(&k))
        && !call.regions.sheet_withheld(&sheet.name)
}

fn ident(sheet: &ooxml_sheets::book::SheetEntry) -> (Option<i64>, String) {
    match sheet.id {
        Some(id) => (Some(id), String::new()),
        None => (None, casefold(&sheet.name)),
    }
}

fn is_outside(edit: &CellEdit, allowed: &Allowed, part: &str) -> bool {
    if edit.kind == "cache_changed" {
        return false;
    }
    if !allowed.allows(
        part,
        Cell {
            row: edit.row,
            column: edit.column,
        },
    ) {
        return true;
    }
    if !allowed.formulas && FORMULA_WRITTEN.contains(&edit.kind) {
        return true;
    }
    !allowed.replace_formulas && FORMULA_REPLACED.contains(&edit.kind)
}

/// A sheet and its workbook.
type Side<'s, 'c> = (&'s BookCall<'c>, &'s ooxml_sheets::book::SheetEntry);

/// One sheet's cells compared, each change added to `diff` (0.1's `integrity._sheet`).
fn compare_sheet(old: Side<'_, '_>, new: Side<'_, '_>, name: &str, diff: &mut CellsDiff) -> Result<(), ToolError> {
    let read = |(call, sheet): Side<'_, '_>| {
        stored_sheet(call.book, sheet).map_err(|e| read_error(call, SourceError::from(e)))
    };
    let (sheet_a, sheet_b) = (read(old)?, read(new)?);
    diff.structure.extend(sheet_structure(
        (old.0, &old.1.name, &sheet_a.structure),
        (new.0, &new.1.name, &sheet_b.structure),
        name,
        diff.formula_text,
    ));
    let (cells_a, cells_b) = (&sheet_a.cells, &sheet_b.cells);
    let hidden: Vec<_> = [old, new]
        .iter()
        .flat_map(|(call, sheet)| call.regions.withheld(&sheet.name))
        .collect();
    let places: BTreeSet<&(u32, u32)> = cells_a.keys().chain(cells_b.keys()).collect();
    for &(row, column) in places {
        let cell = Cell { row, column };
        if hidden.iter().any(|area| area.contains(cell)) {
            continue;
        }
        let (one, two) = (cells_a.get(&(row, column)), cells_b.get(&(row, column)));
        let Some(kind) = kind(one, two) else { continue };
        let mut edit = CellEdit {
            sheet: name.to_owned(),
            row,
            column,
            kind,
            a: None,
            b: None,
            withheld: false,
        };
        if diff.formula_text {
            for ((call, sheet), state, slot) in [(old, one, &mut edit.a), (new, two, &mut edit.b)] {
                let text = state.and_then(|s| s.formula.as_ref()).and_then(text_of);
                match text {
                    Some(text) if withheld(call, &sheet.name, &text, cell) => edit.withheld = true,
                    text => *slot = text,
                }
            }
        }
        diff.edits.push(edit);
    }
    Ok(())
}

/// How a cell changed, if it did (0.1's `integrity._kind`).
fn kind(one: Option<&StoredCell>, two: Option<&StoredCell>) -> Option<&'static str> {
    let (fa, fb) = (
        one.and_then(|c| c.formula.as_ref()),
        two.and_then(|c| c.formula.as_ref()),
    );
    let (va, vb) = (one.and_then(|c| c.value.as_ref()), two.and_then(|c| c.value.as_ref()));
    match (fa, fb) {
        (Some(fa), Some(fb)) => {
            if fa != fb && compared(fa) != compared(fb) {
                Some("formula_changed")
            } else {
                (va != vb).then_some("cache_changed")
            }
        }
        (Some(_), None) => Some(if vb.is_some() {
            "formula_to_literal"
        } else {
            "formula_removed"
        }),
        (None, Some(_)) => Some(if va.is_some() {
            "literal_to_formula"
        } else {
            "formula_added"
        }),
        (None, None) => (va != vb).then_some("value_changed"),
    }
}

/// A formula as stored, as it is compared: its text normalised, a shared member's as its
/// expanded text (by its group's text and place when that cannot be moved).
fn compared(formula: &Stored) -> Stored {
    match formula {
        Stored::Normal(text) => Stored::Normal(normalise(text)),
        Stored::Member { text, rows, columns } => match shift(text, *rows, *columns) {
            Ok(moved) => Stored::Normal(normalise(&moved)),
            Err(_) => Stored::Member {
                text: normalise(text),
                rows: *rows,
                columns: *columns,
            },
        },
        Stored::Array { text, reference } => Stored::Array {
            text: normalise(text),
            reference: reference.clone(),
        },
        Stored::DataTable {
            reference,
            attributes,
            text,
        } => Stored::DataTable {
            reference: reference.clone(),
            attributes: attributes.clone(),
            text: normalise(text),
        },
        other => other.clone(),
    }
}

/// A formula's text as its cell holds it (a shared member's expanded); `None` for a block's
/// other cell, or text that cannot be moved.
fn text_of(formula: &Stored) -> Option<String> {
    match formula {
        Stored::Normal(text) | Stored::Array { text, .. } => Some(text.clone()),
        Stored::DataTable { text, .. } => (!text.is_empty()).then(|| text.clone()),
        Stored::Member { text, rows, columns } => shift(text, *rows, *columns).ok(),
        Stored::Block(_) | Stored::Shared(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{kind, Stored, StoredCell};
    use ooxml_sheets::cells::StoredValue;

    fn cell(formula: Option<Stored>, value: Option<f64>) -> StoredCell {
        StoredCell {
            formula,
            value: value.map(StoredValue::Number),
        }
    }

    #[test]
    fn formulas_are_compared_normalised_and_a_member_as_its_expanded_text() {
        let normal = |t: &str| Some(Stored::Normal(t.to_owned()));
        let same = (
            cell(normal("SUM(A1:A5)"), Some(1.0)),
            cell(normal(" sum( a1:a5 )"), Some(1.0)),
        );
        assert_eq!(kind(Some(&same.0), Some(&same.1)), None);
        let member = Some(Stored::Member {
            text: "A1*2".into(),
            rows: 2,
            columns: 0,
        });
        assert_eq!(
            kind(
                Some(&cell(member.clone(), Some(1.0))),
                Some(&cell(normal("a3*2"), Some(2.0)))
            ),
            Some("cache_changed")
        );
        assert_eq!(
            kind(Some(&cell(member, None)), Some(&cell(normal("A4*2"), None))),
            Some("formula_changed")
        );
        assert_eq!(
            kind(Some(&cell(normal("A1"), Some(1.0))), Some(&cell(None, Some(1.0)))),
            Some("formula_to_literal")
        );
        assert_eq!(kind(Some(&cell(normal("A1"), None)), None), Some("formula_removed"));
        assert_eq!(kind(None, Some(&cell(normal("A1"), None))), Some("formula_added"));
        assert_eq!(
            kind(Some(&cell(None, Some(1.0))), Some(&cell(normal("A1"), None))),
            Some("literal_to_formula")
        );
        assert_eq!(kind(Some(&cell(None, Some(1.0))), None), Some("value_changed"));
        assert_eq!(
            kind(Some(&cell(None, Some(f64::NAN))), Some(&cell(None, Some(f64::NAN)))),
            Some("value_changed")
        );
    }
}
