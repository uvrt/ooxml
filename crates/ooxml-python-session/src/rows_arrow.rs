//! Owns: a bulk read's page as an Arrow record batch (round 69, PR3b: `read_rows`'s form
//! `arrow`): the batch's schema, fixed from the read's first page so every page's batch has
//! it ([`ArrowShape`]); each page's typed values ([`RowValue`]) made the batch's columns, and
//! the batch written as an Arrow IPC stream, which Python reads with pyarrow.
//!
//! A column's type, from the first page's values (blanks aside): all booleans `bool`; whole
//! numbers `int64`; numbers, some not whole, `float64`; dates `date32`; dates and dates with
//! a time `timestamp[us]`; times of day `time64[us]`; elapsed times `duration[us]`; lists of
//! texts `list<utf8>`; anything else (texts, error codes, a mix, or no value on the first
//! page) `utf8`, each value as text. On a later page a value the column's type cannot hold is
//! null, counted as unfit.
//!
//! Must not: know a format, or hold a page past its batch.

use arrow_array::builder::{
    BooleanBuilder, Date32Builder, DurationMicrosecondBuilder, Float64Builder, Int64Builder, ListBuilder,
    StringBuilder, Time64MicrosecondBuilder, TimestampMicrosecondBuilder,
};
use arrow_array::{ArrayRef, RecordBatch, RecordBatchOptions};
use arrow_ipc::writer::StreamWriter;
use arrow_schema::{DataType, Field, Schema, SchemaRef, TimeUnit};
use ooxml_tools::rows::{Clock, Counted, Day, PageRows, RowValue, RowsPage};
use ooxml_tools::ToolError;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::sync::Arc;

/// Where the conversion's internal errors say they came from.
const WHERE: &str = "python-session:rows_arrow";

/// Microseconds in a day.
const DAY_MICROS: i64 = 86_400_000_000;

/// A column's Arrow type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Bool,
    Int,
    Float,
    Date,
    Stamp,
    Time,
    Duration,
    List,
    Text,
}

impl Kind {
    /// The type of a column whose first page's values are of the kinds in `seen` (bits of
    /// [`seen_bit`]).
    fn of(seen: u16) -> Kind {
        let only = |bits: u16| seen != 0 && seen & !bits == 0;
        if only(BOOL) {
            Kind::Bool
        } else if only(INT) {
            Kind::Int
        } else if only(INT | FLOAT) {
            Kind::Float
        } else if only(DATE) {
            Kind::Date
        } else if only(DATE | STAMP) {
            Kind::Stamp
        } else if only(TIME) {
            Kind::Time
        } else if only(DURATION) {
            Kind::Duration
        } else if only(LIST) {
            Kind::List
        } else {
            Kind::Text
        }
    }

    fn data_type(self) -> DataType {
        match self {
            Kind::Bool => DataType::Boolean,
            Kind::Int => DataType::Int64,
            Kind::Float => DataType::Float64,
            Kind::Date => DataType::Date32,
            Kind::Stamp => DataType::Timestamp(TimeUnit::Microsecond, None),
            Kind::Time => DataType::Time64(TimeUnit::Microsecond),
            Kind::Duration => DataType::Duration(TimeUnit::Microsecond),
            Kind::List => DataType::List(Arc::new(Field::new_list_field(DataType::Utf8, true))),
            Kind::Text => DataType::Utf8,
        }
    }

    fn column(self, rows: usize) -> Column {
        match self {
            Kind::Bool => Column::Bool(BooleanBuilder::with_capacity(rows)),
            Kind::Int => Column::Int(Int64Builder::with_capacity(rows)),
            Kind::Float => Column::Float(Float64Builder::with_capacity(rows)),
            Kind::Date => Column::Date(Date32Builder::with_capacity(rows)),
            Kind::Stamp => Column::Stamp(TimestampMicrosecondBuilder::with_capacity(rows)),
            Kind::Time => Column::Time(Time64MicrosecondBuilder::with_capacity(rows)),
            Kind::Duration => Column::Duration(DurationMicrosecondBuilder::with_capacity(rows)),
            Kind::List => Column::List(ListBuilder::with_capacity(StringBuilder::new(), rows)),
            Kind::Text => Column::Text(StringBuilder::with_capacity(rows, rows * 8)),
        }
    }
}

