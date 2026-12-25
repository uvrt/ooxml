//! Owns: [`WorkbookWriter`] -- a workbook written cell by cell, as ooxml-edit's
//! `sheets/workbook.py` writes the cells a chart edit changes (`Worksheet.set_value`, then
//! `sync_tables`, then `Workbook.finish`): a number, a text (a shared string, or inline in
//! a workbook without a table) or nothing put in a cell found by its sheet's name; the
//! sheet's tables named after their headers again; and at the end each written sheet's
//! `dimension` brought up to date and the shared strings saved as Excel saves them (the items
//! no cell uses dropped, every sheet's indices renumbered, the counts brought up to date), the
//! package saved with only the parts that changed written again. And [`NewBook`]: a one-sheet workbook written
//! from nothing (a new chart's); and [`blank`]: a new workbook as `new_document` makes one.
//!
//! At the model level (lane ph4-e1, E1b), ooxml-edit's `Worksheet.write`: text, numbers,
//! booleans, formulas with their saved values, blanks and formats ([`WorkbookWriter::write`],
//! [`WorkbookWriter::set_style`]), a shared formula's master released with its members kept,
//! the calculation chain dropped when a formula changed and `fullCalcOnLoad` set when asked
//! (`calc`).
//!
//! Lane ph4-e2, E5-1b: rich text (runs with the cell's font, [`RichRun`]) and the cell formats
//! a write needs ([`WorkbookWriter::with_number_format`], [`WorkbookWriter::with_wrap_text`]:
//! ooxml-edit's `Styles`, an identical format reused, else one appended).
//!
//! E5-4d: a table made over a written block ([`with_table`], its name and style checked).
//!
//! Must not: evaluate a formula, or change a part that nothing written touches.

pub mod blank;
pub(crate) mod calc;
mod cell_formats;
mod filter;
pub use filter::FILTER_DATABASE;
mod footprint;
mod layout;
mod new_book;
mod new_table;
mod nodes;
mod rich;
pub(crate) mod shared;
mod sheet;
mod strings;
mod styles;
mod table_shift;
mod tables;

pub use cell_formats::{BorderLine, BorderSides, CellFormats, Edges, FontSpec, FormatSpec, MergedSides};
pub use footprint::outside_footprint;
pub use layout::CellLook;
pub use new_book::{NewBook, NewCell, NewValue};
pub use new_table::{
    default_name, name_problem, sheet_filter, suggest_name, taken_names, with_table, NewTable, TableStyles,
    FALLBACK_TABLE_STYLE, MAX_TABLE_NAME,
};
pub use rich::RichRun;
#[cfg(test)]
pub(crate) use sheet::row_walks;
pub use sheet::{
    Cached, CellContent, CellWrite, ColumnRun, ColumnRuns, Locked, RowCell, SharedGroup, SheetLayout, SheetWrites,
    MAX_TEXT,
};

/// A workbook's shared-string index as a writer left it, carried to the package it made
/// ([`crate::source::SourceCache::take_strings`]) so that the next writer does not index
/// every item again ([`WorkbookWriter::for_edit_carrying`]). Opaque.
#[derive(Debug, Clone)]
pub struct SharedStrings(pub(crate) Strings);

impl SharedStrings {
    /// Whether it is the index of `package`'s shared-string table as that holds it now.
    pub(crate) fn is_for(&self, package: &Package) -> bool {
        package
            .tree(&self.0.part)
            .ok()
            .flatten()
            .is_some_and(|tree| self.0.is_for(&self.0.part, tree.root()))
    }

    /// What it holds, for tests to compare a carried index with a fresh one.
    #[cfg(test)]
    pub(crate) fn view(&self) -> (Vec<String>, Vec<bool>, Vec<(String, usize)>) {
        self.0.view()
    }

    /// A fresh index of `package`'s table, where it has one.
    #[cfg(test)]
    pub(crate) fn fresh(package: &Package) -> Option<SharedStrings> {
        WorkbookWriter::of(package.clone()).ok()?.strings.map(SharedStrings)
    }
}

/// What a writer wrote, beside the package it made ([`WorkbookWriter::finish_written`]): the
/// plain writes and layout of each sheet written, and the shared-string index as it left it.
#[derive(Debug)]
pub struct BookWrites {
    /// Each sheet written.
    pub sheets: Vec<SheetWrites>,
    /// The shared-string index, where the workbook has a table.
    pub strings: Option<SharedStrings>,
}
pub use styles::NumberFormatRef;
pub use table_shift::{Axis, Shift};

use crate::book::SheetEntry;
use crate::cells::{ReadSettings, SheetFacts};
use crate::items::descendants;
use crate::source::{SourceCache, SourceError};
use crate::store::notes::CellFacts;
use crate::store::quick::READ;
use crate::store::rows::SheetRows;
pub use crate::store::rows::TreeReason;
use crate::store::valued::{SheetValues, Valued};
use crate::SheetsError;
use crate::Workbook;
use crate::{Area, Cell, Value};
use ooxml_base::{Cancel, NeverCancel};
use ooxml_opc::{Limits, Package};
use ooxml_xml::{Element, Tree};
use sheet::{Finished, SheetEdit};
use std::collections::BTreeMap;
use std::sync::Arc;
use strings::Strings;
use styles::StyleSheet;

/// What a write's plan asks of a sheet ([`WorkbookWriter::write_facts`]), each as a whole
/// pass's facts give it ([`SheetFacts`]): no cell can be written into a merged area but its
/// first, into an array formula's block, or into a protected sheet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteFacts {
    /// The merged areas, in the file's order.
    pub merges: Vec<Area>,
    /// The blocks its array formulas fill, in reading order.
    pub arrays: Arc<[Area]>,
    /// Its `sheetProtection` turns protection on.
    pub protected: bool,
}

impl WriteFacts {
    /// What `facts` give of them.
    #[must_use]
    pub fn of(facts: &SheetFacts) -> WriteFacts {
        WriteFacts {
            merges: facts.merges.clone(),
            arrays: facts.arrays.as_slice().into(),
            protected: facts.protected,
        }
    }
}

