//! Owns: running a data tool ([`DataSession::run`]): its arguments taken as meant (the notes
//! become warnings), its handler ([`open`], [`query`], [`explore`], [`combine`]), the export a call names opened with
//! the defaults when it is not open yet (tool rule 1), and every refusal with its way out
//! (rule 2): an export not registered, a zip's member that is not there, no room, a query's
//! table, column, operator, value or limit, a join's column, keys or relation.
//!
//! Must not: hold a lock while a handler runs.

mod combine;
mod explore;
mod filters;
mod keep;
mod names;
mod open;
mod query;

use crate::args::{DataClose, DataDistinct, DataGroup, DataJoin, DataOpen, DataProfile, DataQuery, DataSearch};
use crate::reply::data_why;
use crate::session::{DataSession, Named, OpenError, Opened};
use ooxml_data::query::{QueryError, Scan};
use ooxml_data::{CancelToken, DataError, TableName};
use ooxml_tools::datasets::DatasetAccess;
use ooxml_tools::offered::Offered;
use ooxml_tools::{
    ArgPath, Done, Failure, Limits, Refusal, ToolArgs, ToolError, ToolResult, ToolSpec, TryCall, WayOut,
};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::sync::Arc;

/// The data tools this crate serves, in order.
pub const TOOLS: [&str; 8] = [
    "data_open",
    "data_query",
    "data_profile",
    "data_distinct",
    "data_search",
    "data_group",
    "data_join",
    "data_close",
];

/// The lines at an export's top a refusal there offers to pass over (`skip_lines`).
const TOP_LINES: u64 = 20;

/// One call: the session, the tool, its arguments as taken, and the host's limits.
pub(crate) struct Call<'a> {
    pub session: &'a DataSession,
    pub tool: &'a str,
    pub arguments: Map<String, Value>,
    pub limits: &'a Limits,
    pub cancel: Option<&'a CancelToken>,
    /// A column the call named in another case, and the one it meant: set by a refusal,
    /// the call is run again with it (tool rule 1).
    pub case_fix: RefCell<Option<(String, String)>>,
    /// The session's datasets, where the host keeps them (a call's `id` keeps its answer).
    pub datasets: Option<&'a dyn DatasetAccess>,
    /// The tools the session offers; `None`: the data tools alone.
    pub offered: Option<&'a Offered>,
}

