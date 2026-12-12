//! Owns: the data tools' definitions -- their arguments, described beside each field, and
//! the tools' descriptions (the `.md` files beside this one).
//!
//! The query words are `xlsx_query`'s where the meaning is the same (`where`, `sort`,
//! `columns`, `limit`, `cursor`, the operators), plus `regex`. Column types are the
//! store's (`int`, `float`, `date`, `timestamp`, `time`, `text`, `bool`): a vocabulary of
//! their own, not a dataset's type labels (`ooxml_tools::datasets::TYPE_LABELS`).
//!
//! Must not: hold a handler.

use ooxml_tools::schema::{Kind, Schema, StringNode};
use ooxml_tools::{ArgEnum, ArgError, ArgPath, ArgType, ToolArgs};
use serde_json::Value;

/// A filter's operator.
#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataOp {
    Eq,
    In,
    Ne,
    NotIn,
    Gt,
    Lt,
    Gte,
    Lte,
    Contains,
    ContainsAny,
    NotContains,
    Regex,
    Blank,
    NotBlank,
    IsTrue,
    IsFalse,
}

/// A filter's value as JSON writes it: text, a number or a boolean.
#[derive(Debug, Clone, PartialEq)]
pub enum DataValue {
    /// Given as text.
    Str(String),
    /// Given as a number.
    Num(f64),
    /// Given as `true` or `false`.
    Bool(bool),
}

impl ArgType for DataValue {
    fn schema() -> Schema {
        Schema::new(Kind::String(StringNode {
            or_number: true,
            or_bool: true,
            ..StringNode::default()
        }))
    }

    fn from_arg_at(value: &Value, at: ArgPath<'_>) -> Result<Self, ArgError> {
        match value {
            Value::String(text) => Ok(Self::Str(text.clone())),
            Value::Number(n) => n.as_f64().map(Self::Num).ok_or_else(|| ArgError::new(at, "a number")),
            Value::Bool(b) => Ok(Self::Bool(*b)),
            _ => Err(ArgError::new(at, "text, a number, true or false")),
        }
    }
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
        value_alias("<=", "lte"),
        value_alias("!=", "ne"),
        value_alias("<>", "ne"),
        value_alias(">", "gt"),
        value_alias("<", "lt")
    )]
    pub op: DataOp,
    /// Value.
    pub value: Option<DataValue>,
    /// For list operators.
    pub values: Option<Vec<DataValue>>,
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

/// A delimiter of a CSV export.
#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataDelimiter {
    #[arg(rename = ",")]
    Comma,
    #[arg(rename = ";")]
    Semicolon,
    #[arg(rename = "|")]
    Pipe,
    Tab,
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
    /// As blanks.
    #[arg(single_as_list)]
    pub blank_values: Option<Vec<String>>,
}

/// `data_open`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "data_open",
    description = include_str!("data_open.md"),
    documents(),
    batchable = false
)]
pub struct DataOpen {
    /// A registered export or zip, or a zip's member (q3.zip/orders.csv).
    pub export: String,
    /// CSV/TSV: the first row names the columns. Default true.
    pub header: Option<bool>,
    /// CSV. Default found.
    pub delimiter: Option<DataDelimiter>,
    /// Decimal mark of all columns.
    pub decimal: Option<DataDecimal>,
    /// Date order of all columns.
    pub date_order: Option<DataDateOrder>,
    /// Columns read otherwise than detected.
    #[arg(single_as_list)]
    pub read: Option<Vec<DataRead>>,
    /// As blanks (N/A).
    #[arg(single_as_list)]
    pub blank_values: Option<Vec<String>>,
    /// Default found.
    pub encoding: Option<String>,
    /// Lines above the header.
    #[arg(minimum = 0)]
    pub skip_lines: Option<i64>,
    /// Members' next page.
    pub cursor: Option<String>,
}

/// `data_close`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "data_close",
    description = "Close an open export, or every open member of a zip.",
    documents(),
    batchable = false
)]
pub struct DataClose {
    /// An open export, or a zip's name.
    pub export: String,
}

/// `data_query`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "data_query",
    description = include_str!("data_query.md"),
    documents(),
    batchable = false
)]
pub struct DataQuery {
    /// An export (orders.csv, q3.zip/orders.csv).
    pub export: String,
    /// Table or its last part. Default records' table.
    pub table: Option<String>,
    /// Columns to give. Default all.
    #[arg(single_as_list)]
    pub columns: Option<Vec<String>>,
    /// Filters, all met; blanks meet only blank. value as JSON writes it (12.5, 2026-01-05). gt/lt/gte/lte: numbers, dates, times; contains, regex: text, case ignored.
    #[arg(rename = "where", single_as_list)]
    pub where_: Option<Vec<DataWhere>>,
    /// Sort keys, first decides first. Blanks last.
    #[arg(single_as_list)]
    pub sort: Option<Vec<DataSort>>,
    /// Matching rows to pass over. Default 0.
    #[arg(minimum = 0)]
    pub offset: Option<i64>,
    /// Rows per page. Default 50, at most 500.
    #[arg(minimum = 1)]
    pub limit: Option<i64>,
    /// Characters per text. Default 2000.
    #[arg(minimum = 1)]
    pub text_chars: Option<i64>,
    /// next_cursor of the previous page, with the same call.
    pub cursor: Option<String>,
    /// Keep all matches (first limit if given) as d:<id>.
    pub id: Option<String>,
}

