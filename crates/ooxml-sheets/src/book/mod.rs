//! Owns: [`Workbook`] -- a SpreadsheetML package opened for reading: its main part, its
//! sheets ([`SheetEntry`]), date system and calculation properties ([`Calculation`],
//! [`Cache`]), read when it opens; and, each read once when first needed, its shared
//! strings ([`SharedStrings`]), number formats ([`Styles`]), defined names
//! ([`DefinedName`]) and tables ([`Table`]).
//!
//! What 0.1's reader reads, it reads alike: the transitional and strict namespaces, and each
//! value as xlsx-agent 0.1 reads it (`cells`). Beside it, the chart tools' reading of a
//! sheet's cells (ooxml-edit's, [`Worksheet`]) and of the shared strings
//! ([`Workbook::shared_string`]), through the same pull reader.
//!
//! With a redaction ([`Workbook::with_redaction`]), every text it gives is redacted: sheet
//! names (shown redacted, the stored name kept: [`SheetEntry::stored_name`]), shared strings,
//! Excel tables' column names, and what [`crate::cells`] reads of a sheet.
//!
//! Must not: change the package, or hold a sheet's tree.

mod calc;
mod comments;
mod names;
mod package;
mod runs;
mod sheets;
mod stored;
mod strings;
mod styles;
mod tables;

use crate::redact::Redaction;
pub use calc::{Cache, Calculation, StaleReason};
pub(crate) use comments::item_text as comments_item_text;
pub use comments::Comment;
pub(crate) use names::range_of;
pub use names::{DefinedName, NotARange};
pub use package::{refusal, refused_words, Refusal};
pub use sheets::{fold_name, pick_sheet, SheetEntry};
pub use stored::{StoredCell, StoredFormula};
pub(crate) use strings::read_xstring;
pub use strings::{decode_xstring, encode_xstring, needs_xstring, SharedStrings};
pub use styles::{classify_format, BuiltinFormats, FormatKind, NumberFormat, Styles};
pub use tables::Table;

pub(crate) use calc::on;

use crate::items::{is_main, item_text as edit_item_text};
use crate::read::strings::{read_item_texts, read_items};
use crate::store::rows::SheetRows;
use crate::store::SheetStore;
use crate::{SheetsError, Worksheet};
use ooxml_opc::{Limits, Package, PartIdentity};
use ooxml_xml::{Element, Tree};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

const REL_OFFICE_DOCUMENT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const REL_OFFICE_DOCUMENT_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument";
const REL_SHARED_STRINGS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings";

type Once<T> = OnceLock<Result<T, SheetsError>>;

/// A sheet part's store, once built (`None`: no such part).
type StoreSlot = Once<Option<Arc<SheetStore>>>;

/// A sheet part's store, and what the part was then.
type Before = (PartIdentity, Arc<StoreSlot>);

/// The sheets read by a version of a workbook, or by one before it where it read them not: for
/// the next version, which reads an unchanged sheet not again, and of one changed the rows
/// changed ([`Workbook::with_read`]). One store of a sheet at most, let go of once the version
/// has its own.
#[derive(Debug, Clone, Default)]
pub struct ReadSheets(Arc<Mutex<HashMap<String, Before>>>);

impl ReadSheets {
    fn held(&self) -> MutexGuard<'_, HashMap<String, Before>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// These for another version, which lets go of its own.
    #[must_use]
    pub fn for_another(&self) -> ReadSheets {
        ReadSheets(Arc::new(Mutex::new(self.held().clone())))
    }
}

/// What the sheets' stores hold now ([`Workbook::held_cells`]), in bytes, and how many cells
/// they have decoded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HeldCells {
    /// The parts' text held while they are read: the most each scan's window has held (its
    /// part is never held whole), until the part is read to its end.
    pub text: usize,
    /// The row indexes.
    pub index: usize,
    /// The blocks of cells decoded so far.
    pub decoded: usize,
    /// The cells decoded so far.
    pub cells: usize,
    /// The rows taken from the version before, not read again.
    pub kept: usize,
    /// How many stores of a version before it holds, of sheets it has not read itself.
    pub older: usize,
}