impl Call<'_> {
    /// The call again, as it was taken.
    pub(crate) fn retry(&self) -> TryCall {
        self.with(&[], &[])
    }

    /// The call with `drop` left out and `set` set.
    pub(crate) fn with(&self, drop: &[&str], set: &[(&str, Value)]) -> TryCall {
        let mut arguments = self.arguments.clone();
        for field in drop {
            arguments.shift_remove(*field);
        }
        for (field, value) in set {
            arguments.insert((*field).to_owned(), value.clone());
        }
        TryCall {
            tool: self.tool.to_owned(),
            arguments,
            fill: Vec::new(),
        }
    }

    /// The way out `names` gives; with none, the call again (nothing else would work: the
    /// application's to fix).
    pub(crate) fn names_or_retry(&self, names: Vec<String>) -> WayOut {
        WayOut::names(names).unwrap_or_else(|| WayOut::call(self.retry()))
    }

    /// How a query of this call reads.
    pub(crate) fn scan(&self) -> Scan<'_> {
        Scan {
            cache: self.session.chunks(),
            cancel: self.cancel,
        }
    }

    /// The open export `export`, opened with the defaults first when it is not open (a
    /// note says so); a zip of one data member stands for it (a note says so).
    pub(crate) fn export(&self, export: &str, notes: &mut Vec<String>) -> Result<Arc<Opened>, ToolError> {
        self.export_at(export, "export", notes)
    }

    /// As [`Call::export`], for the export the argument `field` names.
    pub(crate) fn export_at(
        &self,
        export: &str,
        field: &'static str,
        notes: &mut Vec<String>,
    ) -> Result<Arc<Opened>, ToolError> {
        if let Some(open) = self.session.opened(export) {
            return Ok(open);
        }
        if export.starts_with(ooxml_tools::datasets::DATASET_PREFIX) {
            return Err(self.dataset_named(export, field));
        }
        let mut named = self.session.named(export).map_err(|e| self.open_error_at(e, field))?;
        if let Named::Zip(zip, None) = &named {
            // A zip stands for its one data export; of several, the call names one.
            let members = self
                .session
                .data_members(zip)
                .map_err(|e| self.open_error_at(e, field))?;
            let [one] = members.as_slice() else {
                return Err(ToolError::refusal(
                    Refusal::Ambiguous,
                    format!("{zip} is a zip of {} data exports: name one", members.len()),
                    self.names_or_retry(if members.is_empty() {
                        self.session.registered()
                    } else {
                        members.clone()
                    }),
                )
                .at(field));
            };
            notes.push(format!("{export} holds one data export: read {one}"));
            named = Named::Zip(zip.clone(), one.strip_prefix(&format!("{zip}/")).map(str::to_owned));
        }
        let opening = self
            .session
            .open(
                &named,
                &self.session.import(&named, ooxml_data::Format::Csv),
                self.cancel,
            )
            .map_err(|e| self.open_error_at(e, field))?;
        let opened = opening
            .opened
            .first()
            .cloned()
            .ok_or_else(|| ToolError::internal(format!("{export} opened nothing"), self.tool))?;
        if self.session.first_told_defaults(&opened.export) {
            notes.push(format!(
                "{} opened with the default readings (data_open reads columns otherwise)",
                opened.export
            ));
        }
        notes.extend(opening.warnings.iter().cloned());
        notes.extend(delimiter_warning(&opened.export, &opened.report));
        if let Some(warning) = closed_warning(&opening.closed, self.session.limits().max_open) {
            notes.push(warning);
        }
        Ok(opened)
    }

    /// Whether the session offers `tool` (without a word from the host, the data tools
    /// alone).
    fn offers(&self, tool: &str) -> bool {
        match self.offered {
            Some(offered) => offered.offers(tool),
            None => TOOLS.contains(&tool),
        }
    }

    /// A dataset (`d:<id>`) named where an export goes: the data tools read registered
    /// exports. Where the session offers them, `xlsx_read` reads a dataset and `xlsx_derive`
    /// (`from`) filters, groups and joins one; else the way out is the data call that kept
    /// it, to call again with more filters or groups, or the registered exports (rule 2:
    /// only tools the session offers).
    fn dataset_named(&self, dataset: &str, field: &'static str) -> ToolError {
        let refuse = |message: String, way_out: WayOut| {
            ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(field)
        };
        let derive = self
            .offers("xlsx_derive")
            .then(|| format!("filter, group or join it with xlsx_derive (from {dataset})"));
        if self.offers("xlsx_read") {
            let also = derive.map(|d| format!(", or {d}")).unwrap_or_default();
            return refuse(
                format!("{dataset} is a dataset, not an export: read it with xlsx_read (target {dataset}){also}"),
                WayOut::call(TryCall {
                    tool: "xlsx_read".into(),
                    arguments: Map::from_iter([("target".to_owned(), Value::from(dataset))]),
                    fill: Vec::new(),
                }),
            );
        }
        if let Some(derive) = derive {
            let mut arguments = Map::from_iter([("from".to_owned(), Value::from(dataset))]);
            arguments.insert("id".into(), Value::from("id"));
            return refuse(
                format!("{dataset} is a dataset, not an export: {derive}"),
                WayOut::call(TryCall {
                    tool: "xlsx_derive".into(),
                    arguments,
                    fill: vec!["id".to_owned()],
                }),
            );
        }
        // The data tools alone: the call that kept it, again.
        let recipe = self
            .datasets
            .and_then(|d| d.dataset(dataset, Some(field)).ok())
            .and_then(|named| named.dataset.provenance().cloned());
        let kept_by = recipe.as_ref().and_then(|p| {
            let tool = p.get("tool")?.as_str()?;
            let mut arguments = p.get("arguments")?.as_object()?.clone();
            arguments.shift_remove("id");
            arguments.shift_remove("cursor");
            let file = p.get("file").and_then(Value::as_str).unwrap_or_default().to_owned();
            self.offers(tool).then(|| {
                (
                    file,
                    TryCall {
                        tool: tool.to_owned(),
                        arguments,
                        fill: Vec::new(),
                    },
                )
            })
        });
        match kept_by {
            Some((file, call)) => refuse(
                format!(
                    "{dataset} is a dataset, not an export: the data tools read exports. It was kept by {} of {file}: \
                     call that again (as it was, id left out), with the filters or groups to add",
                    call.tool
                ),
                WayOut::call(call),
            ),
            None => refuse(
                format!("{dataset} is a dataset, not an export: the data tools read exports: name a registered one"),
                self.names_or_retry(self.session.registered()),
            ),
        }
    }

    /// An open refused, with its way out.
    pub(crate) fn open_error(&self, error: OpenError) -> ToolError {
        self.open_error_at(error, "export")
    }

    /// An open of the export the argument `field` names refused, with its way out.
    pub(crate) fn open_error_at(&self, error: OpenError, field: &'static str) -> ToolError {
        match error {
            OpenError::Unknown(names) => {
                let given = self.arguments.get(field).and_then(Value::as_str).unwrap_or_default();
                let message = if names.is_empty() {
                    format!("no export is registered: {given:?} is not one (the application registers files)")
                } else {
                    format!("{given:?} is not a registered export or zip member")
                };
                // With nothing registered, no call would work: the application's to fix.
                let way_out = self.names_or_retry(names);
                ToolError::refusal(Refusal::NotFound, message, way_out).at(field)
            }
            OpenError::NoMember { why, members } => {
                ToolError::refusal(Refusal::NotFound, why, self.names_or_retry(members)).at(field)
            }
            OpenError::Missing(name) => {
                // The file is the application's to give again: the other exports would work.
                let others: Vec<String> = self.session.registered().into_iter().filter(|n| *n != name).collect();
                ToolError::refusal(
                    Refusal::NotFound,
                    format!(
                        "{name}: its registered file is gone and no store of it is kept: \
                         the application registers the file again"
                    ),
                    self.names_or_retry(others),
                )
                .at(field)
            }
            OpenError::Archive(e @ crate::archive::ArchiveError::Limit { .. }) => {
                let refused = ToolError::failure(Failure::Limit, e.to_string()).at(field);
                match e.setting() {
                    Some((setting, limit)) => refused
                        .with_detail("limit", Value::from(limit))
                        .with_detail("setting", Value::from(setting)),
                    None => refused,
                }
            }
            OpenError::Archive(crate::archive::ArchiveError::Unreadable(why)) => ToolError::refusal(
                Refusal::Refused,
                format!("the zip cannot be read: {why}"),
                self.names_or_retry(self.session.registered()),
            )
            .at(field),
            OpenError::Data(export, error) => self.data_error(&export, &error),
        }
    }

    /// An export's import or read failed.
    pub(crate) fn data_error(&self, export: &str, error: &DataError) -> ToolError {
        let why = format!("{export}: {}", data_why(error));
        match error {
            DataError::Limit { limit, max, found, at } => limit_refused(why, limit, *max, *found, at.as_deref()),
            DataError::Cancelled { .. } => ToolError::failure(Failure::Timeout, why),
            DataError::Malformed { at, .. } => {
                // A line near the top that does not read: a title, passed over.
                let skip = !self.arguments.contains_key("skip_lines");
                if let Some(line) = at.line.filter(|&l| skip && l <= TOP_LINES) {
                    let way_out = WayOut::call(self.open_call(export, &[("skip_lines", Value::from(line))]));
                    return ToolError::refusal(Refusal::Refused, why, way_out).at("export");
                }
                // The readings a call gave are the likeliest cause; without them, another export.
                let given = ["read", "decimal", "date_order", "header"]
                    .iter()
                    .any(|f| self.arguments.contains_key(*f));
                let way_out = if given {
                    WayOut::call(self.with(&["read", "decimal", "date_order", "header"], &[]))
                } else {
                    self.names_or_retry(self.session.registered())
                };
                ToolError::refusal(Refusal::Refused, why, way_out).at("export")
            }
            DataError::Encoding { .. } => {
                let way_out = WayOut::call(self.open_call(export, &[("encoding", Value::from("windows-1252"))]));
                ToolError::refusal(Refusal::Refused, why, way_out).at("encoding")
            }
            DataError::Unsettled { unsettled, .. } => {
                let first = unsettled.allows.first().cloned().unwrap_or_default();
                let (call, entry) = self.with_read(unsettled.table.as_deref(), &unsettled.column, |entry| {
                    entry.insert(unsettled.field.to_owned(), Value::from(first));
                });
                let call = TryCall {
                    fill: vec![format!("{entry}.{}", unsettled.field)],
                    ..call
                };
                let options = unsettled.allows.iter().map(|a| Value::from(a.as_str())).collect();
                let way_out = match WayOut::options(options) {
                    Some(options) => options.and_call(call),
                    None => WayOut::call(call),
                };
                ToolError::refusal(Refusal::Ambiguous, why, way_out)
                    .at("read")
                    .with_detail("column", Value::from(unsettled.column.as_str()))
            }
            DataError::NotOfType { unfit, .. } => ToolError::refusal(
                Refusal::Refused,
                why,
                WayOut::call(self.with_blanks(unfit.table.as_deref(), &unfit.column, &unfit.values)),
            )
            .at("read")
            .with_detail("column", Value::from(unfit.column.as_str())),
            _ => ToolError::internal(why, self.tool),
        }
    }

    /// `data_open` of `export` with `set` set: this call when it is one, else a new one.
    fn open_call(&self, export: &str, set: &[(&str, Value)]) -> TryCall {
        if self.tool == "data_open" {
            return self.with(&[], set);
        }
        let mut arguments = Map::from_iter([("export".to_owned(), Value::from(export))]);
        arguments.extend(set.iter().map(|(f, v)| ((*f).to_owned(), v.clone())));
        TryCall {
            tool: "data_open".into(),
            arguments,
            fill: Vec::new(),
        }
    }

    /// This `data_open` call with `values` added to the `blank_values` of its `read` entry for
    /// `column` (of `table`).
    fn with_blanks(&self, table: Option<&str>, column: &str, values: &[String]) -> TryCall {
        self.with_read(table, column, |entry| {
            let blanks = entry.entry("blank_values").or_insert_with(|| Value::Array(Vec::new()));
            if !blanks.is_array() {
                *blanks = Value::Array(vec![blanks.take()]);
            }
            if let Value::Array(blanks) = blanks {
                for value in values {
                    if !blanks.iter().any(|b| b.as_str() == Some(value)) {
                        blanks.push(Value::from(value.as_str()));
                    }
                }
            }
        })
        .0
    }

    /// This `data_open` call with its `read` entry for `column` (of `table`) changed by
    /// `change` (added first when it has none): the call, and the entry's path (`read[2]`).
    fn with_read(
        &self,
        table: Option<&str>,
        column: &str,
        change: impl FnOnce(&mut Map<String, Value>),
    ) -> (TryCall, String) {
        let mut call = self.with(&[], &[]);
        let reads = call.arguments.entry("read").or_insert_with(|| Value::Array(Vec::new()));
        if !reads.is_array() {
            *reads = Value::Array(vec![reads.take()]);
        }
        let Value::Array(reads) = reads else {
            return (call, "read".into());
        };
        let same = |r: &Value| {
            r.get("column").and_then(Value::as_str) == Some(column)
                && r.get("table").and_then(Value::as_str).filter(|t| *t != "root") == table
        };
        let k = match reads.iter().position(same) {
            Some(k) => k,
            None => {
                let mut entry = Map::from_iter([("column".to_owned(), Value::from(column))]);
                if let Some(table) = table {
                    entry.insert("table".into(), Value::from(table));
                }
                reads.push(Value::Object(entry));
                reads.len() - 1
            }
        };
        if let Some(Value::Object(entry)) = reads.get_mut(k) {
            change(entry);
        }
        (call, format!("read[{k}]"))
    }

    /// A query refused: its field, the valid options, or the call that would work.
    /// The full name of the table `given` names in `opened`'s store (its name, or the unique
    /// last parts of it), else of the store's default table (a JSON export's records' table
    /// when they are wrapped in one object); refused at `field` with the names that would do.
    pub(crate) fn table_of(
        &self,
        opened: &Opened,
        given: Option<&str>,
        field: &'static str,
    ) -> Result<String, ToolError> {
        let store = &opened.store;
        let Some(given) = given else {
            return Ok(store.default_table().name().to_owned());
        };
        match store.find_table(given) {
            Ok(table) => Ok(table.name().to_owned()),
            Err(TableName::NotFound { name, tables }) => Err(ToolError::refusal(
                Refusal::NotFound,
                format!("{} has no table {name:?}", opened.export),
                self.names_or_retry(tables),
            )
            .at(field)),
            Err(TableName::Ambiguous { name, tables }) => Err(ToolError::refusal(
                Refusal::Ambiguous,
                format!(
                    "{name:?} ends the names of {} tables of {}: give one's full name",
                    tables.len(),
                    opened.export
                ),
                self.names_or_retry(tables),
            )
            .at(field)),
        }
    }

    pub(crate) fn query_error(&self, export: &str, error: QueryError) -> ToolError {
        match error {
            QueryError::NoTable { name, tables } => ToolError::refusal(
                Refusal::NotFound,
                format!("{export} has no table {name:?}"),
                self.names_or_retry(tables),
            )
            .at("table"),
            QueryError::NoColumn { table, column, columns } => self.no_column(&table, column, columns),
            QueryError::WrongOp { column, op, kind, ops } => ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{op} does not apply to column {column:?} ({kind})"),
                self.names_or_retry(ops.iter().map(|o| (*o).to_owned()).collect()),
            )
            .at(self.op_field(&column, op))
            .with_detail("column", Value::from(column))
            .with_detail("column_type", Value::from(kind)),
            QueryError::BadValue { ref column, .. } => {
                let column = column.clone();
                ToolError::refusal(
                    Refusal::InvalidArguments,
                    error.to_string(),
                    WayOut::call(self.without_filter(&column)),
                )
                .at("where")
                .with_detail("column", Value::from(column))
            }
            QueryError::BadPattern { .. } => ToolError::refusal(
                Refusal::InvalidArguments,
                error.to_string(),
                WayOut::call(self.without_regex()),
            )
            .at("where"),
            QueryError::Ambiguous { column, choices } => ToolError::refusal(
                Refusal::Ambiguous,
                format!("column {column:?} is in both tables: name one"),
                self.names_or_retry(choices),
            )
            .at(self.field_naming(&column))
            .with_detail("column", Value::from(column)),
            QueryError::KeyTypes {
                left,
                left_kind,
                right,
                right_kind,
            } => self.key_types((left, left_kind), (right, right_kind)),
            QueryError::NoRelation { left, right, why } => ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{left:?} and {right:?} are not parent and child: {why}; give on, the key columns to join"),
                WayOut::call(self.with_on_to_fill()),
            )
            .at("on")
            .with_detail("left", Value::from(left))
            .with_detail("right", Value::from(right)),
            QueryError::Limit { limit, max, found, .. } => self.limit(error.to_string(), limit, max, found),
            QueryError::Data(e) => self.data_error(export, &e),
        }
    }

    /// No column `column` in `table` (of `columns`): one in another case is noted for the
    /// call to run again with (rule 1); else the closest name, and the call with it, or the
    /// names (rule 2).
    fn no_column(&self, table: &str, column: String, columns: Vec<String>) -> ToolError {
        let field = self.field_naming(&column);
        if let Some(meant) = names::case_match(&column, &columns) {
            *self.case_fix.borrow_mut() = Some((column.clone(), meant));
        }
        let error = match names::did_you_mean(&column, &columns) {
            Some(meant) => {
                let call = TryCall {
                    tool: self.tool.to_owned(),
                    arguments: names::renamed(&self.arguments, &column, &meant),
                    fill: Vec::new(),
                };
                ToolError::refusal(
                    Refusal::NotFound,
                    format!("no column {column:?} in table {table:?}: did you mean {meant:?}?"),
                    WayOut::call(call),
                )
                .with_detail("did_you_mean", Value::from(meant))
            }
            None => ToolError::refusal(
                Refusal::NotFound,
                format!("no column {column:?} in table {table:?}"),
                self.names_or_retry(columns),
            ),
        };
        error.at(field).with_detail("column", Value::from(column))
    }

    /// Join keys whose types do not compare: both columns and their types, and `on` to fill.
    fn key_types(&self, (left, left_kind): (String, &str), (right, right_kind): (String, &str)) -> ToolError {
        ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "{left:?} ({left_kind}) cannot be joined with {right:?} ({right_kind}): keys join numbers with \
                 numbers, and otherwise only a type with itself"
            ),
            WayOut::call(self.with_on_to_fill()),
        )
        .at("on")
        .with_detail("left", Value::from(left))
        .with_detail("left_type", Value::from(left_kind))
        .with_detail("right", Value::from(right))
        .with_detail("right_type", Value::from(right_kind))
    }

    /// A query past the engine's limit `limit`: its numbers, and its way out said as the call
    /// that takes it (a shorter pattern is the call without its regex; every other limit asks
    /// for a narrower filter).
    fn limit(&self, message: String, limit: &str, max: u64, found: Option<u64>) -> ToolError {
        let way_out = match limit {
            "max_pattern_chars" => self.without_regex(),
            "max_groups" => self.fewer_groups().unwrap_or_else(|| self.with_filter_to_fill()),
            _ => self.with_filter_to_fill(),
        };
        let error = ToolError::failure(Failure::Limit, message)
            .with_way_out(WayOut::call(way_out))
            .at("where")
            .with_detail("name", Value::from(limit))
            .with_detail("limit", Value::from(max));
        match found {
            Some(found) => error.with_detail("given", Value::from(found)),
            None => error,
        }
    }

    /// A grouping past its most groups, said as a call that runs: by one column, that
    /// column's most frequent values (`data_distinct`, the largest groups' row counts); by
    /// more, the grouping without its last column.
    fn fewer_groups(&self) -> Option<TryCall> {
        let by: Vec<Value> = match self.arguments.get("group_by")? {
            Value::Array(items) => items.clone(),
            one => vec![one.clone()],
        };
        if let [one] = by.as_slice() {
            let mut arguments = Map::new();
            for field in ["export", "table", "where"] {
                if let Some(value) = self.arguments.get(field) {
                    arguments.insert(field.to_owned(), value.clone());
                }
            }
            arguments.insert("column".to_owned(), one.clone());
            return Some(TryCall {
                tool: "data_distinct".to_owned(),
                arguments,
                fill: Vec::new(),
            });
        }
        let fewer = by.get(..by.len().saturating_sub(1))?.to_vec();
        Some(self.with(&["cursor"], &[("group_by", Value::from(fewer))]))
    }

    /// The call with one more filter, its column and value examples to replace.
    fn with_filter_to_fill(&self) -> TryCall {
        let mut filters: Vec<Value> = self
            .arguments
            .get("where")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let n = filters.len();
        filters.push(serde_json::json!({"column": "column", "op": "eq", "value": "value"}));
        let mut call = self.with(&["cursor"], &[("where", Value::from(filters))]);
        call.fill = vec![format!("where[{n}].column"), format!("where[{n}].value")];
        call
    }

    /// The call with `on`, a pair of key columns (left, right), as examples to replace.
    fn with_on_to_fill(&self) -> TryCall {
        let on = serde_json::json!([["left_column", "right_column"]]);
        let mut call = self.with(&["cursor"], &[("on", on)]);
        call.fill = vec!["on[0][0]".to_owned(), "on[0][1]".to_owned()];
        call
    }

    /// The argument that names `column`: a filter, a sort key, `columns`, `group_by`, a
    /// measure, a join's key or a distinct's `column`.
    fn field_naming(&self, column: &str) -> &'static str {
        let named = |i: &Value| {
            i.as_str() == Some(column)
                || i.get("column").and_then(Value::as_str) == Some(column)
                || i.as_array()
                    .is_some_and(|pair| pair.iter().any(|n| n.as_str() == Some(column)))
        };
        let names = |field: &str| match self.arguments.get(field) {
            Some(Value::Array(items)) => items.iter().any(named),
            Some(other) => other.as_str() == Some(column),
            None => false,
        };
        ["where", "sort", "columns", "group_by", "measures", "on", "column"]
            .into_iter()
            .find(|f| names(f))
            .unwrap_or("columns")
    }

    /// The argument whose operator `op` a column of `column` does not take: a measure's
    /// (`data_group`), else a filter's.
    fn op_field(&self, column: &str, op: &str) -> &'static str {
        let measure = self
            .arguments
            .get("measures")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items.iter().any(|m| {
                    m.get("column").and_then(Value::as_str) == Some(column)
                        && m.get("fn").and_then(Value::as_str) == Some(op)
                })
            });
        if measure {
            "measures"
        } else {
            "where"
        }
    }

    /// The call without the filters on `column`.
    fn without_filter(&self, column: &str) -> TryCall {
        self.filtered(|item| item.get("column").and_then(Value::as_str) != Some(column))
    }

    /// The call without its `regex` filters.
    fn without_regex(&self) -> TryCall {
        self.filtered(|item| item.get("op").and_then(Value::as_str) != Some("regex"))
    }

    fn filtered(&self, keep: impl Fn(&Value) -> bool) -> TryCall {
        let kept: Vec<Value> = self
            .arguments
            .get("where")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter(|i| keep(i)).cloned().collect())
            .unwrap_or_default();
        if kept.is_empty() {
            self.with(&["where", "cursor"], &[])
        } else {
            self.with(&["cursor"], &[("where", Value::from(kept))])
        }
    }
}

