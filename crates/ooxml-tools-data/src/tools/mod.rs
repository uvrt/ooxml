//! Owns: running a data tool ([`DataSession::run`]): its arguments taken as meant (the notes
//! become warnings), its handler ([`open`], [`query`]), the export a call names opened with
//! the defaults when it is not open yet (tool rule 1), and every refusal with its way out
//! (rule 2): an export not registered, a zip's member that is not there, no room, a query's
//! table, column, operator or value.
//!
//! Must not: hold a lock while a handler runs.

mod open;
mod query;

use crate::args::{DataClose, DataOpen, DataProfile, DataQuery};
use crate::reply::data_why;
use crate::session::{DataSession, Named, OpenError, Opened};
use ooxml_data::query::{QueryError, Scan};
use ooxml_data::{CancelToken, DataError};
use ooxml_tools::{
    ArgPath, Done, Failure, Limits, Refusal, ToolArgs, ToolError, ToolResult, ToolSpec, TryCall, WayOut,
};
use serde_json::{Map, Value};
use std::sync::Arc;

/// The data tools this crate serves, in order.
pub const TOOLS: [&str; 4] = ["data_open", "data_query", "data_profile", "data_close"];

/// One call: the session, the tool, its arguments as taken, and the host's limits.
pub(crate) struct Call<'a> {
    pub session: &'a DataSession,
    pub tool: &'a str,
    pub arguments: Map<String, Value>,
    pub limits: &'a Limits,
    pub cancel: Option<&'a CancelToken>,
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
        if let Some(open) = self.session.opened(export) {
            return Ok(open);
        }
        let mut named = self.session.named(export).map_err(|e| self.open_error(e))?;
        if let Named::Zip(zip, None) = &named {
            // A zip stands for its one data export; of several, the call names one.
            let members = self.session.data_members(zip).map_err(|e| self.open_error(e))?;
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
                .at("export"));
            };
            notes.push(format!("{export} holds one data export: read {one}"));
            named = Named::Zip(zip.clone(), one.strip_prefix(&format!("{zip}/")).map(str::to_owned));
        }
        let opening = self
            .session
            .open(&named, &self.session.import(ooxml_data::Format::Csv), self.cancel)
            .map_err(|e| self.open_error(e))?;
        let opened = opening
            .opened
            .first()
            .cloned()
            .ok_or_else(|| ToolError::internal(format!("{export} opened nothing"), self.tool))?;
        notes.push(format!(
            "{} opened with the default readings (data_open reads columns otherwise)",
            opened.export
        ));
        Ok(opened)
    }

    /// An open refused, with its way out.
    pub(crate) fn open_error(&self, error: OpenError) -> ToolError {
        match error {
            OpenError::Unknown(names) => {
                let given = self.arguments.get("export").and_then(Value::as_str).unwrap_or_default();
                let message = if names.is_empty() {
                    format!("no export is registered: {given:?} is not one (the application registers files)")
                } else {
                    format!("{given:?} is not a registered export or zip member")
                };
                // With nothing registered, no call would work: the application's to fix.
                let way_out = self.names_or_retry(names);
                ToolError::refusal(Refusal::NotFound, message, way_out).at("export")
            }
            OpenError::NoMember { why, members } => {
                ToolError::refusal(Refusal::NotFound, why, self.names_or_retry(members)).at("export")
            }
            OpenError::TooManyMembers(members) => {
                let first = members.first().cloned().unwrap_or_default();
                ToolError::failure(
                    Failure::Limit,
                    format!(
                        "the zip has {} data exports; one open reads at most {}: name a member",
                        members.len(),
                        self.session.limits().max_members
                    ),
                )
                .with_way_out(WayOut::call(self.with(&[], &[("export", Value::from(first))])))
                .at("export")
            }
            OpenError::Full(close) => {
                let oldest = close.first().cloned().unwrap_or_default();
                ToolError::failure(
                    Failure::Limit,
                    format!(
                        "{} exports are open, at most {}: close {} first",
                        self.session.open_exports().len(),
                        self.session.limits().max_open,
                        close.join(", ")
                    ),
                )
                .with_way_out(WayOut::call(TryCall {
                    tool: "data_close".into(),
                    arguments: Map::from_iter([("export".to_owned(), Value::from(oldest))]),
                    fill: Vec::new(),
                }))
            }
            OpenError::Archive(e @ crate::archive::ArchiveError::Limit { .. }) => {
                ToolError::failure(Failure::Limit, e.to_string()).at("export")
            }
            OpenError::Archive(crate::archive::ArchiveError::Unreadable(why)) => ToolError::refusal(
                Refusal::Refused,
                format!("the zip cannot be read: {why}"),
                self.names_or_retry(self.session.registered()),
            )
            .at("export"),
            OpenError::Data(export, error) => self.data_error(&export, &error),
        }
    }

    /// An export's import or read failed.
    pub(crate) fn data_error(&self, export: &str, error: &DataError) -> ToolError {
        let why = format!("{export}: {}", data_why(error));
        match error {
            DataError::Limit { .. } => ToolError::failure(Failure::Limit, why),
            DataError::Cancelled { .. } => ToolError::failure(Failure::Timeout, why),
            DataError::Malformed { .. } => {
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
            _ => ToolError::internal(why, self.tool),
        }
    }

    /// A query refused: its field, the valid options, or the call that would work.
    pub(crate) fn query_error(&self, export: &str, error: QueryError) -> ToolError {
        match error {
            QueryError::NoTable { name, tables } => ToolError::refusal(
                Refusal::NotFound,
                format!("{export} has no table {name:?}"),
                self.names_or_retry(tables),
            )
            .at("table"),
            QueryError::NoColumn { table, column, columns } => ToolError::refusal(
                Refusal::NotFound,
                format!("no column {column:?} in table {table:?}"),
                self.names_or_retry(columns),
            )
            .at(self.field_naming(&column))
            .with_detail("column", Value::from(column)),
            QueryError::WrongOp { column, op, kind, ops } => ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{op} does not apply to column {column:?} ({kind})"),
                self.names_or_retry(ops.iter().map(|o| (*o).to_owned()).collect()),
            )
            .at("where")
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
            QueryError::Limit { .. } => ToolError::failure(Failure::Limit, error.to_string()),
            QueryError::Data(e) => self.data_error(export, &e),
        }
    }

    /// The argument that names `column`: a filter, a sort key, or `columns`.
    fn field_naming(&self, column: &str) -> &'static str {
        let names = |field: &str| {
            self.arguments
                .get(field)
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|i| i.as_str() == Some(column) || i.get("column").and_then(Value::as_str) == Some(column))
                })
        };
        ["where", "sort", "columns"]
            .into_iter()
            .find(|f| names(f))
            .unwrap_or("columns")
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