/// A sheet held as its rows: its skeleton's root, its array blocks where known, and what the
/// pass that found its rows noted of its cells (a pass over the version as it was opened).
type HeldOutline = (Arc<Element>, Option<Arc<[Area]>>, Option<Arc<CellFacts>>);

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL_OFFICE_DOCUMENT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const REL_SHARED_STRINGS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings";
const REL_WORKSHEET: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet";
const REL_STYLES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const REL_TABLE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/table";

/// What a cell is given.
#[derive(Debug, Clone, PartialEq)]
pub enum Write {
    /// Nothing: the value goes, the cell's format stays.
    Blank,
    /// Text, stored as a shared string (inline without a table).
    Text(String),
    /// A finite number.
    Number(f64),
}

/// A workbook being written.
#[derive(Debug)]
pub struct WorkbookWriter {
    package: Package,
    main: String,
    main_root: Arc<Element>,
    strings: Option<Strings>,
    /// The cell formats, read at their first use (`Some(None)`: the workbook has none).
    styles: Option<Option<StyleSheet>>,
    /// The sheets opened, by name (`None`: no such sheet).
    sheets: BTreeMap<String, Option<SheetEdit>>,
    /// Tables whose columns were named again, by part.
    tables: BTreeMap<String, Arc<Element>>,
    /// Whether `calcPr fullCalcOnLoad` was asked for.
    full_calculation: bool,
    /// Whether finishing compacts the shared strings as Excel saves them (a whole file
    /// written: a chart's workbook), or only appends and recounts them (an edit in a
    /// session, whose save compacts: [`compact_on_save`]).
    compact: bool,
    /// Whether the calculation chain goes whatever was written ([`WorkbookWriter::invalidate_calculation`]).
    drop_chain: bool,
    /// The sheets' layouts carried to this package ([`WorkbookWriter::with_layouts`]).
    layouts: Vec<Arc<SheetLayout>>,
    /// Whether the workbook part's root was changed (a defined name written).
    main_changed: bool,
}

/// The content type of a shared-string table.
const CT_SHARED_STRINGS: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml";

/// `package` with a shared-string table where its workbook relates to none that is there
/// (xlsx-agent 0.1's `ensure_shared_strings`: a block's first text given a table, as Excel
/// adds one): an empty `sst` at `xl/sharedStrings.xml`, or the first free
/// `xl/sharedStrings{n}.xml`, declared by an `Override` and related to the workbook. `None`
/// where it has one.
///
/// # Errors
/// [`SheetsError::NotAWorkbook`], or a relationships part that is not XML.
pub fn with_shared_strings(package: &Package) -> Result<Option<Package>, SheetsError> {
    let rels = package.relationships("")?;
    let main = rels
        .targets_of_type(REL_OFFICE_DOCUMENT)
        .next()
        .map(str::to_owned)
        .ok_or(SheetsError::NotAWorkbook)?;
    let held = package.relationships(&main)?.iter().any(|r| {
        !r.external
            && r.rel_type.rsplit('/').next() == Some("sharedStrings")
            && r.target_part.as_deref().is_some_and(|p| package.has_part(p))
    });
    if held {
        return Ok(None);
    }
    let part = if package.has_part("xl/sharedStrings.xml") {
        ooxml_opc::write::unused_name(package, "xl/sharedStrings{n}.xml")
    } else {
        "xl/sharedStrings.xml".to_owned()
    };
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<sst xmlns=\"{}\" count=\"0\" \
         uniqueCount=\"0\"/>",
        crate::SML_NS
    );
    let out = package.with_bytes(&part, Arc::from(xml.into_bytes()));
    let out = ooxml_opc::write::with_override(&out, &part, CT_SHARED_STRINGS)?;
    let (out, _) = ooxml_opc::write::with_relationship(&out, &main, REL_SHARED_STRINGS, &part)?;
    Ok(Some(out))
}

impl WorkbookWriter {
    /// The workbook in `bytes`, opened for writing within `limits`.
    ///
    /// # Errors
    /// The package's errors, [`SheetsError::NotAWorkbook`], or a part's XML error.
    pub fn open(bytes: Arc<[u8]>, limits: &Limits) -> Result<WorkbookWriter, SheetsError> {
        WorkbookWriter::of(Package::open(bytes, limits)?)
    }

    /// The workbook `package` holds, opened for writing (a session's version, no bytes
    /// read again).
    ///
    /// # Errors
    /// [`SheetsError::NotAWorkbook`], or a part's XML error.
    pub fn of(package: Package) -> Result<WorkbookWriter, SheetsError> {
        WorkbookWriter::of_carrying(package, None)
    }

    /// [`WorkbookWriter::of`], the shared strings indexed by `carried` where it is the index
    /// of this package's table (by its root's identity), else afresh.
    fn of_carrying(package: Package, carried: Option<SharedStrings>) -> Result<WorkbookWriter, SheetsError> {
        let rels = package.relationships("")?;
        let main = rels
            .targets_of_type(REL_OFFICE_DOCUMENT)
            .next()
            .map(str::to_owned)
            .ok_or(SheetsError::NotAWorkbook)?;
        let main_root = Arc::clone(package.tree(&main)?.ok_or(SheetsError::NotAWorkbook)?.root());
        let strings = match package.relationships(&main)?.targets_of_type(REL_SHARED_STRINGS).next() {
            Some(part) if package.has_part(part) => package.tree(part)?.map(|tree| match carried {
                Some(SharedStrings(strings)) if strings.is_for(part, tree.root()) => strings,
                _ => Strings::new(part.to_owned(), Arc::clone(tree.root())),
            }),
            _ => None,
        };
        Ok(WorkbookWriter {
            package,
            main,
            main_root,
            strings,
            styles: None,
            sheets: BTreeMap::new(),
            tables: BTreeMap::new(),
            full_calculation: false,
            drop_chain: false,
            compact: true,
            layouts: Vec::new(),
            main_changed: false,
        })
    }

    /// The workbook `package` holds, opened for an edit in a session: new strings appended
    /// and the counts brought up to date, nothing dropped or renumbered, so only the sheets
    /// written and the shared strings change (decision `sst-compact-on-save-2026-12-05`:
    /// the session's save compacts, as Excel's does).
    ///
    /// # Errors
    /// As [`WorkbookWriter::of`].
    pub fn for_edit(package: Package) -> Result<WorkbookWriter, SheetsError> {
        WorkbookWriter::for_edit_carrying(package, None)
    }