/// The name `data_open`'s `delimiter` gives the delimiter `d`.
fn delimiter_label(d: char) -> String {
    if d == '\t' {
        "tab".to_owned()
    } else {
        d.to_string()
    }
}

/// The warning for an export whose delimiter was detected on a close call: both named, and
/// the call that reads it with the other.
pub(crate) fn delimiter_warning(export: &str, report: &ooxml_data::ImportReport) -> Option<String> {
    let (Some(chosen), Some(also)) = (report.delimiter, report.delimiter_also) else {
        return None;
    };
    let call = serde_json::json!({"export": export, "delimiter": delimiter_label(also)});
    Some(format!(
        "{export} read with delimiter {:?}; {:?} split its records nearly as well. If {:?} is right: data_open {call}",
        delimiter_label(chosen),
        delimiter_label(also),
        delimiter_label(also),
    ))
}

/// The warning naming the exports closed to make room, if any.
pub(crate) fn closed_warning(closed: &[String], max_open: usize) -> Option<String> {
    (!closed.is_empty()).then(|| {
        format!(
            "closed {} (least recently used: at most {max_open} exports are open); a later call reopens it from its store",
            closed.join(", ")
        )
    })
}

/// `T`'s call: its arguments taken as meant, `run` given them and the notes.
fn taken<T: ToolArgs>(
    call: &mut Call<'_>,
    arguments: Value,
    run: impl Fn(&T, &Call<'_>, &mut Vec<String>) -> Result<ToolResult, ToolError>,
) -> ToolResult {
    // Taken once: the handler reads it typed, and a way out repeats it as taken.
    let taken = T::spec().accept(arguments).and_then(|accepted| {
        T::from_object(&accepted.arguments, ArgPath::ROOT)
            .map(|args| (args, accepted))
            .map_err(|e| ToolError::internal(e.to_string(), call.tool))
    });
    let (args, accepted) = match taken {
        Ok(taken) => taken,
        Err(error) => return ToolResult::failed(error),
    };
    call.arguments = accepted.arguments;
    let mut notes = accepted.notes;
    let mut result = run(&args, call, &mut notes).unwrap_or_else(ToolResult::failed);
    // A column named in another case: the call again with the column it meant, while each
    // run fixes one more (a call names a handful of columns).
    for _ in 0..MAX_CASE_FIXES {
        let Some((asked, meant)) = call.case_fix.take() else {
            break;
        };
        let arguments = names::renamed(&call.arguments, &asked, &meant);
        let Ok(args) = T::from_object(&arguments, ArgPath::ROOT) else {
            break;
        };
        call.arguments = arguments;
        notes.push(format!("column {asked:?} read as {meant:?}"));
        result = run(&args, call, &mut notes).unwrap_or_else(ToolResult::failed);
    }
    notes.append(&mut result.warnings);
    // A run again repeats the notes of the one before (an export opened stays opened).
    let mut seen = std::collections::HashSet::new();
    notes.retain(|n| seen.insert(n.clone()));
    result.warnings = notes;
    result
}

/// The most columns named in another case one call fixes.
const MAX_CASE_FIXES: usize = 8;

impl DataSession {
    /// The data tools' definitions, in [`TOOLS`]' order.
    #[must_use]
    pub fn specs() -> Vec<ToolSpec> {
        vec![
            DataOpen::spec(),
            DataQuery::spec(),
            DataProfile::spec(),
            DataDistinct::spec(),
            DataSearch::spec(),
            DataGroup::spec(),
            DataJoin::spec(),
            DataClose::spec(),
        ]
    }

    /// Runs the data tool `tool` with `arguments` (as the model wrote them) within
    /// `limits`, stopping at the next chunk once `cancel` is cancelled. Never fails: a
    /// refusal is the result's error. No dataset is kept: a call's `id` is refused
    /// ([`DataSession::run_keeping`] keeps them).
    pub fn run(&self, tool: &str, arguments: Value, limits: &Limits, cancel: Option<&CancelToken>) -> ToolResult {
        self.run_keeping(tool, arguments, limits, cancel, None, None)
    }

    /// [`DataSession::run`], a call's `id` keeping its whole answer as a dataset in
    /// `datasets` (the session's, as the host hands them to a call).
    pub fn run_keeping(
        &self,
        tool: &str,
        mut arguments: Value,
        limits: &Limits,
        cancel: Option<&CancelToken>,
        datasets: Option<&dyn DatasetAccess>,
        offered: Option<&Offered>,
    ) -> ToolResult {
        let mut call = Call {
            session: self,
            tool,
            arguments: arguments.as_object().cloned().unwrap_or_default(),
            limits,
            cancel,
            case_fix: RefCell::default(),
            datasets,
            offered,
        };
        let mut result = match tool {
            "data_open" => match open::header_line_as_skip(&mut call, &mut arguments) {
                Err(refused) => ToolResult::failed(refused),
                Ok(note) => {
                    let mut result = taken::<DataOpen>(&mut call, arguments, open::data_open);
                    if let Some(note) = note {
                        result.warnings.insert(0, note);
                    }
                    result
                }
            },
            "data_close" => taken::<DataClose>(&mut call, arguments, open::data_close),
            "data_query" => taken::<DataQuery>(&mut call, arguments, query::data_query),
            "data_profile" => taken::<DataProfile>(&mut call, arguments, query::data_profile),
            "data_distinct" => taken::<DataDistinct>(&mut call, arguments, explore::data_distinct),
            "data_search" => taken::<DataSearch>(&mut call, arguments, explore::data_search),
            "data_group" => taken::<DataGroup>(&mut call, arguments, combine::data_group),
            "data_join" => {
                let note = combine::on_as_pairs(&mut arguments);
                let mut result = taken::<DataJoin>(&mut call, arguments, combine::data_join);
                if let Some(note) = note {
                    result.warnings.insert(0, note);
                }
                result
            }
            _ => ToolResult::failed(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{tool} is not a data tool"),
                call.names_or_retry(TOOLS.map(str::to_owned).to_vec()),
            )),
        };
        result.app.tool = tool.to_owned();
        // (no document, no change: the envelope's empty fields say nothing)
        result.app.lean = true;
        result
    }
}

