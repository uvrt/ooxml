//! Owns: the host's `data` family (data toolset step 5, PR 4): a session's exports
//! ([`ooxml_tools_data::DataSession`], made on first use from the host's data settings and
//! the session's user locale), the files the application registers by name
//! ([`HostSession::register_data`]), a data tool's call run on them with the host's reply
//! limits and the session's cancel bridged to the import's ([`CancelToken::linked`]), a
//! call's `id` keeping its answer among the session's datasets,
//! `describe`'s listing of them (`exports`), and the refusal of a data tool on a host with
//! no data directory, naming the setting.
//!
//! Must not: take a path, a directory or a locale from a tool's arguments; name a host path
//! in a reply; or hold the stores' lock while an export is read.

use crate::pipeline::At;
use crate::session::HostSession;
use ooxml_data::CancelToken;
use ooxml_numfmt::Locale;
use ooxml_session::blobs::BlobLimits;
use ooxml_session::datasets::CallDatasets;
use ooxml_tools::{Given, GivenCall, Refusal, ToolError, ToolResult};
use ooxml_tools_data::{DataSession, ExportBrief, RegisterOptions};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

/// At most this many exports listed in `describe` (rule 4): `more_exports` counts the rest.
const LISTED: usize = 50;

/// The host setting the data tools need.
const SETTING: &str = "data_dir";

/// A session's data exports: its user locale (the application's, given explicitly; never a
/// default) and its [`DataSession`] once made.
#[derive(Default)]
pub(crate) struct SessionData {
    locale: Option<Locale>,
    made: Mutex<Option<Arc<DataSession>>>,
}

impl SessionData {
    /// Its data session let go ([`HostSession::shutdown`]); a later data call makes a new one.
    pub(crate) fn shut(&self) {
        let made = self.made.lock().unwrap_or_else(PoisonError::into_inner).take();
        drop(made);
    }
}

impl HostSession {
    /// The session's user locale for its data exports: it settles a column that reads both
    /// ways and that nothing in the export settles (`ooxml_data::Import::user_locale`).
    /// `None` (the default): no locale decides; a default locale never counts. Set before the
    /// session's first data call.
    #[must_use]
    pub fn with_data_locale(mut self, locale: Option<Locale>) -> HostSession {
        self.data.locale = locale;
        self
    }

    /// Register the file at `path` (a CSV, TSV, JSON or NDJSON export, or a zip of them)
    /// under `name`, which the data tools name it by, read as `options` say: its own user
    /// locale (the session's stays the documents'), and its key (the SHA-256 the application
    /// holds for the file, trusted: a store built from it before opens without reading the
    /// file, [`RegisterOptions::key`]). The model never sees `path`. A name registered again
    /// names the new file, and closes its open exports.
    ///
    /// # Errors
    /// The host has no data directory (the message names `data_dir`); the name is not one
    /// (empty, past 200 characters, or holding `/`); without a key, the file cannot be read;
    /// the data directory cannot be made.
    pub fn register_data(&self, name: &str, path: impl Into<PathBuf>, options: RegisterOptions) -> Result<(), String> {
        self.data_session()?.register(name, path, options)
    }

    /// The session's exports, made on first use.
    fn data_session(&self) -> Result<Arc<DataSession>, String> {
        let (Some(settings), Some(chunks)) = (&self.host.settings.data, &self.host.chunks) else {
            return Err(format!(
                "the data tools need the host's {SETTING} setting (Toolbox(data_dir=...)): none is set"
            ));
        };
        let mut made = self.data.made.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = made.as_ref() {
            return Ok(Arc::clone(found));
        }
        let mut settings = settings.clone();
        settings.limits.max_field_bytes = self.host.settings.max_field_bytes;
        // An export is streamed, never held whole, so a zip of them has the data tools' own,
        // wider limits until the application sets one: then its value holds, higher or lower.
        let (set, unset) = (self.host.settings.blobs, BlobLimits::default());
        if set.max_uncompressed_bytes != unset.max_uncompressed_bytes {
            settings.zip.max_entry_size = set.max_uncompressed_bytes;
            settings.zip.max_total_size = set.max_uncompressed_bytes;
        }
        if set.max_compression_ratio != unset.max_compression_ratio {
            settings.zip.max_ratio = set.max_compression_ratio;
        }
        if settings.user_locale.is_none() {
            settings.user_locale.clone_from(&self.data.locale);
        }
        // (the directory is the application's: its error names no path)
        let session = DataSession::new(settings, Arc::clone(chunks))
            .map_err(|_| format!("the host's {SETTING} cannot be used as the data tools' cache"))?;
        let session = Arc::new(session);
        *made = Some(Arc::clone(&session));
        Ok(session)
    }