    /// [`WorkbookWriter::for_edit`], starting from the shared-string index `strings` where it
    /// is the one of this package's table (the index an edit left, carried to the package it
    /// made: [`crate::source::SourceCache::take_strings`]), rather than indexing every item.
    ///
    /// # Errors
    /// As [`WorkbookWriter::of`].
    pub fn for_edit_carrying(package: Package, strings: Option<SharedStrings>) -> Result<WorkbookWriter, SheetsError> {
        Ok(WorkbookWriter {
            compact: false,
            ..WorkbookWriter::of_carrying(package, strings)?
        })
    }

    /// Whether the workbook has a sheet named `name` (its relationship and part there).
    ///
    /// # Errors
    /// The sheet's XML error, or a sheet without `sheetData`.
    pub fn has_sheet(&mut self, name: &str) -> Result<bool, SheetsError> {
        Ok(self.sheet(name)?.is_some())
    }

    fn sheet(&mut self, name: &str) -> Result<Option<&mut SheetEdit>, SheetsError> {
        if !self.sheets.contains_key(name) {
            let opened = self.open_sheet(name)?;
            self.sheets.insert(name.to_owned(), opened);
        }
        Ok(self.sheets.get_mut(name).and_then(Option::as_mut))
    }

    fn open_sheet(&self, name: &str) -> Result<Option<SheetEdit>, SheetsError> {
        let Some(part) = self.sheet_part(name)? else {
            return Ok(None);
        };
        let rows = SheetRows::of(&self.package, &part)?;
        self.open_sheet_as(name, part, rows)
    }

    /// The part of the sheet named `name`, where the package has it.
    fn sheet_part(&self, name: &str) -> Result<Option<String>, SheetsError> {
        let found = descendants(&self.main_root, "sheet")
            .into_iter()
            .find(|s| s.attribute(None, "name") == Some(name));
        let Some(id) = found.and_then(|s| s.attribute(Some(REL), "id")) else {
            return Ok(None);
        };
        let rels = self.package.relationships(&self.main)?;
        let part = rels.get(id).and_then(|r| r.target_part.clone());
        Ok(part.filter(|part| self.package.has_part(part)))
    }

    /// The sheet `name` (its part `part`) opened as `rows`, or as a tree where they are none.
    fn open_sheet_as(
        &self,
        name: &str,
        part: String,
        rows: Result<SheetRows, TreeReason>,
    ) -> Result<Option<SheetEdit>, SheetsError> {
        let reason = match rows {
            Ok(rows) => return Ok(Some(SheetEdit::held(part, rows, self.package.limits().xml))),
            Err(reason) => reason,
        };
        let mut sheet = match self.package.tree(&part)? {
            None => return Ok(None),
            Some(tree) => match self.layouts.iter().find(|l| l.is_for(&part, tree.root())) {
                Some(layout) => SheetEdit::from_layout(layout),
                None => SheetEdit::new(part, name, Arc::clone(tree.root()))?,
            },
        };
        sheet.tree_reason = Some(reason);
        Ok(Some(sheet))
    }

    /// What a write's plan asks of the sheet `sheet` of `workbook` (this writer's version of
    /// it, named `name` here), each as a whole pass's facts give it ([`WriteFacts`]); and the
    /// sheet opened for this writer where it has not opened it yet, from the rows `sources`
    /// keeps or by one pass over its rows (kept there for the version's next writer).
    ///
    /// Where the sheet is held as its rows, no cell is read again for them: where the pass
    /// that found the rows noted the cells, the sheet's whole facts are told from its
    /// skeleton (the part without `sheetData`'s rows) and those notes, with the shared
    /// strings' count, and kept in `sources` (for the version's reads, and carried to the
    /// version the write makes); else the merged areas and the protection are read from the
    /// skeleton and the array blocks as carried. Facts `sources` keeps are taken as they are.
    /// Only a sheet edited as a tree ([`TreeReason`]), or one this writer opened before, or
    /// rows an edit left whose array blocks were not carried, or a cell naming a shared string
    /// past the table's end ([`CellFacts::sheet_facts`]), read its whole facts.
    ///
    /// # Errors
    /// The sheet's parts unreadable.
    pub fn write_facts(
        &mut self,
        name: &str,
        sources: &SourceCache,
        workbook: &Workbook,
        sheet: &SheetEntry,
        settings: &ReadSettings,
    ) -> Result<WriteFacts, SourceError> {
        let outline = self.open_held(name, sources, workbook, sheet)?;
        if let Some(kept) = sources.facts_kept(sheet) {
            return Ok(WriteFacts::of(&kept));
        }
        if let Some((root, arrays, cells)) = outline {
            let told = cells.and_then(|cells| crate::cells::sheet_facts_of_rows(workbook, settings, &cells, &root));
            if let Some(facts) = told {
                return Ok(WriteFacts::of(&sources.keep_facts(sheet, facts)));
            }
            let Some(arrays) = arrays else {
                let facts = sources.facts(workbook, sheet, settings)?;
                return Ok(WriteFacts::of(&facts));
            };
            let facts = SheetFacts::outline(&root);
            return Ok(WriteFacts {
                merges: facts.merges,
                arrays,
                protected: facts.protected,
            });
        }
        let facts = sources.facts(workbook, sheet, settings)?;
        Ok(WriteFacts::of(&facts))
    }