/// A finished call's result.
pub(crate) fn done(done: Done) -> Result<ToolResult, ToolError> {
    Ok(ToolResult::done(done))
}

/// The refusal of an export past the store's limit `limit` (`max`, `found` there, at
/// `at`): its numbers as details, with where; for a limit the application sets
/// (`max_field_bytes`), the setting, which only the application changes (no call would work).
fn limit_refused(why: String, limit: &str, max: u64, found: u64, at: Option<&ooxml_data::Location>) -> ToolError {
    let settable = limit == "max_field_bytes";
    let why = if settable {
        format!("{why}: the application reads longer fields by raising its Limits.max_field_bytes")
    } else {
        why
    };
    let mut error = ToolError::failure(Failure::Limit, why)
        .with_detail("limit", Value::from(max))
        .with_detail("given", Value::from(found));
    if settable {
        error = error.with_detail("setting", Value::from(limit));
    }
    if let Some(record) = at.and_then(|at| at.record) {
        error = error.with_detail("record", Value::from(record));
    }
    if let Some(at) = at {
        match (&at.name, at.column) {
            (Some(name), _) => error = error.with_detail("column", Value::from(name.as_str())),
            (None, Some(column)) => error = error.with_detail("column", Value::from(column)),
            (None, None) => {}
        }
    }
    error
}

