//! Owns: the application's bulk reads of a workbook's cells: [`HostSession::rows`] (round 69,
//! PR3: `read_rows`), a paged read of a target's rows, every page of the one version it
//! started on, admitted as an `xlsx_read` call is (its roles, its arguments taken as meant);
//! and [`HostSession::read_cells`] (round 63, R3.7) over it: every cell whole, as
//! `xlsx_read` gives each, joined into one answer ([`CellsJoin`]: the first page's data with
//! every row, merged areas and array blocks gathered, the counts the whole read's).
//!
//! Must not: read past what the tool reads (its target, what it withholds), or offer a model
//! anything: these are the application's calls, never a tool.

use crate::admit::Admit;
use crate::session::{CallAs, HostSession};
use ooxml_base::Cancel;
use ooxml_session::DocId;
use ooxml_tools::rows::{PageRows, RowsAsk, RowsForm, RowsPage, RowsReader};
use ooxml_tools::{Failure, Refusal, ToolError, WayOut};
use serde_json::{Map, Value};
use std::sync::Arc;

/// The tool whose reads these are.
const TOOL: &str = "xlsx_read";
/// The most characters a cell's text holds (Excel's limit): asked for as `text_chars`, so
/// no text is cut.
const TEXT_CHARS: i64 = 32_767;
/// The rows a page of [`HostSession::read_cells`] holds at most.
pub const CELLS_PAGE_ROWS: usize = 1_000;
/// The arguments that only page `xlsx_read`'s reply: a bulk read pages by rows.
const PAGING: [&str; 4] = ["cursor", "limit", "max_chars", "text_chars"];
/// The keys whose lists gather over the pages, each item once.
const GATHERED: [&str; 3] = ["merges", "arrays", "annotated"];
/// The keys a later page gives again, counted over the read so far.
const COUNTED: [&str; 2] = ["cleaned", "extract_unmatched"];