/// `T`'s call: its arguments taken as meant, `run` given them and the notes.
fn taken<T: ToolArgs>(
    call: &mut Call<'_>,
    arguments: Value,
    run: impl FnOnce(&T, &Call<'_>, &mut Vec<String>) -> Result<ToolResult<Value>, ToolError>,
) -> ToolResult<Value> {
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
    notes.append(&mut result.warnings);
    result.warnings = notes;
    result
}

impl DataSession {
    /// The data tools' definitions, in [`TOOLS`]' order.
    #[must_use]
    pub fn specs() -> Vec<ToolSpec> {
        vec![
            DataOpen::spec(),
            DataQuery::spec(),
            DataProfile::spec(),
            DataClose::spec(),
        ]
    }

    /// Runs the data tool `tool` with `arguments` (as the model wrote them) within
    /// `limits`, stopping at the next chunk once `cancel` is cancelled. Never fails: a
    /// refusal is the result's error.
    pub fn run(
        &self,
        tool: &str,
        arguments: Value,
        limits: &Limits,
        cancel: Option<&CancelToken>,
    ) -> ToolResult<Value> {
        let mut call = Call {
            session: self,
            tool,
            arguments: arguments.as_object().cloned().unwrap_or_default(),
            limits,
            cancel,
        };
        let mut result = match tool {
            "data_open" => taken::<DataOpen>(&mut call, arguments, open::data_open),
            "data_close" => taken::<DataClose>(&mut call, arguments, open::data_close),
            "data_query" => taken::<DataQuery>(&mut call, arguments, query::data_query),
            "data_profile" => taken::<DataProfile>(&mut call, arguments, query::data_profile),
            _ => ToolResult::failed(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{tool} is not a data tool"),
                call.names_or_retry(TOOLS.map(str::to_owned).to_vec()),
            )),
        };
        result.app.tool = tool.to_owned();
        result
    }
}

/// A finished call's result.
pub(crate) fn done(done: Done<Value>) -> Result<ToolResult<Value>, ToolError> {
    Ok(ToolResult::done(done))
}
