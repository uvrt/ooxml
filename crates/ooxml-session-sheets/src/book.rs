//! Owns: [`Book`], a workbook as the shared store keeps it: one version's package, the
//! workbook read from it (E1's [`Workbook`]), its regions (its Excel tables, the tables the
//! application declared as it opened and the sheets it withholds: [`Regions`]) and what
//! reading its sources keeps, changed part by part as a package is ([`PartChange`]), keyed by
//! part name.
//!
//! Must not: write a cell (the ports' changes are parts until E5).

use ooxml_opc::{OpcError, Package};
use ooxml_session::{PackageDoc, PartChange};
use ooxml_sheets::redact::Redaction;
use ooxml_sheets::source::{Regions, SourceCache};
use ooxml_sheets::{SheetsError, Workbook};
use ooxml_store::{DocModel, KeySet, Store};
use ooxml_tools_sheets::Noted;
use std::sync::Arc;

/// A workbook at one version.
#[derive(Debug, Clone)]
pub struct Book {
    /// Its package, which the changes apply to.
    doc: PackageDoc,
    /// The workbook read from it, giving every text with the application's terms redacted.
    book: Arc<Workbook>,
    /// The terms the application redacts, kept for every version.
    redaction: Option<Arc<Redaction>>,
    /// Its regions: the declared tables and withheld sheets the open's, the Excel tables
    /// this version's.
    regions: Arc<Regions>,
    /// What reading its sources keeps for the next (each table's cells, its key column):
    /// this version's, read with its session's settings.
    sources: Arc<SourceCache>,
    /// What its session has said once: every version's.
    noted: Arc<Noted>,
}

/// Why a change could not be applied to a workbook.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BookError {
    /// The package refused it.
    #[error(transparent)]
    Package(#[from] OpcError),
    /// The package it made is not a workbook.
    #[error(transparent)]
    Workbook(#[from] SheetsError),
}

impl Book {
    /// The workbook `package` holds, as its first version, checked as xlsx-agent 0.1 checks
    /// one ([`Workbook::from_package_checked`]), every text it gives redacted by `redaction`.
    ///
    /// # Errors
    /// [`SheetsError::Refused`] for a package that is not an Excel workbook (a `.xlsb`'s, say),
    /// or a part's error.
    pub fn new(package: Package, redaction: Option<Arc<Redaction>>) -> Result<Book, SheetsError> {
        let book = Arc::new(Workbook::from_package_checked(package.clone())?.with_redaction(redaction.clone()));
        let regions = Arc::new(Regions::of(&book)?);
        Ok(Book {
            doc: PackageDoc::new(package),
            book,
            redaction,
            regions,
            sources: Arc::default(),
            noted: Arc::default(),
        })
    }

    /// This version with `regions` (the application's tables declared on it) in place of
    /// its Excel tables alone.
    #[must_use]
    pub fn with_regions(mut self, regions: Regions) -> Book {
        self.regions = Arc::new(regions);
        self
    }

    /// The regions at this version.
    #[must_use]
    pub fn regions(&self) -> &Regions {
        &self.regions
    }

    /// The package at this version.
    #[must_use]
    pub fn package(&self) -> &Package {
        self.doc.package()
    }

    /// The workbook at this version, shared (what a dataset made from it may keep, to read
    /// its cells' rich text when asked for).
    #[must_use]
    pub fn workbook(&self) -> &Arc<Workbook> {
        &self.book
    }

    /// What reading this version's sources keeps.
    #[must_use]
    pub fn sources(&self) -> &SourceCache {
        &self.sources
    }

    /// What the workbook's session has said once.
    #[must_use]
    pub fn noted(&self) -> &Noted {
        &self.noted
    }
}

impl DocModel for Book {
    type Key = String;
    type Change = PartChange;
    type Error = BookError;
    type Setup = ();
    type Delta = ();

    fn delta(_: &Self, _: &Self) {}

    fn apply(&mut self, change: &PartChange) -> Result<(), BookError> {
        self.doc
            .apply(change)
            .map_err(|ooxml_session::ModelError::Package(e)| e)?;
        // E5 replaces this with change-level updates: the workbook is read again from the
        // changed package (about 1.3 ms on the largest measured workbook), its memos lost.
        self.book =
            Arc::new(Workbook::from_package(self.doc.package().clone())?.with_redaction(self.redaction.clone()));
        self.regions = Arc::new(self.regions.renewed(&self.book)?);
        self.sources = Arc::default();
        Ok(())
    }

    fn inverse(&self, change: &PartChange) -> Result<PartChange, BookError> {
        self.doc
            .inverse(change)
            .map_err(|ooxml_session::ModelError::Package(e)| BookError::Package(e))
    }

    fn agrees(&self, other: &Self, keys: &KeySet<String>) -> bool {
        self.doc.agrees(&other.doc, keys)
    }

    fn written(change: &PartChange, into: &mut KeySet<String>) {
        PackageDoc::written(change, into);
    }
}

impl ooxml_session::Holds<Book> for Store<Book> {
    fn store(&self) -> &Store<Book> {
        self
    }

    fn package(doc: &Book) -> &Package {
        doc.package()
    }

    fn undo_scopes(&self) -> Option<&dyn ooxml_session::UndoScopes<Book>> {
        Some(&crate::undo_scope::SheetScopes)
    }
}
