//! Owns: `xlsx_write_table`'s `rows` as a typed field ([`TableRows`], phase 5, A3e): read
//! from the call's JSON straight into cells, one small value each, never a `Value` tree; the
//! reader takes exactly what the definition's walk takes (`{}` blank, a member `null` as not
//! given; `tests::the_reader_takes_what_the_walk_takes`), and writes back the JSON, the
//! canonical text and the shape the walk's value would.
//!
//! Must not: read a cell's meaning (blank, text "" as blank, one value only): the handler's.

use super::write_table::WriteTableRows;
use ooxml_tools::canonical::{array_shape, shape_at, Canonical};
use ooxml_tools::schema::Schema;
use ooxml_tools::serde_json::{self, Number, Value};
use ooxml_tools::typed::{FieldReader, FieldType, TypedValue};
use ooxml_tools::ArgType;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::any::Any;
use std::fmt;
use std::sync::Arc;

/// A cell's member: one of the definition's names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    /// `text`.
    Text,
    /// `number`.
    Number,
    /// `bool`.
    Bool,
    /// `date`.
    Date,
    /// `formula`.
    Formula,
    /// `markdown`.
    Markdown,
    /// `blank`.
    Blank,
}

impl Field {
    /// Every member, in the definition's order (the order a cell is taken in).
    pub const ALL: [Field; 7] = [
        Field::Text,
        Field::Number,
        Field::Bool,
        Field::Date,
        Field::Formula,
        Field::Markdown,
        Field::Blank,
    ];

    /// Its name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Field::Text => "text",
            Field::Number => "number",
            Field::Bool => "bool",
            Field::Date => "date",
            Field::Formula => "formula",
            Field::Markdown => "markdown",
            Field::Blank => "blank",
        }
    }

    /// The member `name` names.
    fn named(name: &str) -> Option<Field> {
        Field::ALL.into_iter().find(|field| field.name() == name)
    }

    /// Whether `scalar` is of its kind.
    fn takes(self, scalar: Scalar) -> Option<Member> {
        match (self, scalar) {
            (Field::Number, Scalar::Number(n)) => Some(Member::Number(n)),
            (Field::Bool | Field::Blank, Scalar::Bool(b)) => Some(Member::Bool(b)),
            (Field::Text | Field::Date | Field::Formula | Field::Markdown, Scalar::Str(text)) => {
                Some(Member::Str(text.into_boxed_str()))
            }
            _ => None,
        }
    }
}

/// One cell of `rows` as taken: no member, one, or several (in the definition's order).
#[derive(Debug, Clone, PartialEq)]
pub enum CellIn {
    /// `{}`: no member given (or each `null`).
    Empty,
    /// One member.
    One((Field, Member)),
    /// More than one member, each as given, in the definition's order.
    Several(Box<[(Field, Member)]>),
}

/// One member's value, as given.
#[derive(Debug, Clone, PartialEq)]
pub enum Member {
    /// A text member's.
    Str(Box<str>),
    /// `number`'s, as JSON gave it (a whole number apart from a float).
    Number(Number),
    /// `bool`'s or `blank`'s.
    Bool(bool),
}

impl CellIn {
    /// A cell of the members `given`, by [`Field::ALL`]'s order.
    fn of(given: [Option<Member>; 7]) -> CellIn {
        let mut members = Field::ALL.into_iter().zip(given).filter_map(|(f, m)| m.map(|m| (f, m)));
        let Some(first) = members.next() else {
            return CellIn::Empty;
        };
        match members.next() {
            None => CellIn::One(first),
            Some(second) => CellIn::Several([first, second].into_iter().chain(members).collect()),
        }
    }

    /// Its members, in the definition's order.
    #[must_use]
    pub fn members(&self) -> &[(Field, Member)] {
        match self {
            CellIn::Empty => &[],
            CellIn::One(member) => std::slice::from_ref(member),
            CellIn::Several(members) => members,
        }
    }

    /// Its JSON as taken.
    fn write_json(&self, out: &mut Vec<u8>) {
        out.push(b'{');
        for (k, (field, member)) in self.members().iter().enumerate() {
            if k > 0 {
                out.push(b',');
            }
            out.push(b'"');
            out.extend_from_slice(field.name().as_bytes());
            out.extend_from_slice(b"\":");
            // (writing to a Vec cannot fail)
            let _ = match member {
                Member::Str(text) => serde_json::to_writer(&mut *out, &**text),
                Member::Number(n) => serde_json::to_writer(&mut *out, n),
                Member::Bool(b) => serde_json::to_writer(&mut *out, b),
            };
        }
        out.push(b'}');
    }

    /// Its canonical JSON: its members in the order of their names.
    fn canonical(&self, out: &mut Canonical) {
        let mut members: Vec<&(Field, Member)> = Vec::new();
        let members = match self.members() {
            [one] => std::slice::from_ref(one),
            several => {
                members.extend(several);
                members.sort_by_key(|(field, _)| field.name());
                return Self::canonical_of(members.into_iter(), out);
            }
        };
        Self::canonical_of(members.iter(), out);
    }

