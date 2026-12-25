//! Owns: the data-validation lists over a column's data cells, as a profile gives them
//! (xlsx-agent 0.1.43's `profile.column_lists` and `_allowed`): each list rule (in the
//! sheet's order) that covers some of the column's cells -- how many -- with what it allows:
//! an inline list's items (one string literal, split at its commas, redacted), or the values
//! of the range, or the defined name over one, it takes them from (blanks aside, at most
//! [`ALLOWED_CAP`](super::ALLOWED_CAP)); a source that is not a range has its reason, never evaluated, and one
//! over cells hidden from the model is not read (`withheld`).
//!
//! A formula among the range's cells gives the value every read gives.
//!
//! Must not: evaluate a rule's formula, or give a rule's formula.

use super::validations::{list_values, literal, sheet_names};
use super::{Region, Regions, SourceError, TableReading, Uncalculated};
use crate::address::quote_sheet;
use crate::book::{range_of, DefinedName, NotARange, SheetEntry};
use crate::calculated::Serving;
use crate::cells::{CellData, Validation};
use crate::{Area, Cell, Workbook};
use ooxml_base::pystr::casefold;
use ooxml_base::pystr::py_space;
use std::cell::RefCell;

/// A data-validation list over some of a column's cells.
#[derive(Debug, Clone, PartialEq)]
pub struct AllowedList {
    /// What it allows; `None` when its source is not a range, or is not read.
    pub values: Option<Vec<CellData>>,
    /// How many of the column's data cells the rule covers.
    pub cells: usize,
    /// The range its values come from, as an address (`None` for an inline list).
    pub source: Option<String>,
    /// Why there are no values: `formula`, `unknown_name`, `withheld`, or why the source is
    /// not a range.
    pub reason: Option<String>,
    /// The source held more than [`ALLOWED_CAP`](super::ALLOWED_CAP) values.
    pub cut: bool,
    /// Why formula cells among them are not calculated.
    pub uncalculated: Uncalculated,
}

impl AllowedList {
    fn none(cells: usize, reason: &str) -> AllowedList {
        AllowedList {
            values: None,
            cells,
            source: None,
            reason: Some(reason.to_owned()),
            cut: false,
            uncalculated: Uncalculated::default(),
        }
    }
}

impl TableReading<'_> {
    /// The lists over the data cells of `region`'s column at `index` (each sheet's, for a
    /// table over several sheets; see the module's notes).
    ///
    /// # Errors
    /// A sheet's or a part's XML error; the call was cancelled.
    pub fn column_lists(&self, region: &Region, index: usize) -> Result<Vec<AllowedList>, SourceError> {
        let (workbook, regions) = (self.reading.workbook, self.reading.regions);
        let lists = Lists {
            on: *self,
            serving: RefCell::new(self.serving()),
            regions,
            workbook,
            names: regions.names(workbook)?,
        };
        let Some(span) = &region.span else {
            let Some(data) = region.data() else {
                return Ok(Vec::new());
            };
            let column = region.area.first.column + u32::try_from(index).unwrap_or(0);
            let sheet = workbook.sheets().iter().find(|s| {
                if region.sheet.is_empty() {
                    s.id == region.sheet_id
                } else {
                    s.name == region.sheet
                }
            });
            return lists.over(sheet, column_area(data.first.row, data.last.row, column));
        };
        let Some(column) = span.columns.get(index).copied() else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for part in span.parts.iter().filter(|p| p.rows() > 0) {
            let sheet = workbook.sheets().iter().find(|s| s.name == part.sheet);
            out.extend(lists.over(sheet, column_area(part.first, part.last, column))?);
        }
        Ok(out)
    }
}

fn column_area(top: u32, bottom: u32, column: u32) -> Area {
    Area {
        first: Cell { row: top, column },
        last: Cell { row: bottom, column },
    }
}

/// What the lists are read with.
struct Lists<'a> {
    regions: &'a Regions,
    workbook: &'a Workbook,
    on: TableReading<'a>,
    /// The lists' calculation, within one read's limits.
    serving: RefCell<Serving<'a>>,
    /// The defined names the workbook shows.
    names: Vec<DefinedName>,
}