/// The package's main part: the target of its `officeDocument` relationship.
fn main_part(package: &Package) -> Result<Option<String>, SheetsError> {
    let rels = package.relationships("")?;
    let part = rels
        .targets_of_type(REL_OFFICE_DOCUMENT)
        .chain(rels.targets_of_type(REL_OFFICE_DOCUMENT_STRICT))
        .next()
        .map(str::to_owned);
    Ok(part)
}

/// A workbook, opened for reading. Cheap to share: one package version, its main part's
/// tree, and what was read of it once.
#[derive(Debug)]
pub struct Workbook {
    package: Package,
    part: String,
    tree: Tree,
    xml_limits: ooxml_xml::Limits,
    sheets: Vec<SheetEntry>,
    calculation: Calculation,
    /// The shared strings as 0.1 reads them.
    strings: Once<Arc<SharedStrings>>,
    /// The shared strings as ooxml-edit reads them (the chart tools'); `None` without a table.
    edit_strings: Once<Option<Arc<[String]>>>,
    /// The shared items' rich runs, as 0.1 reads them for Markdown.
    rich_strings: Once<runs::RichTable>,
    styles: Once<Option<Tree>>,
    names: Once<Arc<[DefinedName]>>,
    tables: Once<Arc<[Table]>>,
    /// Whether a formula asks for the clock, looked for once ([`Workbook::asks_the_clock`]).
    clocked: OnceLock<bool>,
    /// Each sheet part's store, built once when first read (`None`: no such part).
    stores: Mutex<HashMap<String, Arc<StoreSlot>>>,
    /// The stores of the versions before, of the sheets it has no store of yet.
    before: ReadSheets,
    /// The terms redacted from every text it gives.
    redaction: Option<Arc<Redaction>>,
}

/// Whether `text` calls `TODAY` or `NOW`, as Excel writes them.
pub(crate) fn asks_the_clock(text: &[u8]) -> bool {
    let mut calls = text.iter().enumerate().filter(|(_, b)| **b == b'(');
    calls.any(|(at, _)| {
        text.get(..at)
            .is_some_and(|t| t.ends_with(b"TODAY") || t.ends_with(b"NOW"))
    })
}

fn read_asks_the_clock(mut reader: impl std::io::Read) -> std::io::Result<bool> {
    const CALL: usize = "TODAY(".len();
    let mut read = vec![0; 1 << 16];
    let mut kept = 0;
    loop {
        let count = reader.read(read.get_mut(kept..).unwrap_or_default())?;
        let held = kept + count;
        if count == 0 || asks_the_clock(read.get(..held).unwrap_or_default()) {
            return Ok(count > 0);
        }
        // a call may go on in what is read next
        let from = held.saturating_sub(CALL);
        read.copy_within(from..held, 0);
        kept = held - from;
    }
}

fn once<T: Clone>(cell: &Once<T>, make: impl FnOnce() -> Result<T, SheetsError>) -> Result<T, SheetsError> {
    cell.get_or_init(make).clone()
}

impl Workbook {
    /// Open an `.xlsx` package from its bytes within `limits`.
    ///
    /// # Errors
    /// The package's own errors, or [`SheetsError::NotAWorkbook`].
    pub fn open(bytes: Arc<[u8]>, limits: &Limits) -> Result<Workbook, SheetsError> {
        Workbook::from_package(Package::open(bytes, limits)?)
    }

    /// Open a file as xlsx-agent 0.1 opens a workbook: a compound file, a BIFF file or
    /// anything but a ZIP is refused before it is unpacked, a package over `limits` or one
    /// that cannot be read is refused, and so is one whose main part declares no Excel kind
    /// ([`SheetsError::Refused`], with 0.1's code).
    ///
    /// # Errors
    /// [`SheetsError::Refused`], or a part's XML error.
    pub fn open_checked(bytes: Arc<[u8]>, limits: &Limits) -> Result<Workbook, SheetsError> {
        if let Some(refused) = refusal(&bytes) {
            return Err(SheetsError::Refused(refused));
        }
        let package = Package::open(bytes, limits).map_err(|error| match error {
            ooxml_opc::OpcError::Zip(ooxml_zip::ZipError::Limit { .. }) => SheetsError::Refused(Refusal::Limit),
            _ => SheetsError::Refused(Refusal::Damaged),
        })?;
        Workbook::from_package_checked(package)
    }

