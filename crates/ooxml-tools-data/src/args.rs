//! Owns: the data tools' definitions -- their arguments, described beside each field, and
//! the tools' descriptions (the `.md` files beside this one).
//!
//! The query words are `xlsx_query`'s where the meaning is the same (`where`, `sort`,
//! `columns`, `limit`, `cursor`, the operators), plus `regex`. Column types are the
//! store's (`int`, `float`, `date`, `timestamp`, `time`, `text`, `bool`): a vocabulary of
//! their own, not a dataset's type labels (`ooxml_tools::datasets::TYPE_LABELS`).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, NumOrStr, ToolArgs};

/// A filter's operator.
#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataOp {
    Eq,
    In,
    Gte,
    Lte,
    Contains,
    ContainsAny,
    Regex,
    Blank,
    NotBlank,
    IsTrue,
    IsFalse,
}

/// One filter of `data_query`.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DataWhere {
    /// Column name.
    pub column: String,
    /// Operator.
    #[arg(
        value_alias("=", "eq"),
        value_alias("==", "eq"),
        value_alias(">=", "gte"),
        value_alias("<=", "lte")
    )]
    pub op: DataOp,
    /// Value.
    pub value: Option<NumOrStr>,
    /// For in, contains_any.
    pub values: Option<Vec<NumOrStr>>,
    /// Ignore case and white space.
    pub loose: Option<bool>,
}

/// One sort key of `data_query`.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DataSort {
    /// Column name.
    pub column: String,
    /// Greatest first.
    pub desc: Option<bool>,
}

/// A decimal mark.
#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataDecimal {
    #[arg(rename = ".")]
    Point,
    #[arg(rename = ",")]
    Comma,
}

/// An order of day and month.
#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataDateOrder {
    Dmy,
    Mdy,
}

/// A type a column is read as.
#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataType {
    Text,
    Bool,
    Int,
    Float,
    Date,
    Timestamp,
    EpochSeconds,
    EpochMillis,
    Time,
}

/// One column of `data_open`'s `read`.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DataRead {
    /// Column name.
    pub column: String,
    /// Its table. Default root.
    pub table: Option<String>,
    /// Read as this type.
    #[arg(rename = "as")]
    pub as_: Option<DataType>,
    /// Its decimal mark.
    pub decimal: Option<DataDecimal>,
    /// Its date order.
    pub date_order: Option<DataDateOrder>,
    /// First year of two-digit years (1950).
    pub two_digit_years_from: Option<i64>,
}

/// `data_open`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(name = "data_open", description = include_str!("data_open.md"))]
pub struct DataOpen {
    /// A registered export or zip, or a zip's member (q3.zip/orders.csv).
    pub export: String,
    /// CSV/TSV: the first row names the columns. Default true.
    pub header: Option<bool>,
    /// Decimal mark of all columns.
    pub decimal: Option<DataDecimal>,
    /// Date order of all columns.
    pub date_order: Option<DataDateOrder>,
    /// Columns read otherwise than detected.
    #[arg(single_as_list)]
    pub read: Option<Vec<DataRead>>,
}

/// `data_close`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "data_close",
    description = "Close an open export, or every open member of a zip."
)]
pub struct DataClose {
    /// An open export, or a zip's name.
    pub export: String,
}

/// `data_query`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(name = "data_query", description = include_str!("data_query.md"))]
pub struct DataQuery {
    /// An export (orders.csv, q3.zip/orders.csv).
    pub export: String,
    /// Table. Default root.
    pub table: Option<String>,
    /// Columns to give. Default all.
    #[arg(single_as_list)]
    pub columns: Option<Vec<String>>,
    /// Filters, all met. value as JSON writes it (12.5, 2026-01-05). gte/lte: numbers, dates, times; contains, regex: text, case ignored.
    #[arg(rename = "where", single_as_list)]
    pub where_: Option<Vec<DataWhere>>,
    /// Sort keys, first decides first. Blanks last.
    #[arg(single_as_list)]
    pub sort: Option<Vec<DataSort>>,
    /// Matching rows to pass over. Default 0.
    #[arg(minimum = 0)]
    pub offset: Option<i64>,
    /// Rows per page. Default 50, at most 500.
    #[arg(minimum = 1, maximum = 500)]
    pub limit: Option<i64>,
    /// Characters per text. Default 2000.
    #[arg(minimum = 1)]
    pub text_chars: Option<i64>,
    /// next_cursor of the previous page, with the same call.
    pub cursor: Option<String>,
}

