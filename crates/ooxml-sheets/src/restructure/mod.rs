//! Owns: whole rows and columns of a worksheet inserted, deleted or moved as Excel inserts,
//! deletes and moves them (Cut, then Insert Cut Cells: [`Move`]) (round 61; 0.1's `edit/restructure.py`, Rust only), every part that refers to
//! the sheet's cells rewritten through one [`Lines`] in one new package ([`restructure`]):
//! - the sheet's own part ([`sheet`]): rows, cells, formulas, widths, merged areas, rules,
//!   hyperlinks, filter, views and breaks;
//! - its tables ([`tables`]): their ranges, and their columns where columns change;
//! - its notes and drawings ([`objects`]);
//! - a span's lines put in a new order, as Excel's one-line moves in turn ([`reorder`]);
//! - every other formula of the workbook: defined names (print area and titles too), other
//!   sheets' cells and rules, table formulas and chart references ([`crate::manage::sites`]).
//!
//! Everything is checked before anything is written ([`Refused`], 0.1's codes):
//! `array_split` (an array formula cut through), `off_grid` (cells that hold something
//! pushed past the grid), `table_header_row` (a table's header row deleted without the
//! table), `protected`, `not_writable`, `strict`, `not_measured` (a data table, a pivot table
//! on the sheet or fed from it), `not_rewritten` (a part that holds places this module does
//! not rewrite: scenarios, custom views, embedded objects and the like, named); a move adds
//! `move_into_itself`, `merge_split` and `array_split` (a merged area or array formula the
//! moved block takes part of, or lands inside) and `table_split` ([`tables`]).
//!
//! What Excel does is measured: crates/ooxml-oracle/excel/observations/structure-excel.json
//! (probes/structure_probe.py), each case a test of this module.
//!
//! Must not: name a cell's value or a formula's text in a change or a refusal.

mod geometry;
pub mod lines;
mod objects;
pub mod refs;
mod reorder;
mod sheet;
mod tables;

pub use lines::{Line, Lines, Move};
pub use reorder::{reorder, Reordered};

use crate::address::{quote_sheet, Area};
use crate::book::SheetEntry;
use crate::manage::sites::{rewritten, sites, SiteKind};
use crate::manage::{Refused, SheetError};
use crate::policy::Allowed;
use crate::widths::{default_face, digit_width};
use crate::write::calc::{drop_calc_chain, request_full_calculation};
use crate::{SheetsError, Workbook};
use ooxml_fonts::OfficeTables;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::Element;
use refs::Refs;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Worksheet children that hold places this module does not rewrite.
const UNHANDLED: [(&str, &str); 8] = [
    ("scenarios", "scenarios"),
    ("dataConsolidate", "a data consolidation"),
    ("customSheetViews", "custom views"),
    ("oleObjects", "embedded objects"),
    ("controls", "form controls"),
    ("cellWatches", "watched cells"),
    ("smartTags", "smart tags"),
    ("webPublishItems", "web publishing items"),
];

/// What an insert or delete did.
#[derive(Debug, Clone)]
pub struct Restructured {
    /// The sheet's name as stored.
    pub sheet: String,
    /// The lines.
    pub lines: Lines,
    /// Formulas rewritten (cells, names, rules, table formulas, chart references).
    pub formulas: usize,
    /// Where a reference became `#REF!`, by address (`Refs!A3`, a name, a rule's range),
    /// every one.
    pub broken: Vec<String>,
    /// What went with deleted cells, by kind (`merges`, `validations`,
    /// `conditional_formats`, `hyperlinks`, `notes`, `drawings`, `table_columns`, `tables`,
    /// `autofilter`).
    pub removed: BTreeMap<&'static str, usize>,
    /// The package after it.
    pub package: Package,
}

/// What a rewriting counted.
#[derive(Debug, Default)]
pub(crate) struct Tally {
    formulas: usize,
    broken: Vec<String>,
    removed: BTreeMap<&'static str, usize>,
}

impl Tally {
    /// `text` rewritten (`None`: unchanged), counted; a new `#REF!` listed at `place`.
    fn formula(&mut self, refs: &Refs<'_>, text: &str, on_sheet: bool, place: &str) -> Option<String> {
        let new = refs.formula(text, on_sheet).ok()??;
        self.formulas += 1;
        if new.broken {
            self.broken.push(place.to_owned());
        }
        Some(new.text)
    }

