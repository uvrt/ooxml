//! One column of a chunk, built from its fields, with its statistics.

use super::infer::{Cell, Kind, Value};
use super::readings::Reading;
use crate::{ColumnStats, DataError};
use arrow_array::builder::{
    BooleanBuilder, Date32Builder, Float64Builder, Int64Builder, StringDictionaryBuilder, Time64MicrosecondBuilder,
    TimestampMicrosecondBuilder,
};
use arrow_array::types::Int32Type;
use arrow_array::{Array, ArrayRef, BooleanArray, Date32Array, Float64Array, Int64Array, StringArray};
use arrow_array::{Time64MicrosecondArray, TimestampMicrosecondArray};
use std::sync::Arc;

/// Microseconds in a day.
const DAY: i64 = 86_400_000_000;

enum Values {
    Bool(BooleanBuilder),
    Int(Int64Builder),
    Float(Float64Builder),
    Date(Date32Builder),
    Time(Time64MicrosecondBuilder),
    Stamp(TimestampMicrosecondBuilder),
    Text(StringDictionaryBuilder<Int32Type>),
}

/// A column of one chunk being built.
pub(crate) struct Column {
    values: Values,
    /// How its fields are read: decided for the column in the first pass.
    reading: Reading,
    /// The values that are not text, as bits, for their distinct count (text's is its
    /// dictionary's length): sorted once at the chunk's end, cheaper than hashing each.
    distinct: Vec<u64>,
    /// The bytes added since the chunk began (text, or 8 per value).
    pub(crate) bytes: usize,
}

impl Column {
    pub(crate) fn new(kind: Kind, reading: Reading) -> Self {
        let values = match kind {
            Kind::Bool => Values::Bool(BooleanBuilder::new()),
            Kind::Int => Values::Int(Int64Builder::new()),
            Kind::Float => Values::Float(Float64Builder::new()),
            Kind::Date => Values::Date(Date32Builder::new()),
            Kind::Time => Values::Time(Time64MicrosecondBuilder::new()),
            Kind::Stamp { zoned } => {
                Values::Stamp(TimestampMicrosecondBuilder::new().with_timezone_opt(zoned.then_some("UTC")))
            }
            Kind::Text => Values::Text(StringDictionaryBuilder::new()),
        };
        Self {
            values,
            reading,
            distinct: Vec::new(),
            bytes: 0,
        }
    }

    /// Adds a field. Its value fits the column's type, which the first pass chose from
    /// every value; one that does not means the export changed between the passes.
    pub(crate) fn push(&mut self, cell: &Cell<'_>) -> Result<(), DataError> {
        // Text is kept as written: only a blank needs reading.
        let value = match (&self.values, cell) {
            (Values::Text(_), Cell::Raw(text)) if !text.is_empty() => Value::Text,
            _ => cell.value_in(self.reading),
        };
        if value == Value::Blank {
            self.append_null();
            return Ok(());
        }
        let bits = match (&mut self.values, value) {
            (Values::Text(b), _) => {
                let text = cell.text();
                self.bytes += text.len();
                b.append(text.as_ref())?;
                return Ok(());
            }
            (Values::Bool(b), Value::Bool(v)) => {
                b.append_value(v);
                u64::from(v)
            }
            (Values::Int(b), Value::Int(v)) => {
                b.append_value(v);
                v as u64
            }
            (Values::Float(b), Value::Int(v)) => push_float(b, v as f64),
            (Values::Float(b), Value::Float(v)) => push_float(b, v),
            (Values::Date(b), Value::Date(v)) => {
                b.append_value(v);
                v as u64
            }
            (Values::Time(b), Value::Time(v)) => {
                b.append_value(v);
                v as u64
            }
            (Values::Stamp(b), Value::Date(v)) => {
                b.append_value(i64::from(v) * DAY);
                (i64::from(v) * DAY) as u64
            }
            (Values::Stamp(b), Value::Stamp { micros, .. }) => {
                b.append_value(micros);
                micros as u64
            }
            _ => return Err(DataError::Invalid("the export changed while it was imported".into())),
        };
        self.bytes += 8;
        self.distinct.push(bits);
        Ok(())
    }

