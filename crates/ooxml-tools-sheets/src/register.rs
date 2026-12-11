//! Owns: the workbook tools' registration ([`register`]), in the order xlsx-agent offers them,
//! each with its port's handler (a tool's options not ported yet are refused by its handler).
//!
//! Must not: hold a tool's logic.

use crate::args::{
    XlsxCompare, XlsxDerive, XlsxFormat, XlsxManageSheets, XlsxProfile, XlsxQuery, XlsxRead, XlsxRecordValues,
    XlsxRowsColumns, XlsxSetCells, XlsxTrace, XlsxValidateData, XlsxWriteTable,
};
use crate::call::Sheets;
use ooxml_tools::Registrar;
use ooxml_tools_shared::{Describe, FindText, SaveDocument, SetProperties};

/// Every workbook tool, in the order xlsx-agent offers them (the session's own --
/// `open_document`, `undo`, `batch`, `read_batch`... -- are the host's).
pub fn register(r: &mut impl Registrar<Sheets>) {
    r.read::<Describe>(crate::read::describe_workbook);
    r.read::<FindText>(crate::read::find_text);
    r.read::<SaveDocument>(crate::save::save_document);
    r.read::<XlsxRead>(crate::read::xlsx_read);
    r.read::<XlsxProfile>(crate::read::xlsx_profile);
    r.read::<XlsxQuery>(crate::read::xlsx_query);
    r.read::<XlsxDerive>(crate::read::xlsx_derive);
    r.read::<XlsxCompare>(crate::read::xlsx_compare);
    r.read::<XlsxValidateData>(crate::read::xlsx_validate_data);
    r.edit::<XlsxSetCells>(crate::edit::xlsx_set_cells);
    r.edit::<XlsxWriteTable>(crate::edit::xlsx_write_table);
    r.edit::<XlsxManageSheets>(crate::edit::xlsx_manage_sheets);
    r.edit::<XlsxRowsColumns>(crate::edit::xlsx_rows_columns);
    r.edit::<XlsxFormat>(crate::edit::xlsx_format);
    r.edit::<SetProperties>(crate::edit::set_properties);
    r.read::<XlsxTrace>(crate::read::xlsx_trace);
    r.read::<XlsxRecordValues>(crate::read::xlsx_record_values);
}