    /// A defined name's formula rewritten ([`Refs::name`]), counted.
    fn name(&mut self, refs: &Refs<'_>, text: &str, place: &str) -> Option<String> {
        let new = refs.name(text).ok()??;
        self.formulas += 1;
        if new.broken {
            self.broken.push(place.to_owned());
        }
        Some(new.text)
    }

    fn removed(&mut self, kind: &'static str) {
        *self.removed.entry(kind).or_default() += 1;
    }
}

/// A cell's reference (`B2`).
fn a1(cell: crate::Cell) -> String {
    cell.reference().unwrap_or_default()
}

fn refused(code: &'static str, detail: String, sheet: &SheetEntry) -> Refused {
    Refused::Sheet(SheetError {
        code,
        detail: Some(detail),
        addresses: vec![format!("{}!", quote_sheet(sheet.stored_name()).unwrap_or_default())],
        referents: Vec::new(),
    })
}

/// `lines` inserted into or deleted from the sheet at `which` (its place among the
/// workbook's sheets), as Excel does it; refused before anything changes.
///
/// # Errors
/// [`Refused`]: the codes of the module's notes, or a part that cannot be read.
pub fn restructure(
    book: &Workbook,
    which: usize,
    mut lines: Lines,
    allowed: Option<&Allowed>,
    office: &OfficeTables,
) -> Result<Restructured, Refused> {
    let entry = book.sheets().get(which).ok_or(SheetsError::NotAWorkbook)?;
    let Some(part) = entry.part.clone().filter(|_| entry.holds_cells()) else {
        return Err(refused("not_a_worksheet", "the sheet holds no cells".into(), entry));
    };
    if book.strict() {
        return Err(refused("strict", "a strict workbook is not restructured".into(), entry));
    }
    if allowed.is_some_and(|a| !a.covers(&part)) {
        return Err(refused(
            "not_writable",
            "the host's write policy does not cover the sheet whole".into(),
            entry,
        ));
    }
    let package = book.package();
    let tree = package.tree(&part)?.ok_or(SheetsError::NotAWorkbook)?;
    let root = tree.root();
    check(root, &lines, entry)?;
    if let Some(m) = lines.moved {
        check_move(root, m, lines.axis, entry)?;
    }
    let tables = tables::plan(book, entry, &part, &mut lines)?;
    let mut refs = Refs::new(&lines, entry.stored_name());
    tables.gone(&mut refs);
    let ctx = sheet::Ctx {
        lines: &lines,
        refs: &refs,
        prefix: format!("{}!", quote_sheet(entry.stored_name()).unwrap_or_default()),
    };
    let mut tally = Tally::default();
    let mut owned = Owned::open(root);
    for (place, name) in owned.elements() {
        if name == "sheetData" {
            let data = owned.read(place).ok_or(SheetsError::NotAWorkbook)?;
            let new = sheet::sheet_data(&data, &ctx, &mut tally);
            owned.remove(place);
            owned.insert(place, Owned::open(&new));
        }
    }
    if let (Line::Column, Some(place)) = (lines.axis, owned.place("cols")) {
        let cols = owned.read(place).ok_or(SheetsError::NotAWorkbook)?;
        owned.remove(place);
        if let Some(new) = sheet::cols(&cols, &lines) {
            owned.insert(place, Owned::open(&new));
        }
    }
    sheet::places(&mut owned, &ctx, &mut tally);
    let mut out = package.with_tree(&part, tree.with_root(Arc::new(owned.close())))?;
    out = tables.write(out, &part, &ctx, &mut tally)?;
    out = objects::rewrite(out, &part, &ctx, &mut tally, tree.root(), digit(book, office)?)?;
    let filter_gone = tally.removed.contains_key("autofilter");
    let own = Own {
        part: &part,
        tables: &tables.parts,
        filter_gone: filter_gone.then_some(which),
    };
    out = others(book, out, entry, &own, &refs, &mut tally)?;
    out = drop_calc_chain(&out, book.part())?;
    if let Some(tree) = out.tree(book.part())? {
        let mut root = Arc::clone(tree.root());
        if filter_gone {
            root = Arc::new(without_filter_name(&root, which));
        }
        if let Some(new) = request_full_calculation(&root) {
            root = Arc::new(new);
        }
        out = out.with_tree(book.part(), tree.with_root(root))?;
    }
    Ok(Restructured {
        sheet: entry.stored_name().to_owned(),
        lines,
        formulas: tally.formulas,
        broken: tally.broken,
        removed: tally.removed,
        package: out,
    })
}

