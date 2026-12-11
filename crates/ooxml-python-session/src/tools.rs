//! Owns: `ooxml_core.tool_specs`, the registry's export for a document kind as a session
//! made now would serve it: the tools' definitions; and
//! `ooxml_core.new_document`, a new blank document's bytes, which the host opens; and
//! `ooxml_core.check_workbook_settings`, the application's workbook configuration checked
//! for its form.
//!
//! Must not: dispatch a call.

use crate::errors::kind_of;
use ooxml_session::DocKind;
use ooxml_tools::compact;
use ooxml_tools_word::new_document::Blank;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use serde_json::Value;

/// The tools' definitions for `kind` as JSON text (a list of `ToolSpec` exports): what a
/// session made now would serve (`data`: the data tools, which serve no document); with the application's asset catalogue where `assets`
/// (`word_drawings`' `asset`, and `word_find_asset` last).
#[pyfunction]
#[pyo3(signature = (kind, *, assets = false))]
pub fn tool_specs(py: Python<'_>, kind: &str, assets: bool) -> PyResult<String> {
    if kind == "data" {
        let exports: Vec<Value> = ooxml_tools_data::DataSession::specs()
            .iter()
            .map(|spec| spec.export(None))
            .collect();
        return Ok(compact(&Value::Array(exports)));
    }
    let kind = kind_of(kind)?;
    Ok(py.detach(|| {
        let exports = match kind {
            DocKind::Pptx => ooxml_session_slides::exports(assets),
            DocKind::Xlsx => ooxml_session_sheets::exports(),
            DocKind::Docx => ooxml_session_word::exports(kind, assets),
        };
        compact(&Value::Array(exports))
    }))
}

/// A new blank document's package (`ooxml_tools_word::new_document::Blank`), as bytes:
/// `page`, its size (A4, Letter, Legal, A5, A3) and whether it is landscape; the text
/// `language`; `separators`, the regional settings' decimal symbol and list separator;
/// `properties`, the title and author (`None`: none) and when it was made (W3CDTF,
/// `2026-11-21T09:00:00Z`).
///
/// # Errors
/// `ValueError` for a page size not named.
#[pyfunction]
#[pyo3(signature = (*, page, language, separators, properties))]
pub fn new_document<'py>(
    py: Python<'py>,
    page: (String, bool),
    language: String,
    separators: (String, String),
    properties: (Option<String>, Option<String>, String),
) -> PyResult<Bound<'py, PyBytes>> {
    let (title, author, created) = properties;
    let blank = Blank {
        page: page.0,
        landscape: page.1,
        language,
        separators,
        title,
        author,
        created,
    };
    let bytes = py.detach(|| blank.bytes()).map_err(PyValueError::new_err)?;
    Ok(PyBytes::new(py, &bytes))
}

/// The application's workbook settings (JSON text) checked for their form: the format's
/// (`grouping`, `local_dates`, `tables`), or with `session` a session's (`tables`,
/// `policies`).
///
/// # Errors
/// `ValueError`, its arguments the message, code, path and valid options.
#[pyfunction]
#[pyo3(signature = (settings, *, session = false))]
pub fn check_workbook_settings(settings: &str, session: bool) -> PyResult<()> {
    let value: Value =
        serde_json::from_str(settings).map_err(|e| PyValueError::new_err(format!("settings: not JSON ({e})")))?;
    let checked = if session {
        ooxml_tools_sheets::config::session_config(&value).map(|_| ())
    } else {
        ooxml_tools_sheets::config::format_config(&value).map(|_| ())
    };
    checked.map_err(|e| crate::host::config_error(&e))
}