    /// A call of the data tool `tool` with `arguments` as the model wrote them, holding
    /// `roles`: run on the session's exports within the host's reply limits, stopped at the
    /// import's next check once the session is cancelled, its refusals naming only the tools
    /// the session offers ([`HostSession::offered`]). A call that gives an `id` keeps its
    /// answer as one of the session's datasets (defined at `at`, the session clock's time
    /// unless given), kept only when it succeeds; one that names a dataset (`d:...`, where an
    /// export goes) reads it, for its refusal's way out.
    pub(crate) fn run_data(
        &self,
        tool: &str,
        arguments: Value,
        at: At<'_>,
        roles: ooxml_tools::roles::RoleSet,
    ) -> ToolResult {
        let retry = Arc::new(Given::new(tool, &arguments));
        let session = match self.data_session() {
            Ok(session) => session,
            Err(message) => return ToolResult::failed(refused(message, &retry)),
        };
        let cancel = Arc::clone(&self.session.context().cancel);
        let token = CancelToken::linked(Arc::new(move || cancel.is_cancelled()));
        let limits = &self.host.settings.limits;
        let offered = self.offered(roles);
        let keeps = arguments
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.is_empty());
        let names_dataset = arguments.as_object().is_some_and(|args| {
            args.values().any(|v| {
                v.as_str()
                    .is_some_and(|s| s.starts_with(ooxml_tools::datasets::DATASET_PREFIX))
            })
        });
        if !keeps && !names_dataset {
            return session.run_keeping(tool, arguments, limits, Some(&token), None, Some(&offered));
        }
        let mut datasets = CallDatasets::new();
        let mut context = self.context(None, at);
        let access = self.hand_datasets(&mut datasets, None, &mut context, &retry);
        let mut result = session.run_keeping(
            tool,
            arguments,
            limits,
            Some(&token),
            Some(access.as_ref()),
            Some(&offered),
        );
        Self::datasets_back(access, &mut context, &mut datasets);
        if !result.is_error() {
            match self.finish_datasets(datasets) {
                Ok(mut stale) => result.warnings.append(&mut stale),
                Err(error) => return ToolResult::failed(error),
            }
        }
        result
    }

    /// `describe`'s `exports`: what the session's exports are (only once one is
    /// registered), at most [`LISTED`], `more_exports` the rest; and how many there are.
    pub(crate) fn exports_brief(&self) -> (Map<String, Value>, usize) {
        let made = self.data.made.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let Some(session) = made else {
            return (Map::new(), 0);
        };
        let exports = session.exports();
        if exports.is_empty() {
            return (Map::new(), 0);
        }
        (listing(&exports), exports.len())
    }
}

/// The exports as `describe` lists them: `exports` (each `{export, kind, tables?: [{table,
/// rows}]}`) and, past [`LISTED`], `more_exports`.
fn listing(exports: &[ExportBrief]) -> Map<String, Value> {
    let listed: Vec<Value> = exports
        .iter()
        .take(LISTED)
        .map(|e| {
            let mut out = Map::new();
            out.insert("export".into(), Value::from(e.export.as_str()));
            out.insert("kind".into(), Value::from(e.kind.as_str()));
            if let Some(tables) = &e.tables {
                let tables: Vec<Value> = tables
                    .iter()
                    .map(|(t, rows)| json!({"table": t, "rows": rows}))
                    .collect();
                out.insert("tables".into(), Value::Array(tables));
            }
            Value::Object(out)
        })
        .collect();
    let mut out = Map::new();
    out.insert("exports".into(), Value::Array(listed));
    if exports.len() > LISTED {
        out.insert("more_exports".into(), Value::from(exports.len() - LISTED));
    }
    out
}

/// The refusal of a data tool on a host with no data directory: `refused`, naming the
/// setting.
fn refused(message: String, retry: &dyn GivenCall) -> ToolError {
    ToolError::refusal(
        Refusal::Refused,
        format!("{message}; the application sets it, the model cannot: tell the user the data tools are off"),
        retry.way_out(),
    )
    .with_detail("setting", Value::from(SETTING))
}

/// The refusal of a call of `name` that is a data tool where the host offers none (no data
/// directory); `None` for any other name.
pub(crate) fn data_unset(name: &str, retry: &dyn GivenCall) -> Option<ToolError> {
    let bare = name.rsplit_once('.').map_or(name, |(_, b)| b);
    ooxml_tools_data::TOOLS.contains(&bare).then(|| {
        refused(
            format!(
                "{bare} is a data tool, which needs the host's {SETTING} setting (Toolbox(data_dir=...)): none is set"
            ),
            retry,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_listing_is_cut_at_fifty_and_says_the_rest() {
        let exports: Vec<ExportBrief> = (0..53)
            .map(|i| ExportBrief {
                export: format!("e{i}.csv"),
                kind: "csv".to_owned(),
                tables: (i == 0).then(|| vec![("root".to_owned(), 3)]),
            })
            .collect();
        let out = listing(&exports);
        assert_eq!(out["exports"].as_array().map(Vec::len), Some(50));
        assert_eq!(out["more_exports"], json!(3));
        assert_eq!(
            out["exports"][0],
            json!({"export": "e0.csv", "kind": "csv", "tables": [{"table": "root", "rows": 3}]})
        );
        assert_eq!(out["exports"][1], json!({"export": "e1.csv", "kind": "csv"}));
    }
}
