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
//! A defined name over a range is a region of its own (no header row, its columns named by
//! letter), and so is the region detected at a header cell ([`super::detect`]): both read
//! through [`Regions::find`], the region detected once per version.
//!
//! Must not: read a cell but through the version's [`SourceCache`] (a capacity's rows aside: [`grown`]).

use super::detect::{lettered, Block, Detecting};
use super::error::{SourceError, SourceErrorKind};
use super::region::{Region, RegionKind, Shape};
use super::SourceCache;
use crate::address::{
    is_address_name, nearest, quote_sheet, RangeAddress, SheetRef, Span as Extent, TableAddress, TableBase,
};
use crate::book::{pick_sheet, DefinedName, SheetEntry};
use crate::cells::{read_area, ReadSettings, ValueType};
use crate::{Area, Cell, SheetsError, Workbook, MAX_COLUMN, MAX_ROW};
use ooxml_base::pyfmt::{list, repr_str};
use ooxml_base::pystr::casefold;
use std::borrow::Cow;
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
    /// declared tables and withheld sheets kept (they are the application's), each declared
    /// table with a capacity holding the data rows its cells hold now ([`grown`]: a row
    /// written by key joins it; undone, it leaves it).
    ///
    /// # Errors
    /// The workbook's parts unreadable.
    pub fn renewed(&self, workbook: &Workbook) -> Result<Regions, SheetsError> {
        Ok(Regions {
            declared: self
                .declared
                .iter()
                .map(|region| grown(region, workbook))
                .collect::<Result<_, _>>()?,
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

    /// Every Excel table whose reference is a range, those on withheld sheets too: what a
    /// formula may name.
    pub(crate) fn every_table(&self) -> &[Region] {
        &self.excel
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

    /// Whether any cell is hidden from the model: a sheet withheld, or a column a declared
    /// table hides.
    #[must_use]
    pub fn withholds(&self) -> bool {
        !self.withheld.is_empty()
            || self
                .declared
                .iter()
                .any(|r| r.span.as_ref().is_some_and(|s| !s.hidden.is_empty()))
    }

    /// The table whose data rows hold every cell of `area` on the sheet called `sheet`, and
    /// the first and last of those rows by position (from 1), as 0.1's `Regions.holding`
    /// finds it: a declared table first (one over several sheets counts its rows sheet by
    /// sheet), then an Excel table the workbook shows; only a table of rows. `None` when no
    /// one table's data rows hold them all: a header or totals row, between tables, or a
    /// range across a table's edge.
    #[must_use]
    pub fn holding(&self, sheet: &str, area: Area) -> Option<(&Region, usize, usize)> {
        let folded = casefold(sheet);
        let at = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
        for region in self.declared.iter().chain(self.tables()) {
            if region.shape != Shape::Rows {
                continue;
            }
            if let Some(span) = &region.span {
                if area.first.column < span.left || area.last.column > span.right {
                    continue;
                }
                let mut before = 0;
                for part in &span.parts {
                    if casefold(&part.sheet) == folded
                        && part.rows() > 0
                        && part.first <= area.first.row
                        && area.last.row <= part.last
                    {
                        return Some((
                            region,
                            at(before + area.first.row - part.first + 1),
                            at(before + area.last.row - part.first + 1),
                        ));
                    }
                    before += part.rows();
                }
                continue;
            }
            let Some(data) = region.data() else { continue };
            if casefold(&region.sheet) == folded
                && data.first.row <= area.first.row
                && area.last.row <= data.last.row
                && data.first.column <= area.first.column
                && area.last.column <= data.last.column
            {
                return Some((
                    region,
                    at(area.first.row - data.first.row + 1),
                    at(area.last.row - data.first.row + 1),
                ));
            }
        }
        None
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

    /// The table, name or region a `t:` address names: an Excel table, a declared table, a
    /// defined name over a range (workbook-wide, or local to the sheet it names), or the
    /// region detected at a header cell (`t:Stock!A1`), whose cells `cache` reads with
    /// `settings` (this version's).
    ///
    /// # Errors
    /// No such table (`not_found`, with the tables, names and regions there are, nearest
    /// first), a name for two things (`ambiguous_name`), a name local to a sheet named
    /// without it (`scoped_name`), an Excel table a declared table replaces (`declared`), a
    /// name that is not a range (`not_a_range`) or over a hidden column's cells
    /// (`declared`), no sheet so named, and what detecting a region refuses.
    pub fn find<'r>(
        &'r self,
        workbook: &Workbook,
        address: &TableAddress,
        cache: &SourceCache,
        settings: &ReadSettings,
    ) -> Result<Cow<'r, Region>, SourceError> {
        let reading = Reading { cache, settings };
        let (name, scope) = match address.base() {
            TableBase::Region(cell) => return self.detect(workbook, cell, &reading).map(Cow::Owned),
            TableBase::Named { name, scope } => (name, scope),
        };
        let names = self.names(workbook)?;
        if let Some(scope) = scope {
            return self
                .scoped(workbook, (address, name, scope), &names, &reading)
                .map(Cow::Owned);
        }
        let folded = casefold(name);
        let tables: Vec<&Region> = self.excel_tables().filter(|t| casefold(&t.name) == folded).collect();
        let found_names: Vec<&DefinedName> = names
            .iter()
            .filter(|n| n.scope.is_none() && n.bad_scope.is_none() && casefold(&n.name) == folded)
            .collect();
        let declared = self.declared.iter().find(|r| casefold(&r.name) == folded);
        let mut kinds: Vec<&'static str> = tables.iter().map(|_| "table").collect();
        kinds.extend(std::iter::repeat_n("name", found_names.len()));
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
        if let Some(found) = found_names.first() {
            return self.name_region(workbook, found, &reading).map(Cow::Owned);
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
            return Ok(Cow::Borrowed(table));
        }
        if let Some(declared) = declared {
            return Ok(Cow::Borrowed(declared));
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

    /// The name local to the sheet `scope` names (`t:Stock!Prices`), `address` naming it.
    fn scoped(
        &self,
        workbook: &Workbook,
        (address, name, scope): (&TableAddress, &str, &SheetRef),
        names: &[DefinedName],
        reading: &Reading<'_>,
    ) -> Result<Region, SourceError> {
        let sheet = self.sheet_of(workbook, scope)?;
        let (sheet_folded, folded) = (casefold(&sheet.name), casefold(name));
        let local = |n: &&DefinedName| n.scope.as_deref().is_some_and(|s| casefold(s) == sheet_folded);
        let found: Vec<&DefinedName> = names
            .iter()
            .filter(local)
            .filter(|n| casefold(&n.name) == folded)
            .collect();
        let whole = address.whole().to_string();
        match found.as_slice() {
            [one] => self.name_region(workbook, one, reading),
            [] => {
                let mut known: Vec<String> = names
                    .iter()
                    .filter(local)
                    .filter(|n| is_address_name(&n.name) && n.bad_scope.is_none())
                    .map(|n| named(&n.name, n.scope.as_deref()))
                    .collect();
                known.extend(self.known(names));
                let candidates: Vec<&str> = known.iter().map(String::as_str).collect();
                Err(SourceError::not_found(
                    "table",
                    format!("no name {} local to sheet {}", repr_str(name), quoted(&sheet.name)),
                    nearest(&whole, &candidates),
                ))
            }
            _ => Err(SourceError::region(
                "ambiguous_name",
                format!("{whole} names more than one defined name; it cannot be resolved"),
                Vec::new(),
            )),
        }
    }

    /// The defined name `name` as a region: its range (whole columns or rows clipped to its
    /// sheet's used range), no header row, its columns named by letter.
    fn name_region(
        &self,
        workbook: &Workbook,
        name: &DefinedName,
        reading: &Reading<'_>,
    ) -> Result<Region, SourceError> {
        let written = if is_address_name(&name.name) && name.bad_scope.is_none() {
            named(&name.name, name.scope.as_deref())
        } else {
            "the name".to_owned()
        };
        let range = match &name.range {
            Ok(range) => range,
            Err(reason) => {
                return Err(SourceError::region(
                    "not_a_range",
                    format!(
                        "{written} is a defined name that is not a range ({}); it is listed, never evaluated",
                        reason.as_str()
                    ),
                    Vec::new(),
                )
                .because(reason.as_str()))
            }
        };
        let sheet = self.sheet_of(workbook, range.sheet())?;
        let whole = range.area();
        let area = if sheet.holds_cells() && range.span() != Extent::Cells {
            let used = reading.cache.facts(workbook, sheet, reading.settings)?.used;
            range.clipped(used)
        } else {
            Some(whole)
        };
        // Whole columns or rows of an empty sheet: the first row (or cell), as 0.1 placed them.
        let area = area.unwrap_or_else(|| {
            let last = if range.span() == Extent::Columns {
                Cell {
                    row: 1,
                    column: whole.last.column,
                }
            } else {
                Cell {
                    row: whole.first.row,
                    column: 1,
                }
            };
            Area {
                first: whole.first,
                last,
            }
        });
        let mut hiding: Vec<String> = Vec::new();
        for (region, hidden) in self.withholding(&sheet.name) {
            let text = region.whole_text();
            if meet(area, hidden) && !hiding.contains(&text) {
                hiding.push(text);
            }
        }
        if !hiding.is_empty() {
            return Err(SourceError::region(
                "declared",
                format!("{written} holds cells of a column hidden from the model by a declared table"),
                hiding,
            ));
        }
        let columns = (area.first.column..=area.last.column).map(lettered).collect();
        let mut region = Region::new(
            RegionKind::Name,
            name.name.clone(),
            (sheet.name.clone(), sheet.id),
            area,
            columns,
        );
        region.header_rows = 0;
        region.scope.clone_from(&name.scope);
        region.hidden = name.hidden;
        Ok(region)
    }

    /// The region detected at `cell` (`t:Stock!A1`).
    fn detect(&self, workbook: &Workbook, cell: &RangeAddress, reading: &Reading<'_>) -> Result<Region, SourceError> {
        let sheet = self.cell_sheet(workbook, cell.sheet())?;
        let detecting = Detecting {
            workbook,
            regions: self,
            cache: reading.cache,
            settings: reading.settings,
        };
        let region = detecting.detect(sheet, cell.area().first, &cell.to_string())?;
        Ok(Region::clone(&region))
    }

    /// The blocks of the sheet called `sheet` outside its tables, each detected or not
    /// (0.1's `Regions.find`), its cells read once through `cache` with `settings`.
    ///
    /// # Errors
    /// No sheet so named, one that holds no cells, or its parts unreadable.
    pub fn blocks(
        &self,
        workbook: &Workbook,
        sheet: &str,
        cache: &SourceCache,
        settings: &ReadSettings,
    ) -> Result<Vec<Block>, SourceError> {
        let sheet = self.cell_sheet(workbook, &SheetRef::Name(sheet.to_owned()))?;
        Detecting {
            workbook,
            regions: self,
            cache,
            settings,
        }
        .blocks(sheet)
    }

    /// The sheet `sheet` names among those the workbook shows (none withheld): by name, as
    /// Excel matches names; by id, its `sheetId`.
    ///
    /// # Errors
    /// No such sheet (`not_found`, a `sheet` or `sheet id`), with the nearest or the ids.
    pub fn sheet_of<'w>(&self, workbook: &'w Workbook, sheet: &SheetRef) -> Result<&'w SheetEntry, SourceError> {
        let shown: Vec<&SheetEntry> = workbook
            .sheets()
            .iter()
            .filter(|s| !self.sheet_withheld(&s.name))
            .collect();
        match sheet {
            SheetRef::Id(id) => {
                if let Some(found) = shown.iter().find(|s| s.id == Some(i64::from(*id))) {
                    return Ok(found);
                }
                let ids: Vec<String> = shown.iter().filter_map(|s| s.id).map(|i| format!("#{i}")).collect();
                Err(SourceError::not_found(
                    "sheet id",
                    format!(
                        "no sheet with id {id}; the ids are {}",
                        list(ids.iter().map(|i| repr_str(i)))
                    ),
                    ids.iter().take(50).cloned().collect(),
                ))
            }
            SheetRef::Name(name) => {
                let names: Vec<&str> = shown.iter().map(|s| s.name.as_str()).collect();
                let found = pick_sheet(&names, name);
                if let [one] = found.as_slice() {
                    if let Some(sheet) = shown.get(*one) {
                        return Ok(sheet);
                    }
                }
                if !found.is_empty() {
                    let alike: Vec<String> = found
                        .iter()
                        .filter_map(|i| shown.get(*i))
                        .map(|s| quoted(&s.name))
                        .collect();
                    return Err(SourceError::not_found(
                        "sheet",
                        format!(
                            "no sheet {}; {} differ from it only in their outer spaces: name one as stored",
                            repr_str(name),
                            alike.join(", ")
                        ),
                        alike,
                    ));
                }
                let written: Vec<String> = shown
                    .iter()
                    .filter(|s| !s.name.is_empty())
                    .map(|s| quoted(&s.name))
                    .collect();
                let every: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
                let candidates: Vec<&str> = written.iter().map(String::as_str).collect();
                Err(SourceError::not_found(
                    "sheet",
                    format!(
                        "no sheet {}; the sheets are {}",
                        repr_str(name),
                        list(every.iter().map(|i| repr_str(i)))
                    ),
                    nearest(&quoted(name), &candidates),
                ))
            }
        }
    }

    /// [`Self::sheet_of`], a sheet that holds cells.
    ///
    /// # Errors
    /// As [`Self::sheet_of`]; a sheet that holds no cells ([`SourceErrorKind::NoCells`]).
    pub fn cell_sheet<'w>(&self, workbook: &'w Workbook, sheet: &SheetRef) -> Result<&'w SheetEntry, SourceError> {
        let found = self.sheet_of(workbook, sheet)?;
        if found.holds_cells() {
            return Ok(found);
        }
        let shown = if found.name.is_empty() {
            found.id.map(|i| i.to_string()).unwrap_or_default()
        } else {
            quoted(&found.name)
        };
        Err(SourceError {
            kind: SourceErrorKind::NoCells,
            message: format!(
                "sheet {shown} is a {} and holds no cells",
                found.kind.as_deref().unwrap_or("sheet of no known type")
            ),
            valid_options: Vec::new(),
            reason: None,
        })
    }

    /// The cells of `sheet` in columns hidden from the model, each with the declared table
    /// that hides them.
    pub(crate) fn withholding(&self, sheet: &str) -> Vec<(&Region, Area)> {
        let folded = casefold(sheet);
        let mut out = Vec::new();
        for region in &self.declared {
            let Some(span) = &region.span else { continue };
            for (s, area) in span.withheld() {
                if casefold(s) == folded {
                    out.push((region, area));
                }
            }
        }
        out
    }
}

