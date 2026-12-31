//! Owns: `xlsx_derive`'s definition (xlsx-agent 0.1.43's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeriveOp {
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

/// One item of `xlsx_derive`'s `DeriveWhere`.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DeriveWhere {
    pub column: String,
    pub op: DeriveOp,
    pub value: Option<String>,
    /// For in, contains_any.
    pub values: Option<Vec<String>>,
    /// Text ignoring case and all white space.
    pub loose: Option<bool>,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeriveFn {
    Count,
    Sum,
    Mean,
    Median,
    Min,
    Max,
    First,
    Last,
    Share,
    Distinct,
}

/// One item of `xlsx_derive`'s `DeriveMeasures`.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DeriveMeasures {
    #[arg(rename = "fn")]
    pub fn_: DeriveFn,
    /// None: count or share of rows.
    pub column: Option<String>,
    /// Its column's name.
    #[arg(rename = "as")]
    pub as_: Option<String>,
}

/// Group by ranges of a number or date column: [a, b), the last [a, b].
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DeriveBins {
    pub column: String,
    /// Increasing, written as filter values.
    pub edges: Vec<String>,
    #[arg(rename = "as")]
    pub as_: Option<String>,
}

/// One item of `xlsx_derive`'s `DeriveSort`.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DeriveSort {
    pub column: String,
    pub desc: Option<bool>,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeriveCoerce {
    NumberAsText,
    DateAsText,
}

/// First, add another table's columns to each row of the outer from, by key, e.g. {from: "t:Issues", on: ["Ref", "Items"], columns: ["Issue"]}. Every row kept (blank if unmatched); several matches: each added cell a list.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DeriveJoin {
    /// The table (t:) or dataset (d:) to join.
    #[arg(rename = "from")]
    pub from_: String,
    /// Two names: [key column of the outer from (the rows joined to), key column of this join's table]. A list cell (a split column) matches by any of its items.
    pub on: Vec<String>,
    /// This join's table's columns to add. Default: all but its key.
    pub columns: Option<Vec<String>>,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeriveFillCoerce {
    Number,
    Date,
}

/// One item of `xlsx_derive`'s `DeriveFill`.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DeriveFill {
    pub column: String,
    #[arg(rename = "from")]
    pub from_: String,
    pub coerce: Option<DeriveFillCoerce>,
}

/// After fill: a row per part of column's text, other cells repeated.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DeriveSplit {
    pub column: String,
    /// Default: line breaks.
    pub by: Option<String>,
}

/// `xlsx_derive`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_derive",
    description = include_str!("derive.md")
)]
pub struct XlsxDerive {
    /// Table or region (t:Products), or dataset (d:by_region).
    #[arg(rename = "from", datasets)]
    pub from_: String,
    /// Dataset id: by_region (letters, digits, _ . -).
    pub id: String,
    /// Document id; not needed for a dataset (d:).
    pub doc: Option<String>,
    /// Filters, all met. value: text as is, no quotes; 12.5, true, dates ISO (2026-01-05), percent as the fraction. gte/lte: numbers, dates, times. contains: text, case ignored; eq/in match exactly; contains_any: any of values.
    #[arg(rename = "where")]
    pub where_: Option<Vec<DeriveWhere>>,
    /// Columns to group by.
    pub group_by: Option<Vec<String>>,
    /// Default: count of rows.
    pub measures: Option<Vec<DeriveMeasures>>,
    /// Group by ranges of a number or date column: [a, b), the last [a, b].
    pub bins: Option<DeriveBins>,
    /// A column whose values become columns.
    pub pivot: Option<String>,
    /// The pivot's columns, in this order, written as filter values ("" for the blank cells); a value without rows still gets its column (count 0, other measures blank). Rows of a value not listed are left out and named in pivot_unlisted.
    pub pivot_values: Option<Vec<String>>,
    /// By output column (group_by, a measure's as), not input; first decides first. Blanks last.
    pub sort: Option<Vec<DeriveSort>>,
    /// Keep the first rows after sorting.
    #[arg(minimum = 1, maximum = 1000)]
    pub top: Option<i64>,
    /// Decimals, half away from zero; reported values only.
    #[arg(minimum = -15, maximum = 15)]
    pub round: Option<i64>,
    /// Opt in: read numbers or dates stored as text.
    pub coerce: Option<Vec<DeriveCoerce>>,
    /// First, add another table's columns to each row of the outer from, by key, e.g. {from: "t:Issues", on: ["Ref", "Items"], columns: ["Issue"]}. Every row kept (blank if unmatched); several matches: each added cell a list.
    pub join: Option<DeriveJoin>,
    /// After join: each blank of column takes the same row's value of the fill's from column, e.g. {column: "Limit", from: "Default"}. Sources kept, marked filled.
    pub fill: Option<Vec<DeriveFill>>,
    /// After fill: a row per part of column's text, other cells repeated.
    pub split: Option<DeriveSplit>,
}
