//! Owns: `xlsx_record_values`'s definition (xlsx-agent 0.1.43's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, NumOrStr, ToolArgs};

/// One item of `xlsx_record_values`'s `RecordValuesValues`.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct RecordValuesValues {
    pub key: String,
    pub value: NumOrStr,
    /// Short reason.
    pub note: Option<String>,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordValuesType {
    Text,
    Number,
}

/// `xlsx_record_values`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_record_values",
    description = include_str!("record_values.md"),
    group = "xlsx_record"
)]
pub struct XlsxRecordValues {
    /// Document id.
    pub doc: String,
    /// Table (t:Products).
    pub table: String,
    /// Key column; matched exactly.
    pub key: String,
    /// Column judged.
    pub source: String,
    /// Values' column name.
    pub column: String,
    /// Dataset id.
    pub id: String,
    /// One per key.
    #[arg(min_items = 1)]
    pub values: Vec<RecordValuesValues>,
    /// number: values must be numbers.
    #[arg(rename = "type")]
    pub type_: Option<RecordValuesType>,
    /// Add to d:<id> instead of replacing it.
    pub add: Option<bool>,
}