/// What reading a version's cells keeps them in, and reads them with.
struct Reading<'a> {
    cache: &'a SourceCache,
    settings: &'a ReadSettings,
}

/// A sheet's name as an address writes it (quoted when it must be).
fn quoted(name: &str) -> String {
    quote_sheet(name).unwrap_or_else(|_| name.to_owned())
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

/// `region` with the data rows its cells hold now, where it is a declared table with a
/// capacity (0.1's `refresh_capacity` and `grown_to`): from its last data row down while
/// the next row holds a value or a formula in any of its columns, within its capacity, then
/// up while its last row is empty. Its capacity's rows are read on their own (a cell's being
/// empty does not depend on how it reads), not through the version's [`SourceCache`].
fn grown(region: &Region, workbook: &Workbook) -> Result<Region, SheetsError> {
    let Some(room) = region.capacity_rows() else {
        return Ok(region.clone());
    };
    let Some(sheet) = workbook.sheets().iter().find(|s| s.name == room.sheet) else {
        return Ok(region.clone());
    };
    let area = Area {
        first: Cell {
            row: room.first,
            column: room.left,
        },
        last: Cell {
            row: room.end,
            column: room.right,
        },
    };
    let cells = read_area(workbook, sheet, area, &ReadSettings::default())?;
    let held = |row: u32| {
        row >= room.first
            && cells
                .rows
                .get(usize::try_from(row - room.first).unwrap_or(usize::MAX))
                .is_some_and(|r| {
                    r.iter()
                        .flatten()
                        .any(|c| c.t != ValueType::Blank || c.formula.is_some())
                })
    };
    let mut last = room.last;
    while last < room.end && held(last + 1) {
        last += 1;
    }
    while last >= room.first && !held(last) {
        last -= 1;
    }
    Ok(if last == room.last {
        region.clone()
    } else {
        region.with_last_row(last)
    })
}
