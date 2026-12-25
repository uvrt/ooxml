//! Owns: [`SheetsFormat`] (the workbook kind: its tools, hints and the application's
//! configuration; detection and the refusals before a file is unpacked, as xlsx-agent 0.1.43
//! detects; opening, and a new workbook made: [`crate::new_book`]) and [`SheetsDoc`] (one
//! open workbook: its versions in the shared store, its lossless save, `open_document`'s
//! summary, its tool calls run on the workbook at the version each reads, and the rows a
//! source names, read for another document's call: [`crate::source`]).
//!
//! Must not: change a workbook but through the store, or keep state a refused call left: a
//! refused call changes nothing.

use crate::book::{Book, Read};
use crate::call::SheetsCall;
use crate::source::reason;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::{BaseError, Cancel, LocalMoment, NeverCancel};
use ooxml_fonts::OfficeTables;
use ooxml_opc::Package;
use ooxml_session::edit_seam::{CallCommit, Made};
use ooxml_session::problems::{Problem, Validation};
use ooxml_session::{
    AnyVersion, CallContext, DocKind, Finished, Format, FormatDoc, FormatRun, NewDocument, OpenEnv, Registry, SaveHow,
    SessionError, SourceRead, StoreClock, Stored, StoredDoc,
};
use ooxml_sheets::book::{refused_words, Refusal as FileRefusal};
use ooxml_sheets::calculated::Versions;
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::declare::{declare_tables, DeclareError, DeclaredTables, UncheckedKeys};
use ooxml_sheets::policy::{Allowed, PolicyError};
use ooxml_sheets::source::{Counted, TableReading};
use ooxml_sheets::structure::Checker;
use ooxml_sheets::Workbook;
use ooxml_store::Store;
use ooxml_tools::datasets::Dataset;
use ooxml_tools::rows::{RowsAsk, RowsReader};
use ooxml_tools::{CallEnv, OpEffects, Tool, ToolError, ToolResult};
use ooxml_tools_sheets::config::{
    redaction, Declared, FormatConfig, HiddenSheets, SessionConfig, TableSpec, WritePolicy,
};
use ooxml_tools_sheets::{config_refused, OtherBook, OtherDoc};
use serde_json::{Map, Value};
use std::any::Any;
use std::sync::Arc;

/// Where a workbook's internal errors say they came from.
const WHERE: &str = "session-sheets";

/// The extensions of the workbooks this format opens.
const EXTENSIONS: [&str; 4] = [".xlsx", ".xlsm", ".xltx", ".xltm"];
/// Excel's other extensions: claimed so that the refusal says why.
const REFUSED_EXTENSIONS: [&str; 3] = [".xlsb", ".xls", ".xlt"];

/// The address prefix a workbook's sources take (`t:Products`).
pub const TABLE_PREFIX: &str = "t:";

/// Excel workbooks, as a session holds them, with the application's configuration (never a
/// model's): the format's ([`FormatConfig`]: the reader's settings and the tables declared
/// on every workbook it opens), and a session's own in its [`ooxml_session::FormatSettings`]
/// ([`SessionConfig`]: its declared tables in place of the format's, its write policies).
#[derive(Debug, Clone)]
pub struct SheetsFormat {
    /// The format's settings, checked for their form
    /// ([`ooxml_tools_sheets::config::format_config`]).
    pub config: FormatConfig,
    /// The Office tables its column widths are measured with (the font bundle's).
    pub office: Arc<OfficeTables>,
}

impl SheetsFormat {
    /// The format with the default settings, column widths measured with `office`.
    #[must_use]
    pub fn new(office: Arc<OfficeTables>) -> SheetsFormat {
        SheetsFormat {
            config: FormatConfig::default(),
            office,
        }
    }
}

/// The workbook tools, registered on `tools` (what [`SheetsFormat`] serves, whatever its
/// settings).
pub(crate) fn register(tools: &mut Registry) {
    ooxml_tools_sheets::register(&mut tools.registrar(DocKind::Xlsx));
    // a sheet's changes alone (`undo`'s scope: the book's SheetScopes)
    tools.undo_by_scope(DocKind::Xlsx, "sheet's (Sales)");
}

