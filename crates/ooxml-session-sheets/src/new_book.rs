//! Owns: `new_document` of a workbook as xlsx-agent 0.1's handler makes one: a blank workbook
//! with the title, author and date asked, or a template blob's content saved as a workbook
//! (its properties the template's: a title or author given is ignored, with a warning,
//! `xlsx-template-ignores-properties-2026-12-09`); a size refused, a workbook having none;
//! and the reply 0.1 gives of the workbook made (its sheets).
//!
//! Must not: write a part (`ooxml_sheets::write::blank`), or open the workbook in the session
//! (the host does).

use ooxml_session::{NewDocument, OpenEnv};
use ooxml_sheets::write::blank::{blank, from_template};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use serde_json::{Map, Value};
use std::sync::Arc;

const WHERE: &str = "session-sheets:new_document";

/// The bytes of the workbook `made` asks for.
///
/// # Errors
/// `invalid_arguments` at `size` for a size (a workbook has none; the way out is the call
/// without it), at `template_blob` for a template that is no workbook; an internal error
/// where the workbook cannot be written.
pub fn new_book(made: &NewDocument<'_>, env: &OpenEnv<'_>) -> Result<Vec<u8>, ToolError> {
    if made.size.is_some_and(|size| !size.is_empty()) {
        let mut retry: TryCall = made.retry.clone();
        retry.arguments.remove("size");
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "a workbook has no page or slide size: leave size out",
            WayOut::call(retry),
        )
        .at("size"));
    }
    let Some(template) = made.template else {
        return blank(made.title, made.author, made.created).map_err(|e| ToolError::internal(e.to_string(), WHERE));
    };
    from_template(Arc::from(template), &env.context.limits).map_err(|error| {
        ToolError::refusal(
            Refusal::InvalidArguments,
            format!("the template is not a workbook: {error}"),
            WayOut::call(made.retry.clone()),
        )
        .at("template_blob")
    })
}

/// What `new_document` warns of in `made`: a title or author given with a template, which
/// the workbook made does not take (it keeps the template's properties; decision
/// `xlsx-template-ignores-properties-2026-12-09`).
#[must_use]
pub fn warnings(made: &NewDocument<'_>) -> Vec<String> {
    if made.template.is_none() {
        return Vec::new();
    }
    let given: Vec<&str> = [("title", made.title), ("author", made.author)]
        .into_iter()
        .filter(|(_, value)| value.is_some_and(|v| !v.is_empty()))
        .map(|(name, _)| name)
        .collect();
    if given.is_empty() {
        return Vec::new();
    }
    vec![format!(
        "{} ignored: a workbook made from a template keeps the template's properties",
        given.join(" and ")
    )]
}

/// What 0.1 replies of the workbook made: `Made <name> as <id>`, the host's description of
/// it (`described`) and its sheets by name (`sheets`).
#[must_use]
pub fn made_reply(described: &Map<String, Value>, id: &str, sheets: Vec<String>) -> (String, Map<String, Value>) {
    let name = described.get("name").and_then(Value::as_str).unwrap_or_default();
    let mut data = described.clone();
    data.insert("sheets".into(), Value::from(sheets));
    (format!("Made {name} as {id}"), data)
}