impl HostSession {
    /// A paged read of `target` in the workbook `doc` (`options`: `xlsx_read`'s other
    /// arguments), `page_rows` rows a page, in `form`, as `how`'s roles: the pages are read
    /// as they are asked for, every one of the version the read started on, whatever is
    /// committed meanwhile.
    ///
    /// # Errors
    /// `xlsx_read`'s refusal of the call (its roles, its arguments), a document not open, or
    /// one that is no workbook.
    pub fn rows(
        &self,
        doc: &str,
        target: &str,
        options: &Map<String, Value>,
        (form, page_rows): (RowsForm, usize),
        how: &CallAs,
    ) -> Result<Box<dyn RowsReader>, ToolError> {
        let roles = self
            .narrowed(how.roles)
            .map_err(|why| ToolError::refusal(Refusal::Refused, why, WayOut::one(Value::from(TOOL))))?;
        let mut arguments = options.clone();
        for key in PAGING {
            arguments.remove(key);
        }
        arguments.insert("doc".into(), Value::from(doc));
        arguments.insert("target".into(), Value::from(target));
        arguments.insert("text_chars".into(), Value::from(TEXT_CHARS));
        let admitted = self
            .admit(TOOL, Value::Object(arguments), roles, Admit::Call)
            .map_err(|refused| refused.error)?;
        let id = DocId::parse(doc).ok_or_else(|| not_open(doc))?;
        let opened = self.session.snapshot(&id).map_err(|e| e.to_tool_error())?;
        let format = self.session.format_doc(&id).map_err(|e| e.to_tool_error())?;
        let ask = RowsAsk {
            arguments: admitted.arguments,
            form,
            page_rows: page_rows.max(1),
            limits: self.host.settings.limits,
            doc: doc.to_owned(),
            file: opened.name().to_owned(),
            cancel: Arc::clone(&self.session.context().cancel),
            now: how.now,
        };
        let reader = format.rows(opened.any(), ask).unwrap_or_else(|| {
            Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!(
                    "{doc} is a {} document: a bulk read reads a workbook's cells",
                    opened.kind().as_str()
                ),
                WayOut::one(Value::from("describe")),
            )
            .at("doc"))
        })?;
        Ok(Box::new(Noted {
            reader,
            notes: admitted.notes,
        }))
    }

    /// Every cell of `target` in `doc`, as `xlsx_read` gives it with `options` (its other
    /// arguments: `formats`, `formulas`, `comments`, `hyperlinks`, `merges`, `columns`...),
    /// each cell whole, all of one version: `{"data": the first page's data with every row,
    /// merges/arrays/annotated gathered, cleaned/extract_unmatched the whole read's; "pages":
    /// the pages read; "version"; "warnings": each once}`. `max_rows` stops once that many
    /// rows are read (a page's rows at most past it), with `"next_cursor"`: `xlsx_read`'s,
    /// to go on from.
    ///
    /// # Errors
    /// The tool's refusal, as it gave it.
    pub fn read_cells(
        &self,
        doc: &str,
        target: &str,
        options: &Map<String, Value>,
        max_rows: Option<usize>,
        how: &CallAs,
    ) -> Result<Value, ToolError> {
        let mut rows = Vec::new();
        let mut answer = self.read_cells_with(doc, target, options, max_rows, how, &mut |row| {
            rows.push(Value::Array(row));
        })?;
        if let Some(Value::Object(data)) = answer.get_mut("data") {
            data.insert("rows".into(), Value::Array(rows));
        }
        Ok(answer)
    }

    /// [`HostSession::read_cells`], each row handed to `take` as its page is read: the answer
    /// without `data.rows`, which the rows handed out make, in their order.
    ///
    /// # Errors
    /// As [`HostSession::read_cells`].
    pub fn read_cells_with(
        &self,
        doc: &str,
        target: &str,
        options: &Map<String, Value>,
        max_rows: Option<usize>,
        how: &CallAs,
        take: &mut dyn FnMut(Vec<Value>),
    ) -> Result<Value, ToolError> {
        let page_rows = match max_rows {
            // equal pages, as few as hold max_rows
            Some(most) => most.div_ceil(most.div_ceil(CELLS_PAGE_ROWS).max(1)).max(1),
            None => CELLS_PAGE_ROWS,
        };
        let mut reader = self.rows(doc, target, options, (RowsForm::Cells, page_rows), how)?;
        let mut joined = CellsJoin::new(self.host.settings.read_cells);
        while let Some(page) = reader.next_page() {
            let next = joined.page(page?, take)?;
            if next.is_none() || max_rows.is_some_and(|most| joined.rows >= most) {
                return Ok(joined.answer(next));
            }
        }
        Ok(joined.answer(None))
    }
}

/// A read whose first page says what its admission read as what.
struct Noted {
    reader: Box<dyn RowsReader>,
    notes: Vec<String>,
}

impl RowsReader for Noted {
    fn next_page(&mut self) -> Option<Result<RowsPage, ToolError>> {
        let mut page = self.reader.next_page();
        if let Some(Ok(page)) = &mut page {
            let mut warnings = std::mem::take(&mut self.notes);
            warnings.append(&mut page.warnings);
            page.warnings = warnings;
        }
        page
    }

    fn version(&self) -> u64 {
        self.reader.version()
    }

    fn stopped_by(&mut self, stop: Arc<dyn Cancel>) {
        self.reader.stopped_by(stop);
    }
}

/// A document named that is not open (`not_found`).
fn not_open(doc: &str) -> ToolError {
    ToolError::refusal(
        Refusal::NotFound,
        format!("no open document {}", ooxml_tools::pyfmt::repr_str(doc)),
        WayOut::one(Value::from("describe")),
    )
    .at("doc")
}

/// The pages of a read of cells ([`RowsForm::Cells`]) joined into one answer.
#[derive(Debug, Default)]
pub struct CellsJoin {
    /// The most cells the read gives (`Limits.max_read_cells`); `None`: no cap.
    most: Option<usize>,
    /// The cells handed out so far.
    cells: usize,
    /// The first page's data, without its rows.
    head: Map<String, Value>,
    /// The rows handed out so far.
    pub rows: usize,
    pages: usize,
    version: Option<u64>,
    warnings: Vec<String>,
    /// Why formula cells are not calculated, each reason and name once, and the cells no entry
    /// counts.
    not_calculated: (Vec<Value>, usize),
}

