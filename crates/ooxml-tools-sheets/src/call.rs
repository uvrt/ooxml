//! Owns: what a workbook's tool is handed ([`BookCall`]: the workbook at the version the call
//! reads, with its regions, what reading it keeps and the settings it is read with; the name
//! the call gives it, the tool and its arguments as the host took them, the host's limits on
//! the reply; the other workbooks it names, [`OtherDoc`]), the
//! format's types ([`Sheets`]), and the refusal of a tool or form not ported yet
//! ([`not_supported`], decision D1's shape).
//!
//! Must not: change the workbook.

use ooxml_base::{Cancel, Resting};
use ooxml_fonts::OfficeTables;
use ooxml_sheets::calculated::{Seen, Versions};
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::config::WritePolicy;
use ooxml_sheets::source::{Regions, SourceCache, TableReading};
use ooxml_sheets::Workbook;
use ooxml_tools::datasets::DatasetAccess;
use ooxml_tools::{FormatTypes, Limits};
use serde_json::{Map, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The workbook format's types: a tool reads, and edits through, one [`BookCall`].
#[derive(Debug, Clone, Copy)]
pub struct Sheets;

impl FormatTypes for Sheets {
    type Version<'a> = BookCall<'a>;
    type Editing<'a> = BookCall<'a>;
    type Tracked = ();
}

/// One call on a workbook, as its handler is handed it.
#[derive(Clone, Copy)]
pub struct BookCall<'a> {
    /// The workbook at the version the call reads, shared (a dataset the call makes may keep
    /// it, to read its cells' rich text when asked for).
    pub book: &'a Arc<Workbook>,
    /// Its regions at that version: its Excel tables, the tables the application declared
    /// and the sheets it withholds.
    pub regions: &'a Regions,
    /// What reading that version keeps (each table's cells, each sheet's facts).
    pub sources: &'a SourceCache,
    /// What the workbook's versions keep of their formulas' calculations.
    pub versions: &'a Versions,
    /// The call's cancellation.
    pub cancel: &'a dyn Cancel,
    /// What of the clock the values calculated for the call rest on.
    pub seen: &'a Seen,
    /// How its cells are read, and the moment `TODAY` and `NOW` give (the format's reader settings).
    pub settings: &'a ReadSettings,
    /// The host's limits on the reply.
    pub limits: &'a Limits,
    /// What the workbook's session has said once.
    pub noted: &'a Noted,
    /// The name the call gives the workbook (its reply names it so).
    pub doc: &'a str,
    /// The number of the workbook's state the call reads (its reply's `version`): what a
    /// cursor of a check of it belongs to.
    pub version: u64,
    /// The workbook's own name, as it was opened (`describe` names it).
    pub name: &'a str,
    /// The application's write policies on it, each narrowing the ones before (none: the
    /// session's role decides what is written).
    pub policies: &'a [WritePolicy],
    /// The tool called.
    pub tool: &'a str,
    /// Its arguments, as the host took them.
    pub arguments: &'a Map<String, Value>,
    /// The session's datasets as the call reads them (`d:...`); `None`: the host hands none.
    pub datasets: Option<&'a dyn DatasetAccess>,
    /// The other documents the call names (`xlsx_compare`'s `b`), at the versions it reads.
    pub others: &'a [OtherDoc<'a>],
    /// Where an editing call's edits are committed (the session's); `None` for a read.
    pub editor: Option<&'a dyn crate::edit::BookEditor>,
    /// The workbook as it was opened (what a save reads back the session's changes
    /// against); `None`: not known (another document a call names).
    pub opened: Option<&'a Arc<Workbook>>,
    /// The Office tables its column widths are measured with (the font bundle's).
    pub office: &'a OfficeTables,
}

/// Another document a call names besides its own, at the version the call reads.
#[derive(Clone, Copy)]
pub struct OtherDoc<'a> {
    /// The name the call gives it.
    pub doc: &'a str,
    /// Its kind (`xlsx`, `docx`, `pptx`).
    pub kind: &'a str,
    /// The workbook, for a workbook; `None` for another kind of document.
    pub book: Option<OtherBook<'a>>,
}

/// Another workbook a call names: what its own call would be handed of it.
#[derive(Clone, Copy)]
pub struct OtherBook<'a> {
    /// The workbook at the version the call reads.
    pub book: &'a Arc<Workbook>,
    /// Its regions at that version.
    pub regions: &'a Regions,
    /// What reading that version keeps.
    pub sources: &'a SourceCache,
    /// What its versions keep of their calculations.
    pub versions: &'a Versions,
    /// What its session has said once.
    pub noted: &'a Noted,
    /// The number of its state the call reads.
    pub version: u64,
    /// Its own name, as it was opened.
    pub name: &'a str,
}

impl<'a> BookCall<'a> {
    /// The workbook's tables as the call reads them: formula values Excel would not keep are
    /// calculated.
    #[must_use]
    pub fn tables(&self) -> TableReading<'a> {
        TableReading::new(
            (self.book, self.regions),
            (self.settings, self.sources),
            self.versions,
            self.cancel,
        )
        .noting(self.seen)
    }

    /// What of the clock the values calculated for the call so far rest on.
    pub(crate) fn resting(&self) -> Resting {
        self.seen.resting(self.settings.now)
    }

    /// The document the call names `doc`, as a call on it: another workbook it names, read
    /// with this call's settings, tool and arguments (no write policy, no datasets); `Err`
    /// with the kind of a document that is no workbook; the call itself for any other name
    /// (the session hands the call's own document once, however the call spells it).
    ///
    /// # Errors
    /// The kind of a document the call names that is no workbook.
    pub fn named(&self, doc: &str) -> Result<BookCall<'a>, &'a str> {
        let Some(other) = self.others.iter().find(|o| o.doc == doc) else {
            return Ok(*self);
        };
        match other.book {
            Some(held) => Ok(BookCall {
                book: held.book,
                regions: held.regions,
                sources: held.sources,
                versions: held.versions,
                noted: held.noted,
                doc: other.doc,
                version: held.version,
                name: held.name,
                policies: &[],
                datasets: None,
                others: &[],
                opened: None,
                ..*self
            }),
            None => Err(other.kind),
        }
    }

    /// The call as asked, apart from its workbook.
    #[must_use]
    pub fn asked(&self) -> Asked<'a> {
        Asked {
            tool: self.tool,
            arguments: self.arguments,
            limits: self.limits,
        }
    }
}

/// A call as asked, apart from any workbook: the tool, its arguments and the host's limits on
/// the reply (what a refusal's way out and a page's budget are made of).
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    /// The tool called.
    pub tool: &'a str,
    /// Its arguments, as the host took them.
    pub arguments: &'a Map<String, Value>,
    /// The host's limits on the reply.
    pub limits: &'a Limits,
}

/// What a workbook's session has said once, as 0.1 kept it on the workbook: a note the
/// first such call gives, and none after (every version of the workbook shares it).
#[derive(Debug, Default)]
pub struct Noted {
    rows_for_cells: AtomicBool,
}

impl Noted {
    /// Whether this is the first read of a sheet's cells as the table rows that hold them.
    pub(crate) fn first_rows_for_cells(&self) -> bool {
        !self.rows_for_cells.swap(true, Ordering::Relaxed)
    }
}