/// What a move does to the run `a..=b` (an area's lines along the axis) that Excel refuses:
/// the moved block takes part of it, or lands inside it.
fn parted(m: Move, a: u32, b: u32) -> bool {
    let overlaps = m.first <= b && a <= m.last;
    let inside = m.first <= a && b <= m.last;
    (overlaps && !inside) || (a < m.before && m.before <= b && !inside)
}

/// The refusals a move gives, beyond those of [`check`]: a block moved into itself, a
/// merged area or an array formula the move parts (measured: Excel's alert).
fn check_move(root: &Element, m: Move, axis: Line, entry: &SheetEntry) -> Result<(), Refused> {
    let one = |n: u32| match axis {
        Line::Row => n.to_string(),
        Line::Column => crate::address::column_letters(n).unwrap_or_default(),
    };
    // measured: Excel refuses a column moved before itself (plan_move_column_C_before_C)
    if m.first <= m.before && m.before <= m.last {
        return Err(refused(
            "move_into_itself",
            format!(
                "{}:{} cannot go before {}, inside itself: give before outside the moved lines",
                one(m.first),
                one(m.last),
                one(m.before)
            ),
            entry,
        ));
    }
    let along = |area: Area| match axis {
        Line::Row => (area.first.row, area.last.row),
        Line::Column => (area.first.column, area.last.column),
    };
    let merges = root
        .child_elements()
        .filter(|e| e.name().local() == "mergeCells")
        .flat_map(|e| e.child_elements())
        .filter_map(|e| e.attribute(None, "ref"))
        .filter_map(|r| Area::parse_lenient(r).ok());
    for area in merges {
        let (a, b) = along(area);
        if parted(m, a, b) {
            return Err(refused(
                "merge_split",
                format!(
                    "the merged cells {} would be parted by the move, which Excel refuses: unmerge them first, or move \
                     all of their lines",
                    area.reference().unwrap_or_default()
                ),
                entry,
            ));
        }
    }
    let data = root.child_elements().find(|e| e.name().local() == "sheetData");
    let arrays = data
        .iter()
        .flat_map(|d| d.child_elements())
        .flat_map(|r| r.child_elements())
        .filter_map(|c| c.child_elements().find(|e| e.name().local() == "f"))
        .filter(|f| f.attribute(None, "t") == Some("array"))
        .filter_map(|f| f.attribute(None, "ref").and_then(|r| Area::parse_lenient(r).ok()));
    for area in arrays {
        let (a, b) = along(area);
        if parted(m, a, b) {
            return Err(refused(
                "array_split",
                format!(
                    "the array formula at {} would be parted by the move, which Excel refuses: move all of its lines, \
                     or none",
                    area.reference().unwrap_or_default()
                ),
                entry,
            ));
        }
    }
    Ok(())
}

