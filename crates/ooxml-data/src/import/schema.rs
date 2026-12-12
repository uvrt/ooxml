//! What a host says about an export's reading, and what the import reports of it: the
//! delimiter ([`Delimiter`]), a column's type or reading where detection would choose
//! otherwise ([`ColumnRead`]), and how each column was read ([`ColumnReading`]).

use serde::{Deserialize, Serialize};

/// A delimited export's delimiter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Delimiter {
    /// Found in the export: a `sep=` first line (as Excel writes one), else the one of tab,
    /// `;`, `|` and `,` that splits the header and the first records alike, all but a few.
    ///
    /// The data says it, not the host: exports from several locales arrive at one host.
    #[default]
    Auto,
    /// `,`.
    Comma,
    /// `;`.
    Semicolon,
    /// Tab.
    Tab,
    /// `|`.
    Pipe,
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
    /// Times of day without a date (`10:30`, `10:30:15.25`, `1:30 PM`).
    Time,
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
    /// The first year of the century a two-digit year falls in (`1950`: `50` is 1950, `49`
    /// is 2049). Detected: 1969, POSIX's window.
    pub two_digit_years_from: Option<i32>,
    /// Values of this column that are blanks (`Never`, `N/A`), beside the import's own
    /// ([`super::Import::blank_values`]).
    pub blank_values: Vec<String>,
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
            two_digit_years_from: None,
            blank_values: Vec::new(),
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
    /// Another column of the export: its values read one way only, and no column of the
    /// export reads the other way (an export is written in one locale).
    File,
    /// The import's own reading ([`super::Import::decimal`], [`super::Import::date_order`]).
    Import,
    /// The user's locale the caller gave ([`super::Import::user_locale`]): nothing in the
    /// export settled it. Its tag is in the `_from` field.
    Locale,
    /// The import's schema.
    Schema,
}

/// A column whose values read both ways, the readings giving different values: the first
/// such value. Unless a schema, the import or another column of the export settled it, the
/// column is text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ambiguity {
    /// `decimal` or `date_order`.
    pub axis: String,
    /// The record (from 1) of the first value that reads both ways.
    pub record: u64,
    /// That value (its first 32 bytes).
    pub value: String,
    /// The readings the values allow: `.` and `,`, or `dmy` and `mdy`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allows: Vec<String>,
    /// Other columns of the export read one way and others the other way: they settle
    /// nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub file_conflict: bool,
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
    /// The column whose values chose it, when another's did ([`ReadBy::File`]): its name,
    /// after its table's and a `/` when it is in another table; the locale's tag when the
    /// user's locale did ([`ReadBy::Locale`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimal_from: Option<String>,
    /// Its dates' order, where it had dates written day or month first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_order: Option<DateOrder>,
    /// Who chose it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_order_by: Option<ReadBy>,
    /// The column whose values chose it, as [`ColumnReading::decimal_from`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_order_from: Option<String>,
    /// Some of its dates had a two-digit year: the first year of the century they were
    /// read in (1969, POSIX's window, unless a schema said otherwise).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub two_digit_years_from: Option<i32>,
    /// The readings the column's values allowed both ways, with different values: the
    /// column is text, unless a schema, the import or another column settled it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ambiguous: Vec<Ambiguity>,
    /// The schema's type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_type: Option<ReadAs>,
    /// Its numbers were written with this currency symbol, every one of them; the symbol
    /// is kept here and the amounts are numbers. (A column of several symbols, or of
    /// amounts with and without one, is text.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// A schema read a column of several currency symbols, or of amounts with and without
    /// one, as numbers: `currency` is the first symbol.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mixed_currency: bool,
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
    /// read as integers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epoch_hint: Option<ReadAs>,
    /// Every value is an integer that is a day of the calendar written `YYYYMMDD` (ISO
    /// 8601's basic format): `date`. A schema's `as_type: date` reads it as dates; it is
    /// read as integers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_hint: Option<ReadAs>,
    /// A delimited export's column whose cells are all JSON objects or arrays: kept as
    /// text, and its JSON read into the columns and tables named after it (`<column>.<key>`,
    /// `<column>#items`, `root.<column>`). A schema's `as_type: text` leaves it unread.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub json_parsed: bool,
    /// Values read as blanks because the import's or the column's `blank_values` name them.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub blank_values: u64,
    /// Why a column whose values mostly read as one type is text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_because: Option<TextBecause>,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// Why a column is text when most of its values read as one type: the values that did not.
/// Naming them as `blank_values`, or a schema's `as_type`, reads the column as the type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextBecause {
    /// The type the other values read as.
    #[serde(rename = "type")]
    pub as_type: ReadAs,
    /// The values that are not of it.
    pub values: u64,
    /// The first of them (at most 3): where and what.
    pub first: Vec<Unread>,
}

/// A value that did not read as its column's type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unread {
    /// Its record (from 1).
    pub record: u64,
    /// The value (its first 32 bytes).
    pub value: String,
}