const BOOL: u16 = 1;
const INT: u16 = 1 << 1;
const FLOAT: u16 = 1 << 2;
const DATE: u16 = 1 << 3;
const STAMP: u16 = 1 << 4;
const TIME: u16 = 1 << 5;
const DURATION: u16 = 1 << 6;
const LIST: u16 = 1 << 7;
const OTHER: u16 = 1 << 8;

/// The kind bit of a value; 0 for a blank.
fn seen_bit(value: &RowValue) -> u16 {
    match value {
        RowValue::Blank => 0,
        RowValue::Bool(_) => BOOL,
        RowValue::Int(_) => INT,
        RowValue::Float(_) => FLOAT,
        RowValue::Date(_) => DATE,
        RowValue::DateTime(..) => STAMP,
        RowValue::Time(_) => TIME,
        RowValue::Duration(_) => DURATION,
        RowValue::List(_) => LIST,
        RowValue::Text(_) | RowValue::Error(_) => OTHER,
    }
}

/// The schema of a read's batches, fixed from its first page.
pub(crate) struct ArrowShape {
    names: Vec<String>,
    kinds: Vec<Kind>,
    schema: SchemaRef,
}

impl ArrowShape {
    /// The schema of `first`, a read's first page: a column for each of its columns (and for
    /// any cell of a row past them), named as the page names them, a repeated name given
    /// `_2`, `_3`... and an empty one `column_N` (N its position, from 1).
    pub(crate) fn of(first: &RowsPage) -> ArrowShape {
        let rows: &[Vec<RowValue>] = match &first.rows {
            PageRows::Values(rows) => rows,
            PageRows::Cells(_) => &[],
        };
        let width = rows.iter().map(Vec::len).fold(first.columns.len(), usize::max);
        let mut seen = vec![0u16; width];
        for row in rows {
            for (bits, value) in seen.iter_mut().zip(row) {
                *bits |= seen_bit(value);
            }
        }
        let kinds: Vec<Kind> = seen.into_iter().map(Kind::of).collect();
        let names = names(&first.columns, width);
        let fields: Vec<Field> = names
            .iter()
            .zip(&kinds)
            .map(|(name, kind)| Field::new(name.as_str(), kind.data_type(), true))
            .collect();
        ArrowShape {
            names,
            kinds,
            schema: Arc::new(Schema::new(fields)),
        }
    }

    /// `page`'s rows as a record batch of this schema, written as an Arrow IPC stream, and
    /// the cells its columns could not hold (given null), each named `<column>, row <n>`, `n`
    /// its row's position in the read.
    ///
    /// # Errors
    /// An internal error where the page holds no typed values, or the batch is not written.
    pub(crate) fn batch(&self, page: &RowsPage) -> Result<(Vec<u8>, Counted), ToolError> {
        let PageRows::Values(rows) = &page.rows else {
            return Err(ToolError::internal("an Arrow page reads typed values", WHERE));
        };
        let mut columns: Vec<Column> = self.kinds.iter().map(|k| k.column(rows.len())).collect();
        let mut unfit = Counted::default();
        for (n, row) in rows.iter().enumerate() {
            let at = |c: usize| {
                let name = self.names.get(c).map_or("", String::as_str);
                format!("{name}, row {}", page.first_row + n)
            };
            for (c, column) in columns.iter_mut().enumerate() {
                let value = row.get(c).unwrap_or(&RowValue::Blank);
                if !column.push(value) {
                    unfit.add(&at(c));
                }
            }
            for (c, value) in row.iter().enumerate().skip(columns.len()) {
                if *value != RowValue::Blank {
                    unfit.add(&format!("column {}, row {}", c + 1, page.first_row + n));
                }
            }
        }
        let arrays: Vec<ArrayRef> = columns.iter_mut().map(Column::finish).collect();
        let options = RecordBatchOptions::new().with_row_count(Some(rows.len()));
        let failed = |e: arrow_schema::ArrowError| ToolError::internal(format!("an Arrow page: {e}"), WHERE);
        let batch = RecordBatch::try_new_with_options(self.schema.clone(), arrays, &options).map_err(failed)?;
        let mut out = Vec::new();
        let mut writer = StreamWriter::try_new(&mut out, &self.schema).map_err(failed)?;
        writer.write(&batch).map_err(failed)?;
        writer.finish().map_err(failed)?;
        drop(writer);
        Ok((out, unfit))
    }
}

