//! Owns: one version of a workbook's regions ([`Regions`]): its Excel tables, the tables the
//! application declares ([`crate::declare`]) and the sheets it withholds from the model; and
//! what a `t:` address names among them ([`Regions::find`]), as xlsx-agent 0.1's
//! `read/regions.py` finds it, with its refusals word for word: no such table, one name for
//! two things, a name local to a sheet, an Excel table a declared table replaces.
//!
//! A withheld sheet shows nothing: its tables are no tables, and a defined name local to it,
//! over its cells or whose formula names it is no name. An Excel table a declared table
//! covers any cell of is replaced by it: left out of [`Regions::tables`], and `t:<table>` is
//! refused toward the declared table (`declared`).
//!
//! An Excel table or defined name whose name holds a term the workbook redacts is no table or
//! name: a stand-in for a name would be a guess (its cells still read by address).
//!
//! A defined name, a sheet-scoped name and a detected region are refused as not supported
//! (`workbook-regions-wait-for-e2-2026-12-02`): E2 reads them.
//!
//! Must not: read a cell.

use super::error::{SourceError, SourceErrorKind};
use super::region::Region;
use crate::address::{is_address_name, nearest, SheetRef, TableAddress, TableBase};
use crate::book::DefinedName;
use crate::{Area, Cell, SheetsError, Workbook, MAX_COLUMN, MAX_ROW};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use std::collections::BTreeSet;

/// One version of a workbook's regions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Regions {
    /// Every Excel table whose reference is a range, those on withheld sheets too.
    excel: Vec<Region>,
    /// The tables declared, in the order declared.
    declared: Vec<Region>,
    /// The sheets withheld from the model, by name folded.
    withheld: BTreeSet<String>,
}

impl Regions {
    /// The Excel tables of `workbook`, nothing declared or withheld.
    ///
    /// # Errors
    /// The workbook's parts unreadable.
    pub fn of(workbook: &Workbook) -> Result<Regions, SheetsError> {
        let held = |name: &str| workbook.redaction().is_some_and(|r| r.holds(name));
        let excel = workbook
            .tables()?
            .iter()
            .filter(|t| !t.flags.iter().any(|(code, _)| code == "bad_ref"))
            .filter(|t| !held(&t.name))
            .filter_map(|t| {
                let id = workbook.sheets().iter().find(|s| s.name == t.sheet).and_then(|s| s.id);
                t.area.map(|area| Region::of(t, area, id))
            })
            .collect();
        Ok(Regions {
            excel,
            declared: Vec::new(),
            withheld: BTreeSet::new(),
        })
    }

    /// These regions on another version of the workbook: its Excel tables read again, the
    /// declared tables and withheld sheets kept (they are the application's).
    ///
    /// # Errors
    /// The workbook's parts unreadable.
    pub fn renewed(&self, workbook: &Workbook) -> Result<Regions, SheetsError> {
        Ok(Regions {
            declared: self.declared.clone(),
            withheld: self.withheld.clone(),
            ..Regions::of(workbook)?
        })
    }

    /// These regions with `declared` kept and the sheets `withheld` (by name folded) withheld.
    #[must_use]
    pub(crate) fn declaring(mut self, declared: Vec<Region>, withheld: BTreeSet<String>) -> Regions {
        self.declared = declared;
        self.withheld = withheld;
        self
    }

    /// The sheets withheld from the model, by name folded.
    #[must_use]
    pub fn withheld_sheets(&self) -> &BTreeSet<String> {
        &self.withheld
    }

    /// Whether the sheet called `name` is withheld from the model.
    #[must_use]
    pub fn sheet_withheld(&self, name: &str) -> bool {
        !name.is_empty() && self.withheld.contains(&casefold(name))
    }

    /// Every Excel table the workbook shows, those a declared table covers too (their names
    /// stay taken): none on a withheld sheet.
    pub fn excel_tables(&self) -> impl Iterator<Item = &Region> {
        self.excel.iter().filter(|t| !self.sheet_withheld(&t.sheet))
    }