    /// The workbook a package holds, checked as xlsx-agent 0.1 checks an unpacked file
    /// before reading it: a main part, declaring an Excel kind ([`SheetsError::Refused`],
    /// with 0.1's code: `not_a_workbook`, `xlsb`), then read as [`Workbook::from_package`]
    /// reads it.
    ///
    /// # Errors
    /// [`SheetsError::Refused`], or the package's or a part's XML error.
    pub fn from_package_checked(package: Package) -> Result<Workbook, SheetsError> {
        let part = main_part(&package)?
            .filter(|part| package.has_part(part))
            .ok_or(SheetsError::Refused(Refusal::NotAWorkbook))?;
        if let Some(refused) = package::kind_refusal(&package, &part) {
            return Err(SheetsError::Refused(refused));
        }
        Workbook::from_package(package).map_err(|error| match error {
            SheetsError::NotAWorkbook => SheetsError::Refused(Refusal::NotAWorkbook),
            other => other,
        })
    }

    /// The workbook a package holds: its main part (the package's `officeDocument`
    /// relationship), parsed, and its sheets read.
    ///
    /// # Errors
    /// [`SheetsError::NotAWorkbook`] without a main part, or its XML's error.
    pub fn from_package(package: Package) -> Result<Workbook, SheetsError> {
        let part = main_part(&package)?.ok_or(SheetsError::NotAWorkbook)?;
        let tree = package.tree(&part)?.ok_or(SheetsError::NotAWorkbook)?;
        let sheets = sheets::read_sheets(&package, &part, tree.root())?;
        let calculation = Calculation::read(tree.root());
        Ok(Workbook {
            package,
            part,
            tree,
            xml_limits: ooxml_xml::Limits::default(),
            sheets,
            calculation,
            strings: OnceLock::new(),
            edit_strings: OnceLock::new(),
            rich_strings: OnceLock::new(),
            styles: OnceLock::new(),
            names: OnceLock::new(),
            tables: OnceLock::new(),
            clocked: OnceLock::new(),
            stores: Mutex::new(HashMap::new()),
            before: ReadSheets::default(),
            redaction: None,
        })
    }

    /// This workbook reading its parts within `limits` (the package's, for a reader that
    /// streams it): set as it opens, before anything else is read.
    #[must_use]
    pub fn with_xml_limits(mut self, limits: ooxml_xml::Limits) -> Workbook {
        self.xml_limits = limits;
        self
    }

    /// This workbook giving every text with `redaction`'s terms replaced (none: as stored):
    /// set as it opens, before anything else is read.
    #[must_use]
    pub fn with_redaction(self, redaction: Option<Arc<Redaction>>) -> Workbook {
        let Some(redaction) = redaction else {
            return self;
        };
        let mut sheets = self.sheets;
        for sheet in &mut sheets {
            if let Some(stored) = sheet.stored.take() {
                sheet.name = stored;
            }
        }
        sheets::shown_names(&mut sheets, &redaction);
        Workbook {
            sheets,
            strings: OnceLock::new(),
            names: OnceLock::new(),
            tables: OnceLock::new(),
            redaction: Some(redaction),
            ..self
        }
    }

    /// The sheets read so far, by it or by a version before it.
    #[must_use]
    pub fn read_sheets(&self) -> ReadSheets {
        let known = self.before.for_another();
        let held = self.stores.lock().unwrap_or_else(PoisonError::into_inner);
        let named = held.iter().filter(|(_, slot)| slot.get().is_some());
        let own = named.filter_map(|(part, slot)| {
            let content = self.package.part(part)?.identity();
            Some((part.clone(), (content, Arc::clone(slot))))
        });
        known.held().extend(own);
        known
    }

    /// This workbook with the sheets a version before `read`, for as far as it holds the same:
    /// set as it opens, before anything else is read. It lets go of each in `read` as it takes it.
    #[must_use]
    pub fn with_read(self, read: &ReadSheets) -> Workbook {
        let before = read.clone();
        before.held().retain(|part, _| self.package.has_part(part));
        Workbook { before, ..self }
    }