#[cfg(test)]
mod tests {
    //! The query errors no data tool reaches yet (a join's and a grouping's), mapped to their
    //! refusals with the way out (tool rule 2). Every name here is made up.
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use super::*;
    use crate::DataSettings;
    use ooxml_data::ChunkCache;
    use serde_json::json;

    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    /// A session in its own scratch directory (the tests run side by side).
    fn session() -> (DataSession, std::path::PathBuf) {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ooxml-tools-data-map-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = DataSession::new(DataSettings::new(dir.join("cache")), Arc::new(ChunkCache::new(1 << 20))).unwrap();
        (s, dir)
    }

    fn mapped(arguments: Value, error: QueryError) -> Value {
        mapped_for("data_query", arguments, error)
    }

    fn mapped_for(tool: &str, arguments: Value, error: QueryError) -> Value {
        let (s, dir) = session();
        let call = Call {
            session: &s,
            tool,
            arguments: arguments.as_object().cloned().unwrap(),
            limits: &Limits::DEFAULT,
            cancel: None,
            case_fix: RefCell::default(),
            datasets: None,
            offered: None,
        };
        let json = call.query_error("orders.csv", error).to_json();
        let _ = std::fs::remove_dir_all(dir);
        json
    }

    #[test]
    fn ambiguous_gives_the_names_that_would_do() {
        let e = mapped(
            json!({"export": "orders.csv", "columns": ["id"]}),
            QueryError::Ambiguous {
                column: "id".into(),
                choices: vec!["left.id".into(), "right.id".into()],
            },
        );
        assert_eq!(e["code"], "ambiguous", "{e}");
        assert_eq!(e["field"], "columns", "{e}");
        assert_eq!(e["valid_options"], json!(["left.id", "right.id"]), "{e}");
        assert_eq!(e["details"]["column"], "id", "{e}");
    }