/// Whether `name` ends in one of `extensions`, case aside.
fn named(name: &str, extensions: &[&str]) -> bool {
    let lower = name.to_lowercase();
    extensions.iter().any(|e| lower.ends_with(e))
}

impl SheetsFormat {
    /// Whether `name` is an Excel file's name, of a kind opened or refused.
    fn excel_name(name: &str) -> bool {
        named(name, &EXTENSIONS) || named(name, &REFUSED_EXTENSIONS)
    }
}

impl Format for SheetsFormat {
    fn kind(&self) -> DocKind {
        DocKind::Xlsx
    }

    fn source_prefixes(&self) -> Vec<String> {
        vec![TABLE_PREFIX.to_owned()]
    }

    /// A refused change names the workbook at the version it read, as xlsx-agent 0.1's
    /// replies do.
    fn refusal_names_document(&self) -> bool {
        true
    }

    /// A run of a workbook's source addresses written compactly, as 0.1 wrote them: a
    /// column's cells as ranges, one table column's keys as a key set
    /// (`ooxml_sheets::source::merge_sources`).
    fn merge_sources(&self, sources: Vec<String>) -> Vec<String> {
        ooxml_sheets::source::merge_sources(sources)
    }

    fn register(&self, tools: &mut Registry) {
        register(tools);
    }

