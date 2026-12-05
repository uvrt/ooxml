//! Owns: a workbook's refusal as a tool error ([`source_error`]): each kind of
//! `ooxml_sheets::source::SourceError` given the code 0.1's `tool_error` gave it
//! (`REGION_CODES`, `NameNotFound`, a header's `reason`), a sheet that holds no cells refused
//! as 0.1's read tools refused it, and the refusal 0.1 did not have: saved values Excel would
//! not keep (`stale-saved-values-refused-2026-12-02`), whose way out is [`RESAVE`].
//!
//! Must not: word a refusal (the library's message is the message).

use ooxml_sheets::config::ConfigError;
use ooxml_sheets::source::{SourceError, SourceErrorKind};
use ooxml_tools::{Failure, Refusal, ToolError, WayOut};
use serde_json::Value;

/// Where a workbook's internal errors say they came from.
const WHERE: &str = "tools-sheets source";
/// The way out of a stale saved value.
pub const RESAVE: &str = "open and save the workbook in Excel, then try again";
/// The most options a refusal lists, as 0.1 cut them.
const OPTIONS: usize = 50;

/// A refused source or read as 0.1's `tool_error` made it; where 0.1 offered no options,
/// the way out is `describe`.
#[must_use]
pub fn source_error(error: SourceError) -> ToolError {
    source_error_or(error, || WayOut::one(Value::from("describe")))
}

/// [`source_error`], `none` the way out where 0.1 offered no options.
#[must_use]
pub fn source_error_or(error: SourceError, none: impl Fn() -> WayOut) -> ToolError {
    let options = || -> Vec<Value> {
        error
            .valid_options
            .iter()
            .take(OPTIONS)
            .map(|o| Value::from(o.as_str()))
            .collect()
    };
    let way_out = || WayOut::options(options()).unwrap_or_else(&none);
    match &error.kind {
        SourceErrorKind::NotFound { what } => ToolError::refusal(Refusal::NotFound, error.message.clone(), way_out())
            .with_detail("what", Value::from(*what)),
        SourceErrorKind::Region(code) => {
            let refused = match *code {
                "ambiguous_name" | "duplicate_key" => Some(Refusal::Ambiguous),
                "scoped_name" | "position_out_of_range" | "no_header" => Some(Refusal::NotFound),
                "not_rows" | "no_key_set" | "bad_name" | "headers_required" | "bad_headers" => {
                    Some(Refusal::InvalidArguments)
                }
                "too_many_cells" => None,
                _ => Some(Refusal::Refused),
            };
            let out = match refused {
                Some(refused) => ToolError::refusal(refused, error.message.clone(), way_out()),
                None => ToolError::failure(Failure::Limit, error.message.clone()),
            }
            .with_detail("code", Value::from(*code));
            match error.reason {
                Some(reason) => out.with_detail("reason", Value::from(reason)),
                None => out,
            }
        }
        SourceErrorKind::Stale { cache, cells, count } => ToolError::refusal(
            Refusal::Refused,
            error.message.clone(),
            WayOut::one(Value::from(RESAVE)),
        )
        .with_detail("code", Value::from("stale_saved_values"))
        .with_detail("cache", Value::from(cache.as_str()))
        .with_detail("reason", Value::from(stale_reason(*cache)))
        .with_detail("cells", Value::from(cells.clone()))
        .with_detail("count", Value::from(*count)),
        SourceErrorKind::NoCells => ToolError::refusal(Refusal::Refused, error.message.clone(), way_out()),
        SourceErrorKind::Unreadable => ToolError::internal(error.message.clone(), WHERE),
    }
}

/// Why a cache is not trusted, as a refusal's `details` names it.
fn stale_reason(cache: ooxml_sheets::book::Cache) -> &'static str {
    match cache {
        ooxml_sheets::book::Cache::Stale(reason) => reason.as_str(),
        other => other.as_str(),
    }
}

/// A declaration or write policy refused, as 0.1's `tool_error` made it: `refused`,
/// with its code and path as details. Its way out is the configuration's options, or its
/// path, which the application fixes (rule 2: a refusal always carries one).
pub fn config_refused(error: &ConfigError) -> ToolError {
    let options: Vec<Value> = error.valid_options.iter().map(|o| Value::from(o.as_str())).collect();
    let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from(error.path.as_str())));
    ToolError::refusal(Refusal::Refused, error.message.clone(), way_out)
        .with_detail("code", Value::from(error.code.as_str()))
        .with_detail("path", Value::from(error.path.as_str()))
}
