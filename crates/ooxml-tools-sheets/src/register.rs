//! Owns: the workbook tools' registration ([`register`]), in the order xlsx-agent offers them,
//! each with the handler it has today: its port (`xlsx_read`), or the refusal of a tool not
//! ported yet ([`crate::not_supported`]). A port replaces a tool's handler here.
//!
//! Must not: hold a tool's logic.

use crate::args::{
    XlsxCompare, XlsxDerive, XlsxFormat, XlsxManageSheets, XlsxProfile, XlsxQuery, XlsxRead, XlsxRecordValues,
    XlsxSetCells, XlsxTrace, XlsxValidateData, XlsxWriteTable,
};
use crate::call::{not_supported, BookCall, Sheets};
use ooxml_base::Cancel;
use ooxml_tools::{Done, Registrar, ToolError, ToolResult};
use ooxml_tools_shared::{Describe, FindText, SaveDocument};
use serde_json::Value;

/// A reading tool not ported yet: refused, nothing read.
fn waiting_read<T>(_: &T, call: &BookCall<'_>, _: &dyn Cancel) -> Result<Done<Value>, ToolError> {
    Err(not_supported(call))
}

/// An editing tool not ported yet: refused, nothing changed.
fn waiting_edit<T>(_: &T, call: &BookCall<'_>) -> ToolResult<Value> {
    ToolResult::failed(not_supported(call))
}

/// Every workbook tool, in the order xlsx-agent offers them (the session's own --
/// `open_document`, `undo`, `batch`, `read_batch`... -- are the host's).
pub fn register(r: &mut impl Registrar<Sheets>) {
    r.read::<Describe>(crate::read::describe_workbook);
    r.read::<FindText>(crate::read::find_text);
    r.read::<SaveDocument>(waiting_read);
    r.read::<XlsxRead>(crate::read::xlsx_read);
    r.read::<XlsxProfile>(crate::read::xlsx_profile);
    r.read::<XlsxQuery>(crate::read::xlsx_query);
    r.read::<XlsxDerive>(crate::read::xlsx_derive);
    r.read::<XlsxCompare>(crate::read::xlsx_compare);
    r.read::<XlsxValidateData>(crate::read::xlsx_validate_data);
    r.edit::<XlsxSetCells>(crate::edit::xlsx_set_cells);
    r.edit::<XlsxWriteTable>(waiting_edit);
    r.edit::<XlsxManageSheets>(waiting_edit);
    r.edit::<XlsxFormat>(waiting_edit);
    r.read::<XlsxTrace>(crate::read::xlsx_trace);
    r.read::<XlsxRecordValues>(crate::read::xlsx_record_values);
}