    fn append_null(&mut self) {
        self.bytes += 1;
        match &mut self.values {
            Values::Bool(b) => b.append_null(),
            Values::Int(b) => b.append_null(),
            Values::Float(b) => b.append_null(),
            Values::Date(b) => b.append_null(),
            Values::Time(b) => b.append_null(),
            Values::Stamp(b) => b.append_null(),
            Values::Text(b) => b.append_null(),
        }
    }

    /// The chunk's column and its statistics; the column starts again, empty.
    pub(crate) fn finish(&mut self) -> (ArrayRef, ColumnStats) {
        self.distinct.sort_unstable();
        self.distinct.dedup();
        let distinct = u32::try_from(self.distinct.len()).ok();
        self.distinct.clear();
        self.bytes = 0;
        let (array, min, max, distinct): (ArrayRef, Option<ArrayRef>, Option<ArrayRef>, Option<u32>) =
            match &mut self.values {
                Values::Bool(b) => {
                    let a = b.finish();
                    let (min, max) = bounds(a.iter().flatten(), |v| Arc::new(BooleanArray::from(vec![v])));
                    (Arc::new(a), min, max, distinct)
                }
                Values::Int(b) => {
                    let a = b.finish();
                    let (min, max) = bounds(a.iter().flatten(), |v| Arc::new(Int64Array::from(vec![v])));
                    (Arc::new(a), min, max, distinct)
                }
                Values::Float(b) => {
                    let a = b.finish();
                    let (min, max) = bounds(a.iter().flatten().map(Total), |v| {
                        Arc::new(Float64Array::from(vec![v.0]))
                    });
                    (Arc::new(a), min, max, distinct)
                }
                Values::Date(b) => {
                    let a = b.finish();
                    let (min, max) = bounds(a.iter().flatten(), |v| Arc::new(Date32Array::from(vec![v])));
                    (Arc::new(a), min, max, distinct)
                }
                Values::Time(b) => {
                    let a = b.finish();
                    let (min, max) = bounds(a.iter().flatten(), |v| Arc::new(Time64MicrosecondArray::from(vec![v])));
                    (Arc::new(a), min, max, distinct)
                }
                Values::Stamp(b) => {
                    let a = b.finish();
                    let zone = a.timezone().map(Arc::<str>::from);
                    let one = |v| -> ArrayRef {
                        Arc::new(TimestampMicrosecondArray::from(vec![v]).with_timezone_opt(zone.clone()))
                    };
                    let (min, max) = bounds(a.iter().flatten(), one);
                    (Arc::new(a), min, max, distinct)
                }
                Values::Text(b) => {
                    let a = b.finish();
                    let words = a.values().as_any().downcast_ref::<StringArray>().cloned();
                    let words = words.unwrap_or_else(|| StringArray::from(Vec::<&str>::new()));
                    let (min, max) = bounds(words.iter().flatten(), |v| Arc::new(StringArray::from(vec![v])));
                    (Arc::new(a), min, max, u32::try_from(words.len()).ok())
                }
            };
        let blanks = u32::try_from(array.null_count()).ok();
        let stats = ColumnStats {
            blanks,
            distinct,
            min,
            max,
        };
        (array, stats)
    }
}

fn push_float(b: &mut Float64Builder, v: f64) -> u64 {
    b.append_value(v);
    // -0.0 and 0.0 are one value.
    (v + 0.0).to_bits()
}

/// A float ordered totally (the importer takes no NaN).
#[derive(Clone, Copy, PartialEq, PartialOrd)]
struct Total(f64);

/// The least and the greatest of `values`, each as an array of one.
fn bounds<T: PartialOrd + Copy>(
    values: impl Iterator<Item = T>,
    one: impl Fn(T) -> ArrayRef,
) -> (Option<ArrayRef>, Option<ArrayRef>) {
    let mut range: Option<(T, T)> = None;
    for v in values {
        range = Some(match range {
            None => (v, v),
            Some((lo, hi)) => (if v < lo { v } else { lo }, if v > hi { v } else { hi }),
        });
    }
    range.map_or((None, None), |(lo, hi)| (Some(one(lo)), Some(one(hi))))
}