    /// The Excel tables less those a declared table covers: what the workbook shows of its
    /// tables.
    pub fn tables(&self) -> impl Iterator<Item = &Region> {
        self.excel_tables().filter(|t| self.replaced_by(t).is_none())
    }

    /// The tables declared, in the order declared.
    #[must_use]
    pub fn declared(&self) -> &[Region] {
        &self.declared
    }

    /// The declared table that covers any cell of the Excel table `table`, and so replaces
    /// it.
    #[must_use]
    pub fn replaced_by(&self, table: &Region) -> Option<&Region> {
        let folded = casefold(&table.sheet);
        self.declared.iter().find(|region| {
            covered(region)
                .iter()
                .any(|(sheet, area)| casefold(sheet) == folded && meet(*area, table.area))
        })
    }

    /// The cells of `sheet` hidden from the model: every cell of a withheld sheet, else the
    /// columns the declared tables hide there.
    #[must_use]
    pub fn withheld(&self, sheet: &str) -> Vec<Area> {
        if self.sheet_withheld(sheet) {
            return vec![Area {
                first: Cell { row: 1, column: 1 },
                last: Cell {
                    row: MAX_ROW,
                    column: MAX_COLUMN,
                },
            }];
        }
        let folded = casefold(sheet);
        self.declared
            .iter()
            .filter_map(|r| r.span.as_ref())
            .flat_map(|span| span.withheld())
            .filter(|(s, _)| casefold(s) == folded)
            .map(|(_, area)| area)
            .collect()
    }

    /// The defined names the workbook shows: none local to a withheld sheet, over its cells,
    /// or whose formula holds its name.
    ///
    /// # Errors
    /// The workbook's parts unreadable.
    pub fn names(&self, workbook: &Workbook) -> Result<Vec<DefinedName>, SheetsError> {
        let every = workbook.defined_names()?;
        let held = |name: &str| workbook.redaction().is_some_and(|r| r.holds(name));
        Ok(every
            .iter()
            .filter(|n| self.withheld.is_empty() || !self.name_withheld(n))
            .filter(|n| !held(&n.name))
            .cloned()
            .collect())
    }

    fn name_withheld(&self, name: &DefinedName) -> bool {
        if name.scope.as_deref().is_some_and(|s| self.sheet_withheld(s)) {
            return true;
        }
        if let Ok(range) = &name.range {
            return matches!(range.sheet(), SheetRef::Name(s) if self.sheet_withheld(s));
        }
        let folded = casefold(&name.formula);
        self.withheld.iter().any(|sheet| folded.contains(sheet.as_str()))
    }

    /// The tables, names and regions a `t:` address may name, as 0.1's `known` lists them.
    ///
    /// # Errors
    /// The workbook's parts unreadable.
    pub fn known_names(&self, workbook: &Workbook) -> Result<Vec<String>, SheetsError> {
        Ok(self.known(&self.names(workbook)?))
    }

    /// The tables, workbook-wide names over a range, declared tables, then sheet-scoped
    /// names, as `t:` addresses, each once (0.1's `known`).
    fn known(&self, names: &[DefinedName]) -> Vec<String> {
        let mut out: Vec<String> = self
            .tables()
            .filter(|t| is_address_name(&t.name))
            .map(|t| named(&t.name, None))
            .collect();
        let listed = |scoped: bool| {
            names
                .iter()
                .filter(move |n| n.range.is_ok() && n.scope.is_some() == scoped)
                .filter(|n| is_address_name(&n.name) && n.bad_scope.is_none())
                .map(|n| named(&n.name, n.scope.as_deref()))
                .collect::<Vec<_>>()
        };
        out.extend(listed(false));
        out.extend(self.declared.iter().map(|r| named(&r.name, None)));
        out.extend(listed(true));
        let mut seen = std::collections::HashSet::new();
        out.retain(|t| seen.insert(t.clone()));
        out
    }

