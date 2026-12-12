//! JSON exports, a record at a time: an array of objects (`[{...}, {...}]`), one object
//! (`{"value": [...]}`, as many APIs wrap their records), or one object per line (NDJSON);
//! told apart by their first byte, and for an object by what follows it.
//!
//! A record of an array or of a line is handed on whole, as a JSON value
//! ([`super::tables`] makes its rows), so its bytes are bounded by `max_columns` x
//! `max_field_bytes`. An export's first object is read member by member ([`objects`]): each
//! array in it, at any depth of its objects, is handed on an item at a time, so an envelope
//! of records is read with one item's memory, as an array is; its other members are
//! scalars, kept until it ends. Bytes that are not JSON are refused at their line and column.

use crate::{DataError, Limits, Location};
use serde::de::{DeserializeSeed, Error as _, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::cell::{Cell as Shared, RefCell};
use std::io::{BufRead, Read};
use std::rc::Rc;

/// The JSON reader's version, part of every JSON import's recipe: 2 reads an object member
/// by member, and hands each record's arrays' rows on before its own (so its tables are in
/// the order their arrays are first met, depth first).
pub(crate) const READER_VERSION: u32 = 2;

/// The limit a record's bytes are refused by.
pub(crate) const RECORD_LIMIT: &str = "max_columns x max_field_bytes (one JSON record)";

/// What a reader hands on: the record's number (from 1), its first line (0 when not known)
/// and its value.
pub(crate) type OnRecord<'f> = dyn FnMut(u64, u64, Value) -> Result<(), DataError> + 'f;

/// How an export begins: its first byte that is not white space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Start {
    /// `[`: an array of records.
    Array,
    /// `{`: an object, then perhaps more, one per line.
    Object,
    /// Anything else (or nothing): read as lines, which refuse it where it is.
    Other,
}

/// How the export begins, after white space and a byte order mark.
pub(crate) fn start(src: &mut (impl BufRead + ?Sized)) -> Result<Start, DataError> {
    loop {
        let chunk = src.fill_buf().map_err(super::read_error)?;
        let Some(&first) = chunk.first() else {
            return Ok(Start::Other);
        };
        if first.is_ascii_whitespace() {
            src.consume(1);
            continue;
        }
        if chunk.starts_with(b"\xEF\xBB\xBF") {
            src.consume(3);
            continue;
        }
        return Ok(match first {
            b'[' => Start::Array,
            b'{' => Start::Object,
            _ => Start::Other,
        });
    }
}

/// Reads every record of an export of one object per line, the first on line 1.
pub(crate) fn lines(src: impl BufRead, limits: &Limits, on: &mut OnRecord<'_>) -> Result<(), DataError> {
    lines_after(src, limits, on, (0, 0, 0))
}

/// Reads every record of the rest of an export of one object per line, after `line`s,
/// `record`s and `byte`s already read.
fn lines_after(
    mut src: impl BufRead,
    limits: &Limits,
    on: &mut OnRecord<'_>,
    (mut line, mut record, mut byte): (u64, u64, u64),
) -> Result<(), DataError> {
    let bound = record_bound(limits);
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
    let bound = record_bound(limits);
    let counted = Counted::new(src, bound);
    let (read, mark) = (counted.read.clone(), counted.mark.clone());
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
    done.map_err(|e| parse_error(e, read.get()))
}

/// Where a reader is: the bytes read and the line it is on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Here {
    pub(crate) byte: u64,
    pub(crate) line: u64,
}