/// The columns' names: `columns`' (to `width`), each once.
fn names(columns: &[String], width: usize) -> Vec<String> {
    let mut taken = HashSet::new();
    (0..width)
        .map(|c| {
            let base = columns
                .get(c)
                .filter(|name| !name.is_empty())
                .cloned()
                .unwrap_or_else(|| format!("column_{}", c + 1));
            let mut name = base.clone();
            let mut n = 2;
            while taken.contains(&name) {
                name = format!("{base}_{n}");
                n += 1;
            }
            taken.insert(name.clone());
            name
        })
        .collect()
}

/// A column being built.
enum Column {
    Bool(BooleanBuilder),
    Int(Int64Builder),
    Float(Float64Builder),
    Date(Date32Builder),
    Stamp(TimestampMicrosecondBuilder),
    Time(Time64MicrosecondBuilder),
    Duration(DurationMicrosecondBuilder),
    List(ListBuilder<StringBuilder>),
    Text(StringBuilder),
}

impl Column {
    /// `value` added: whether the column holds it (else a null is added).
    fn push(&mut self, value: &RowValue) -> bool {
        if let Column::Text(b) = self {
            match text_of(value) {
                Some(text) => b.append_value(text),
                None => b.append_null(),
            }
            return true;
        }
        if let Column::List(b) = self {
            return match value {
                RowValue::List(items) => {
                    for item in items {
                        b.values().append_value(item);
                    }
                    b.append(true);
                    true
                }
                other => {
                    b.append_null();
                    *other == RowValue::Blank
                }
            };
        }
        let fits = match (&mut *self, value) {
            (Column::Bool(b), RowValue::Bool(v)) => {
                b.append_value(*v);
                true
            }
            (Column::Int(b), RowValue::Int(n)) => put(b, Some(*n)),
            (Column::Int(b), RowValue::Float(f)) => put(b, whole(*f)),
            (Column::Float(b), RowValue::Float(f)) => put(b, Some(*f)),
            #[allow(clippy::cast_precision_loss)] // a whole number in a float column, as Python's float()
            (Column::Float(b), RowValue::Int(n)) => put(b, Some(*n as f64)),
            (Column::Date(b), RowValue::Date(d)) => put(b, i32::try_from(days(*d)).ok()),
            (Column::Stamp(b), RowValue::Date(d)) => put(b, Some(days(*d) * DAY_MICROS)),
            (Column::Stamp(b), RowValue::DateTime(d, c)) => put(b, Some(days(*d) * DAY_MICROS + micros(*c))),
            (Column::Time(b), RowValue::Time(c)) => put(b, Some(micros(*c))),
            (Column::Duration(b), RowValue::Duration(ms)) => put(b, ms.checked_mul(1000)),
            _ => false,
        };
        if !fits {
            self.append_null();
        }
        fits || *value == RowValue::Blank
    }

    fn append_null(&mut self) {
        match self {
            Column::Bool(b) => b.append_null(),
            Column::Int(b) => b.append_null(),
            Column::Float(b) => b.append_null(),
            Column::Date(b) => b.append_null(),
            Column::Stamp(b) => b.append_null(),
            Column::Time(b) => b.append_null(),
            Column::Duration(b) => b.append_null(),
            Column::List(b) => b.append_null(),
            Column::Text(b) => b.append_null(),
        }
    }

