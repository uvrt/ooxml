//! JSON exports, a record at a time: an array of objects (`[{...}, {...}]`) or one object per
//! line (NDJSON), told apart by their first byte.
//!
//! A record's nested objects are flattened: `{"a": {"b": 1}}` is the column `a.b`. An array
//! is kept as one field of JSON text. A record that is not an object, or bytes that are not
//! JSON, are refused at their line and column. A record is read whole, so its bytes are
//! bounded by `max_columns` x `max_field_bytes`.

use super::infer::Cell;
use crate::{DataError, Limits, Location};
use serde::de::{DeserializeSeed, Error as _, SeqAccess, Visitor};
use serde_json::Value;
use std::cell::{Cell as Shared, RefCell};
use std::io::{BufRead, Read};
use std::rc::Rc;

/// The limit a record's bytes are refused by.
pub(crate) const RECORD_LIMIT: &str = "max_columns x max_field_bytes (one JSON record)";

/// What a reader hands on: the record's number (from 1), its first line (0 when not known)
/// and its value.
pub(crate) type OnRecord<'f> = dyn FnMut(u64, u64, Value) -> Result<(), DataError> + 'f;

/// Whether the export is an array (else one object per line): its first byte that is not
/// white space is `[`.
pub(crate) fn is_array(src: &mut (impl BufRead + ?Sized)) -> Result<bool, DataError> {
    loop {
        let chunk = src.fill_buf().map_err(super::read_error)?;
        let Some(&first) = chunk.first() else { return Ok(false) };
        if first.is_ascii_whitespace() {
            src.consume(1);
            continue;
        }
        if chunk.starts_with(b"\xEF\xBB\xBF") {
            src.consume(3);
            continue;
        }
        return Ok(first == b'[');
    }
}

/// Reads every record of an export of one object per line.
pub(crate) fn lines(mut src: impl BufRead, limits: &Limits, on: &mut OnRecord<'_>) -> Result<(), DataError> {
    let bound = record_bound(limits);
    let (mut line, mut record, mut byte) = (0u64, 0u64, 0u64);
    let mut text = Vec::new();
    loop {
        text.clear();
        line += 1;
        let start = byte;
        // The line, read no further than the bound.
        loop {
            let chunk = src.fill_buf().map_err(super::read_error)?;
            if chunk.is_empty() {
                break;
            }
            let (part, end) = match chunk.iter().position(|&b| b == b'\n') {
                Some(at) => (chunk.get(..=at).unwrap_or_default(), true),
                None => (chunk, false),
            };
            text.extend_from_slice(part);
            let used = part.len();
            src.consume(used);
            byte += used as u64;
            if text.len() as u64 > bound {
                let at = Location {
                    line: Some(line),
                    record: Some(record + 1),
                    ..Location::default()
                };
                return Err(record_limit(bound, text.len() as u64, at));
            }
            if end {
                break;
            }
        }
        if text.is_empty() {
            return Ok(());
        }
        if text.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        record += 1;
        let value = serde_json::from_slice::<Value>(&text).map_err(|e| {
            let at = Location {
                line: Some(line),
                record: Some(record),
                byte: Some(start + e.column().saturating_sub(1) as u64),
                ..Location::default()
            };
            DataError::malformed(at, format!("{e}: each line holds one JSON object"))
        })?;
        on(record, line, value)?;
    }
}

/// Reads every record of an export that is one JSON array.
pub(crate) fn array(src: impl Read, limits: &Limits, on: &mut OnRecord<'_>) -> Result<(), DataError> {
    let read = Rc::new(Shared::new(0u64));
    let mark = Rc::new(Shared::new(0u64));
    let bound = record_bound(limits);
    let counted = Counted {
        src,
        read: read.clone(),
        mark: mark.clone(),
        bound,
    };
    let failed = RefCell::new(None);
    let mut de = serde_json::Deserializer::from_reader(counted);
    let seed = Records {
        on,
        bound,
        mark: &mark,
        read: &read,
        failed: &failed,
    };
    let done = seed.deserialize(&mut de).and_then(|()| de.end());
    if let Some(err) = failed.into_inner() {
        return Err(err);
    }
    done.map_err(|e| {
        let at = Location {
            line: Some(e.line() as u64),
            byte: Some(read.get()),
            ..Location::default()
        };
        DataError::malformed(
            at,
            format!("{e}: a JSON export is an array of objects, or one object per line"),
        )
    })
}