    /// The sheet `name` (`sheet` of the version) opened where this writer has not opened it:
    /// from the rows `sources` keeps, else by a pass (its rows then kept there, a part as the
    /// version was opened); where it is held as its rows, its skeleton's root, its array
    /// blocks where known (the pass's, or kept), and the pass's notes of its cells. The cells the
    /// pass read are `workbook`'s, where it has not read them all: the version the write makes
    /// takes the rows it does not change from them.
    fn open_held(
        &mut self,
        name: &str,
        sources: &SourceCache,
        workbook: &Workbook,
        sheet: &SheetEntry,
    ) -> Result<Option<HeldOutline>, SheetsError> {
        if self.sheets.contains_key(name) {
            return Ok(None);
        }
        let Some(part) = self
            .sheet_part(name)?
            .filter(|part| sheet.part.as_deref() == Some(part.as_str()))
        else {
            return Ok(None);
        };
        let rows = match sources.rows().of(&self.package, &part) {
            Some(kept) => Ok(kept),
            None => {
                let found = SheetRows::found(&self.package, &part, workbook.lacks_store(&self.package, &part))?;
                let rows = found.map(|(rows, store)| {
                    store.into_iter().for_each(|store| workbook.keep_store(&part, store));
                    rows
                });
                let passed = !matches!(self.package.part(&part), Some(ooxml_opc::PartVersion::Pieces(_)));
                if let (Ok(found), true) = (&rows, passed) {
                    sources.keep_rows(&self.package, &part, found.clone());
                }
                rows
            }
        };
        let outline = rows.as_ref().ok().map(|rows| {
            let arrays = rows
                .cells
                .as_ref()
                .map(|cells| Arc::clone(&cells.arrays))
                .or_else(|| sources.arrays_kept(&part));
            if let Some(arrays) = &arrays {
                sources.keep_arrays(&part, Arc::clone(arrays));
            }
            (Arc::clone(rows.skeleton.root()), arrays, rows.cells.clone())
        });
        let opened = self.open_sheet_as(name, part, rows)?;
        self.sheets.insert(name.to_owned(), opened);
        Ok(outline)
    }

    /// The rows numbered `rows` of the sheet named `name` read ahead of the reads a write
    /// makes of them: a sheet held as its rows reads those not held together, in the order
    /// of the part (each stretch of its entry inflated once). Nothing for a sheet held as a
    /// tree, or not opened.
    ///
    /// # Errors
    /// As [`WorkbookWriter::has_sheet`].
    pub fn read_ahead(&mut self, name: &str, rows: &[u32]) -> Result<(), SheetsError> {
        if let Some(sheet) = self.sheet(name)? {
            sheet.read_ahead(rows);
        }
        Ok(())
    }

    /// Each sheet opened that is written as a tree rather than as its rows' bytes, and why
    /// (efficiency step E3: a few cells written into a large sheet should not parse it).
    #[must_use]
    pub fn tree_reasons(&self) -> Vec<(String, TreeReason)> {
        self.sheets
            .values()
            .flatten()
            .filter_map(|s| s.tree_reason.map(|r| (s.part.clone(), r)))
            .collect()
    }

    /// What the cell `cell` of the sheet `name` holds now.
    ///
    /// # Errors
    /// As [`WorkbookWriter::has_sheet`], or a cell that cannot be read.
    pub fn value(&mut self, name: &str, cell: Cell) -> Result<Option<Value>, SheetsError> {
        if self.sheet(name)?.is_none() {
            return Ok(None);
        }
        match self.sheets.get(name).and_then(Option::as_ref) {
            Some(sheet) => sheet.value(cell, self.strings.as_ref()),
            None => Ok(None),
        }
    }

    /// Write `value` into `cell` of the sheet `name` (a new cell styled as `style_from`, where
    /// given and styled), then name its tables' columns after their headers again.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`] for a sheet that is not there; [`SheetsError::Unsupported`]
    /// for a cell holding a formula or a table this does not read; a reference that cannot
    /// be read.
    pub fn set_value(
        &mut self,
        name: &str,
        cell: Cell,
        value: &Write,
        style_from: Option<Cell>,
    ) -> Result<(), SheetsError> {
        self.write_cell(name, cell, value, style_from)?;
        self.sync_tables(name)
    }

    /// [`WorkbookWriter::set_value`] without naming the tables' columns again (`set_value`
    /// alone; [`WorkbookWriter::sync_tables`] after).
    ///
    /// # Errors
    /// As [`WorkbookWriter::set_value`].
    pub fn write_cell(
        &mut self,
        name: &str,
        cell: Cell,
        value: &Write,
        style_from: Option<Cell>,
    ) -> Result<(), SheetsError> {
        let mut strings = self.strings.take();
        let written = self
            .opened(name)
            .and_then(|sheet| sheet.set_value(cell, value, style_from, &mut strings));
        self.strings = strings;
        written
    }

    /// Write `value` into `cell` of the sheet `name` at the model level, with the format
    /// `style` (`None` keeps the cell's): ooxml-edit's `Worksheet.write`. Whether anything
    /// changed; a formula written or replaced drops the calculation chain when the workbook
    /// is finished.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; [`SheetsError::InvalidWrite`] for a value or position a
    /// cell cannot hold; [`SheetsError::SharedFormula`] for the master of a shared formula
    /// (release it first); a reference that cannot be read.
    pub fn write(
        &mut self,
        name: &str,
        cell: Cell,
        value: &CellWrite,
        style: Option<u32>,
    ) -> Result<bool, SheetsError> {
        if matches!(value, CellWrite::Rich(_)) {
            self.style_sheet()?;
        }
        let mut strings = self.strings.take();
        let styles = self.styles.take();
        let written = self.opened(name).and_then(|sheet| {
            sheet.write(
                cell,
                value,
                style,
                &mut strings,
                styles.as_ref().and_then(Option::as_ref),
            )
        });
        self.strings = strings;
        self.styles = styles;
        written
    }

    /// Write `cells` into row `row` of the sheet `name`, in the order given: what
    /// [`WorkbookWriter::write`] of each cell in turn does, byte for byte, the row made whole
    /// where the sheet holds none (phase 5 A3). How many changed a cell.
    ///
    /// # Errors
    /// As [`WorkbookWriter::write`], for the first cell refused; the writer is then left
    /// part written, to be dropped.
    pub fn write_row(&mut self, name: &str, row: u32, cells: &[RowCell]) -> Result<usize, SheetsError> {
        if cells.iter().any(|(_, value, _)| matches!(value, CellWrite::Rich(_))) {
            self.style_sheet()?;
        }
        let mut strings = self.strings.take();
        let styles = self.styles.take();
        let written = self
            .opened(name)
            .and_then(|sheet| sheet.write_row(row, cells, &mut strings, styles.as_ref().and_then(Option::as_ref)));
        self.strings = strings;
        self.styles = styles;
        written
    }