    /// The table a `t:` address names: an Excel table or a declared one.
    ///
    /// # Errors
    /// No such table (`not_found`, with the tables, names and regions there are, nearest
    /// first), a name for two things (`ambiguous_name`), a name local to a sheet named
    /// without it (`scoped_name`), an Excel table a declared table replaces (`declared`);
    /// a defined name, a sheet-scoped name or a detected region is not supported until E2.
    pub fn find(&self, workbook: &Workbook, address: &TableAddress) -> Result<&Region, SourceError> {
        let (name, scope) = match address.base() {
            TableBase::Region(_) => return Err(not_supported("a detected region", address)),
            TableBase::Named { name, scope } => (name, scope),
        };
        if scope.is_some() {
            return Err(not_supported("a sheet-scoped name", address));
        }
        let folded = casefold(name);
        let names = self.names(workbook)?;
        let tables: Vec<&Region> = self.excel_tables().filter(|t| casefold(&t.name) == folded).collect();
        let found_names = names
            .iter()
            .filter(|n| n.scope.is_none() && n.bad_scope.is_none() && casefold(&n.name) == folded)
            .count();
        let declared = self.declared.iter().find(|r| casefold(&r.name) == folded);
        let mut kinds: Vec<&'static str> = tables.iter().map(|_| "table").collect();
        kinds.extend(std::iter::repeat_n("name", found_names));
        kinds.extend(declared.map(|_| "declared"));
        if kinds.len() > 1 {
            kinds.sort_unstable();
            kinds.dedup();
            return Err(SourceError::region(
                "ambiguous_name",
                format!(
                    "t:{name} names more than one thing in the workbook ({}); it cannot be resolved",
                    kinds.join(", ")
                ),
                Vec::new(),
            ));
        }
        if found_names == 1 {
            return Err(not_supported("a defined name", address));
        }
        if let Some(table) = tables.first() {
            if let Some(declared) = self.replaced_by(table) {
                let text = named(&declared.name, None);
                return Err(SourceError::region(
                    "declared",
                    format!(
                        "t:{} lies in {text}, a declared table: address it as {text}",
                        table.name
                    ),
                    vec![text.clone()],
                ));
            }
            return Ok(table);
        }
        if let Some(declared) = declared {
            return Ok(declared);
        }
        let options: Vec<String> = names
            .iter()
            .filter(|n| n.scope.is_some() && casefold(&n.name) == folded)
            .filter(|n| is_address_name(&n.name) && n.bad_scope.is_none())
            .map(|n| named(&n.name, n.scope.as_deref()))
            .collect();
        if let Some(first) = options.first() {
            return Err(SourceError::region(
                "scoped_name",
                format!("t:{name} is local to a sheet; it is written with its sheet, as {first}"),
                options.clone(),
            ));
        }
        let known = self.known(&names);
        let listed: Vec<String> = known.iter().take(50).map(|k| repr_str(k)).collect();
        let candidates: Vec<&str> = known.iter().map(String::as_str).collect();
        Err(SourceError::not_found(
            "table",
            format!("no table, name or region t:{name}; there are [{}]", listed.join(", ")),
            nearest(&format!("t:{name}"), &candidates),
        ))
    }
}

/// The cells of the sheets a declared table covers, each with its sheet.
pub(crate) fn covered(region: &Region) -> Vec<(&str, Area)> {
    match &region.span {
        Some(span) => span.areas(),
        None => vec![(region.sheet.as_str(), region.area)],
    }
}

/// Whether two areas share a cell.
pub(crate) fn meet(one: Area, two: Area) -> bool {
    !(one.last.row < two.first.row
        || two.last.row < one.first.row
        || one.last.column < two.first.column
        || two.last.column < one.first.column)
}

/// A table's or name's `t:` address, as text.
pub(crate) fn named(name: &str, scope: Option<&str>) -> String {
    let base = TableBase::Named {
        name: name.to_owned(),
        scope: scope.map(|s| SheetRef::Name(s.to_owned())),
    };
    TableAddress::new(base, crate::address::Selection::default())
        .map_or_else(|_| format!("t:{name}"), |a| a.to_string())
}

fn not_supported(what: &'static str, address: &TableAddress) -> SourceError {
    SourceError {
        kind: SourceErrorKind::NotSupported { what },
        message: format!("{} names {what}; a source is an Excel table until E2", address.whole()),
        valid_options: Vec::new(),
    }
}