    fn canonical_of<'m>(members: impl Iterator<Item = &'m (Field, Member)>, out: &mut Canonical) {
        out.push(b"{");
        for (k, (field, member)) in members.enumerate() {
            if k > 0 {
                out.push(b",");
            }
            out.push(b"\"");
            out.push(field.name().as_bytes());
            out.push(b"\":");
            match member {
                Member::Str(text) => out.string(text),
                Member::Number(n) => out.number(n),
                Member::Bool(true) => out.push(b"true"),
                Member::Bool(false) => out.push(b"false"),
            }
        }
        out.push(b"}");
    }

    /// Whether a text member holds `text`.
    fn holds_text(&self, text: &str) -> bool {
        self.members()
            .iter()
            .any(|(_, member)| matches!(member, Member::Str(t) if t.contains(text)))
    }

    /// Its value as taken.
    fn to_value(&self) -> Value {
        let members = self.members().iter().map(|(field, member)| {
            let value = match member {
                Member::Str(t) => Value::from(&**t),
                Member::Number(n) => Value::Number(n.clone()),
                Member::Bool(b) => Value::Bool(*b),
            };
            (field.name().to_owned(), value)
        });
        Value::Object(members.collect())
    }
}

/// `xlsx_write_table`'s `rows`, taken: each row's cells.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableRows {
    rows: Vec<Vec<CellIn>>,
}

impl TableRows {
    /// The rows.
    #[must_use]
    pub fn rows(&self) -> &[Vec<CellIn>] {
        &self.rows
    }

    /// `value` read as rows; `None` where the walk would refuse it.
    #[must_use]
    pub fn of_value(value: &Value) -> Option<TableRows> {
        RowsSeed.deserialize(value).ok().flatten()
    }
}

impl TypedValue for TableRows {
    fn write_json(&self, out: &mut Vec<u8>) {
        out.push(b'[');
        for (r, row) in self.rows.iter().enumerate() {
            if r > 0 {
                out.push(b',');
            }
            out.push(b'[');
            for (c, cell) in row.iter().enumerate() {
                if c > 0 {
                    out.push(b',');
                }
                cell.write_json(out);
            }
            out.push(b']');
        }
        out.push(b']');
    }

    fn canonical(&self, out: &mut Canonical) {
        out.push(b"[");
        for (r, row) in self.rows.iter().enumerate() {
            if r > 0 {
                out.push(b",");
            }
            out.push(b"[");
            for (c, cell) in row.iter().enumerate() {
                if c > 0 {
                    out.push(b",");
                }
                cell.canonical(out);
            }
            out.push(b"]");
        }
        out.push(b"]");
    }

    fn shape(&self, depth: usize) -> Value {
        let first = || {
            let row = self.rows.first().map(|row| row.iter().map(CellIn::to_value).collect());
            shape_at(&Value::Array(row.unwrap_or_default()), depth + 1)
        };
        array_shape(first, self.rows.len(), depth)
    }

    fn holds_text(&self, text: &str) -> bool {
        self.rows.iter().flatten().any(|cell| cell.holds_text(text))
    }

    fn into_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync> {
        self
    }
}

impl FieldType for TableRows {
    fn schema() -> Schema {
        <Vec<Vec<WriteTableRows>>>::schema()
    }

    fn definition_problems() -> Vec<String> {
        <Vec<Vec<WriteTableRows>>>::definition_problems()
    }

    fn reader() -> &'static dyn FieldReader {
        &Reader
    }
}

/// [`TableRows`]' reader.
struct Reader;

impl FieldReader for Reader {
    fn take_text(&self, text: &str) -> Result<Option<Arc<dyn TypedValue>>, serde_json::Error> {
        let mut de = serde_json::Deserializer::from_str(text);
        let rows = RowsSeed.deserialize(&mut de)?;
        de.end()?;
        Ok(rows.map(|rows| Arc::new(rows) as Arc<dyn TypedValue>))
    }

    fn take_value(&self, value: &Value) -> Option<Arc<dyn TypedValue>> {
        TableRows::of_value(value).map(|rows| Arc::new(rows) as Arc<dyn TypedValue>)
    }
}

/// What is read where the walk would refuse: `None`, the rest only read past.
type Taken<T> = Option<T>;

/// A visitor's answer to a scalar where it takes a container: not taken.
macro_rules! not_scalars {
    () => {
        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
            Ok(None)
        }
    };
}

/// A visitor's answer to an array where it takes an object: not taken, read past.
macro_rules! not_seq {
    () => {
        fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
            drain_seq(seq)?;
            Ok(None)
        }
    };
}