/// The bytes a record may have.
fn record_bound(limits: &Limits) -> u64 {
    limits.max_columns.saturating_mul(limits.max_field_bytes).max(1 << 16)
}

fn record_limit(max: u64, found: u64, at: Location) -> DataError {
    DataError::Limit {
        limit: RECORD_LIMIT,
        max,
        found,
        at: Some(at),
    }
}

/// The array's elements, each handed on as it is read.
struct Records<'a, 'f> {
    on: &'a mut OnRecord<'f>,
    bound: u64,
    mark: &'a Shared<u64>,
    read: &'a Shared<u64>,
    failed: &'a RefCell<Option<DataError>>,
}

impl<'de> DeserializeSeed<'de> for Records<'_, '_> {
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(self, de: D) -> Result<(), D::Error> {
        de.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Records<'_, '_> {
    type Value = ();

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an array of objects")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let mut record = 0;
        loop {
            self.mark.set(self.read.get());
            let next = seq.next_element::<Value>();
            let value = match next {
                Ok(Some(value)) => value,
                Ok(None) => return Ok(()),
                Err(e) => {
                    let found = self.read.get() - self.mark.get();
                    if found > self.bound {
                        let at = Location {
                            record: Some(record + 1),
                            byte: Some(self.read.get()),
                            ..Location::default()
                        };
                        *self.failed.borrow_mut() = Some(record_limit(self.bound, found, at));
                    }
                    return Err(e);
                }
            };
            record += 1;
            if let Err(err) = (self.on)(record, 0, value) {
                *self.failed.borrow_mut() = Some(err);
                return Err(A::Error::custom("refused"));
            }
        }
    }
}

/// Counts the bytes read, and refuses a record past its bound.
struct Counted<R> {
    src: R,
    read: Rc<Shared<u64>>,
    mark: Rc<Shared<u64>>,
    bound: u64,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.read.get() - self.mark.get() > self.bound {
            return Err(std::io::Error::other(RECORD_LIMIT));
        }
        let n = self.src.read(buf)?;
        self.read.set(self.read.get() + n as u64);
        Ok(n)
    }
}

/// Calls `on` with each field of `record` (a top-level object): its column's path and its
/// value. Refuses a record that is not an object.
pub(crate) fn fields<'v>(
    record: &'v Value,
    at: &Location,
    on: &mut dyn FnMut(&str, Cell<'v>) -> Result<(), DataError>,
) -> Result<(), DataError> {
    let Value::Object(map) = record else {
        let kind = match record {
            Value::Array(_) => "an array",
            Value::String(_) => "a string",
            Value::Number(_) => "a number",
            Value::Bool(_) => "a boolean",
            _ => "null",
        };
        let why = format!(
            "this record is {kind}, not an object: a JSON export is an array of objects, or one object per line"
        );
        return Err(DataError::malformed(at.clone(), why));
    };
    let mut path = String::new();
    flatten(map, &mut path, on)
}

fn flatten<'v>(
    map: &'v serde_json::Map<String, Value>,
    path: &mut String,
    on: &mut dyn FnMut(&str, Cell<'v>) -> Result<(), DataError>,
) -> Result<(), DataError> {
    for (key, value) in map {
        let len = path.len();
        if !path.is_empty() {
            path.push('.');
        }
        path.push_str(key);
        let cell = match value {
            Value::Object(inner) => {
                flatten(inner, path, on)?;
                path.truncate(len);
                continue;
            }
            Value::Null => Cell::Blank,
            Value::String(text) if text.is_empty() => Cell::Blank,
            Value::String(text) => Cell::Str(text),
            Value::Bool(b) => Cell::Bool(*b),
            Value::Number(n) => Cell::Num(n),
            Value::Array(_) => Cell::Text(value.to_string().into()),
        };
        on(path, cell)?;
        path.truncate(len);
    }
    Ok(())
}