    fn tool_hints(&self) -> Vec<(String, String)> {
        ooxml_tools_sheets::TOOL_HINTS
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    /// 0.1's refusals at detection: a `.xls` (a compound file holding a workbook stream, or
    /// a bare BIFF file named as an Excel file) and an encrypted file named as a workbook.
    fn refused(&self, bytes: &[u8], name: &str) -> Option<String> {
        let (refused, words) = refused_words(bytes)?;
        let excel = Self::excel_name(name);
        let compound = bytes.starts_with(ooxml_opc::compound::CFB_SIGNATURE);
        let claimed = match refused {
            FileRefusal::Xls => compound || excel,
            FileRefusal::Encrypted => excel,
            _ => false,
        };
        claimed.then_some(words)
    }

    fn open(&self, package: Package, env: &OpenEnv<'_>) -> Result<Arc<dyn FormatDoc>, SessionError> {
        let session = env.settings.of(DocKind::Xlsx);
        let session = session.as_deref().and_then(|s| s.downcast_ref::<SessionConfig>());
        let declared = session.and_then(|s| s.tables.as_ref()).unwrap_or(&self.config.tables);
        let redaction =
            redaction(declared).map_err(|e| SessionError::Refused(ToolError::internal(e.message, WHERE)))?;
        let versions = Arc::new(Versions::within(Arc::clone(&env.context.budget)));
        let book = Book::new(package, redaction)
            .map_err(SessionError::format)?
            .with_versions(Arc::clone(&versions));
        // Read in the session's locale, as 0.1 read a workbook joining a session.
        let settings = ReadSettings {
            grouping: self.config.reader.grouping,
            local_dates: self.config.reader.local_dates,
            locale: env.locale.cloned().unwrap_or_else(|| ReadSettings::default().locale),
            now: None, // each call has its own
        };
        let (book, warnings) = if declared.is_empty() {
            (book, Vec::new())
        } else {
            let made = declare(&book, declared, &settings, (&versions, &*env.context.cancel))?;
            let book = book.with_regions(made.regions).map_err(SessionError::format)?;
            (book, made.unchecked.iter().map(unchecked_warning).collect())
        };
        // The write policies are checked against the workbook as it joins the session (0.1's
        // `check_policy`): a sheet, table or column it does not have refuses the open.
        let policies = session.map(|s| s.policies.clone()).unwrap_or_default();
        if !policies.is_empty() {
            let read = book.read().map_err(SessionError::format)?;
            Allowed::resolve(read.workbook(), (read.regions(), read.sources(), &settings), &policies).map_err(
                |error| {
                    SessionError::Refused(match error {
                        PolicyError::Refused(refused) => config_refused(&refused),
                        PolicyError::Unreadable(message) => ToolError::internal(message, WHERE),
                    })
                },
            )?;
        }
        let clock = Arc::new(StoreClock(Arc::clone(&env.context.clock)));
        let read = book.read().map_err(SessionError::format)?;
        let opened = Arc::clone(read.workbook());
        versions.opened_as(&opened, read.sources());
        let checker = Checker::default();
        let baseline = crate::validation::baseline(&checker, &opened).map_err(SessionError::format)?;
        Ok(Arc::new(SheetsDoc {
            opened,
            baseline,
            checker,
            stored: Stored::new(Store::new(book, env.store, clock)),
            versions,
            warnings,
            settings,
            policies,
            office: Arc::clone(&self.office),
        }))
    }

    /// A workbook: bytes of a ZIP named as one, or holding `xl/workbook.xml` (or a `.xlsb`'s
    /// `xl/workbook.bin`, which the open refuses with its reason).
    fn detect(&self, bytes: &[u8], name: &str) -> bool {
        if !bytes.starts_with(b"PK") {
            return false;
        }
        if Self::excel_name(name) {
            return true;
        }
        ooxml_zip::Archive::read(Arc::from(bytes), &ooxml_base::ZipLimits::default()).is_ok_and(|archive| {
            archive
                .entries()
                .iter()
                .any(|e| matches!(e.meta().name.as_str(), "xl/workbook.xml" | "xl/workbook.bin"))
        })
    }

    fn new_document(&self, made: &NewDocument<'_>, env: &OpenEnv<'_>) -> Result<Vec<u8>, ToolError> {
        crate::new_book::new_book(made, env)
    }

    fn new_document_warnings(&self, made: &NewDocument<'_>) -> Vec<String> {
        crate::new_book::warnings(made)
    }

    /// A workbook tool reading a dataset alone (`xlsx_read`, `xlsx_query` or `xlsx_derive` of `d:...`, no
    /// `doc`), answered without a workbook; one naming no dataset refused as 0.1 did (`doc` names the
    /// workbook), nothing read.
    fn without_document(
        &self,
        tool: &str,
        arguments: &Map<String, Value>,
        context: &CallContext,
    ) -> Option<ToolResult> {
        ooxml_tools_sheets::without_workbook(tool, arguments, context.datasets.as_deref(), &context.limits)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// One open workbook.
pub struct SheetsDoc {
    /// The workbook as it was opened: what a save reads the session's changes back against.
    opened: Arc<Workbook>,
    /// The structure issues it opened with: what the save gate holds a version's against.
    baseline: Vec<Problem>,
    /// What checks its versions' structure: the calculation chain read once, not per save.
    checker: Checker,
    /// Its versions and history.
    stored: Stored<Book>,
    /// What its versions keep of their formulas' calculations, within the session's budget.
    versions: Arc<Versions>,
    /// What its opening noticed ([`FormatDoc::opening_warnings`]).
    warnings: Vec<String>,
    /// How its cells are read for a source (the format's reader settings, en-US as 0.1
    /// read them).
    settings: ReadSettings,
    /// The application's write policies, each narrowing the ones before: a write must pass
    /// every one, resolved against the version it writes (`ooxml_sheets::policy::Allowed`).
    policies: Vec<WritePolicy>,
    /// The Office tables its column widths are measured with.
    office: Arc<OfficeTables>,
}

impl SheetsDoc {
    /// The application's write policies (none: the session's role decides what is written).
    #[must_use]
    pub fn policies(&self) -> &[WritePolicy] {
        &self.policies
    }

    /// `at` as the workbook it is.
    fn book(at: &AnyVersion) -> Result<&Book, SessionError> {
        at.snapshot::<Book>()
            .map(|s| s.doc())
            .ok_or_else(|| SessionError::Format("not a workbook's version".into()))
    }

    /// How a read at `now` reads its cells.
    fn settings(&self, now: Option<LocalMoment>) -> ReadSettings {
        ReadSettings {
            now,
            ..self.settings.clone()
        }
    }

    /// `at` as the workbook it is, and what it reads from its package.
    fn read(at: &AnyVersion) -> Result<(&Book, &Read), SessionError> {
        let book = Self::book(at)?;
        Ok((book, book.read().map_err(SessionError::format)?))
    }
}

impl FormatDoc for SheetsDoc {
    fn stored(&self) -> &dyn StoredDoc {
        &self.stored
    }

    /// The rows a source names in the workbook at `at` ([`crate::source::dataset`]): its
    /// cells read once per version, a formula's value calculated where Excel would not keep the
    /// saved one, and one not calculated served as saved and said; a table, declared table, defined name,
    /// scoped name or detected region.
    fn source(&self, at: &AnyVersion, address: &str, how: SourceRead<'_>) -> Option<Result<Dataset, ToolError>> {
        Some(match Self::book(at) {
            Ok(book) => crate::source::dataset(
                book,
                address,
                None,
                (&self.settings(how.now), &self.versions, how.cancel),
            ),
            Err(error) => Err(ToolError::internal(error.to_string(), WHERE)),
        })
    }

    /// [`Self::source`] refusing more than `max_cells` values as 0.1's region read did
    /// (`too_many_cells`: name a column or a key set).
    fn source_within(
        &self,
        at: &AnyVersion,
        address: &str,
        max_cells: usize,
        how: SourceRead<'_>,
    ) -> Option<Result<Dataset, ToolError>> {
        Some(match Self::book(at) {
            Ok(book) => crate::source::dataset(
                book,
                address,
                Some(max_cells),
                (&self.settings(how.now), &self.versions, how.cancel),
            ),
            Err(error) => Err(ToolError::internal(error.to_string(), WHERE)),
        })
    }

    /// A bulk read of the version `at` (round 69, PR3): its pages read as `xlsx_read` reads
    /// the target, a page at a time ([`crate::rows::SheetsRows`]).
    fn rows(&self, at: &AnyVersion, ask: RowsAsk) -> Option<Result<Box<dyn RowsReader>, ToolError>> {
        let kept = (Arc::clone(&self.office), Arc::clone(&self.versions));
        let read = crate::rows::SheetsRows::new(at.clone(), ask, self.settings.clone(), kept);
        Some(read.map(|r| Box::new(r) as Box<dyn RowsReader>))
    }

    /// The tables a deck's or document's text may quote, as `t:` addresses: every Excel
    /// table the workbook shows (none on a withheld sheet, none a declared table replaces),
    /// in the workbook's order, then every declared table (one that replaces an Excel table
    /// as the declared one): a check of numbers reads them.
    fn value_sources(&self, at: &AnyVersion) -> Option<Vec<String>> {
        let regions = Self::read(at).ok()?.1.regions();
        Some(
            regions
                .tables()
                .chain(regions.declared())
                .map(|t| format!("{TABLE_PREFIX}{}", t.name))
                .collect(),
        )
    }

    /// The workbook's bytes, its formula cells with the values a read gives where the session's
    /// edits ask Excel to calculate ([`TableReading::saved`]), its shared strings compacted as
    /// Excel saves them where those edits changed them (decision
    /// `sst-compact-on-save-2026-12-05`): no saved file carries a text or a value an edit
    /// replaced; an untouched workbook saves byte for byte.
    fn save(&self, at: &AnyVersion, how: SaveHow) -> Result<ooxml_session::FormatSaved, SessionError> {
        let (_, read) = Self::read(at)?;
        let settings = self.settings(how.now);
        let on = (read.workbook().as_ref(), read.regions());
        let tables = TableReading::new(on, (&settings, read.sources()), &self.versions, &NeverCancel);
        let valued = tables.saved().map_err(SessionError::format)?.package;
        let package = valued.as_ref().unwrap_or(at.package());
        match ooxml_sheets::write::compact_on_save(package).map_err(SessionError::format)? {
            Some(compacted) => Ok(ooxml_session::FormatSaved::bytes(compacted.save()?)),
            None => Ok(ooxml_session::FormatSaved::bytes(package.save()?)),
        }
    }

    fn run(&self, tool: &dyn Tool, run: &FormatRun<'_>) -> ToolResult {
        let (book, read) = match Self::read(run.doc.any()) {
            Ok(both) => both,
            Err(error) => return ToolResult::failed(ToolError::internal(error.to_string(), WHERE)),
        };
        let others: Vec<OtherDoc<'_>> = run
            .others
            .iter()
            .map(|(doc, opened)| OtherDoc {
                doc,
                kind: opened.kind().as_str(),
                book: Self::read(opened.any()).ok().map(|(other, read)| OtherBook {
                    book: read.workbook(),
                    regions: read.regions(),
                    sources: read.sources(),
                    versions: other.versions(),
                    noted: other.noted(),
                    version: opened.number(),
                    name: opened.name(),
                }),
            })
            .collect();
        let settings = self.settings(run.context.now);
        let editor = crate::editor::CallEditor {
            commit: CallCommit {
                store: self.stored.store(),
                caller: &run.context.caller,
                txn: run.txn,
                made: run.made,
            },
            settings: &settings,
            office: &self.office,
            versions: &self.versions,
            cancel: run.cancel,
        };
        let call = SheetsCall {
            book,
            read,
            versions: &self.versions,
            editor: Some(&editor),
            settings: &settings,
            limits: &run.context.limits,
            name: run.named,
            version: run.doc.number(),
            file: run.doc.name(),
            policies: &self.policies,
            cancel: run.cancel,
            datasets: run.context.datasets.as_deref(),
            others: &others,
            opened: &self.opened,
            office: &self.office,
        };
        let mut effects = OpEffects::default();
        let mut env = CallEnv {
            cancel: run.cancel,
            format: &call,
            effects: &mut effects,
            typed: run.typed,
        };
        let mut result = tool.run(run.arguments, &mut env);
        effects.give_to(&mut result);
        result
    }

    fn finish(&self, made: Box<dyn Any + Send>, _run: &FormatRun<'_>) -> Option<Finished> {
        let made = *made.downcast::<Made<Book>>().ok()?;
        Some(made.finished(Book::package))
    }

    /// What a call touched, as xlsx-agent 0.1.43 says it (`docformat.touched`): each sheet
    /// whose part, or a part it draws from, changed, in the workbook's order; every other part
    /// changed but the content types.
    fn touched(&self, before: &AnyVersion, after: &AnyVersion, _made: Option<&(dyn Any + Send + Sync)>) -> Vec<Value> {
        let Ok((_, read)) = Self::read(after) else {
            return Vec::new();
        };
        crate::touched::touched(read.workbook(), before.package(), after.package())
    }

    fn baseline(&self) -> Vec<Problem> {
        self.baseline.clone()
    }

    /// The declared tables whose keys were not all checked, a warning each.
    fn opening_warnings(&self) -> Vec<String> {
        self.warnings.clone()
    }

    /// The structure issues of the version `at` against those the workbook opened with
    /// ([`crate::validation`]); a part that cannot be read is a new problem naming it
    /// ([`crate::validation::unreadable`]), never a check skipped. `None` only for a version
    /// that is not a workbook's.
    fn validation(&self, at: &AnyVersion) -> Option<Validation> {
        let book = Self::book(at).ok()?;
        let checked = book.read().and_then(|read| {
            crate::validation::validation(&self.checker, &self.opened, &self.baseline, read.workbook())
        });
        Some(checked.unwrap_or_else(|error| crate::validation::unreadable(&self.opened, &self.baseline, &error)))
    }

    /// xlsx-agent's summary of an opened workbook: cheap facts, no cell read -- its kind,
    /// sheets (none withheld from the model), hidden sheets where there are any, tables (the
    /// Excel tables the workbook shows and the declared ones), and what to call next.
    fn summary(&self, at: &AnyVersion) -> Option<Map<String, Value>> {
        let (_, held) = Self::read(at).ok()?;
        let (book, regions) = (held.workbook(), held.regions());
        let sheets: Vec<_> = book
            .sheets()
            .iter()
            .filter(|s| !regions.sheet_withheld(&s.name))
            .collect();
        let hidden = sheets.iter().filter(|s| s.state != "visible").count();
        let tables = regions.tables().count() + regions.declared().len();
        let mut out = Map::new();
        out.insert("kind".into(), Value::from(book.kind()?));
        out.insert("sheets".into(), Value::from(sheets.len()));
        if hidden > 0 {
            out.insert("hidden_sheets".into(), Value::from(hidden));
        }
        out.insert("tables".into(), Value::from(tables));
        out.insert("next".into(), Value::from("call describe"));
        Some(out)
    }

    /// 0.1's reply of a new workbook: the host's description with its sheets by name (none
    /// withheld from the model).
    fn made(&self, at: &AnyVersion, id: &str, described: &Map<String, Value>) -> Option<(String, Map<String, Value>)> {
        let (_, held) = Self::read(at).ok()?;
        let regions = held.regions();
        let sheets = held
            .workbook()
            .sheets()
            .iter()
            .filter(|s| !regions.sheet_withheld(&s.name))
            .map(|s| s.name.clone())
            .collect();
        Some(crate::new_book::made_reply(described, id, sheets))
    }

    fn state(&self, _at: &AnyVersion) -> Option<String> {
        None
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The application's `declared` tables and withheld sheets declared on `book` as it opens,
/// its cells read with `settings` (its texts redacted as it opened), its key cells calculated
/// within `versions`, kept for the version's next read, until `cancel`.
///
/// # Errors
/// A declaration that does not fit the workbook, refused with 0.1's code, path, words and
/// options.
fn declare(
    book: &Book,
    declared: &[Declared],
    settings: &ReadSettings,
    (versions, cancel): (&Versions, &dyn Cancel),
) -> Result<DeclaredTables, SessionError> {
    let tables: Vec<TableSpec> = declared
        .iter()
        .filter_map(|d| match d {
            Declared::Table(table) => Some(table.clone()),
            _ => None,
        })
        .collect();
    let hidden: Vec<HiddenSheets> = declared
        .iter()
        .filter_map(|d| match d {
            Declared::Hidden(hidden) => Some(hidden.clone()),
            _ => None,
        })
        .collect();
    let read = book.read().map_err(SessionError::format)?;
    let on = (settings, read.sources());
    declare_tables(read.workbook(), &tables, &hidden, on, versions, cancel).map_err(|error| match error {
        DeclareError::Refused(refused) => SessionError::Refused(config_refused(&refused)),
        DeclareError::Unreadable(message) => SessionError::Refused(ToolError::internal(message, WHERE)),
        DeclareError::Cancelled => SessionError::Base(BaseError::Cancelled),
    })
}

/// The reasons a warning lists before counting the rest.
const REASONS: usize = 3;

/// What an application is told of a declared table whose keys were not all checked: how many,
/// why, and the first cells; never a cell's content.
fn unchecked_warning(keys: &UncheckedKeys) -> String {
    let more = |n: usize| if n > 0 { format!(" and {n} more") } else { String::new() };
    let cells = |of: &Counted| format!("{}{}", of.cells.join(", "), more(of.count - of.cells.len()));
    let mut why = Vec::new();
    let entries = keys.why.entries.iter().take(REASONS);
    let listed: Vec<String> = entries.clone().map(reason).collect();
    if !listed.is_empty() {
        let rest = keys.why.cells() - entries.map(|e| e.count).sum::<usize>();
        why.push(format!("not calculated: {}{}", listed.join(", "), more(rest)));
    }
    if keys.clock.count > 0 {
        why.push(format!(
            "resting on TODAY or NOW, so another day may give others: {}",
            cells(&keys.clock)
        ));
    }
    if keys.unverified.count > 0 {
        why.push(format!(
            "calculated from saved values that may be out of date: {}",
            cells(&keys.unverified)
        ));
    }
    format!(
        "{TABLE_PREFIX}{}: {} of {} keys in column {} were not checked for blanks and doubles: {}",
        keys.table,
        keys.count(),
        keys.rows,
        repr_str(&keys.column),
        why.join("; ")
    )
}