/// The refusals the sheet's own part gives, before anything changes.
fn check(root: &Element, lines: &Lines, entry: &SheetEntry) -> Result<(), Refused> {
    for (name, what) in UNHANDLED {
        if root.child_elements().any(|e| e.name().local() == name) {
            return Err(refused(
                "not_rewritten",
                format!("the sheet holds {what}, whose places are not rewritten"),
                entry,
            ));
        }
    }
    if root.child_elements().any(|e| e.name().local() == "sheetProtection") {
        return Err(refused(
            "protected",
            "the sheet is protected: unprotect it first".into(),
            entry,
        ));
    }
    let along = |cell: crate::Cell| match lines.axis {
        Line::Row => cell.row,
        Line::Column => cell.column,
    };
    let edge = lines.axis.limit().saturating_sub(lines.count());
    let data = root.child_elements().find(|e| e.name().local() == "sheetData");
    for row in data.iter().flat_map(|d| d.child_elements()) {
        for c in row.child_elements() {
            let Some(at) = c.attribute(None, "r").and_then(|r| crate::Cell::parse(r).ok()) else {
                continue;
            };
            if lines.insert && along(at) > edge && c.child_elements().next().is_some() {
                return Err(refused(
                    "off_grid",
                    format!(
                        "cells holding something would be pushed off the sheet ({}): delete lines at the end first",
                        a1(at)
                    ),
                    entry,
                ));
            }
            let Some(f) = c.child_elements().find(|e| e.name().local() == "f") else {
                continue;
            };
            match f.attribute(None, "t") {
                Some("dataTable") => {
                    return Err(refused(
                        "not_measured",
                        "the sheet holds a data table, whose restructuring is not measured".into(),
                        entry,
                    ))
                }
                Some("array") => {
                    let Some(area) = f
                        .attribute(None, "ref")
                        .and_then(|r| crate::Area::parse_lenient(r).ok())
                    else {
                        continue;
                    };
                    let (a, b) = match lines.axis {
                        Line::Row => (area.first.row, area.last.row),
                        Line::Column => (area.first.column, area.last.column),
                    };
                    let cut = (a..=b).filter(|n| lines.deleted(*n)).count();
                    let split = lines.inside(a, b) || (cut > 0 && cut < (b - a + 1) as usize);
                    if split {
                        return Err(refused(
                            "array_split",
                            format!(
                                "the array formula at {} would be cut through, which Excel refuses: insert or delete \
                                 around it, or delete all of it",
                                area.reference().unwrap_or_default()
                            ),
                            entry,
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// The widest digit of the workbook's default font, in points (`office`'s tables).
fn digit(book: &Workbook, office: &OfficeTables) -> Result<u32, SheetsError> {
    let package = book.package();
    let styles = package
        .relationships(book.part())?
        .targets_of_type(REL_STYLES)
        .next()
        .map(str::to_owned);
    let root = match styles {
        Some(part) if package.has_part(&part) => package.tree(&part)?.map(|t| Arc::clone(t.root())),
        _ => None,
    };
    Ok(digit_width(office, &default_face(root.as_deref())))
}

/// The styles relationship.
const REL_STYLES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";

/// The name of a sheet's autofilter range, dropped with the filter (measured).
const FILTER_NAME: &str = "_xlnm._FilterDatabase";

/// The workbook's root without sheet `which`'s `_xlnm._FilterDatabase` name (its
/// `definedNames` dropped when left empty).
fn without_filter_name(root: &Arc<Element>, which: usize) -> Element {
    let mut owned = Owned::open(root);
    let index = which.to_string();
    let Some(holder) = owned.place("definedNames") else {
        return owned.close();
    };
    let mut empty = false;
    if let Some(names) = owned.at(holder) {
        for at in names.places("definedName").into_iter().rev() {
            if names
                .at(at)
                .is_some_and(|n| n.attr("name") == Some(FILTER_NAME) && n.attr("localSheetId") == Some(index.as_str()))
            {
                names.remove(at);
            }
        }
        empty = names.places("definedName").is_empty();
    }
    if empty {
        owned.remove(holder);
    }
    owned.close()
}

/// What [`others`] leaves to the sheet's own rewriting: its part, its tables' parts, and its
/// `_FilterDatabase` name when the filter went (the sheet's index).
struct Own<'a> {
    part: &'a str,
    tables: &'a [String],
    filter_gone: Option<usize>,
}

/// Every formula outside the sheet's own part and tables that may name it: defined names,
/// other sheets' cells and rules and tables' formulas, chart references; a pivot cache fed
/// from the sheet refused.
fn others(
    book: &Workbook,
    package: Package,
    entry: &SheetEntry,
    own: &Own<'_>,
    refs: &Refs<'_>,
    tally: &mut Tally,
) -> Result<Package, Refused> {
    let filter_name = own.filter_gone.map(|i| i.to_string());
    let mut words = vec![entry.stored_name().to_owned()];
    words.extend(refs.gone_tables.iter().cloned());
    words.extend(refs.gone_columns.keys().cloned());
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let found = sites(book, &words)?;
    let mut changes = Vec::new();
    for site in &found {
        if site.part == own.part || own.tables.contains(&site.part) {
            continue;
        }
        match site.kind {
            SiteKind::PivotCache => {
                if crate::book::fold_name(&site.text) == crate::book::fold_name(entry.stored_name()) {
                    return Err(refused(
                        "not_measured",
                        format!("a pivot cache ({}) is fed from the sheet", site.address),
                        entry,
                    ));
                }
            }
            SiteKind::Hyperlink => {}
            SiteKind::Name
                if site.local_sheet.is_some()
                    && site.local_sheet == filter_name
                    && site.address.ends_with(FILTER_NAME) => {}
            SiteKind::Name => {
                if let Some(new) = tally.name(refs, &site.text, &site.address) {
                    changes.push((site, new));
                }
            }
            _ => {
                if let Some(new) = tally.formula(refs, &site.text, false, &site.address) {
                    changes.push((site, new));
                }
            }
        }
    }
    Ok(rewritten(&package, &changes)?)
}
