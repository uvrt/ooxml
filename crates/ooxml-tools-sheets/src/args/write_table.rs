//! Owns: `xlsx_write_table`'s definition (xlsx-agent 0.1.43's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::schema::Schema;
use ooxml_tools::serde_json::Value;
use ooxml_tools::{ArgError, ArgPath, ArgType, ToolArgs};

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

/// `rows`: rows of [`WriteTableRows`] as the definition gives them. The handler reads the
/// cells straight from the call's arguments (one pass, no struct made per cell), so nothing
/// is read here but that they are given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rows;

impl ArgType for Rows {
    fn schema() -> Schema {
        <Vec<Vec<WriteTableRows>>>::schema()
    }

    fn definition_problems() -> Vec<String> {
        <Vec<Vec<WriteTableRows>>>::definition_problems()
    }

    fn from_arg_at(value: &Value, at: ArgPath<'_>) -> Result<Self, ArgError> {
        value
            .as_array()
            .map(|_| Rows)
            .ok_or_else(|| ArgError::new(at, "an array"))
    }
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
    pub rows: Option<Rows>,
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
