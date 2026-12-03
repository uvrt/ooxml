//! Owns: whether a formula's text reaches a cell hidden from the model
//! ([`Regions::formula_withheld`], xlsx-agent 0.1.43's `Regions.formula_withheld`), so that a
//! read gives its saved value but not its text: a reference over such a cell, on its sheet or
//! another; a structured reference to a table's hidden column, or to the whole table; a
//! defined name over one, or whose formula reaches one; `INDIRECT` or `OFFSET`; a reference
//! it cannot place ([`super::reach`]); the name of a withheld sheet anywhere in the text.
//! Each answer is kept for the version ([`SourceCache`]).
//!
//! Must not: give a formula's text anywhere.

use super::reach::{filled, references, Reference};
use super::regions::meet;
use super::{Region, Regions, SourceCache};
use crate::address::SheetRef;
use crate::book::{DefinedName, NotARange};
use crate::{Area, Cell, Workbook};
use ooxml_base::pystr::casefold;
use std::collections::HashSet;
use std::sync::PoisonError;

/// A formula judged: its sheet (folded), its text, the rows and columns its fill runs
/// beyond its first cell, and the cell where the text holds a structured reference (`[@x]`
/// is the cell's own table's).
pub(super) type Judged = (String, String, u32, u32, Option<Cell>);

/// How deep a defined name's formula is followed into the names it names.
const NAMES_FOLLOWED: usize = 16;

impl Regions {
    /// Whether the formula `text` of `cell` on `sheet` (its name) reaches a cell hidden from
    /// the model (see the module's notes); `fill` is the range a shared formula's group
    /// fills from `cell`, whose references move with it. Kept in `cache` (this version's).
    #[must_use]
    pub fn formula_withheld(
        &self,
        workbook: &Workbook,
        cache: &SourceCache,
        text: &str,
        sheet: &str,
        cell: Cell,
        fill: Option<Area>,
    ) -> bool {
        if !self.withholds() {
            return false;
        }
        let (rows, columns) = fill.map_or((0, 0), |f| (f.last.row - f.first.row, f.last.column - f.first.column));
        let key: Judged = (
            casefold(sheet),
            text.to_owned(),
            rows,
            columns,
            text.contains('[').then_some(cell),
        );
        if let Some(found) = cache.reach().get(&key) {
            return *found;
        }
        let names = workbook.defined_names().ok();
        let judge = Judge {
            regions: self,
            workbook,
            names: names.as_deref().unwrap_or_default(),
        };
        let found = self.mentions(text) || judge.reaches(text, sheet, cell, (rows, columns), &mut HashSet::new());
        cache.reach().insert(key, found);
        found
    }

    /// Whether the formula `text` (of a cell or name on `sheet`) names a sheet withheld from
    /// the model (0.1's `_text_names_withheld_sheet`): its name anywhere in the text, a run of
    /// sheets over it, a table on it, or a defined name that does (local to one, over its
    /// cells, or with a formula that names one). A hyperlink's place is judged so.
    #[must_use]
    pub fn names_withheld_sheet(&self, workbook: &Workbook, text: &str, sheet: Option<&str>) -> bool {
        if self.withheld_sheets().is_empty() || text.is_empty() {
            return false;
        }
        let names = workbook.defined_names().ok();
        let judge = Judge {
            regions: self,
            workbook,
            names: names.as_deref().unwrap_or_default(),
        };
        judge.names_sheet(text, sheet, &mut HashSet::new())
    }

    /// Whether `text` holds the name of a withheld sheet, anywhere (in a reference or a
    /// string): its text would say the name of a sheet withheld from the model.
    fn mentions(&self, text: &str) -> bool {
        let sheets = self.withheld_sheets();
        if sheets.is_empty() {
            return false;
        }
        let folded = casefold(text);
        sheets.iter().any(|name| folded.contains(name.as_str()))
    }
}

