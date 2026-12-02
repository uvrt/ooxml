//! Owns: `xlsx_validate_data`'s definition (xlsx-agent 0.1.43's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidateDataType {
    Number,
    Percent,
    Date,
    Time,
    Datetime,
    Text,
    Bool,
    Error,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidateDataCase {
    Exact,
    Ignore,
}

/// A column to check, by its header.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct ValidateDataColumns {
    pub name: String,
    #[arg(rename = "type")]
    pub type_: Option<ValidateDataType>,
    /// No blanks.
    pub required: Option<bool>,
    pub unique: Option<bool>,
    /// As filter values; needs type.
    pub min: Option<String>,
    pub max: Option<String>,
    /// Values are min (or 0) plus whole steps: 0.5 for halves.
    pub step: Option<f64>,
    /// Allowed values.
    #[arg(rename = "enum")]
    pub enum_: Option<Vec<String>>,
    /// Text in enum or list. Default exact.
    pub case: Option<ValidateDataCase>,
    /// Allowed: the column's own drop-down list.
    pub validation_list: Option<bool>,
    /// Regex text must fully match.
    pub pattern: Option<String>,
}

/// A table or region to check.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct ValidateDataTables {
    /// t:Products; or declare one: range, name, header_rows, headers.
    pub table: Option<String>,
    pub range: Option<String>,
    pub name: Option<String>,
    #[arg(minimum = 0)]
    pub header_rows: Option<i64>,
    pub headers: Option<Vec<String>>,
    /// Key columns: unique together, never blank.
    pub key: Option<Vec<String>>,
    #[arg(items_describe = "A column to check, by its header.")]
    pub columns: Option<Vec<ValidateDataColumns>>,
}

/// What the workbook must hold.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct ValidateDataSchema {
    /// Required sheets.
    pub sheets: Option<Vec<String>>,
    #[arg(items_describe = "A table or region to check.")]
    pub tables: Option<Vec<ValidateDataTables>>,
}

/// `xlsx_validate_data`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_validate_data",
    description = include_str!("validate_data.md")
)]
pub struct XlsxValidateData {
    /// Document id.
    pub doc: String,
    /// What the workbook must hold.
    pub schema: ValidateDataSchema,
    /// next_cursor of the previous page, with the same call.
    pub cursor: Option<String>,
}
