//! Owns: every cell compared by address, formulas by their text (xlsx-agent 0.1.43's
//! `integrity.compare_cells`, `xlsx_compare`'s `cells`): over every sheet both workbooks have
//! (by id, else by name), each cell that differs, by kind ([`KINDS`]): a formula changed --
//! compared as normalised, a shared member as its expanded text --, become a value, a value
//! become a formula, a formula removed or added, a value changed, a cached value changed
//! under the same formula: each side's as every read gives it, calculated where it has no saved
//! one a read keeps ([`ByPlace`]), and not compared where a side has none. A cell hidden from
//! the model is not compared. With `formula_text`, each side's formula, unless a redaction matches it or it reaches a hidden cell
//! (`withheld`). Against `a`'s write policies, the changes they do not allow ([`CellsDiff`]'s
//! `outside`). Structural changes are listed apart ([`super::structure`]). Listed bounded
//! ([`CellsDiff::json`]): counts, each kind's cells as capped ranges, the first structural
//! changes.
//!
//! Must not: change a workbook; give a formula's text but on a change, when asked.

use super::super::calculate::{ByPlace, BATCH, WHOLE_WORKBOOK};
use super::super::read_error;
use super::structure::{names, sheet_structure, structure_counts, withheld, StructureChange};
use crate::call::BookCall;
use crate::ranges::{by_sheet, capped, MAX_RANGES};
use crate::refusals::config_refused;
use ooxml_base::pystr::casefold;
use ooxml_formula::{normalise, shift};
use ooxml_sheets::address::format_cell;
use ooxml_sheets::address::format_sheet;
use ooxml_sheets::book::{decode_xstring, Cache};
use ooxml_sheets::calculated::Serving;
use ooxml_sheets::cells::{stored_sheet, Stored, StoredCell, StoredSheet, StoredValue, TypedCell};
use ooxml_sheets::policy::{Allowed, PolicyError};
use ooxml_sheets::source::{SourceError, Uncalculated};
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
    /// The cells of one formula not compared, a side without a value; and those compared by an
    /// old one.
    pub(super) not_compared: usize,
    pub(super) old_values: usize,
    /// Why cells of one formula are not calculated, `a`'s and `b`'s.
    pub(super) uncalculated: (Uncalculated, Uncalculated),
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
    pub(super) fn json(&self) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("sheets".into(), Value::from(self.sheets.len()));
        out.insert("counts".into(), counts_json(&self.counts(self.edits.iter())));
        for (name, n) in [("not_compared", self.not_compared), ("old_values", self.old_values)] {
            if n > 0 {
                out.insert(name.into(), Value::from(n));
            }
        }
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
        out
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
        not_compared: 0,
        old_values: 0,
        uncalculated: Default::default(),
    };
    let mut calculated = [a, b].map(|call| ByPlace::new(call, WHOLE_WORKBOOK));
    let mut parts: HashMap<String, String> = HashMap::new();
    for sheet in b.book.sheets().iter().filter(|s| holds_cells(b, s)) {
        let Some(other) = earlier.get(&ident(sheet)) else {
            continue;
        };
        let name = format_sheet(Some(&sheet.name), sheet.id.and_then(|i| u32::try_from(i).ok())).unwrap_or_default();
        diff.sheets.push(name.clone());
        parts.insert(name.clone(), other.part.clone().unwrap_or_default());
        compare_sheet((a, other), (b, sheet), &name, &mut calculated, &mut diff)?;
    }
    diff.uncalculated = calculated.map(|c| c.why).into();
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
fn compare_sheet(
    old: Side<'_, '_>,
    new: Side<'_, '_>,
    name: &str,
    [calculated_a, calculated_b]: &mut [ByPlace<'_>; 2],
    diff: &mut CellsDiff,
) -> Result<(), ToolError> {
    let read = |(call, sheet): Side<'_, '_>| {
        stored_sheet(call.book, sheet).map_err(|e| read_error(call, SourceError::from(e)))
    };
    let (mut sheet_a, mut sheet_b) = (read(old)?, read(new)?);
    diff.structure.extend(sheet_structure(
        (old.0, &old.1.name, &sheet_a.structure),
        (new.0, &new.1.name, &sheet_b.structure),
        name,
        diff.formula_text,
    ));
    let hidden: Vec<_> = [old, new]
        .iter()
        .flat_map(|(call, sheet)| call.regions.withheld(&sheet.name))
        .collect();
    let shown = |(row, column): &(u32, u32)| {
        let (row, column) = (*row, *column);
        !hidden.iter().any(|area| area.contains(Cell { row, column }))
    };
    let places: BTreeSet<(u32, u32)> = sheet_a.cells.keys().chain(sheet_b.cells.keys()).copied().collect();
    let any = sheet_a.asks || sheet_b.asks;
    let mut asking = Vec::new();
    for place in places.iter().filter(|place| any && shown(place)) {
        let (one, two) = (sheet_a.cells.get(place), sheet_b.cells.get(place));
        if [one, two].into_iter().flatten().any(asks) && one_formula(one, two) {
            asking.push(*place);
        }
    }
    for places in asking.chunks(BATCH) {
        give(old, &mut sheet_a, places, calculated_a)?;
        give(new, &mut sheet_b, places, calculated_b)?;
    }
    for (row, column) in places.into_iter().filter(shown) {
        let cell = Cell { row, column };
        let (one, two) = (sheet_a.cells.get(&(row, column)), sheet_b.cells.get(&(row, column)));
        let kind = match kind(one, two) {
            Compared::Same => continue,
            Compared::NoValue => {
                diff.not_compared += 1;
                continue;
            }
            Compared::Old(kind) => {
                diff.old_values += 1;
                kind
            }
            Compared::Changed(kind) => Some(kind),
        };
        let Some(kind) = kind else { continue };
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

/// Whether a formula's value is to be calculated, or may be gone with that of the block's first
/// cell.
fn asks(cell: &StoredCell) -> bool {
    cell.cache.map_or(cell.filled.is_some(), Serving::calculates)
}

/// The cells at `places` of a sheet that ask for it given their calculated values.
fn give(
    (call, sheet): Side<'_, '_>,
    stored: &mut StoredSheet,
    places: &[(u32, u32)],
    calculated: &mut ByPlace<'_>,
) -> Result<(), ToolError> {
    let name = sheet.written();
    let bare = |(row, column): &(u32, u32)| {
        let stored = stored.cells.get(&(*row, *column)).filter(|c| asks(c))?;
        let cell = Cell {
            row: *row,
            column: *column,
        };
        Some(match (stored.cache, stored.filled) {
            (None, first) => TypedCell::filled_at(&name, cell, first?),
            (Some(cache), _) => TypedCell::formula_at(&name, cell, cache),
        })
    };
    let mut cells: Vec<TypedCell> = places.iter().filter_map(bare).collect();
    calculated.serve(call, &mut cells)?;
    for cell in cells.iter().filter(|c| !Serving::wants(c)) {
        if let Some(slot) = stored.cells.get_mut(&(cell.cell.row, cell.cell.column)) {
            slot.value = StoredValue::of(cell);
            slot.cache = Some(cell.formula.as_ref().map_or(Cache::Outdated, |f| f.cache));
        }
    }
    Ok(())
}

/// What comparing a cell's two sides gives.
#[derive(Debug, PartialEq)]
enum Compared {
    Same,
    /// How it changed.
    Changed(&'static str),
    /// One formula, by a value that may be old: whether that changed.
    Old(Option<&'static str>),
    /// One formula, a side without a value.
    NoValue,
}

/// How a cell changed, if it did (0.1's `integrity._kind`): only under one formula is its value
/// looked at.
fn kind(one: Option<&StoredCell>, two: Option<&StoredCell>) -> Compared {
    let formula = |c: Option<&StoredCell>| c.is_some_and(|c| c.formula.is_some());
    let value = |c: Option<&StoredCell>| c.is_some_and(|c| c.value.is_some());
    Compared::Changed(match (formula(one), formula(two)) {
        (true, true) if one_formula(one, two) => return cached(one, two),
        (true, true) => "formula_changed",
        (true, false) if value(two) => "formula_to_literal",
        (true, false) => "formula_removed",
        (false, true) if value(one) => "literal_to_formula",
        (false, true) => "formula_added",
        (false, false) if one.map(|c| &c.value) == two.map(|c| &c.value) => return Compared::Same,
        (false, false) => "value_changed",
    })
}

/// Whether both sides hold one formula.
fn one_formula(one: Option<&StoredCell>, two: Option<&StoredCell>) -> bool {
    match (
        one.and_then(|c| c.formula.as_ref()),
        two.and_then(|c| c.formula.as_ref()),
    ) {
        (Some(one), Some(two)) => one == two || compared(one) == compared(two),
        _ => false,
    }
}

/// The values of one formula on two sides compared.
fn cached(one: Option<&StoredCell>, two: Option<&StoredCell>) -> Compared {
    let (Some(one), Some(two)) = (one, two) else {
        return Compared::Same;
    };
    let status = |c: &StoredCell| c.cache.map_or("", Cache::as_read);
    let any = |wanted: &str| status(one) == wanted || status(two) == wanted;
    let changed = (!same_value(one, two)).then_some("cache_changed");
    match changed {
        _ if any("absent") => Compared::NoValue,
        _ if any("invalidated") => Compared::Old(changed),
        Some(changed) => Compared::Changed(changed),
        None => Compared::Same,
    }
}

/// Whether two values are the same: as stored, or, where one was calculated here, numbers by
/// their 15 significant digits, those Excel shows, and the others however a file writes them.
fn same_value(one: &StoredCell, two: &StoredCell) -> bool {
    let calculated = |c: &StoredCell| matches!(c.cache, Some(Cache::Calculated(_)));
    if !calculated(one) && !calculated(two) {
        return one.value == two.value;
    }
    let text = |c: &StoredCell, text: &str| {
        if calculated(c) {
            text.to_owned()
        } else {
            decode_xstring(text)
        }
    };
    let truth = |text: &str| matches!(text, "1" | "true");
    match (&one.value, &two.value) {
        (Some(StoredValue::Number(a)), Some(StoredValue::Number(b))) => ooxml_tools::sources::same_number(*a, *b),
        (Some(StoredValue::Text(a)), Some(StoredValue::Text(b))) => text(one, a) == text(two, b),
        (Some(StoredValue::Bool(a)), Some(StoredValue::Bool(b))) => truth(a) == truth(b),
        (a, b) => a == b,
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
    use super::{kind, Compared, Stored, StoredCell};
    use ooxml_sheets::book::Cache;
    use ooxml_sheets::cells::StoredValue;

    fn cell(formula: Option<Stored>, value: Option<f64>) -> StoredCell {
        StoredCell {
            cache: formula
                .as_ref()
                .map(|_| if value.is_some() { Cache::Saved } else { Cache::Absent }),
            formula,
            filled: None,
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
        assert_eq!(kind(Some(&same.0), Some(&same.1)), Compared::Same);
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
            Compared::Changed("cache_changed")
        );
        assert_eq!(
            kind(Some(&cell(member, None)), Some(&cell(normal("A4*2"), None))),
            Compared::Changed("formula_changed")
        );
        assert_eq!(
            kind(Some(&cell(normal("A1"), Some(1.0))), Some(&cell(None, Some(1.0)))),
            Compared::Changed("formula_to_literal")
        );
        assert_eq!(
            kind(Some(&cell(normal("A1"), None)), None),
            Compared::Changed("formula_removed")
        );
        assert_eq!(
            kind(None, Some(&cell(normal("A1"), None))),
            Compared::Changed("formula_added")
        );
        assert_eq!(
            kind(Some(&cell(None, Some(1.0))), Some(&cell(normal("A1"), None))),
            Compared::Changed("literal_to_formula")
        );
        assert_eq!(
            kind(Some(&cell(None, Some(1.0))), None),
            Compared::Changed("value_changed")
        );
        assert_eq!(
            kind(Some(&cell(None, Some(f64::NAN))), Some(&cell(None, Some(f64::NAN)))),
            Compared::Changed("value_changed")
        );
    }
}