/// What a formula is judged against.
struct Judge<'a> {
    regions: &'a Regions,
    workbook: &'a Workbook,
    /// Every defined name, those of withheld sheets too: what a formula may name.
    names: &'a [DefinedName],
}

impl Judge<'_> {
    fn hides(&self, sheet: &str, area: Area) -> bool {
        self.regions.withheld(sheet).iter().any(|hidden| meet(area, *hidden))
    }

    fn reaches(&self, text: &str, sheet: &str, cell: Cell, fill: (u32, u32), seen: &mut HashSet<usize>) -> bool {
        for reference in references(text) {
            match reference {
                Reference::Anywhere => return true,
                Reference::Cells { sheets, first, last } => {
                    let area = filled(first, last, fill.0, fill.1);
                    if self
                        .sheets(sheets.as_deref(), sheet)
                        .iter()
                        .any(|s| self.hides(s, area))
                    {
                        return true;
                    }
                }
                Reference::Table { name, columns } => match self.table(name.as_deref(), sheet, cell) {
                    None if name.is_none() => return true, // [@Note] outside every table
                    None => {}
                    Some(table) => match table_columns(table, &columns) {
                        None => return true,
                        Some(named) if self.hides(&table.sheet, named) => return true,
                        Some(_) => {}
                    },
                },
                Reference::Name { sheets, name } => {
                    if let Some((at, defined)) = self.name(&name, sheets.as_deref(), sheet) {
                        match &defined.range {
                            Ok(range) => {
                                if let SheetRef::Name(on) = range.sheet() {
                                    if self.hides(on, range.area()) {
                                        return true;
                                    }
                                }
                            }
                            Err(NotARange::Formula) if !seen.contains(&at) && seen.len() < NAMES_FOLLOWED => {
                                seen.insert(at);
                                let scope = defined.scope.as_deref().unwrap_or(sheet);
                                if self.reaches(&defined.formula, scope, cell, (0, 0), seen) {
                                    return true;
                                }
                            }
                            Err(_) => {}
                        }
                        continue;
                    }
                    let table = if sheets.is_none() {
                        self.table(Some(&name), sheet, cell)
                    } else {
                        None
                    };
                    if table.is_some_and(|t| self.hides(&t.sheet, t.area)) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Whether `text` names a withheld sheet ([`Regions::names_withheld_sheet`]); `seen`:
    /// the names followed so far.
    fn names_sheet(&self, text: &str, sheet: Option<&str>, seen: &mut HashSet<usize>) -> bool {
        let regions = self.regions;
        if text.is_empty() {
            return false;
        }
        if regions.mentions(text) {
            return true;
        }
        let own = sheet.unwrap_or_default();
        let on_withheld = |table: Option<&Region>| table.is_some_and(|t| regions.sheet_withheld(&t.sheet));
        for reference in references(text) {
            match reference {
                Reference::Cells {
                    sheets: Some(sheets), ..
                } if sheets.len() > 1 => {
                    if self
                        .sheets(Some(&sheets), own)
                        .iter()
                        .any(|s| regions.sheet_withheld(s))
                    {
                        return true;
                    }
                }
                Reference::Table { name: Some(name), .. } => {
                    if on_withheld(self.table(Some(&name), own, Cell { row: 1, column: 1 })) {
                        return true;
                    }
                }
                Reference::Name { sheets, name } => {
                    if sheets.is_none() && on_withheld(self.table(Some(&name), own, Cell { row: 1, column: 1 })) {
                        return true;
                    }
                    if let Some((at, defined)) = self.name(&name, sheets.as_deref(), own) {
                        if !seen.contains(&at) && seen.len() < NAMES_FOLLOWED {
                            seen.insert(at);
                            if self.name_on_withheld(defined, seen) {
                                return true;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Whether the defined name belongs to a withheld sheet (0.1's `_names_withheld_sheet`):
    /// local to one, over its cells, or with a formula that names one.
    fn name_on_withheld(&self, defined: &DefinedName, seen: &mut HashSet<usize>) -> bool {
        let regions = self.regions;
        if defined.scope.as_deref().is_some_and(|s| regions.sheet_withheld(s)) {
            return true;
        }
        match &defined.range {
            Ok(range) => match range.sheet() {
                SheetRef::Name(on) => regions.sheet_withheld(on),
                SheetRef::Id(_) => false,
            },
            Err(_) => self.names_sheet(&defined.formula, defined.scope.as_deref(), seen),
        }
    }

    /// The sheets a reference's prefix names: the formula's own, one, or every sheet from
    /// one to another in the tabs' order (all of them, when either is no sheet).
    fn sheets(&self, named: Option<&[String]>, own: &str) -> Vec<String> {
        match named {
            None => vec![own.to_owned()],
            Some([one]) => vec![one.clone()],
            Some(pair) => {
                let names: Vec<String> = self.workbook.sheets().iter().map(|s| s.name.clone()).collect();
                let at = |n: &String| {
                    let folded = casefold(n);
                    names.iter().position(|s| casefold(s) == folded)
                };
                match (pair.first().and_then(at), pair.last().and_then(at)) {
                    (Some(a), Some(b)) => names
                        .get(a.min(b)..=a.max(b))
                        .map(<[String]>::to_vec)
                        .unwrap_or_default(),
                    _ => names,
                }
            }
        }
    }

    /// The Excel table a structured reference names (`None`: the one `cell` on `sheet` lies
    /// in), those on withheld sheets too.
    fn table(&self, name: Option<&str>, sheet: &str, cell: Cell) -> Option<&Region> {
        let folded_sheet = casefold(sheet);
        self.regions.every_table().iter().find(|table| match name {
            None => {
                casefold(&table.sheet) == folded_sheet
                    && (table.area.first.row..=table.area.last.row).contains(&cell.row)
                    && (table.area.first.column..=table.area.last.column).contains(&cell.column)
            }
            Some(name) => casefold(&table.name) == casefold(name),
        })
    }

    /// The defined name a formula on `sheet` means by `name` (with its place among the
    /// workbook's): the one local to the sheet its prefix names, else to `sheet`, else the
    /// workbook-wide one.
    fn name(&self, name: &str, sheets: Option<&[String]>, sheet: &str) -> Option<(usize, &DefinedName)> {
        let folded = casefold(name);
        let scope = match sheets {
            Some([one]) => casefold(one),
            _ => casefold(sheet),
        };
        let found = || {
            self.names
                .iter()
                .enumerate()
                .filter(|(_, n)| casefold(&n.name) == folded)
        };
        if let Some(local) = found().find(|(_, n)| n.scope.as_ref().is_some_and(|s| casefold(s) == scope)) {
            return Some(local);
        }
        if sheets.is_some() {
            return None;
        }
        found().find(|(_, n)| n.scope.is_none())
    }
}

/// The cells of `table` a structured reference names: every row (header and totals too),
/// the columns from the first given to the last, every column for none; `None` when a
/// column is not the table's.
fn table_columns(table: &Region, columns: &[String]) -> Option<Area> {
    if columns.is_empty() {
        return Some(table.area);
    }
    let folded: Vec<String> = table.columns.iter().map(|c| casefold(c)).collect();
    let mut at = Vec::with_capacity(columns.len());
    for column in columns {
        let wanted = casefold(column);
        at.push(u32::try_from(folded.iter().position(|c| *c == wanted)?).ok()?);
    }
    let (low, high) = (*at.iter().min()?, *at.iter().max()?);
    let left = table.area.first.column;
    Some(Area {
        first: Cell {
            row: table.area.first.row,
            column: left + low,
        },
        last: Cell {
            row: table.area.last.row,
            column: left + high,
        },
    })
}

impl SourceCache {
    fn reach(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<Judged, bool>> {
        self.reach.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