    fn finish(&mut self) -> ArrayRef {
        match self {
            Column::Bool(b) => Arc::new(b.finish()),
            Column::Int(b) => Arc::new(b.finish()),
            Column::Float(b) => Arc::new(b.finish()),
            Column::Date(b) => Arc::new(b.finish()),
            Column::Stamp(b) => Arc::new(b.finish()),
            Column::Time(b) => Arc::new(b.finish()),
            Column::Duration(b) => Arc::new(b.finish()),
            Column::List(b) => Arc::new(b.finish()),
            Column::Text(b) => Arc::new(b.finish()),
        }
    }
}

/// `value` added to `b` where there is one: whether there was.
fn put<T: arrow_array::ArrowPrimitiveType>(
    b: &mut arrow_array::builder::PrimitiveBuilder<T>,
    value: Option<T::Native>,
) -> bool {
    match value {
        Some(v) => {
            b.append_value(v);
            true
        }
        None => false,
    }
}

/// `f` as a whole number, where it is one an `i64` holds.
#[allow(clippy::cast_possible_truncation)] // checked whole and in range first
fn whole(f: f64) -> Option<i64> {
    const LIMIT: f64 = 9_223_372_036_854_775_808.0; // 2^63
    (f.fract() == 0.0 && (-LIMIT..LIMIT).contains(&f)).then_some(f as i64)
}

/// Days from 1970-01-01 to `d` (proleptic Gregorian).
fn days(d: Day) -> i64 {
    let (m, y) = (i64::from(d.month), i64::from(d.year) - i64::from(d.month <= 2));
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(d.day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Microseconds from midnight to `c`.
fn micros(c: Clock) -> i64 {
    ((i64::from(c.hour) * 60 + i64::from(c.minute)) * 60 + i64::from(c.second)) * 1_000_000 + i64::from(c.milli) * 1000
}

/// A value as a text column holds it; `None` for a blank.
fn text_of(value: &RowValue) -> Option<String> {
    let mut out = String::new();
    match value {
        RowValue::Blank => return None,
        RowValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        RowValue::Int(n) => out = n.to_string(),
        // the shortest text that reads back as the same number (as JSON writes it)
        RowValue::Float(f) => out = serde_json::Number::from_f64(*f).map_or_else(|| f.to_string(), |n| n.to_string()),
        RowValue::Text(text) | RowValue::Error(text) => out.clone_from(text),
        RowValue::Date(d) => day_text(&mut out, *d),
        RowValue::DateTime(d, c) => {
            day_text(&mut out, *d);
            out.push('T');
            clock_text(&mut out, *c);
        }
        RowValue::Time(c) => clock_text(&mut out, *c),
        RowValue::Duration(ms) => {
            // as xlsx_read gives an elapsed time: PT{h}H{m}M{s}S, a minus before a negative one
            let sign = if *ms < 0 { "-" } else { "" };
            let ms = ms.unsigned_abs();
            let (s, milli) = (ms / 1000, ms % 1000);
            let _ = write!(out, "{sign}PT{}H{}M{}", s / 3600, s / 60 % 60, s % 60);
            if milli > 0 {
                let _ = write!(out, ".{}", format!("{milli:03}").trim_end_matches('0'));
            }
            out.push('S');
        }
        RowValue::List(items) => out = serde_json::to_string(items).unwrap_or_default(),
    }
    Some(out)
}

fn day_text(out: &mut String, d: Day) {
    let _ = write!(out, "{:04}-{:02}-{:02}", d.year, d.month, d.day);
}

fn clock_text(out: &mut String, c: Clock) {
    let _ = write!(out, "{:02}:{:02}:{:02}", c.hour, c.minute, c.second);
    if c.milli > 0 {
        let _ = write!(out, ".{:03}", c.milli);
    }
}