    fn style_sheet(&mut self) -> Result<Option<&mut StyleSheet>, SheetsError> {
        if self.styles.is_none() {
            let part = self
                .package
                .relationships(&self.main)?
                .targets_of_type(REL_STYLES)
                .next()
                .map(str::to_owned);
            let found = match part {
                Some(part) if self.package.has_part(&part) => self
                    .package
                    .tree(&part)?
                    .map(|tree| StyleSheet::new(part, Arc::clone(tree.root()))),
                _ => None,
            };
            self.styles = Some(found);
        }
        Ok(self.styles.as_mut().and_then(Option::as_mut))
    }

    /// How many cell formats the workbook has; `None` when it has no style part.
    ///
    /// # Errors
    /// The style part's XML error.
    pub fn style_count(&mut self) -> Result<Option<usize>, SheetsError> {
        Ok(self.style_sheet()?.map(|s| s.count()))
    }

    /// The cell format that is `style` with the number format `format` and everything else
    /// the same: `style` itself when it has it, an identical one, or one appended (a code to
    /// the workbook's own formats when new).
    ///
    /// # Errors
    /// A workbook without cell formats, or a format `style` that it does not have.
    pub fn with_number_format(&mut self, style: u32, format: &NumberFormatRef) -> Result<u32, SheetsError> {
        self.style_sheet()?
            .ok_or_else(no_formats)?
            .with_number_format(style, format)
    }

    /// The cell format that is `style` with its text wrapped, everything else the same.
    ///
    /// # Errors
    /// As [`WorkbookWriter::with_number_format`].
    pub fn with_wrap_text(&mut self, style: u32) -> Result<u32, SheetsError> {
        self.style_sheet()?.ok_or_else(no_formats)?.with_wrap_text(style)
    }

    /// Whether each cell format locks its cells on a protected sheet ([`Locked`]): every
    /// one when the workbook has no cell formats.
    ///
    /// # Errors
    /// The style part's XML error.
    pub fn locks(&mut self) -> Result<Locked, SheetsError> {
        Ok(self.style_sheet()?.map(|s| s.locked()).unwrap_or_default())
    }

    /// Whether `cell` of the sheet `name` is locked by its format, as one typed there takes
    /// it ([`WorkbookWriter::style`], inherited), `locks` the workbook's.
    ///
    /// # Errors
    /// As [`WorkbookWriter::style`].
    pub fn locked(&mut self, name: &str, cell: Cell, locks: &Locked) -> Result<bool, SheetsError> {
        Ok(locks.style(self.style(name, cell, true)?))
    }