/// `data_profile`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "data_profile",
    description = include_str!("data_profile.md"),
    documents(),
    batchable = false
)]
pub struct DataProfile {
    /// An export (orders.csv, q3.zip/orders.csv).
    pub export: String,
    /// Table or its last part. Default records' table.
    pub table: Option<String>,
    /// Only these columns. Default all.
    #[arg(single_as_list)]
    pub columns: Option<Vec<String>>,
    /// next_cursor of the previous page, with the same call.
    pub cursor: Option<String>,
}

/// `data_distinct`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "data_distinct",
    description = include_str!("data_distinct.md"),
    documents(),
    batchable = false
)]
pub struct DataDistinct {
    /// An export (orders.csv, q3.zip/orders.csv).
    pub export: String,
    /// Table or its last part. Default records' table.
    pub table: Option<String>,
    /// Column name.
    pub column: String,
    /// Filters, as data_query's.
    #[arg(rename = "where", single_as_list)]
    pub where_: Option<Vec<DataWhere>>,
    /// Default 50, at most 500.
    #[arg(minimum = 1)]
    pub limit: Option<i64>,
    /// The previous page's next_cursor.
    pub cursor: Option<String>,
    /// Keep all matches (first limit if given) as d:<id>.
    pub id: Option<String>,
}

/// `data_search`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "data_search",
    description = include_str!("data_search.md"),
    documents(),
    batchable = false
)]
pub struct DataSearch {
    /// An export (orders.csv, q3.zip/orders.csv).
    pub export: String,
    /// Text to find, case ignored. Numbers, dates, times and true/false also find equal values.
    pub text: String,
    /// text is a regular expression (text columns only). Default false.
    pub regex: Option<bool>,
    /// Default 50, at most 500.
    #[arg(minimum = 1)]
    pub limit: Option<i64>,
    /// The previous page's next_cursor.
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
    CountDistinct,
}

/// One measure of `data_group` or `data_join`.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct DataMeasure {
    /// sum, mean: numbers only.
    #[arg(
        rename = "fn",
        value_alias("avg", "mean"),
        value_alias("average", "mean"),
        value_alias("distinct", "count_distinct"),
        value_alias("nunique", "count_distinct")
    )]
    pub fn_: DataFn,
    /// None with count: rows.
    pub column: Option<String>,
}

/// `data_group`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "data_group",
    description = include_str!("data_group.md"),
    documents(),
    batchable = false
)]
pub struct DataGroup {
    /// An export (orders.csv, q3.zip/orders.csv).
    pub export: String,
    /// Table or its last part. Default records' table.
    pub table: Option<String>,
    /// Default none: one group.
    #[arg(single_as_list, alias = "by")]
    pub group_by: Option<Vec<String>>,
    /// Default count of rows.
    #[arg(single_as_list)]
    pub measures: Option<Vec<DataMeasure>>,
    /// Filters, as data_query's.
    #[arg(rename = "where", single_as_list)]
    pub where_: Option<Vec<DataWhere>>,
    /// By group_by or a measure (count, sum(amount)).
    #[arg(single_as_list)]
    pub sort: Option<Vec<DataSort>>,
    /// Default 50, at most 500.
    #[arg(minimum = 1)]
    pub limit: Option<i64>,
    /// The previous page's next_cursor.
    pub cursor: Option<String>,
    /// Keep all matches (first limit if given) as d:<id>.
    pub id: Option<String>,
}

/// Which left rows a join gives.
#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataJoinKind {
    Inner,
    Left,
    Anti,
}

/// `data_join`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "data_join",
    description = include_str!("data_join.md"),
    documents(),
    batchable = false
)]
pub struct DataJoin {
    /// An export (orders.csv, q3.zip/orders.csv).
    pub left: String,
    /// As data_query's table.
    pub left_table: Option<String>,
    /// Right export. Default left.
    pub right: Option<String>,
    /// Default left_table's parent.
    pub right_table: Option<String>,
    /// [left column, right column] pairs. Default: child with parent.
    pub on: Option<Vec<Vec<String>>>,
    /// Default inner. anti: left rows without a match.
    pub kind: Option<DataJoinKind>,
    /// As where, on right's columns, applied before joining.
    #[arg(single_as_list)]
    pub right_where: Option<Vec<DataWhere>>,
    /// Default all; left.x/right.x where both have x.
    #[arg(single_as_list)]
    pub columns: Option<Vec<String>>,
    /// Filters, as data_query's.
    #[arg(rename = "where", single_as_list)]
    pub where_: Option<Vec<DataWhere>>,
    /// Group the joined rows: one group if only measures.
    #[arg(single_as_list, alias = "by")]
    pub group_by: Option<Vec<String>>,
    /// Per group; default count of rows.
    #[arg(single_as_list)]
    pub measures: Option<Vec<DataMeasure>>,
    /// As data_query's; groups by group_by or a measure.
    #[arg(single_as_list)]
    pub sort: Option<Vec<DataSort>>,
    /// Default 50, at most 500.
    #[arg(minimum = 1)]
    pub limit: Option<i64>,
    /// The previous page's next_cursor.
    pub cursor: Option<String>,
    /// Keep all matches (first limit if given) as d:<id>.
    pub id: Option<String>,
}