impl Lists<'_> {
    /// The lists of `sheet` over `area` (one column's cells).
    fn over(&self, sheet: Option<&SheetEntry>, area: Area) -> Result<Vec<AllowedList>, SourceError> {
        let Some(sheet) = sheet.filter(|s| s.holds_cells()) else {
            return Ok(Vec::new());
        };
        let facts = self.on.reading.cache.facts(self.workbook, sheet, self.on.settings)?;
        let mut out = Vec::new();
        for rule in facts.validations.iter().filter(|r| r.kind == "list") {
            let cells = covered(&rule.areas, area);
            if cells > 0 {
                out.push(self.allowed(&sheet.name, rule, cells)?);
            }
        }
        Ok(out)
    }

    /// What `rule` on `sheet` allows, over `cells` of the column.
    fn allowed(&self, sheet: &str, rule: &Validation, cells: usize) -> Result<AllowedList, SourceError> {
        let mut text = rule.formula1.as_deref().unwrap_or_default().trim_matches(py_space);
        if let Some(rest) = text.strip_prefix('=') {
            text = rest.trim_start_matches(py_space);
        }
        if text.is_empty() {
            return Ok(AllowedList::none(cells, "formula"));
        }
        if let Some(items) = whole_literal(text) {
            let values = self
                .workbook
                .redacted(&items)
                .split(',')
                .map(|v| CellData::Text(v.to_owned()))
                .collect();
            return Ok(AllowedList {
                values: Some(values),
                cells,
                source: None,
                reason: None,
                cut: false,
                uncalculated: Uncalculated::default(),
            });
        }
        let written = if text.contains('!') {
            text.to_owned()
        } else {
            format!("{}!{text}", quote_sheet(sheet).unwrap_or_else(|_| sheet.to_owned()))
        };
        let mut found = range_of(&written, &sheet_names(self.workbook.sheets())).map_err(|r| r.as_str().to_owned());
        if matches!(found, Err(ref r) if r == NotARange::Formula.as_str()) && !text.contains('!') {
            found = self.named_range(sheet, text);
        }
        let target = match found {
            Ok(target) => target,
            Err(reason) => return Ok(AllowedList::none(cells, &reason)),
        };
        let source = Some(target.to_string());
        let Ok(on) = self.regions.sheet_of(self.workbook, target.sheet()) else {
            return Ok(AllowedList {
                values: Some(Vec::new()),
                cells,
                source,
                reason: None,
                cut: false,
                uncalculated: Uncalculated::default(),
            });
        };
        let area = target.area();
        if self
            .regions
            .withheld(&on.name)
            .iter()
            .any(|a| super::regions::meet(*a, area))
        {
            return Ok(AllowedList {
                source,
                ..AllowedList::none(cells, "withheld")
            });
        }
        let listed = list_values(&self.on, &mut self.serving.borrow_mut(), on, area)?;
        Ok(AllowedList {
            values: Some(listed.values),
            cells,
            source,
            reason: None,
            cut: listed.cut,
            uncalculated: listed.uncalculated,
        })
    }

    /// A list's source given as a defined name: the one local to the rule's sheet first,
    /// then the workbook-wide one, as Excel looks a name up from a sheet.
    fn named_range(&self, sheet: &str, text: &str) -> Result<crate::address::RangeAddress, String> {
        let folded = casefold(text);
        let sheet = casefold(sheet);
        let local: Vec<&DefinedName> = self
            .names
            .iter()
            .filter(|n| n.scope.as_deref().is_some_and(|s| casefold(s) == sheet) && casefold(&n.name) == folded)
            .collect();
        let wide: Vec<&DefinedName> = self
            .names
            .iter()
            .filter(|n| n.scope.is_none() && n.bad_scope.is_none() && casefold(&n.name) == folded)
            .collect();
        let found = if local.is_empty() { wide } else { local };
        match found.as_slice() {
            [] => Err("unknown_name".to_owned()),
            [one] => one.range.clone().map_err(|r| r.as_str().to_owned()),
            _ => Err("formula".to_owned()),
        }
    }
}

/// A formula that is one string literal (`"Red,Green"`, `""` a quote inside) as its text;
/// `None` for anything else.
fn whole_literal(text: &str) -> Option<String> {
    let chars = text.chars().count();
    if chars < 2 || !text.starts_with('"') || !text.ends_with('"') {
        return None;
    }
    let body = text.get(1..text.len() - 1)?;
    if body.replace("\"\"", "").contains('"') {
        return None;
    }
    literal(text)
}

/// How many cells of `column` (one column's area) `areas` cover, overlaps counted once.
fn covered(areas: &[Area], column: Area) -> usize {
    let mut spans: Vec<(u32, u32)> = areas
        .iter()
        .filter(|a| (a.first.column..=a.last.column).contains(&column.first.column))
        .filter_map(|a| {
            let (top, bottom) = (a.first.row.max(column.first.row), a.last.row.min(column.last.row));
            (top <= bottom).then_some((top, bottom))
        })
        .collect();
    spans.sort_unstable();
    let (mut total, mut end) = (0usize, 0u32);
    for (top, bottom) in spans {
        let top = top.max(end + 1);
        if top <= bottom {
            total += usize::try_from(bottom - top + 1).unwrap_or(0);
            end = bottom;
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_and_coverage() {
        assert_eq!(whole_literal("\"Red,Green\"").as_deref(), Some("Red,Green"));
        assert_eq!(whole_literal("\"a\"\"b\"").as_deref(), Some("a\"b"));
        assert_eq!(whole_literal("\"a\"b\""), None);
        assert_eq!(whole_literal("\""), None);
        let area = |t, b| column_area(t, b, 3);
        assert_eq!(covered(&[area(1, 10), area(5, 20)], area(2, 12)), 11);
        assert_eq!(covered(&[column_area(1, 10, 4)], area(2, 12)), 0);
    }
}