    /// The unlocked cells of the sheet `name` as ranges of `label` (whole columns, whole rows,
    /// then blocks), at most `limit`, and whether there are more.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn unlocked(
        &mut self,
        name: &str,
        locks: &Locked,
        label: &str,
        limit: usize,
    ) -> Result<(Vec<String>, bool), SheetsError> {
        self.opened(name)?.unlocked(locks, label, limit)
    }

    /// What `cell` of the sheet `name` holds now ([`CellContent`]).
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; a cell that cannot be read.
    pub fn content(&mut self, name: &str, cell: Cell) -> Result<CellContent, SheetsError> {
        let strings = self.strings.take();
        let found = self
            .opened(name)
            .and_then(|sheet| sheet.content(cell, strings.as_ref()));
        self.strings = strings;
        found
    }

    /// The format of `cell` of the sheet `name`: its own, or with `inherited` for a cell with
    /// none its row's or column's (what a value typed there takes).
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; a cell that cannot be read.
    pub fn style(&mut self, name: &str, cell: Cell, inherited: bool) -> Result<u32, SheetsError> {
        self.opened(name)?.style(cell, inherited)
    }

    /// Whether the sheet `name` holds row `row` (written or not): where it does not, each of
    /// its cells holds nothing and has no format of its own, and one typed there takes its
    /// column's ([`WorkbookWriter::style`]).
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn has_row(&mut self, name: &str, row: u32) -> Result<bool, SheetsError> {
        Ok(self.opened(name)?.row_place(i64::from(row)).is_some())
    }

    /// Whether row `row` of the sheet `name` has a height of its own (`customHeight`).
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn custom_height(&mut self, name: &str, row: u32) -> Result<bool, SheetsError> {
        Ok(self.opened(name)?.custom_height(row))
    }

    /// Give `cell` of the sheet `name` the format `style`, its value untouched; whether
    /// anything changed (`set_style`).
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; a position off the grid.
    pub fn set_style(&mut self, name: &str, cell: Cell, style: u32) -> Result<bool, SheetsError> {
        self.opened(name)?.set_style(cell, style)
    }

    /// The shared formula group `cell` of the sheet `name` is a member of.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; a reference that cannot be read.
    pub fn shared_group(&mut self, name: &str, cell: Cell) -> Result<Option<SharedGroup>, SheetsError> {
        self.opened(name)?.shared_group(cell)
    }

    /// Take the master `cell` of the sheet `name` out of its shared formula group, every
    /// other member keeping its formula (`release_shared`); the cells whose formula changed.
    /// `translate(text, rows, columns)` moves the master's formula by a member's offset.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; `translate`'s refusal, before anything changes.
    pub fn release_shared(
        &mut self,
        name: &str,
        cell: Cell,
        translate: &dyn Fn(&str, i64, i64) -> Result<String, SheetsError>,
        written: &[Cell],
    ) -> Result<Vec<Cell>, SheetsError> {
        self.opened(name)?.release_shared(cell, translate, written)
    }

    /// Ask the application to recalculate every formula when it opens the workbook
    /// (`calcPr fullCalcOnLoad="1"`, written when the workbook is finished); whether that
    /// changes the workbook (it does not ask already).
    pub fn request_full_calculation(&mut self) -> bool {
        let asked = self.full_calculation || calc::request_full_calculation(&self.main_root).is_none();
        self.full_calculation = true;
        !asked
    }

    /// Every formula's cached value may be stale now, as xlsx-agent's edits say after any
    /// write (0.1's `Editor.write`): the calculation chain is dropped and the application asked
    /// to recalculate on open, whatever was written.
    pub fn invalidate_calculation(&mut self) {
        self.request_full_calculation();
        self.drop_chain = true;
    }

    /// The sheet `name`, opened.
    fn opened(&mut self, name: &str) -> Result<&mut SheetEdit, SheetsError> {
        self.sheet(name)?.ok_or_else(|| SheetsError::NoSheet(name.to_owned()))
    }

    /// Whether `cell` of the sheet `name` holds no value (`is_empty`: a cell with only a
    /// style counts as empty).
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; a cell that cannot be read.
    pub fn is_empty(&mut self, name: &str, cell: Cell) -> Result<bool, SheetsError> {
        self.opened(name)?;
        match self.sheets.get(name).and_then(Option::as_ref) {
            Some(sheet) => sheet.is_empty(cell, self.strings.as_ref()),
            None => Err(SheetsError::NoSheet(name.to_owned())),
        }
    }

    /// Move the cell at `from` of the sheet `name` -- value, formula and style -- onto `to`
    /// (`move`).
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; a reference that cannot be read.
    pub fn move_cell(&mut self, name: &str, from: Cell, to: Cell) -> Result<(), SheetsError> {
        self.opened(name)?.move_cell(from, to)
    }

    /// Remove `cell` of the sheet `name`, style and all (`clear`).
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; [`SheetsError::Unsupported`] for a cell holding a formula.
    pub fn clear(&mut self, name: &str, cell: Cell) -> Result<(), SheetsError> {
        self.opened(name)?.clear(cell)
    }

    /// Keep the tables of the sheet `name` in step with a line of cells put in or taken out
    /// (`shift_tables`).
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; [`SheetsError::Unsupported`] for a table reference this
    /// does not read.
    pub fn shift_tables(&mut self, name: &str, shift: Shift) -> Result<(), SheetsError> {
        let part = self.opened(name)?.part.clone();
        for table in self.package.relationships(&part)?.targets_of_type(REL_TABLE) {
            let Some(root) = self.table_root(table)? else { continue };
            if let Some(changed) = table_shift::shifted(&root, shift)? {
                self.tables.insert(table.to_owned(), Arc::new(changed));
            }
        }
        Ok(())
    }

    fn table_root(&self, part: &str) -> Result<Option<Arc<Element>>, SheetsError> {
        Ok(match self.tables.get(part) {
            Some(root) => Some(Arc::clone(root)),
            None => self.package.tree(part)?.map(|tree| Arc::clone(tree.root())),
        })
    }

    /// Grow the table part `part` to `area`, its AutoFilter to the same less its `totals`
    /// rows (xlsx-agent 0.1.43's `_grow`: rows appended below it).
    ///
    /// # Errors
    /// [`SheetsError::InvalidWrite`] where there is no such table part; an area off the grid.
    pub fn grow_table(&mut self, part: &str, area: Area, totals: u32) -> Result<(), SheetsError> {
        let root = self
            .table_root(part)?
            .ok_or_else(|| SheetsError::InvalidWrite(format!("no table part {part}")))?;
        let grown = tables::grown(&root, area, totals)?;
        self.tables.insert(part.to_owned(), Arc::new(grown));
        Ok(())
    }

    /// Whether a table part was changed (grown, shifted or its columns named again).
    #[must_use]
    pub fn tables_changed(&self) -> bool {
        !self.tables.is_empty()
    }

    /// Name the columns of the tables of the sheet `name` after their header cells again
    /// (`sync_tables`).
    ///
    /// # Errors
    /// [`SheetsError::Unsupported`] for a table this does not read; a header that cannot be
    /// read.
    pub fn sync_tables(&mut self, name: &str) -> Result<(), SheetsError> {
        let Some(sheet) = self.sheets.get(name).and_then(Option::as_ref) else {
            return Ok(());
        };
        for part in self.package.relationships(&sheet.part)?.targets_of_type(REL_TABLE) {
            let Some(root) = self.table_root(part)? else { continue };
            if let Some(changed) = tables::synced(&root, sheet, self.strings.as_ref())? {
                self.tables.insert(part.to_owned(), Arc::new(changed));
            }
        }
        Ok(())
    }

    /// The workbook's bytes with what was written (`None` where nothing changed): each written
    /// sheet's `dimension` brought up to date, and the shared strings as Excel saves them
    /// (`Workbook.finish`, then what Excel does on save): the items no cell uses any more
    /// dropped, every sheet's indices renumbered, `count` and `uniqueCount` brought up to date
    /// ([`WorkbookWriter::shared_strings`]).
    ///
    /// # Errors
    /// A part's XML error, or the package's when it is saved.
    pub fn finish(self) -> Result<Option<Vec<u8>>, SheetsError> {
        Ok(match self.finish_package()? {
            Some(package) => Some(package.save()?),
            None => None,
        })
    }

    /// This writer opening a sheet on one of `layouts` where it is that sheet's root's (the
    /// layouts carried to its package: [`crate::source::SourceCache::layouts`]) rather than
    /// passing over its rows.
    #[must_use]
    pub fn with_layouts(self, layouts: Vec<Arc<SheetLayout>>) -> WorkbookWriter {
        WorkbookWriter { layouts, ..self }
    }

    /// [`WorkbookWriter::finish`]'s package, not saved: `None` where nothing changed.
    ///
    /// # Errors
    /// A part's XML error.
    pub fn finish_package(self) -> Result<Option<Package>, SheetsError> {
        Ok(self.finish_written()?.map(|(package, _)| package))
    }

    /// [`WorkbookWriter::finish_package`], with the plain writes made to each sheet written
    /// and its layout as written ([`SheetWrites`]), and the shared-string index as left
    /// ([`BookWrites`]): what a reader carries the sheets' facts, layouts and the index to the
    /// package with ([`crate::source::SourceCache::carried`]).
    ///
    /// # Errors
    /// A part's XML error.
    pub fn finish_written(mut self) -> Result<Option<(Package, BookWrites)>, SheetsError> {
        let written: Vec<&mut SheetEdit> = self.sheets.values_mut().flatten().filter(|s| s.changed).collect();
        let any_sheet = !written.is_empty();
        for sheet in written {
            sheet.measure()?;
        }
        let mut package = self.package.clone();
        let mut changed = false;
        for sheet in self.sheets.values_mut().flatten().filter(|s| s.changed) {
            package = match sheet.finished()? {
                Finished::Pieces(pieces) => package.with_pieces(&sheet.part, pieces),
                Finished::Tree(tree) => package.with_tree(&sheet.part, tree)?,
                Finished::Root(root) => with_root(&package, &sheet.part, &root)?,
            };
            changed = true;
        }
        let string_cells: i64 = self.sheets.values().flatten().map(|s| s.string_cells).sum();
        let mut left = None;
        if let Some(mut strings) = self.strings.take() {
            if self.compact {
                if strings.changed || any_sheet {
                    package = self.shared_strings(package, &mut strings, Saving::plain(&NeverCancel))?;
                }
            } else if strings.changed || string_cells != 0 {
                let stated = strings.stated_count().unwrap_or(0);
                strings.recount(usize::try_from(stated.saturating_add(string_cells)).unwrap_or(0));
            }
            if strings.changed {
                let root = Arc::clone(strings.root());
                package = with_root(&package, &strings.part, &root)?;
                changed = true;
            }
            left = Some(SharedStrings(strings.carried()));
        }
        if let Some(Some(styles)) = &self.styles {
            if styles.changed {
                package = with_root(&package, &styles.part, &styles.root)?;
                changed = true;
            }
        }
        for (part, root) in &self.tables {
            package = with_root(&package, part, root)?;
            changed = true;
        }
        if self.drop_chain || self.sheets.values().flatten().any(|s| s.formulas_changed) {
            let dropped = calc::drop_calc_chain(&package, &self.main)?;
            changed |= !dropped.same_parts(&package);
            package = dropped;
        }
        if self.full_calculation {
            if let Some(root) = calc::request_full_calculation(&self.main_root) {
                self.main_root = Arc::new(root);
                self.main_changed = true;
            }
        }
        if self.main_changed {
            package = with_root(&package, &self.main, &self.main_root)?;
            changed = true;
        }
        let sheets = self
            .sheets
            .values()
            .flatten()
            .filter(|s| s.changed)
            .map(SheetEdit::writes)
            .collect();
        let writes = BookWrites { sheets, strings: left };
        Ok(changed.then_some((package, writes)))
    }

    /// `package` (the written sheets in it) with the shared strings as Excel saves them
    /// (excel/observations/shared-strings-excel.json): the items no cell of any worksheet
    /// uses dropped, the others kept as they are in their order ([`Strings::compact`]), each
    /// worksheet whose indices change renumbered in place, written or not, and `count` (the
    /// cells holding a shared string) and `uniqueCount` brought up to date. Every sheet is
    /// scanned ([`shared::uses`]), its tree never built, the sheets side by side.
    ///
    /// The items are only recounted, none dropped, where an index could be misread: a cell
    /// whose index is not one item's, a sheet that is not a transitional worksheet in UTF-8,
    /// or cells this does not renumber (macro sheets, shared-workbook revisions).
    ///
    /// The cells `saving` gives a value hold no shared string any more, and are given it in the same
    /// pass that renumbers their sheet.
    fn shared_strings(
        &self,
        package: Package,
        strings: &mut Strings,
        saving: Saving<'_>,
    ) -> Result<Package, SheetsError> {
        let rels = package.relationships(&self.main)?;
        let parts: Vec<String> = rels
            .targets_of_type(REL_WORKSHEET)
            .filter(|part| package.has_part(part))
            .map(str::to_owned)
            .collect();
        let other_cells = OTHER_CELLS
            .iter()
            .any(|kind| rels.targets_of_type(kind).next().is_some());
        let items = strings.len();
        let scanned = parallel(&parts, |part| match saving.valued(&package, part) {
            Some(sheet) => sheet.uses(items),
            None => match package.read(part)? {
                Some(bytes) => shared::uses(part, &bytes, items),
                None => Ok(shared::Uses::default()),
            },
        })?;
        let cells = scanned.iter().map(|u| u.cells).sum();
        let exact = !other_cells && scanned.iter().all(|u| u.exact);
        let map = if exact {
            let mut used = vec![false; items];
            for uses in &scanned {
                for (all, one) in used.iter_mut().zip(&uses.used) {
                    *all |= *one;
                }
            }
            strings.compact(&used)
        } else {
            None
        };
        strings.recount(cells);
        // the sheets holding an index at or past the first item dropped
        let first = map
            .as_ref()
            .map_or(items, |map| map.iter().position(Option::is_none).unwrap_or(items));
        let moved = |uses: &shared::Uses| uses.highest.is_some_and(|h| h >= first);
        let moved: Vec<String> = parts
            .iter()
            .zip(&scanned)
            .filter(|(part, uses)| moved(uses) && saving.valued(&package, part).is_none())
            .map(|(part, _)| part.clone())
            .collect();
        let map = map.as_deref();
        let renumbered = parallel(&moved, |part| match (package.read(part)?, map) {
            (Some(bytes), Some(map)) => shared::renumbered(part, &bytes, map),
            _ => Ok(None),
        })?;
        let mut package = saving.write(package, map)?;
        for (part, bytes) in moved.iter().zip(renumbered) {
            if let Some(bytes) = bytes {
                package = package.with_bytes(part, Arc::from(bytes));
            }
        }
        Ok(package)
    }
}