    /// The terms redacted from every text it gives, if any.
    #[must_use]
    pub fn redaction(&self) -> Option<&Arc<Redaction>> {
        self.redaction.as_ref()
    }

    /// `text` as this workbook gives it: redacted, or as it is.
    #[must_use]
    pub fn redacted<'t>(&self, text: &'t str) -> std::borrow::Cow<'t, str> {
        match &self.redaction {
            Some(redaction) => redaction.text(text),
            None => std::borrow::Cow::Borrowed(text),
        }
    }

    /// The Excel kind its main part declares (`xlsx`, `xlsm`, `xltx`, `xltm`); `None` for a
    /// package of no Excel kind (one [`Workbook::open_checked`] refuses).
    #[must_use]
    pub fn kind(&self) -> Option<&'static str> {
        package::kind_of(&self.package, &self.part)
    }

    /// The XML limits its parts are read within.
    pub(crate) fn xml_limits(&self) -> &ooxml_xml::Limits {
        &self.xml_limits
    }

    /// The package.
    pub fn package(&self) -> &Package {
        &self.package
    }

    /// The main part, `xl/workbook.xml`.
    pub fn part(&self) -> &str {
        &self.part
    }

    /// The main part's root element.
    pub(crate) fn root(&self) -> &Element {
        self.tree.root()
    }

    /// Every sheet, in the workbook's order.
    pub fn sheets(&self) -> &[SheetEntry] {
        &self.sheets
    }

    /// The sheets' names, in the workbook's order.
    pub fn sheet_names(&self) -> Vec<String> {
        self.sheets.iter().map(|s| s.name.clone()).collect()
    }

    /// The sheet named `name` (the first of that name, names compared exactly), read as the
    /// chart tools read it; `None` when there is none, or its part is missing.
    ///
    /// # Errors
    /// The sheet part's XML error, or [`SheetsError::NoSheetData`].
    pub fn sheet(&self, name: &str) -> Result<Option<Worksheet<'_>>, SheetsError> {
        let found = self.sheets.iter().find(|s| s.name == name);
        let Some(part) = found.and_then(|s| s.part.clone()) else {
            return Ok(None);
        };
        match self.store(&part)? {
            None => Ok(None),
            Some(store) => Worksheet::new(self, &store, name).map(Some),
        }
    }

    /// The store of the sheet `part` -- its rows indexed, its cells decoded a block at a time
    /// when first read -- built once for this version and shared by every reader; `None` when
    /// the package has no such part.
    ///
    /// # Errors
    /// The part's XML error.
    pub(crate) fn store(&self, part: &str) -> Result<Option<Arc<SheetStore>>, SheetsError> {
        self.store_or(part, || None)
    }

    /// [`Self::store`] of a sheet that `edited`, a later version, holds with other rows: made
    /// from its store, where this one is not read yet, only the rows that differ read. `rows`:
    /// this one's, as the edits began from them.
    ///
    /// # Errors
    /// As [`Self::store`].
    pub(crate) fn store_before(
        &self,
        part: &str,
        edited: &Workbook,
        rows: &SheetRows,
    ) -> Result<Option<Arc<SheetStore>>, SheetsError> {
        self.store_or(part, || {
            let known = edited.store(part).ok()??;
            let (now, own) = (edited.package.part(part)?, rows.unwritten()?);
            SheetStore::after(&known, now, &own, &self.xml_limits)
        })
    }

    /// [`Self::store`], built by `known` where that gives one.
    fn store_or(
        &self,
        part: &str,
        known: impl FnOnce() -> Option<SheetStore>,
    ) -> Result<Option<Arc<SheetStore>>, SheetsError> {
        if !self.package.has_part(part) {
            return Ok(None);
        }
        let own = self.package.part(part);
        let same = |content: &PartIdentity| own.is_some_and(|own| own.identity() == *content);
        let slot = {
            let mut held = self.stores.lock().unwrap_or_else(PoisonError::into_inner);
            let slot = held.entry(part.to_owned()).or_insert_with(|| {
                let mut before = self.before.held();
                let known = before.get(part).is_some_and(|(content, _)| same(content));
                let known = known.then(|| before.remove(part)).flatten();
                known.map_or_else(Arc::default, |(_, slot)| slot)
            });
            Arc::clone(slot)
        };
        slot.get_or_init(|| {
            let before = self.before.held().remove(part);
            let carried = before.and_then(|before| self.carried(part, &before));
            if let Some(store) = carried.or_else(known) {
                return Ok(Some(Arc::new(store)));
            }
            Ok(self
                .package
                .reader(part)?
                .map(|source| Arc::new(SheetStore::build(part, source, &self.xml_limits))))
        })
        .clone()
    }

    /// Whether the sheet `part`, as `package` holds it, is this workbook's and no store of it is
    /// read to its end, here or in a version before: [`Self::keep_store`] takes one.
    pub(crate) fn lacks_store(&self, package: &Package, part: &str) -> bool {
        let (Some(own), Some(theirs)) = (self.package.part(part), package.part(part)) else {
            return false;
        };
        let whole = |slot: &StoreSlot| matches!(slot.get(), Some(Ok(Some(store))) if store.whole());
        let held = self.stores.lock().unwrap_or_else(PoisonError::into_inner);
        let before = self.before.held();
        let slots = held.get(part).into_iter().chain(before.get(part).map(|(_, slot)| slot));
        own.identity() == theirs.identity()
            && package.limits().xml == self.xml_limits
            && !slots.into_iter().any(|slot| whole(slot))
    }

    /// `store`, made of the sheet `part` by a pass over it whole, in place of one read in part.
    pub(crate) fn keep_store(&self, part: &str, store: SheetStore) {
        let mut held = self.stores.lock().unwrap_or_else(PoisonError::into_inner);
        self.before.held().remove(part);
        held.insert(part.to_owned(), Arc::new(OnceLock::from(Ok(Some(Arc::new(store))))));
    }

    /// The store of the sheet `part` made from the one of a version `before`, with what the part
    /// was then; `None` where the part is to be read whole.
    fn carried(&self, part: &str, (was, slot): &Before) -> Option<SheetStore> {
        let before = slot.get()?.as_ref().ok()?.as_ref()?;
        SheetStore::after(before, was.content(), self.package.part(part)?, &self.xml_limits)
    }

    /// What the stores of the sheets read so far hold.
    pub fn held_cells(&self) -> HeldCells {
        let held = self.stores.lock().unwrap_or_else(PoisonError::into_inner);
        let older = self.before.held().len();
        let none = HeldCells {
            older,
            ..HeldCells::default()
        };
        held.values()
            .filter_map(|slot| slot.get().and_then(|s| s.as_ref().ok()).cloned().flatten())
            .fold(none, |sum, store| {
                let one = store.held();
                HeldCells {
                    text: sum.text + one.text,
                    index: sum.index + one.index,
                    decoded: sum.decoded + one.decoded,
                    cells: sum.cells + one.cells,
                    kept: sum.kept + one.kept,
                    older: sum.older,
                }
            })
    }

    /// Whether the workbook part is in strict OOXML's namespace (`purl.oclc.org`), which
    /// 0.1 reads and never edits (its `Workbook.strict`).
    pub fn strict(&self) -> bool {
        self.root().name().namespace() == Some(crate::items::SML_STRICT_NS)
    }

    /// Whether dates count from 1904 (`workbookPr date1904`) rather than 1900.
    pub fn date1904(&self) -> bool {
        self.root()
            .child_elements()
            .find(|e| is_main(e, "workbookPr"))
            .is_some_and(|p| on(p.attribute(None, "date1904")))
    }

    /// Whether the workbook's structure or windows are locked (`workbookProtection`
    /// `lockStructure` or `lockWindows`).
    pub fn protected(&self) -> bool {
        self.root()
            .child_elements()
            .find(|e| is_main(e, "workbookProtection"))
            .is_some_and(|p| on(p.attribute(None, "lockStructure")) || on(p.attribute(None, "lockWindows")))
    }

    /// Whether a sheet that holds no cells (a chart sheet, a dialog sheet) is protected: its
    /// part's `sheetProtection` turns it on (`content` for a chart sheet, else `sheet`). A
    /// sheet of cells says so in its facts ([`crate::cells::SheetFacts::protected`]).
    ///
    /// # Errors
    /// The part's XML error.
    pub fn protected_without_cells(&self, sheet: &SheetEntry) -> Result<bool, SheetsError> {
        let Some(part) = sheet.part.as_deref() else {
            return Ok(false);
        };
        let Some(tree) = self.package.tree(part)? else {
            return Ok(false);
        };
        let attribute = if sheet.kind.as_deref() == Some("chartsheet") {
            "content"
        } else {
            "sheet"
        };
        let protected = tree
            .root()
            .child_elements()
            .find(|e| is_main(e, "sheetProtection"))
            .is_some_and(|p| on(p.attribute(None, attribute)));
        Ok(protected)
    }

    /// The calculation properties as written.
    pub fn calculation(&self) -> &Calculation {
        &self.calculation
    }

    /// The part related to the main part by a relationship whose type ends in `kind`
    /// (`sharedStrings`, `styles`), transitional and strict alike, that the package holds.
    pub(crate) fn related(&self, kind: &str) -> Result<Option<String>, SheetsError> {
        let rels = self.package.relationships(&self.part)?;
        let found = rels
            .iter()
            .filter(|r| !r.external && r.rel_type.rsplit('/').next() == Some(kind))
            .filter_map(|r| r.target_part.clone())
            .find(|p| self.package.has_part(p));
        Ok(found)
    }

    /// The shared strings, as 0.1 reads them, read once.
    ///
    /// # Errors
    /// The table's XML error.
    pub fn strings(&self) -> Result<Arc<SharedStrings>, SheetsError> {
        once(&self.strings, || {
            let Some(part) = self.related("sharedStrings")? else {
                return Ok(Arc::new(SharedStrings::default()));
            };
            let bytes = self.package.read(&part)?.unwrap_or_else(|| Arc::from(&[][..]));
            let items = read_item_texts(&part, &bytes, &self.xml_limits)?
                .iter()
                .map(|text| {
                    let text = decode_xstring(text);
                    match self.redacted(&text) {
                        std::borrow::Cow::Owned(changed) => changed,
                        std::borrow::Cow::Borrowed(_) => text,
                    }
                })
                .collect();
            Ok(Arc::new(SharedStrings::from_items(items)))
        })
    }

    /// The shared strings, where they were read.
    pub(crate) fn strings_read(&self) -> Option<Arc<SharedStrings>> {
        self.strings.get()?.as_ref().ok().cloned()
    }

    /// The shared strings as stored, before any redaction (which could make two texts one):
    /// what two workbooks compared cell by cell compare. Read again when redacted.
    ///
    /// # Errors
    /// The table's XML error.
    pub fn strings_as_stored(&self) -> Result<Arc<SharedStrings>, SheetsError> {
        if self.redaction.is_none() {
            return self.strings();
        }
        let Some(part) = self.related("sharedStrings")? else {
            return Ok(Arc::new(SharedStrings::default()));
        };
        let bytes = self.package.read(&part)?.unwrap_or_else(|| Arc::from(&[][..]));
        let items = read_item_texts(&part, &bytes, &self.xml_limits)?
            .iter()
            .map(|text| decode_xstring(text))
            .collect();
        Ok(Arc::new(SharedStrings::from_items(items)))
    }

    /// The number formats, read once, with `builtins` for ids without a code of the file's.
    ///
    /// # Errors
    /// The style part's XML error.
    pub fn styles(&self, builtins: BuiltinFormats) -> Result<Styles, SheetsError> {
        let tree = once(&self.styles, || match self.related("styles")? {
            Some(part) => Ok(self.package.tree(&part)?),
            None => Ok(None),
        })?;
        Ok(Styles::new(tree.as_ref().map(Tree::root).map(|r| &**r), builtins))
    }

    /// The workbook's default font (the `Normal` style's; Calibri 11 without a stylesheet),
    /// the face its column widths are counted in.
    ///
    /// # Errors
    /// The style part's XML error.
    pub fn default_face(&self) -> Result<crate::widths::Face, SheetsError> {
        let tree = once(&self.styles, || match self.related("styles")? {
            Some(part) => Ok(self.package.tree(&part)?),
            None => Ok(None),
        })?;
        Ok(crate::widths::default_face(tree.as_ref().map(Tree::root).map(|r| &**r)))
    }

    /// The defined names, in the file's order.
    ///
    /// # Errors
    /// None today; kept for the reads that may fail.
    pub fn defined_names(&self) -> Result<Arc<[DefinedName]>, SheetsError> {
        once(&self.names, || {
            let holder = self.root().child_elements().find(|e| is_main(e, "definedNames"));
            Ok(names::read_names(holder.map(|h| &**h), &self.sheets).into())
        })
    }

    /// Whether any formula or defined name calls `TODAY` or `NOW`: the text of the parts, looked
    /// through once and not read as cells. A comment or a text that holds the call counts too:
    /// that costs time alone. False for a part that cannot be read.
    pub(crate) fn asks_the_clock(&self) -> bool {
        *self.clocked.get_or_init(|| {
            let names = self.defined_names().unwrap_or_default();
            let parts = || self.sheets.iter().filter_map(|sheet| sheet.part.as_deref());
            names.iter().any(|name| asks_the_clock(name.formula.as_bytes()))
                || parts().any(|part| {
                    let reader = self.package.reader(part).ok().flatten();
                    reader.is_some_and(|reader| read_asks_the_clock(reader).unwrap_or(false))
                })
        })
    }

    /// The table parts, sheet by sheet in the workbook's order, each in the order its sheet
    /// relates to it.
    ///
    /// # Errors
    /// A sheet's relationships, or a table part's XML error.
    pub fn tables(&self) -> Result<Arc<[Table]>, SheetsError> {
        once(&self.tables, || {
            let mut out = Vec::new();
            for sheet in &self.sheets {
                let (Some(part), Some("worksheet")) = (&sheet.part, sheet.kind.as_deref()) else {
                    continue;
                };
                let written = sheet.written();
                let rels = self.package.relationships(part)?;
                let mut seen = HashSet::new();
                for id in rels
                    .iter()
                    .map(|r| r.id.as_str())
                    .filter(|id| seen.insert(*id))
                    .collect::<Vec<_>>()
                {
                    let Some(rel) = rels.get(id) else { continue };
                    let Some(target) = rel.target_part.as_deref().filter(|p| self.package.has_part(p)) else {
                        continue;
                    };
                    if rel.external || rel.rel_type.rsplit('/').next() != Some("table") {
                        continue;
                    }
                    if let Some(tree) = self.package.tree(target)? {
                        if let Some(table) =
                            tables::read_table(tree.root(), &sheet.name, &written, target, self.redaction.as_deref())
                        {
                            out.push(table);
                        }
                    }
                }
            }
            Ok(out.into())
        })
    }

    /// The calculated columns of `table` (its part's `calculatedColumnFormula`s, ECMA-376
    /// Part 1, §18.5.1.1, as 0.1's `edit/tables.py` `_facts` reads them): each column's place
    /// among the `tableColumn`s and its formula's text, an array formula's left out.
    ///
    /// # Errors
    /// The table part's XML error.
    pub fn calculated_columns(&self, table: &Table) -> Result<Vec<(usize, String)>, SheetsError> {
        Ok(match self.package.tree(&table.part)? {
            Some(tree) => tables::calculated(tree.root()),
            None => Vec::new(),
        })
    }

    /// Shared string `index`'s text, as ooxml-edit reads it (the chart tools').
    ///
    /// # Errors
    /// [`SheetsError::NoSharedString`] for an index the table lacks (or without a table), or
    /// the table's XML error.
    pub fn shared_string(&self, index: i64) -> Result<String, SheetsError> {
        let missing = || SheetsError::NoSharedString(index);
        let table = once(&self.edit_strings, || {
            let rels = self.package.relationships(&self.part)?;
            let Some(part) = rels.targets_of_type(REL_SHARED_STRINGS).next().map(str::to_owned) else {
                return Ok(None);
            };
            let Some(bytes) = self.package.read(&part)? else {
                return Ok(None);
            };
            let mut items = Vec::new();
            read_items(&part, &bytes, &self.xml_limits, &mut |item| {
                if crate::items::is(&item, "si") {
                    items.push(edit_item_text(&item));
                }
            })?;
            Ok(Some(items.into()))
        })?;
        let table = table.ok_or_else(missing)?;
        let at = usize::try_from(index).map_err(|_| missing())?;
        table.get(at).cloned().ok_or_else(missing)
    }
}