/// What a reader of a record member by member ([`objects`]) hands on, in the record's
/// order. A member's path is its keys joined by `.`.
pub(crate) trait Members {
    /// The record (from 1) begins.
    fn begin(&mut self, record: u64);
    /// A scalar member (null, a boolean, a number or a string).
    fn scalar(&mut self, path: String, value: Value) -> Result<(), DataError>;
    /// An array member begins (at `here`): the handle its items and its end are given with.
    fn array(&mut self, path: String, here: Here) -> Result<usize, DataError>;
    /// The array's `item`th item (from 0), which ends at `here`.
    fn item(&mut self, array: usize, item: u64, value: Value, here: Here) -> Result<(), DataError>;
    /// The array ended, with `items` items.
    fn array_end(&mut self, array: usize, items: u64);
    /// The record ended (at `here`).
    fn end(&mut self, here: Here) -> Result<(), DataError>;
    /// A later record (`record`, on `line`), read whole.
    fn whole(&mut self, record: u64, line: u64, value: Value) -> Result<(), DataError>;
}

/// Reads an export that begins with an object: that object member by member, then, when
/// more follows, every other line's record whole ([`Members::whole`]), as NDJSON. Whether
/// the export was the one object.
pub(crate) fn objects(src: &mut dyn BufRead, limits: &Limits, members: &mut dyn Members) -> Result<bool, DataError> {
    let bound = record_bound(limits);
    let counted = Counted::new(&mut *src, bound);
    let (read, mark, newlines) = (counted.read.clone(), counted.mark.clone(), counted.newlines.clone());
    let failed = RefCell::new(None);
    {
        let mut de = serde_json::Deserializer::from_reader(counted);
        let reader = Reader {
            members: RefCell::new(&mut *members),
            bound,
            mark: &mark,
            read: &read,
            newlines: &newlines,
            failed: &failed,
        };
        reader.members.borrow_mut().begin(1);
        let done = Member {
            reader: &reader,
            path: String::new(),
        }
        .deserialize(&mut de);
        if let Some(err) = failed.borrow_mut().take() {
            return Err(err);
        }
        done.map_err(|e| parse_error(e, read.get()))?;
        reader.members.borrow_mut().end(reader.here())?;
    }
    // What follows the object: nothing but white space, or more records, one per line.
    loop {
        let chunk = src.fill_buf().map_err(super::read_error)?;
        let Some(&first) = chunk.first() else { return Ok(true) };
        if first == b'\n' {
            break;
        }
        if !first.is_ascii_whitespace() {
            let at = Location {
                line: Some(newlines.get() + 1),
                byte: Some(read.get()),
                ..Location::default()
            };
            let why = "more after the export's first object on its line: a JSON export is an array of objects, \
                       one object, or one object per line";
            return Err(DataError::malformed(at, why));
        }
        src.consume(1);
        read.set(read.get() + 1);
    }
    let mut on = |record: u64, line: u64, value: Value| members.whole(record, line, value);
    lines_after(src, limits, &mut on, (newlines.get(), 1, read.get()))?;
    Ok(false)
}

/// A JSON error at `byte` as the import's error.
fn parse_error(e: serde_json::Error, byte: u64) -> DataError {
    if e.is_io() {
        // A reader's own refusal (a limit, a cancel) passes through serde_json as I/O.
        return super::read_error(std::io::Error::from(e));
    }
    let at = Location {
        line: Some(e.line() as u64),
        byte: Some(byte),
        ..Location::default()
    };
    DataError::malformed(
        at,
        format!("{e}: a JSON export is an array of objects, one object, or one object per line"),
    )
}

/// The state of a record read member by member.
struct Reader<'a, 'm> {
    members: RefCell<&'a mut (dyn Members + 'm)>,
    bound: u64,
    mark: &'a Shared<u64>,
    read: &'a Shared<u64>,
    newlines: &'a Shared<u64>,
    failed: &'a RefCell<Option<DataError>>,
}

impl Reader<'_, '_> {
    fn here(&self) -> Here {
        Here {
            byte: self.read.get(),
            line: self.newlines.get() + 1,
        }
    }

    /// `done` of a hand-on: its refusal kept, and raised through serde as an error.
    fn kept<E: serde::de::Error>(&self, done: Result<(), DataError>) -> Result<(), E> {
        done.map_err(|err| {
            *self.failed.borrow_mut() = Some(err);
            E::custom("refused")
        })
    }

    /// A value of at most `bound` bytes begins here.
    fn begin_value(&self) {
        self.mark.set(self.read.get());
    }

