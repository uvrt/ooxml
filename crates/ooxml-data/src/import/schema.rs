//! What a host says about an export's reading, and what the import reports of it: the
//! delimiter ([`Delimiter`]), a column's type or reading where detection would choose
//! otherwise ([`ColumnRead`]), and how each column was read ([`ColumnReading`]).

use serde::{Deserialize, Serialize};

/// A delimited export's delimiter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Delimiter {
    /// Found in the export: a `sep=` first line (as Excel writes one), else the one of `,`,
    /// `;` and tab that splits the first records alike.
    ///
    /// Excel itself splits a CSV on the system's list separator: this reads the data
    /// instead, on purpose, as exports from several locales arrive at one host.
    #[default]
    Auto,
    /// `,`.
    Comma,
    /// `;`.
    Semicolon,
    /// Tab.
    Tab,
}

/// How an export's delimiter was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DelimiterBy {
    /// The import said it.
    Given,
    /// The export's `sep=` first line.
    SepLine,
    /// It split the first records alike.
    Detected,
    /// No candidate was in the first records: one column, read with the locale's list
    /// separator.
    SingleColumn,
}

/// The order of a date's day and month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateOrder {
    /// Day first: `31/12/2026`.
    Dmy,
    /// Month first: `12/31/2026`.
    Mdy,
}

/// A type a schema reads a column as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadAs {
    /// Text, as written.
    Text,
    /// `true`/`false`.
    Bool,
    /// 64-bit integers.
    Int,
    /// Doubles (integers too).
    Float,
    /// Days.
    Date,
    /// Dates and times (all with an offset, or none).
    Timestamp,
    /// Integers counting seconds since 1970-01-01 UTC, read as UTC timestamps.
    EpochSeconds,
    /// Integers counting milliseconds since 1970-01-01 UTC, read as UTC timestamps.
    EpochMillis,
}

/// A host's reading of one column, over what the import would detect. A field left `None`
/// is detected. Part of the import's recipe, so of its key.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct ColumnRead {
    /// The table (`root` when `None`).
    pub table: Option<String>,
    /// The column's name, as the store names it (a dotted path for nested JSON).
    pub column: String,
    /// The type: a value that is not one under the column's reading is refused, with
    /// where.
    pub as_type: Option<ReadAs>,
    /// The decimal mark, `.` or `,`.
    pub decimal: Option<char>,
    /// The order of day and month.
    pub date_order: Option<DateOrder>,
}

impl ColumnRead {
    /// A reading of the root's column `column`, all of it detected until fields are set.
    #[must_use]
    pub fn new(column: &str) -> Self {
        Self {
            table: None,
            column: column.to_owned(),
            as_type: None,
            decimal: None,
            date_order: None,
        }
    }

    /// Its table's name.
    pub(crate) fn table_name(&self) -> &str {
        self.table.as_deref().unwrap_or(crate::format::ROOT)
    }
}

/// Who decided a column's reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadBy {
    /// Its values: they read one way only.
    Data,
    /// The import's locale: they read both ways.
    Locale,
    /// The import's schema.
    Schema,
}

/// A column whose values read both ways, the readings giving different values: the first
/// such value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ambiguity {
    /// `decimal` or `date_order`.
    pub axis: String,
    /// The record (from 1) of the first value that reads both ways.
    pub record: u64,
    /// That value (its first 32 bytes).
    pub value: String,
}

/// How an import read one column, kept in the column's metadata (`ooxml-data.reading`).
/// Only a column some reading applied to has one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ColumnReading {
    /// The table.
    #[serde(skip)]
    pub table: String,
    /// The column.
    #[serde(skip)]
    pub column: String,
    /// Its numbers' decimal mark, where it had numbers with a mark or groups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimal: Option<char>,
    /// Who chose it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimal_by: Option<ReadBy>,
    /// Its dates' order, where it had dates written day or month first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_order: Option<DateOrder>,
    /// Who chose it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_order_by: Option<ReadBy>,
    /// The readings the column's values allowed both ways, with different values: the
    /// choice is the locale's or the schema's, and it may be wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ambiguous: Vec<Ambiguity>,
    /// The schema's type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_type: Option<ReadAs>,
    /// Some of its numbers were percentages, read as hundredths.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub percent: bool,
    /// The distinct offsets of its timestamps (`+02:00`), at most 8; each value is stored
    /// as UTC.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offsets: Vec<String>,
    /// It had more distinct offsets than those listed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more_offsets: bool,
    /// Every value is an integer of the 21st century as seconds or milliseconds since
    /// 1970 (`epoch_seconds`, `epoch_millis`): the schema reads it as timestamps. It is
    /// read as integers, as Excel reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epoch_hint: Option<ReadAs>,
}
