//! Owns: [`SheetsFormat`] (the workbook kind: its tools, hints and the application's
//! configuration; detection and the refusals before a file is unpacked, as xlsx-agent 0.1.43
//! detects; opening, and the refusal of a new workbook until its port) and [`SheetsDoc`] (one
//! open workbook: its versions in the shared store, its lossless save, `open_document`'s
//! summary, and its tool calls run on the workbook at the version each reads; the rows a
//! source names refused until X1).
//!
//! Must not: change a workbook but through the store, or keep state a refused call left: a
//! refused call changes nothing.

use crate::book::Book;
use crate::call::SheetsCall;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use ooxml_opc::Package;
use ooxml_session::problems::Problem;
use ooxml_session::{
    AnyVersion, DocKind, Finished, Format, FormatDoc, FormatRun, NewDocument, OpenEnv, Registry, SessionError,
    StoreClock, Stored, StoredDoc,
};
use ooxml_sheets::address::{TableAddress, TableBase};
use ooxml_sheets::book::{refused_words, Refusal as FileRefusal};
use ooxml_sheets::Workbook;
use ooxml_store::Store;
use ooxml_tools::datasets::Dataset;
use ooxml_tools::{CallEnv, OpEffects, Refusal, Tool, ToolError, ToolResult, WayOut};
use ooxml_tools_sheets::config::{FormatConfig, SessionConfig};
use ooxml_tools_sheets::{refusal, SERVED};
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
#[derive(Debug, Clone, Default)]
pub struct SheetsFormat {
    /// The format's settings, checked for their form
    /// ([`ooxml_tools_sheets::config::format_config`]).
    pub config: FormatConfig,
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

    fn register(&self, tools: &mut Registry) {
        ooxml_tools_sheets::register(&mut tools.registrar(self.kind()));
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
        let compound = bytes.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1");
        let claimed = match refused {
            FileRefusal::Xls => compound || excel,
            FileRefusal::Encrypted => excel,
            _ => false,
        };
        claimed.then_some(words)
    }