    /// The refusal of a value past `bound` bytes, kept; `e` returned.
    fn over<E>(&self, e: E) -> E {
        let found = self.read.get() - self.mark.get();
        if found > self.bound && self.failed.borrow().is_none() {
            let at = Location {
                line: Some(self.newlines.get() + 1),
                record: Some(1),
                byte: Some(self.read.get()),
                ..Location::default()
            };
            *self.failed.borrow_mut() = Some(record_limit(self.bound, found, at));
        }
        e
    }
}

/// The member at `path` of a record read member by member.
struct Member<'r, 'a, 'm> {
    reader: &'r Reader<'a, 'm>,
    path: String,
}

impl<'de> DeserializeSeed<'de> for Member<'_, '_, '_> {
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(self, de: D) -> Result<(), D::Error> {
        if self.path.is_empty() {
            // The record itself: an object.
            return de.deserialize_map(self);
        }
        de.deserialize_any(self)
    }
}

impl Member<'_, '_, '_> {
    fn scalar<E: serde::de::Error>(self, value: Value) -> Result<(), E> {
        let done = self.reader.members.borrow_mut().scalar(self.path, value);
        self.reader.kept(done)
    }
}

impl<'de> Visitor<'de> for Member<'_, '_, '_> {
    type Value = ();

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let reader = self.reader;
        while let Some(key) = map.next_key::<String>()? {
            let mut path = self.path.clone();
            if !path.is_empty() {
                path.push('.');
            }
            path.push_str(&key);
            reader.begin_value();
            map.next_value_seed(Member { reader, path })
                .map_err(|e| reader.over(e))?;
        }
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let reader = self.reader;
        let begun = reader.members.borrow_mut().array(self.path, reader.here());
        let array = match begun {
            Ok(array) => array,
            Err(err) => return reader.kept(Err(err)),
        };
        let mut items = 0;
        loop {
            reader.begin_value();
            let Some(value) = seq.next_element::<Value>().map_err(|e| reader.over(e))? else {
                break;
            };
            let done = reader.members.borrow_mut().item(array, items, value, reader.here());
            reader.kept(done)?;
            items += 1;
        }
        reader.members.borrow_mut().array_end(array, items);
        Ok(())
    }

    fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<(), E> {
        self.scalar(Value::Bool(v))
    }

    fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<(), E> {
        self.scalar(Value::from(v))
    }

    fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<(), E> {
        self.scalar(Value::from(v))
    }

    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<(), E> {
        self.scalar(serde_json::Number::from_f64(v).map_or(Value::Null, Value::Number))
    }

    fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<(), E> {
        self.scalar(Value::String(v.to_owned()))
    }

    fn visit_string<E: serde::de::Error>(self, v: String) -> Result<(), E> {
        self.scalar(Value::String(v))
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<(), E> {
        self.scalar(Value::Null)
    }

    fn visit_none<E: serde::de::Error>(self) -> Result<(), E> {
        self.scalar(Value::Null)
    }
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
        at: Some(Box::new(at)),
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

/// Counts the bytes and lines read, and refuses a record past its bound.
struct Counted<R> {
    src: R,
    read: Rc<Shared<u64>>,
    mark: Rc<Shared<u64>>,
    newlines: Rc<Shared<u64>>,
    bound: u64,
}

impl<R> Counted<R> {
    fn new(src: R, bound: u64) -> Self {
        Self {
            src,
            read: Rc::default(),
            mark: Rc::default(),
            newlines: Rc::default(),
            bound,
        }
    }
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.read.get() - self.mark.get() > self.bound {
            return Err(std::io::Error::other(RECORD_LIMIT));
        }
        let n = self.src.read(buf)?;
        self.read.set(self.read.get() + n as u64);
        let lines = buf.get(..n).unwrap_or_default().iter().filter(|&&b| b == b'\n').count();
        self.newlines.set(self.newlines.get() + lines as u64);
        Ok(n)
    }
}
