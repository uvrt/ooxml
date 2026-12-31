//! Owns: `xlsx_query`'s definition (xlsx-agent 0.1.43's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryOp {
    Eq,
    In,
    Gte,
    Lte,
    Contains,
    ContainsAny,
    WordsGt,
    Blank,
    NotBlank,
    IsTrue,
    IsFalse,
}

/// One item of `xlsx_query`'s `QueryWhere`.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct QueryWhere {
    pub column: String,
    pub op: QueryOp,
    pub value: Option<String>,
    /// For in, contains_any.
    pub values: Option<Vec<String>>,
    /// Text ignoring case and all white space.
    pub loose: Option<bool>,
}

/// One item of `xlsx_query`'s `QuerySort`.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct QuerySort {
    pub column: String,
    pub desc: Option<bool>,
}

/// `xlsx_query`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_query",
    description = include_str!("query.md")
)]
pub struct XlsxQuery {
    /// A table or region (t:Products, t:Stock!A1) or dataset (d:by_region).
    #[arg(datasets)]
    pub table: String,
    /// Document id; not needed for a dataset (d:).
    pub doc: Option<String>,
    /// Columns to give, by name. Default all.
    pub columns: Option<Vec<String>>,
    /// Filters, all met. value: text as is, no quotes; 12.5, true, dates ISO (2026-01-05), percent as the fraction. gte/lte: numbers, dates, times. contains: text, case ignored; eq/in match exactly; contains_any: any of values.
    #[arg(rename = "where")]
    pub where_: Option<Vec<QueryWhere>>,
    /// Sort keys, first decides first. Other types, then blanks, last.
    pub sort: Option<Vec<QuerySort>>,
    /// Rows per page. Default {rows_per_page}, at most 500.
    #[arg(minimum = 1, maximum = 500)]
    pub limit: Option<i64>,
    /// Characters per text. Default 2000.
    #[arg(minimum = 1, alias = "max_text_chars", alias = "text_length", alias = "max_chars")]
    pub text_chars: Option<i64>,
    /// next_cursor of the previous page, with the same call.
    pub cursor: Option<String>,
}