    fn open(&self, package: Package, env: &OpenEnv<'_>) -> Result<Arc<dyn FormatDoc>, SessionError> {
        let book = Book::new(package).map_err(SessionError::format)?;
        let session = env.settings.of(DocKind::Xlsx);
        let session = session.as_deref().and_then(|s| s.downcast_ref::<SessionConfig>());
        let tables = session.and_then(|s| s.tables.as_ref()).unwrap_or(&self.config.tables);
        // E2 ports declared tables and E5 the write policy: until then a workbook they would
        // apply to is not opened, so nothing reads it undeclared or writes it unchecked.
        if !tables.is_empty() {
            return Err(SessionError::Refused(refusal(
                "open_document of a workbook with declared tables",
            )));
        }
        if session.is_some_and(|s| !s.policies.is_empty()) {
            return Err(SessionError::Refused(refusal(
                "open_document of a workbook with a write policy",
            )));
        }
        let clock = Arc::new(StoreClock(Arc::clone(&env.context.clock)));
        Ok(Arc::new(SheetsDoc {
            stored: Stored::new(Store::new(book, env.store, clock)),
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

    fn new_document(&self, made: &NewDocument<'_>, _env: &OpenEnv<'_>) -> Result<Vec<u8>, ToolError> {
        let way_out = WayOut::names(SERVED).unwrap_or_else(|| WayOut::call(made.retry.clone()));
        Err(ToolError::not_supported("new_document of a workbook", way_out))
    }

    /// A workbook tool reading a dataset alone (`xlsx_read` of `d:...`, no `doc`): refused not
    /// supported until its port, nothing read.
    fn without_document(&self, tool: &str, _arguments: &Map<String, Value>) -> Option<ToolResult<Value>> {
        Some(ToolResult::failed(refusal(&format!("{tool} on a dataset"))))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The `t:` names of `book` -- its Excel tables and workbook-wide defined names over a range,
/// in its order -- when `address` names a table or name it does not have; `None` when it has
/// it, or the address is a region by its cell (`t:Stock!A1`) or no table address at all.
fn unknown_name(book: &Workbook, address: &str) -> Option<Vec<String>> {
    let Ok(parsed) = TableAddress::parse(address) else {
        return None;
    };
    let TableBase::Named { name, scope: None } = parsed.base() else {
        return None;
    };
    let tables = book.tables().ok()?;
    let names = book.defined_names().ok()?;
    let known: Vec<String> = tables
        .iter()
        .filter(|t| t.area.is_some())
        .map(|t| t.name.clone())
        .chain(
            names
                .iter()
                .filter(|n| n.scope.is_none() && !n.builtin && n.range.is_ok())
                .map(|n| n.name.clone()),
        )
        .collect();
    let wanted = casefold(name);
    if known.iter().any(|k| casefold(k) == wanted) {
        return None;
    }
    Some(known.iter().map(|k| format!("{TABLE_PREFIX}{k}")).collect())
}

/// 0.1's refusal of a table or name the workbook does not have (`NameNotFound`): the names
/// there are, as Python's `repr` of their list writes them, the nearest as its options.
fn no_such_table(address: &str, names: &[String]) -> ToolError {
    let listed: Vec<String> = names.iter().map(|n| repr_str(n)).collect();
    let base = address.split('/').next().unwrap_or(address);
    let message = format!("no table, name or region {base}; there are [{}]", listed.join(", "));
    let wanted = base.strip_prefix(TABLE_PREFIX).unwrap_or(base);
    let bare: Vec<&str> = names
        .iter()
        .map(|n| n.strip_prefix(TABLE_PREFIX).unwrap_or(n))
        .collect();
    let near = ooxml_tools_sheets::config::nearest(wanted, &bare);
    let way_out = WayOut::names(near.into_iter().map(|n| format!("{TABLE_PREFIX}{n}")))
        .unwrap_or_else(|| WayOut::one(Value::from("describe")));
    ToolError::refusal(Refusal::NotFound, message, way_out).with_detail("what", Value::from("table"))
}

/// One open workbook.
pub struct SheetsDoc {
    /// Its versions and history.
    stored: Stored<Book>,
}

impl SheetsDoc {
    /// `at` as the workbook it is.
    fn book(at: &AnyVersion) -> Result<&Book, SessionError> {
        at.snapshot::<Book>()
            .map(|s| s.doc())
            .ok_or_else(|| SessionError::Format("not a workbook's version".into()))
    }
}

impl FormatDoc for SheetsDoc {
    fn stored(&self) -> &dyn StoredDoc {
        &self.stored
    }

    /// The rows a source names in the workbook: not served until X1, which reads them with
    /// each formula's saved value trusted only where Excel would keep it
    /// (`ooxml_sheets::book::Cache`); the host refuses the call that names one
    /// (`workbook-sources-wait-for-x1-2026-12-02`). A name the workbook does not have is
    /// `not_found`, as 0.1 said it, so a call naming another document's table by mistake is
    /// refined as before (its own table, the tables there are).
    fn source(&self, at: &AnyVersion, address: &str) -> Option<Result<Dataset, ToolError>> {
        let book = match Self::book(at) {
            Ok(book) => book.workbook(),
            Err(error) => return Some(Err(ToolError::internal(error.to_string(), WHERE))),
        };
        Some(Err(match unknown_name(book, address) {
            Some(names) => no_such_table(address, &names),
            None => refusal(&format!("{address} from a workbook")),
        }))
    }

    /// The tables a deck's or document's text may quote, as `t:` addresses: every Excel
    /// table, in the workbook's order (a check of numbers reads them, and waits for X1).
    fn value_sources(&self, at: &AnyVersion) -> Option<Vec<String>> {
        let tables = Self::book(at).ok()?.workbook().tables().ok()?;
        Some(
            tables
                .iter()
                .filter(|t| t.area.is_some())
                .map(|t| format!("{TABLE_PREFIX}{}", t.name))
                .collect(),
        )
    }

    fn save(&self, at: &AnyVersion, _checked: bool) -> Result<Vec<u8>, SessionError> {
        Ok(at.package().save()?)
    }

    fn run(&self, tool: &dyn Tool, run: &FormatRun<'_>) -> ToolResult<Value> {
        let book = match Self::book(run.doc.any()) {
            Ok(book) => book,
            Err(error) => return ToolResult::failed(ToolError::internal(error.to_string(), WHERE)),
        };
        let call = SheetsCall {
            book: book.workbook(),
            name: run.named,
            cancel: run.cancel,
        };
        let mut effects = OpEffects::default();
        let mut env = CallEnv {
            cancel: run.cancel,
            format: &call,
            effects: &mut effects,
        };
        let mut result = tool.run(run.arguments, &mut env);
        effects.give_to(&mut result);
        result
    }

    fn finish(&self, _made: Box<dyn Any + Send>, _run: &FormatRun<'_>) -> Option<Finished> {
        None
    }

    fn baseline(&self) -> Vec<Problem> {
        Vec::new()
    }

    /// xlsx-agent's summary of an opened workbook: cheap facts, no cell read -- its kind,
    /// sheets, hidden sheets where there are any, Excel tables, and what to call next.
    fn summary(&self, at: &AnyVersion) -> Option<Map<String, Value>> {
        let book = Self::book(at).ok()?.workbook();
        let sheets = book.sheets();
        let hidden = sheets.iter().filter(|s| s.state != "visible").count();
        let tables = book.tables().ok()?.iter().filter(|t| t.area.is_some()).count();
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

    fn state(&self, _at: &AnyVersion) -> Option<String> {
        None
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
