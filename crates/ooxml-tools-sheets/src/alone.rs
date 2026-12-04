//! Owns: a workbook tool's call that names no workbook ([`without_workbook`]): `xlsx_read`,
//! `xlsx_query` and `xlsx_derive` of a dataset (`d:...`), which need none, as 0.1 answered
//! them; any other is the host's to refuse.
//!
//! Must not: read a workbook.

use crate::args::{XlsxDerive, XlsxQuery, XlsxRead};
use crate::call::Asked;
use crate::read::{derive_alone, query_dataset, read_dataset};
use ooxml_sheets::address::DATASET_PREFIX;
use ooxml_tools::datasets::DatasetAccess;
use ooxml_tools::{Limits, ToolArgs, ToolResult};
use serde_json::{Map, Value};

/// The reply to `tool` called with `arguments` and no workbook, reading the session's
/// `datasets`: `None` for a call it does not answer (not a dataset's read, query or derive).
#[must_use]
pub fn without_workbook(
    tool: &str,
    arguments: &Map<String, Value>,
    datasets: Option<&dyn DatasetAccess>,
    limits: &Limits,
) -> Option<ToolResult<Value>> {
    let field = match tool {
        "xlsx_read" => "target",
        "xlsx_query" => "table",
        "xlsx_derive" => "from",
        _ => return None,
    };
    let named = arguments.get(field).and_then(Value::as_str)?;
    if !named.starts_with(DATASET_PREFIX) {
        return None;
    }
    let asked = Asked {
        tool,
        arguments,
        limits,
    };
    let Some(access) = datasets else {
        return Some(ToolResult::failed(crate::read::no_datasets(tool)));
    };
    let ran = match tool {
        "xlsx_read" => XlsxRead::accept(Value::Object(arguments.clone()), None)
            .and_then(|(args, _)| read_dataset(&args, asked, access)),
        "xlsx_derive" => XlsxDerive::accept(Value::Object(arguments.clone()), None)
            .and_then(|(args, _)| derive_alone(&args, asked, access)),
        _ => XlsxQuery::accept(Value::Object(arguments.clone()), None)
            .and_then(|(args, _)| query_dataset(&args, asked, access)),
    };
    Some(match ran {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    })
}