impl CellsJoin {
    /// A join of at most `most` cells (`None`: no cap).
    #[must_use]
    pub fn new(most: Option<usize>) -> CellsJoin {
        CellsJoin {
            most,
            ..CellsJoin::default()
        }
    }

    /// `page` joined in, its rows handed to `take`: the next page's cursor, `None` after
    /// the last.
    ///
    /// # Errors
    /// `limit` where the read's cells pass the join's cap (`max_read_cells`), its way out
    /// the paged read: nothing past the cap is handed out.
    pub fn page(&mut self, page: RowsPage, take: &mut dyn FnMut(Vec<Value>)) -> Result<Option<String>, ToolError> {
        if let (Some(most), PageRows::Cells(rows)) = (self.most, &page.rows) {
            let cells = self.cells + rows.iter().map(Vec::len).sum::<usize>();
            if cells > most {
                return Err(ToolError::failure(
                    Failure::Limit,
                    format!(
                        "read_cells reads at most {most} cells (Limits.max_read_cells), and {} holds more: read it a page at a time with read_rows",
                        page.data.as_ref().and_then(|d| d.get("target")).and_then(Value::as_str).unwrap_or("the target")
                    ),
                )
                .with_limit(most, cells)
                .with_detail("setting", Value::from("max_read_cells")));
            }
            self.cells = cells;
        }
        self.pages += 1;
        self.version = Some(page.version);
        for warning in page.warnings {
            if !self.warnings.contains(&warning) {
                self.warnings.push(warning);
            }
        }
        let mut data = page.data.unwrap_or_default();
        for entry in page.not_calculated {
            uncalculated(&mut self.not_calculated.0, entry);
        }
        self.not_calculated.1 += page.more_not_calculated;
        data.remove("not_calculated");
        // (as the pages of xlsx_read were joined: their places taken by a swap)
        data.remove("rows");
        data.remove("cut");
        if self.pages == 1 {
            self.head = data;
        } else {
            for key in GATHERED {
                if let Some(Value::Array(more)) = data.remove(key) {
                    let list = self.head.entry(key).or_insert_with(|| Value::Array(Vec::new()));
                    if let Value::Array(list) = list {
                        for item in more {
                            if !list.contains(&item) {
                                list.push(item);
                            }
                        }
                    }
                }
            }
            for key in COUNTED {
                if let Some(count) = data.remove(key) {
                    self.head.insert(key.into(), count);
                }
            }
        }
        if let PageRows::Cells(rows) = page.rows {
            self.rows += rows.len();
            rows.into_iter().for_each(&mut *take);
        }
        Ok(page.next_cursor)
    }

    /// The answer, without `data.rows`: the head, the pages, the version and the warnings;
    /// `next_cursor` where the read stopped before the target's end.
    #[must_use]
    pub fn answer(mut self, next_cursor: Option<String>) -> Value {
        let (entries, more) = self.not_calculated;
        if !entries.is_empty() {
            self.head.insert("not_calculated".into(), Value::Array(entries));
        }
        if more > 0 {
            self.head.insert("more_not_calculated".into(), Value::from(more));
        }
        let mut out = Map::new();
        out.insert("data".into(), Value::Object(self.head));
        out.insert("pages".into(), Value::from(self.pages));
        out.insert("version".into(), self.version.map_or(Value::Null, Value::from));
        out.insert("warnings".into(), self.warnings.into_iter().map(Value::from).collect());
        if let Some(cursor) = next_cursor {
            out.insert("next_cursor".into(), Value::from(cursor));
        }
        Value::Object(out)
    }
}

/// `entry`, a page's of `not_calculated`, counted in `entries`: with the one of its reason and
/// name, where there is one.
fn uncalculated(entries: &mut Vec<Value>, entry: Value) {
    let same = |known: &&mut Value| ["reason", "name"].iter().all(|key| known.get(key) == entry.get(key));
    let Some(Value::Object(known)) = entries.iter_mut().find(same) else {
        entries.push(entry);
        return;
    };
    for key in ["count", "old_values"] {
        if let Some(more) = entry.get(key).and_then(Value::as_u64) {
            let count = known.get(key).and_then(Value::as_u64).unwrap_or(0);
            known.insert(key.into(), Value::from(count + more));
        }
    }
}