    #[test]
    fn key_types_give_both_types_and_on_to_fill() {
        let e = mapped(
            json!({"export": "orders.csv", "on": [["sku", "price"]], "cursor": "x"}),
            QueryError::KeyTypes {
                left: "sku".into(),
                left_kind: "text",
                right: "price".into(),
                right_kind: "float",
            },
        );
        assert_eq!(e["code"], "invalid_arguments", "{e}");
        assert_eq!(e["field"], "on", "{e}");
        assert_eq!(e["details"]["left_type"], "text", "{e}");
        assert_eq!(e["details"]["right_type"], "float", "{e}");
        assert_eq!(e["details"]["left"], "sku", "{e}");
        let try_call = &e["try_call"];
        assert_eq!(
            try_call["arguments"]["on"],
            json!([["left_column", "right_column"]]),
            "{e}"
        );
        assert_eq!(try_call["fill"], json!(["on[0][0]", "on[0][1]"]), "{e}");
        assert!(try_call["arguments"].get("cursor").is_none(), "{e}");
    }

    #[test]
    fn no_relation_says_how_to_give_on() {
        let e = mapped(
            json!({"export": "orders.csv"}),
            QueryError::NoRelation {
                left: "orders".into(),
                right: "regions".into(),
                why: "they come from two exports".into(),
            },
        );
        assert_eq!(e["code"], "invalid_arguments", "{e}");
        assert_eq!(e["field"], "on", "{e}");
        assert!(e["message"].as_str().unwrap().contains("give on"), "{e}");
        assert_eq!(
            e["try_call"]["arguments"]["on"],
            json!([["left_column", "right_column"]]),
            "{e}"
        );
        assert_eq!(e["try_call"]["fill"], json!(["on[0][0]", "on[0][1]"]), "{e}");
    }

