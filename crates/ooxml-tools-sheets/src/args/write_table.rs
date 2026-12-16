//! Owns: `xlsx_write_table`'s definition (xlsx-agent 0.1.43's, byte-equal).
//!
//! Must not: hold a handler.

use super::table_rows::TableRows;
use ooxml_tools::typed::TypedField;
use ooxml_tools::ToolArgs;

/// One item of `xlsx_write_table`'s `WriteTableRows`.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct WriteTableRows {
    pub text: Option<String>,
    pub number: Option<f64>,
    pub bool: Option<bool>,
    pub date: Option<String>,
    pub formula: Option<String>,
    pub markdown: Option<String>,
    pub blank: Option<bool>,
}

/// `xlsx_write_table`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_write_table",
    description = include_str!("write_table.md"),
    group = "xlsx_edit",
    mutates,
    strict = false
)]
pub struct XlsxWriteTable {
    /// Document id.
    pub doc: String,
    /// Stock!B2, or t:<table> to append.
    pub at: String,
    /// Column names: the first row.
    pub headers: Option<Vec<String>>,
    /// Cells as in xlsx_set_cells; {} blank.
    pub rows: Option<TypedField<TableRows>>,
    /// d:<id>: a dataset's columns and rows instead.
    #[arg(rename = "from")]
    pub from_: Option<String>,
    /// Make an Excel table: filters, banding.
    pub table: Option<bool>,
    /// Table name.
    pub name: Option<String>,
    /// Table style; default the workbook's.
    pub style: Option<String>,
    /// Write over non-empty cells.
    pub overwrite: Option<bool>,
}
