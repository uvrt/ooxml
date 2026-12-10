//! Owns: a workbook tool's call that names no workbook ([`without_workbook`]): `xlsx_read`,
//! `xlsx_query` and `xlsx_derive` of a dataset (`d:...`), which need none, as 0.1 answered
//! them, and refused, as 0.1 refused it, where they name none; any other tool's call names
//! its workbook (the host's acceptance requires it).
//!
//! Must not: read a workbook.

use crate::args::{XlsxDerive, XlsxQuery, XlsxRead};
use crate::call::Asked;
use crate::read::{derive_alone, query_dataset, read_dataset};
use ooxml_sheets::address::DATASET_PREFIX;
use ooxml_tools::datasets::DatasetAccess;
use ooxml_tools::{Limits, Refusal, ToolArgs, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{Map, Value};

/// The reply to `tool` called with `arguments` and no workbook, reading the session's
/// `datasets`: a dataset's read, query or derive answered, the same tool naming no dataset
/// refused ([`no_workbook`]); `None` for another tool.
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
    if !arguments
        .get(field)
        .and_then(Value::as_str)
        .is_some_and(|named| named.starts_with(DATASET_PREFIX))
    {
        return Some(ToolResult::failed(no_workbook(tool, arguments)));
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

/// 0.1's refusal of a read, query or derive naming neither a workbook nor a dataset
/// (`workbook_of`: `invalid_arguments` at `doc`), its way out the same call with a workbook's
/// `doc` to fill.
fn no_workbook(tool: &str, arguments: &Map<String, Value>) -> ToolError {
    let mut with_doc = arguments.clone();
    with_doc.insert("doc".into(), Value::from("<doc>"));
    ToolError::refusal(
        Refusal::InvalidArguments,
        "doc names the workbook (only a dataset, d:, needs none)",
        WayOut::call(TryCall {
            tool: tool.to_owned(),
            arguments: with_doc,
            fill: vec!["doc".into()],
        }),
    )
    .at("doc")
}
