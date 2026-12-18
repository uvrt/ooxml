//! Owns: the application's whole read of a workbook's cells (round 63, R3.7):
//! [`HostSession::read_cells`] runs `xlsx_read` page after page through the session's own
//! call path, following `next_cursor`, and gives the cells whole: a row a page split
//! between its cells (`cut.cells`) joined again, a text given in parts (`from`, `length`)
//! joined into one value. Each application reads whole cells the same way instead of
//! rebuilding the join.
//!
//! The pages are one version's: where the workbook changes between pages (another writer's
//! commit), the read starts again, at most [`RESTARTS`] times, then is refused.
//!
//! Must not: read past what the tool gives (its pages, its limits, what it withholds), or
//! offer a model anything: it is the application's call, never a tool.

use crate::session::{CallAs, HostSession};
use ooxml_tools::{Outcome, Refusal, ToolError, WayOut};
use serde_json::{Map, Value};

/// The tool whose pages are read.
const TOOL: &str = "xlsx_read";
/// How many times a read starts again when the workbook changes under it.
pub const RESTARTS: usize = 3;
/// The most characters a cell's text holds (Excel's limit): asked for as `text_chars`, so
/// no text is cut, only given in parts where it is longer than a page.
const TEXT_CHARS: i64 = 32_767;
/// The most rows a page holds (`limit`'s maximum).
const PAGE_ROWS: i64 = 500;
/// The keys whose lists gather over the pages, each item once.
const GATHERED: [&str; 3] = ["merges", "arrays", "annotated"];

impl HostSession {
    /// Every cell of `target` in `doc`, as `xlsx_read` gives it with `options` (its other
    /// arguments: `formats`, `formulas`, `comments`, `hyperlinks`, `merges`, `columns`...),
    /// each cell whole: `{"data": the first page's data with rows of every page, a split
    /// row joined, a text in parts joined, merges/arrays/annotated gathered; "pages": the
    /// pages read; "version": the version read; "warnings": each once}`. `max_rows` stops
    /// after that many rows, with `"next_cursor"` to go on from.
    ///
    /// # Errors
    /// The tool's refusal of a page, as it gave it; `refused` where the workbook changed
    /// under the read more than [`RESTARTS`] times.
    pub fn read_cells(
        &self,
        doc: &str,
        target: &str,
        options: &Map<String, Value>,
        max_rows: Option<usize>,
        how: &CallAs,
    ) -> Result<Value, ToolError> {
        for _ in 0..=RESTARTS {
            if let Some(read) = self.read_once(doc, target, options, max_rows, how)? {
                return Ok(read);
            }
        }
        Err(ToolError::refusal(
            Refusal::Refused,
            format!(
                "{target}: the workbook changed while it was read, {} times: read it when its writers pause, or read a page at a time with xlsx_read",
                RESTARTS + 1
            ),
            WayOut::one(Value::from(TOOL)),
        )
        .with_detail("code", Value::from("changed_while_read")))
    }

    /// One read of every page; `None` where the workbook changed between pages.
    fn read_once(
        &self,
        doc: &str,
        target: &str,
        options: &Map<String, Value>,
        max_rows: Option<usize>,
        how: &CallAs,
    ) -> Result<Option<Value>, ToolError> {
        let mut arguments = options.clone();
        arguments.insert("doc".into(), Value::from(doc));
        arguments.insert("target".into(), Value::from(target));
        arguments.insert("text_chars".into(), Value::from(TEXT_CHARS));
        arguments.entry("limit").or_insert(Value::from(PAGE_ROWS));
        arguments.remove("cursor");
        let mut joined = Joined::default();
        loop {
            let result =
                self.call(TOOL, Value::Object(arguments.clone()), how)
                    .map_err(|crate::NotRun::Roles(why)| {
                        ToolError::refusal(Refusal::Refused, why, WayOut::one(Value::from(TOOL)))
                    })?;
            let done = match result.outcome {
                Outcome::Done(done) => *done,
                Outcome::Failed(error) => return Err(error),
            };
            match (joined.version, result.version) {
                (Some(then), Some(now)) if then != now => return Ok(None),
                _ => joined.version = result.version,
            }
            for warning in result.warnings {
                if !joined.warnings.contains(&warning) {
                    joined.warnings.push(warning);
                }
            }
            let ooxml_tools::Done { data, next_cursor, .. } = done;
            joined.page(data.map_or(Value::Null, ooxml_tools::Data::into_value));
            let full = max_rows.is_some_and(|most| joined.rows.len() >= most);
            match next_cursor {
                Some(cursor) if !full => {
                    arguments.insert("cursor".into(), Value::from(cursor));
                }
                next => return Ok(Some(joined.answer(next))),
            }
        }
    }
}

/// The pages read so far, joined.
#[derive(Debug, Default)]
struct Joined {
    /// The first page's data, without its rows.
    head: Map<String, Value>,
    /// Every row so far, its cells whole.
    rows: Vec<Vec<Value>>,
    /// The last page left its last row unfinished (`cut.cells`) or inside a text
    /// (`cut.continues`): the next page's first row goes on with it.
    open: bool,
    pages: usize,
    version: Option<u64>,
    warnings: Vec<String>,
}

impl Joined {
    /// `data`, the next page's, joined in.
    fn page(&mut self, data: Value) {
        let Value::Object(mut data) = data else {
            return;
        };
        self.pages += 1;
        let rows = match data.remove("rows") {
            Some(Value::Array(rows)) => rows,
            _ => Vec::new(),
        };
        let cut = data.remove("cut");
        let open = cut
            .as_ref()
            .is_some_and(|c| c.get("cells").is_some() || c.get("continues").is_some());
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
        }
        for (n, row) in rows.into_iter().enumerate() {
            let Value::Array(cells) = row else {
                continue;
            };
            match self.rows.last_mut().filter(|_| n == 0 && self.open) {
                Some(last) => {
                    for cell in cells {
                        join_cell(last, cell);
                    }
                }
                None => self.rows.push(cells.into_iter().map(whole).collect()),
            }
        }
        self.open = open;
    }

    /// The answer: the head with every row, the pages, the version and the warnings.
    fn answer(mut self, next_cursor: Option<String>) -> Value {
        self.head.insert(
            "rows".into(),
            Value::Array(self.rows.into_iter().map(Value::Array).collect()),
        );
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

/// `cell`, the next of a row a page split, joined to `row`: a text's next part appended to
/// the cell it continues, any other cell added after.
fn join_cell(row: &mut Vec<Value>, cell: Value) {
    let continues = cell.get("from").and_then(Value::as_u64).is_some_and(|from| from > 0);
    if continues {
        if let Some(last) = row.last_mut().filter(|last| last.get("a") == cell.get("a")) {
            let more = cell.get("v").and_then(Value::as_str).unwrap_or_default().to_owned();
            if let Some(Value::String(text)) = last.get_mut("v") {
                text.push_str(&more);
                return;
            }
        }
    }
    row.push(whole(cell));
}

/// A cell without what says it is a part (`from`, `length`), once its parts are joined.
fn whole(mut cell: Value) -> Value {
    if let Value::Object(map) = &mut cell {
        if map.contains_key("from") {
            map.remove("from");
            map.remove("length");
        }
    }
    cell
}