/// What a save writes in a version's formula cells: each sheet part's values, in the parts' order.
pub(crate) struct Saving<'a> {
    pub(crate) values: Vec<(String, SheetValues)>,
    pub(crate) limits: ooxml_xml::Limits,
    /// The bytes of a sheet read at once.
    pub(crate) window: usize,
    pub(crate) cancel: &'a dyn Cancel,
}

impl<'a> Saving<'a> {
    /// No values.
    fn plain(cancel: &'a dyn Cancel) -> Saving<'a> {
        Saving {
            values: Vec::new(),
            limits: ooxml_xml::Limits::default(),
            window: READ,
            cancel,
        }
    }

    pub(crate) fn valued<'s>(&'s self, package: &'s Package, part: &'s str) -> Option<Valued<'s>> {
        let (_, values) = self.values.iter().find(|(own, _)| own == part)?;
        Some(Valued {
            package,
            part,
            values,
            limits: &self.limits,
            window: self.window,
            cancel: self.cancel,
        })
    }

    /// `package` with the values, and the indices of their sheets as `map` has them. The values are
    /// let go before the package takes what was written.
    fn write(self, package: Package, map: Option<&[Option<usize>]>) -> Result<Package, SheetsError> {
        let parts: Vec<String> = self.values.iter().map(|(part, _)| part.clone()).collect();
        let written = parallel(&parts, |part| {
            let sheet = self.valued(&package, part);
            sheet.map(|sheet| sheet.written(map)).transpose()
        })?;
        drop(self);
        let mut out = package;
        for (part, written) in parts.iter().zip(written) {
            if let Some(written) = written {
                out = out.with_written(part, written)?;
            }
        }
        Ok(out)
    }
}