/// A visitor's answer to an object where it takes an array: not taken, read past.
macro_rules! not_map {
    () => {
        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
            drain_map(map)?;
            Ok(None)
        }
    };
}

/// The rows: an array of arrays of cells.
struct RowsSeed;

impl<'de> DeserializeSeed<'de> for RowsSeed {
    type Value = Taken<TableRows>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for RowsSeed {
    type Value = Taken<TableRows>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("rows")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut rows = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(row) = seq.next_element_seed(RowSeed)? {
            let Some(row) = row else {
                drain_seq(seq)?;
                return Ok(None);
            };
            rows.push(row);
        }
        Ok(Some(TableRows { rows }))
    }

    not_scalars!();
    not_map!();
}

/// One row: an array of cells.
struct RowSeed;

impl<'de> DeserializeSeed<'de> for RowSeed {
    type Value = Taken<Vec<CellIn>>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for RowSeed {
    type Value = Taken<Vec<CellIn>>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a row")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut cells = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(cell) = seq.next_element_seed(CellSeed)? {
            let Some(cell) = cell else {
                drain_seq(seq)?;
                return Ok(None);
            };
            cells.push(cell);
        }
        Ok(Some(cells))
    }

    not_scalars!();
    not_map!();
}

/// One cell: an object of [`Field`]s.
struct CellSeed;

impl<'de> DeserializeSeed<'de> for CellSeed {
    type Value = Taken<CellIn>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for CellSeed {
    type Value = Taken<CellIn>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a cell")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut given: [Option<Member>; 7] = Default::default();
        while let Some(field) = map.next_key_seed(KeySeed)? {
            let scalar = map.next_value_seed(ScalarSeed)?;
            // a member taken only of its kind; `null`, as not given (a repeated name: its last)
            let member = match (field, scalar) {
                (Some(_), Scalar::Null) => None,
                (Some(field), scalar) => match field.takes(scalar) {
                    Some(member) => Some(member),
                    None => {
                        drain_map(map)?;
                        return Ok(None);
                    }
                },
                (None, _) => {
                    drain_map(map)?;
                    return Ok(None);
                }
            };
            if let Some(slot) = field.and_then(|f| given.get_mut(f as usize)) {
                *slot = member;
            }
        }
        Ok(Some(CellIn::of(given)))
    }

    not_scalars!();
    not_seq!();
}

/// A cell's member name: the member, `None` for another name.
struct KeySeed;

impl<'de> DeserializeSeed<'de> for KeySeed {
    type Value = Option<Field>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_str(self)
    }
}

impl Visitor<'_> for KeySeed {
    type Value = Option<Field>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a name")
    }

    fn visit_str<E: serde::de::Error>(self, name: &str) -> Result<Self::Value, E> {
        Ok(Field::named(name))
    }
}

/// A member's value as given: a scalar, or anything else (read past).
enum Scalar {
    Null,
    Bool(bool),
    Number(Number),
    Str(String),
    Other,
}

struct ScalarSeed;

impl<'de> DeserializeSeed<'de> for ScalarSeed {
    type Value = Scalar;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for ScalarSeed {
    type Value = Scalar;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a value")
    }

    fn visit_unit<E>(self) -> Result<Scalar, E> {
        Ok(Scalar::Null)
    }

    fn visit_none<E>(self) -> Result<Scalar, E> {
        Ok(Scalar::Null)
    }

    fn visit_bool<E>(self, b: bool) -> Result<Scalar, E> {
        Ok(Scalar::Bool(b))
    }

    fn visit_u64<E>(self, n: u64) -> Result<Scalar, E> {
        Ok(Scalar::Number(n.into()))
    }

    fn visit_i64<E>(self, n: i64) -> Result<Scalar, E> {
        Ok(Scalar::Number(n.into()))
    }

    fn visit_f64<E>(self, n: f64) -> Result<Scalar, E> {
        Ok(Number::from_f64(n).map_or(Scalar::Null, Scalar::Number))
    }

    fn visit_str<E>(self, text: &str) -> Result<Scalar, E> {
        Ok(Scalar::Str(text.to_owned()))
    }

    fn visit_string<E>(self, text: String) -> Result<Scalar, E> {
        Ok(Scalar::Str(text))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Scalar, A::Error> {
        drain_seq(seq)?;
        Ok(Scalar::Other)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Scalar, A::Error> {
        drain_map(map)?;
        Ok(Scalar::Other)
    }
}

/// The rest of a sequence read past (still read: a fault later in the text is no JSON).
fn drain_seq<'de, A: SeqAccess<'de>>(mut seq: A) -> Result<(), A::Error> {
    while seq.next_element::<IgnoredAny>()?.is_some() {}
    Ok(())
}

/// The rest of a map read past.
fn drain_map<'de, A: MapAccess<'de>>(mut map: A) -> Result<(), A::Error> {
    while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
    Ok(())
}

#[cfg(test)]
#[path = "table_rows_tests.rs"]
mod tests;
