//! Owns: [`Book`], a workbook as the shared store keeps it: one version's package, the
//! workbook read from it (E1's [`Workbook`]), its regions (its Excel tables, the tables the
//! application declared as it opened and the sheets it withholds: [`Regions`]) and what
//! reading its sources keeps, changed part by part as a package is ([`PartChange`]), keyed by
//! part name.
//!
//! Must not: write a cell (the edits' changes are parts).

use ooxml_opc::{OpcError, Package};
use ooxml_session::{PackageDoc, PartChange};
use ooxml_sheets::book::ReadSheets;
use ooxml_sheets::calculated::Versions;
use ooxml_sheets::redact::Redaction;
use ooxml_sheets::source::{Regions, SourceCache};
use ooxml_sheets::{SheetsError, Workbook};
use ooxml_store::{DocModel, KeySet, Store};
use ooxml_tools_sheets::Noted;
use std::sync::{Arc, OnceLock};

/// A workbook at one version.
#[derive(Debug, Clone)]
pub struct Book {
    /// Its package, which the changes apply to.
    doc: PackageDoc,
    /// The terms the application redacts, kept for every version.
    redaction: Option<Arc<Redaction>>,
    /// The regions of the version this one was changed from (or this one's, once read):
    /// what this version's are renewed from.
    regions_from: Arc<Regions>,
    /// The sheets the version this one was changed from had read, or one before it.
    sheets_from: ReadSheets,
    /// What reading this version's sources keeps, which begins with what the version before had
    /// found of the sheets that are the same.
    sources: Arc<SourceCache>,
    /// What is read from the package, once per version, on first use ([`Book::read`]): a
    /// commit reads its version as it prepares it, so a package that is no workbook refuses
    /// the commit.
    read: OnceLock<Result<Read, SheetsError>>,
    /// What its session has said once: every version's.
    noted: Arc<Noted>,
    /// What its versions keep of their calculations together, and the one it was opened as.
    versions: Arc<Versions>,
}

/// What a version of a workbook reads from its package.
#[derive(Debug, Clone)]
pub struct Read {
    /// The workbook read from it, giving every text with the application's terms redacted.
    book: Arc<Workbook>,
    /// Its regions: the declared tables and withheld sheets the open's, the Excel tables
    /// this version's.
    regions: Arc<Regions>,
    /// What reading its sources keeps for the next (each table's cells, its key column):
    /// this version's, read with its session's settings.
    sources: Arc<SourceCache>,
}

impl Read {
    /// The workbook, shared (what a dataset made from it may keep, to read its cells' rich
    /// text when asked for).
    #[must_use]
    pub fn workbook(&self) -> &Arc<Workbook> {
        &self.book
    }

    /// The regions.
    #[must_use]
    pub fn regions(&self) -> &Regions {
        &self.regions
    }

    /// What reading this version's sources keeps.
    #[must_use]
    pub fn sources(&self) -> &SourceCache {
        &self.sources
    }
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
            redaction,
            regions_from: Arc::clone(&regions),
            sheets_from: ReadSheets::default(),
            sources: Arc::default(),
            read: OnceLock::from(Ok(Read {
                book,
                regions,
                sources: Arc::default(),
            })),
            noted: Arc::default(),
            versions: Arc::default(),
        })
    }

    /// This version with `versions` for what its calculations keep.
    #[must_use]
    pub fn with_versions(self, versions: Arc<Versions>) -> Book {
        Book { versions, ..self }
    }

    /// What its versions keep of their calculations.
    #[must_use]
    pub fn versions(&self) -> &Versions {
        &self.versions
    }

    /// This version with `regions` (the application's tables declared on it) in place of
    /// its Excel tables alone.
    ///
    /// # Errors
    /// The workbook's, where its package is no workbook.
    pub fn with_regions(self, regions: Regions) -> Result<Book, SheetsError> {
        let read = self.read()?.clone();
        let regions = Arc::new(regions);
        Ok(Book {
            regions_from: Arc::clone(&regions),
            read: OnceLock::from(Ok(Read { regions, ..read })),
            ..self
        })
    }

    /// What this version reads from its package: read once, the first time it is asked for.
    ///
    /// # Errors
    /// [`SheetsError`] where the package is no workbook (a commit's refused as it prepares).
    pub fn read(&self) -> Result<&Read, SheetsError> {
        self.read
            .get_or_init(|| {
                let book = Arc::new(
                    Workbook::from_package(self.doc.package().clone())?
                        .with_redaction(self.redaction.clone())
                        .with_read(&self.sheets_from),
                );
                let regions = Arc::new(self.regions_from.renewed(&book)?);
                Ok(Read {
                    book,
                    regions,
                    sources: Arc::clone(&self.sources),
                })
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Whether this version's package was read already.
    #[cfg(test)]
    pub(crate) fn was_read(&self) -> bool {
        self.read.get().is_some()
    }

    /// The package at this version.
    #[must_use]
    pub fn package(&self) -> &Package {
        self.doc.package()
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
        // read again on first use, once for the version a commit makes (its prepare reads
        // it: Book::read), not once per part
        self.sheets_from = match self.read.get() {
            Some(Ok(read)) => {
                self.regions_from = Arc::clone(&read.regions);
                read.book.read_sheets()
            }
            _ => self.sheets_from.for_another(),
        };
        let facts = match self.read.get() {
            Some(Ok(read)) => read.sources.read_facts(&read.book),
            _ => self.sources.given(),
        };
        self.sources = Arc::new(SourceCache::keeping(facts)); // another version's from here
        self.read = OnceLock::new();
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