    #[test]
    fn a_group_or_join_limit_asks_for_one_more_filter() {
        let e = mapped(
            json!({"export": "orders.csv", "where": [{"column": "region", "op": "eq", "value": "north"}],
                   "cursor": "x"}),
            QueryError::Limit {
                limit: "max_groups",
                max: 10_000,
                found: None,
                way_out: "add a where condition, or group by fewer columns",
            },
        );
        assert_eq!(e["code"], "limit", "{e}");
        assert_eq!(e["field"], "where", "{e}");
        assert_eq!(e["details"]["name"], "max_groups", "{e}");
        assert_eq!(e["details"]["limit"], 10_000, "{e}");
        assert!(e["details"].get("given").is_none(), "{e}");
        assert!(e["message"].as_str().unwrap().contains("group by fewer columns"), "{e}");
        let try_call = &e["try_call"];
        assert_eq!(
            try_call["arguments"]["where"],
            json!([{"column": "region", "op": "eq", "value": "north"},
                   {"column": "column", "op": "eq", "value": "value"}]),
            "{e}"
        );
        assert_eq!(try_call["fill"], json!(["where[1].column", "where[1].value"]), "{e}");
        assert!(try_call["arguments"].get("cursor").is_none(), "{e}");
    }

    #[test]
    fn too_many_groups_is_said_as_a_call_that_runs() {
        let limit = || QueryError::Limit {
            limit: "max_groups",
            max: 100_000,
            found: None,
            way_out: "add a where condition, or group by fewer columns",
        };
        let filter = json!({"column": "region", "op": "eq", "value": "north"});
        // By one column: its most frequent values, the largest groups.
        let e = mapped_for(
            "data_group",
            json!({"export": "orders.csv", "group_by": ["customer"], "where": [filter], "cursor": "x"}),
            limit(),
        );
        assert_eq!(
            e["try_call"],
            json!({"tool": "data_distinct",
                   "arguments": {"export": "orders.csv", "where": [filter], "column": "customer"}}),
            "{e}"
        );
        // By two: by the first only.
        let e = mapped_for(
            "data_group",
            json!({"export": "orders.csv", "group_by": ["region", "customer"]}),
            limit(),
        );
        assert_eq!(e["try_call"]["arguments"]["group_by"], json!(["region"]), "{e}");
        assert!(e["try_call"].get("fill").is_none(), "{e}");
    }
}