/// The relationships from a workbook to parts whose cells may hold a shared string's index
/// that the writer does not renumber.
const OTHER_CELLS: [&str; 3] = [
    "http://schemas.microsoft.com/office/2006/relationships/xlMacrosheet",
    "http://schemas.microsoft.com/office/2006/relationships/xlIntlMacrosheet",
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/revisionHeaders",
];

/// `each` of `items`, the items split among the machine's threads; their results in order.
fn parallel<T: Send>(
    items: &[String],
    each: impl Fn(&String) -> Result<T, SheetsError> + Sync,
) -> Result<Vec<T>, SheetsError> {
    let workers = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(items.len())
        .max(1);
    let size = items.len().div_ceil(workers).max(1);
    let each = &each;
    let chunks: Vec<Result<Vec<T>, SheetsError>> = std::thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(size)
            .map(|chunk| scope.spawn(move || chunk.iter().map(each).collect::<Result<Vec<T>, SheetsError>>()))
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(SheetsError::Unsupported("a sheet's scan failed".to_owned())))
            })
            .collect()
    });
    let mut out = Vec::with_capacity(items.len());
    for chunk in chunks {
        out.extend(chunk?);
    }
    Ok(out)
}

/// `package` with `part`'s root replaced by `root` (its prolog kept).
fn no_formats() -> SheetsError {
    SheetsError::InvalidWrite("the workbook has no cell formats".to_owned())
}

fn with_root(package: &Package, part: &str, root: &Arc<Element>) -> Result<Package, SheetsError> {
    let tree = package.tree(part)?.unwrap_or_else(|| Tree::from_root(Arc::clone(root)));
    Ok(package.with_tree(part, tree.with_root(Arc::clone(root)))?)
}

/// `package` after cells went from it other than by a write (a sheet deleted or cleared), as
/// 0.1's sheet operations leave it (`drop_calc_chain`, `request_full_calculation`, and the
/// shared strings marked changed so the step's `finish` recounts them): the calculation
/// chain dropped, a full recalculation asked for, and the shared strings' `count` (the cells
/// of every worksheet holding one) and `uniqueCount` brought up to date where the table
/// states them, the table written anew either way.
///
/// # Errors
/// A part's XML error.
pub fn after_cells_removed(package: Package) -> Result<Package, SheetsError> {
    let mut writer = WorkbookWriter::for_edit(package.clone())?;
    writer.invalidate_calculation();
    let mut strings = writer.strings.take();
    let main = writer.main.clone();
    let mut out = writer.finish_package()?.unwrap_or(package);
    if let Some(strings) = strings.as_mut() {
        let rels = out.relationships(&main)?;
        let parts: Vec<String> = rels
            .targets_of_type(REL_WORKSHEET)
            .filter(|part| out.has_part(part))
            .map(str::to_owned)
            .collect();
        let items = strings.len();
        let scanned = parallel(&parts, |part| match out.read(part)? {
            Some(bytes) => shared::uses(part, &bytes, items),
            None => Ok(shared::Uses::default()),
        })?;
        strings.recount(scanned.iter().map(|u| u.cells).sum());
        let root = Arc::clone(strings.root());
        out = with_root(&out, &strings.part, &root)?;
    }
    Ok(out)
}

/// `package` with its shared strings as Excel saves them ([`WorkbookWriter::finish`]'s
/// compaction: the items no cell uses dropped, the sheets renumbered, the counts brought up
/// to date), where a session's edits changed them (its part no longer the archive's entry);
/// `None` where nothing changes. What a session's save of an edited workbook runs, so no
/// saved file carries a text an edit replaced (decision `sst-compact-on-save-2026-12-05`).
///
/// # Errors
/// A part's XML error.
pub fn compact_on_save(package: &Package) -> Result<Option<Package>, SheetsError> {
    written_on_save(package, Saving::plain(&NeverCancel))
}

/// [`compact_on_save`], with `saving`'s values: the one place a save's sheets are written.
///
/// # Errors
/// A part's XML error, or a stop.
pub(crate) fn written_on_save(package: &Package, saving: Saving<'_>) -> Result<Option<Package>, SheetsError> {
    let writer = WorkbookWriter::of(package.clone())?;
    let strings = writer.strings.clone();
    let edited = |s: &Strings| !matches!(package.part(&s.part), None | Some(ooxml_opc::PartVersion::Raw(_)));
    let Some(mut strings) = strings.filter(edited) else {
        let values = !saving.values.is_empty();
        return values.then(|| saving.write(package.clone(), None)).transpose();
    };
    let mut out = writer.shared_strings(package.clone(), &mut strings, saving)?;
    if strings.changed {
        let root = Arc::clone(strings.root());
        out = with_root(&out, &strings.part, &root)?;
    }
    // compressed once, now: the package holds no text of them, and is saved again by a copy
    for part in out.changed_from(package) {
        if let (None, Some(bytes)) = (out.stored_entry(&part), out.read_saved(&part)?) {
            out = out.with_compressed(&part, &bytes)?;
        }
    }
    Ok((!out.same_parts(package)).then_some(out))
}