/// `data_profile`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(name = "data_profile", description = include_str!("data_profile.md"))]
pub struct DataProfile {
    /// An export (orders.csv, q3.zip/orders.csv).
    pub export: String,
    /// Table. Default root.
    pub table: Option<String>,
    /// Only these columns. Default all.
    #[arg(single_as_list)]
    pub columns: Option<Vec<String>>,
    /// next_cursor of the previous page, with the same call.
    pub cursor: Option<String>,
}

/// `data_distinct`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(name = "data_distinct", description = include_str!("data_distinct.md"))]
pub struct DataDistinct {
    /// An export (orders.csv, q3.zip/orders.csv).
    pub export: String,
    /// Table. Default root.
    pub table: Option<String>,
    /// Column name.
    pub column: String,
    /// Only rows meeting these filters, as data_query's.
    #[arg(rename = "where", single_as_list)]
    pub where_: Option<Vec<DataWhere>>,
    /// Values per page. Default 50, at most 500.
    #[arg(minimum = 1, maximum = 500)]
    pub limit: Option<i64>,
    /// next_cursor of the previous page, with the same call.
    pub cursor: Option<String>,
}

/// `data_search`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(name = "data_search", description = include_str!("data_search.md"))]
pub struct DataSearch {
    /// An export (orders.csv, q3.zip/orders.csv).
    pub export: String,
    /// Text to find, case ignored. Numbers, dates, times and true/false also find equal values.
    pub text: String,
    /// text is a regular expression (text columns only). Default false.
    pub regex: Option<bool>,
    /// Hits per page. Default 50, at most 500.
    #[arg(minimum = 1, maximum = 500)]
    pub limit: Option<i64>,
    /// next_cursor of the previous page, with the same call.
    pub cursor: Option<String>,
}

/// What a measure gives of a group's values.
#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataFn {
    Count,
    Sum,
    Min,
    Max,
    Mean,
}

/// One measure of `data_group`.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DataMeasure {
    /// sum, mean: numbers only.
    #[arg(rename = "fn", value_alias("avg", "mean"), value_alias("average", "mean"))]
    pub fn_: DataFn,
    /// None: count of rows.
    pub column: Option<String>,
}

/// `data_group`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(name = "data_group", description = include_str!("data_group.md"))]
pub struct DataGroup {
    /// An export (orders.csv, q3.zip/orders.csv).
    pub export: String,
    /// Table. Default root.
    pub table: Option<String>,
    /// Columns whose values make a group. Default none: one group.
    #[arg(single_as_list, alias = "by")]
    pub group_by: Option<Vec<String>>,
    /// Default count of rows.
    #[arg(single_as_list)]
    pub measures: Option<Vec<DataMeasure>>,
    /// Only rows meeting these filters, as data_query's.
    #[arg(rename = "where", single_as_list)]
    pub where_: Option<Vec<DataWhere>>,
    /// By a group_by column or a measure (count, sum(amount)). Default group_by.
    #[arg(single_as_list)]
    pub sort: Option<Vec<DataSort>>,
    /// Groups per page. Default 50, at most 500.
    #[arg(minimum = 1, maximum = 500)]
    pub limit: Option<i64>,
    /// next_cursor of the previous page, with the same call.
    pub cursor: Option<String>,
}

/// Which left rows a join gives.
#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataJoinKind {
    Inner,
    Left,
}

/// `data_join`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(name = "data_join", description = include_str!("data_join.md"))]
pub struct DataJoin {
    /// Left export (orders.csv, q3.zip/orders.csv).
    pub left: String,
    /// Its table. Default root.
    pub left_table: Option<String>,
    /// Right export. Default left.
    pub right: Option<String>,
    /// Its table. Default root.
    pub right_table: Option<String>,
    /// Key pairs [left column, right column]. Default: a child table with its parent.
    pub on: Option<Vec<Vec<String>>>,
    /// Default inner.
    pub kind: Option<DataJoinKind>,
    /// Columns to give; left.x/right.x where both have x. Default all.
    #[arg(single_as_list)]
    pub columns: Option<Vec<String>>,
    /// Filters of joined rows, as data_query's.
    #[arg(rename = "where", single_as_list)]
    pub where_: Option<Vec<DataWhere>>,
    /// Sort keys, first decides first. Blanks last.
    #[arg(single_as_list)]
    pub sort: Option<Vec<DataSort>>,
    /// Rows per page. Default 50, at most 500.
    #[arg(minimum = 1, maximum = 500)]
    pub limit: Option<i64>,
    /// next_cursor of the previous page, with the same call.
    pub cursor: Option<String>,
}
