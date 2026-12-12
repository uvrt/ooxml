//! Owns: the workbook tools' registration ([`register`]), in the order xlsx-agent offers them,
//! each with its port's handler (a tool's options not ported yet are refused by its handler),
//! its refusals' codes checked against its documented list in a debug build ([`crate::codes`]).
//!
//! Must not: hold a tool's logic.

use crate::args::{
    XlsxCompare, XlsxDerive, XlsxFormat, XlsxManageSheets, XlsxProfile, XlsxQuery, XlsxRead, XlsxRecordValues,
    XlsxRowsColumns, XlsxSetCells, XlsxTrace, XlsxValidateData, XlsxWriteTable,
};
use crate::call::{BookCall, Sheets};
use ooxml_base::Cancel;
use ooxml_tools::{Done, Outcome, Registrar, ToolError, ToolResult};
use serde_json::Value;
use ooxml_tools_shared::{Describe, FindText, SaveDocument, SetProperties};

/// `$run`, a reading tool's handler, its refusals' `details.code` checked against the tool's
/// documented list ([`crate::codes`]) in a debug build.
macro_rules! read {
    ($args:ty, $run:path) => {{
        fn run(
            args: &$args,
            call: &BookCall<'_>,
            cancel: &dyn Cancel,
        ) -> Result<Done<Value>, ToolError> {
            let out = $run(args, call, cancel);
            if let Err(error) = &out {
                crate::codes::check(call.tool, error);
            }
            out
        }
        run
    }};
}

/// `$run`, an editing tool's handler, checked as [`read!`] checks a reading one.
macro_rules! edit {
    ($args:ty, $run:path) => {{
        fn run(args: &$args, call: &BookCall<'_>) -> ToolResult<Value> {
            let out = $run(args, call);
            if let Outcome::Failed(error) = &out.outcome {
                crate::codes::check(call.tool, error);
            }
            out
        }
        run
    }};
}

/// Every workbook tool, in the order xlsx-agent offers them (the session's own --
/// `open_document`, `undo`, `batch`, `read_batch`... -- are the host's).
pub fn register(r: &mut impl Registrar<Sheets>) {
    r.read::<Describe>(read!(Describe, crate::read::describe_workbook));
    r.read::<FindText>(read!(FindText, crate::read::find_text));
    r.read::<SaveDocument>(read!(SaveDocument, crate::save::save_document));
    r.read::<XlsxRead>(read!(XlsxRead, crate::read::xlsx_read));
    r.read::<XlsxProfile>(read!(XlsxProfile, crate::read::xlsx_profile));
    r.read::<XlsxQuery>(read!(XlsxQuery, crate::read::xlsx_query));
    r.read::<XlsxDerive>(read!(XlsxDerive, crate::read::xlsx_derive));
    r.read::<XlsxCompare>(read!(XlsxCompare, crate::read::xlsx_compare));
    r.read::<XlsxValidateData>(read!(XlsxValidateData, crate::read::xlsx_validate_data));
    r.edit::<XlsxSetCells>(edit!(XlsxSetCells, crate::edit::xlsx_set_cells));
    r.edit::<XlsxWriteTable>(edit!(XlsxWriteTable, crate::edit::xlsx_write_table));
    r.edit::<XlsxManageSheets>(edit!(XlsxManageSheets, crate::edit::xlsx_manage_sheets));
    r.edit::<XlsxRowsColumns>(edit!(XlsxRowsColumns, crate::edit::xlsx_rows_columns));
    r.edit::<XlsxFormat>(edit!(XlsxFormat, crate::edit::xlsx_format));
    r.edit::<SetProperties>(edit!(SetProperties, crate::edit::set_properties));
    r.read::<XlsxTrace>(read!(XlsxTrace, crate::read::xlsx_trace));
    r.read::<XlsxRecordValues>(read!(XlsxRecordValues, crate::read::xlsx_record_values));
}
