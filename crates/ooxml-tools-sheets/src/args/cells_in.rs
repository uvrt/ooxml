//! Owns: `xlsx_set_cells`' `cells` as a typed field ([`CellsIn`], phase 5, A3f): read from the
//! call's JSON straight into items, never a `Value` tree of them. The reader takes exactly what
//! the definition's walk takes (an address, each member of its kind, a member `null` as not
//! given, `row` a whole number read as one, `expect` one of its values, `comment` with its
//! `text`; `tests::the_reader_takes_what_the_walk_takes`), and writes back the JSON, the
//! canonical text and the shape the walk's value would.
//!
//! Must not: read an item's meaning (one value only, a note alone): the handler's.

use super::seed::{array_of, drain_map, NameSeed, Names, Part, Seed};
use super::set_cells::{SetCellsCells, SetCellsComment, SetCellsExpect};
use ooxml_tools::canonical::{array_shape, shape_at, Canonical};
use ooxml_tools::schema::Schema;
use ooxml_tools::serde_json::{self, Map, Number, Value};
use ooxml_tools::typed::{FieldReader, FieldType, TypedValue};
use ooxml_tools::ArgType;
use serde::de::{DeserializeSeed, MapAccess, SeqAccess};
use std::any::Any;
use std::sync::Arc;

/// `xlsx_set_cells`' `cells`, taken: its items in order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CellsIn {
    items: Vec<CellItem>,
}

impl std::ops::Deref for CellsIn {
    type Target = [CellItem];

    fn deref(&self) -> &[CellItem] {
        &self.items
    }
}

/// One item of `cells` as taken: the definition's `SetCellsCells`, a number as JSON gave it.
#[allow(missing_docs)]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CellItem {
    pub address: String,
    pub text: Option<String>,
    /// As JSON gave it (a whole number apart from a float, exact past 2^53).
    pub number: Option<Number>,
    pub bool: Option<bool>,
    pub date: Option<String>,
    pub format: Option<String>,
    pub formula: Option<String>,
    pub blank: Option<bool>,
    pub markdown: Option<String>,
    pub expect: Option<SetCellsExpect>,
    pub expect_value: Option<String>,
    /// A whole number, as the walk takes it (`3.0` as `3`); a whole number past `i64`'s
    /// range as given.
    pub row: Option<Number>,
    pub comment: Option<SetCellsComment>,
}

/// An item's member names, in the definition's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Name {
    Address,
    Text,
    Number,
    Bool,
    Date,
    Format,
    Formula,
    Blank,
    Markdown,
    Expect,
    ExpectValue,
    Row,
    Comment,
}

impl Name {
    /// Every member, in the definition's order.
    const ALL: [Name; 13] = [
        Name::Address,
        Name::Text,
        Name::Number,
        Name::Bool,
        Name::Date,
        Name::Format,
        Name::Formula,
        Name::Blank,
        Name::Markdown,
        Name::Expect,
        Name::ExpectValue,
        Name::Row,
        Name::Comment,
    ];

    /// Every member, in the order of their names (the canonical text's).
    const SORTED: [Name; 13] = [
        Name::Address,
        Name::Blank,
        Name::Bool,
        Name::Comment,
        Name::Date,
        Name::Expect,
        Name::ExpectValue,
        Name::Format,
        Name::Formula,
        Name::Markdown,
        Name::Number,
        Name::Row,
        Name::Text,
    ];

    fn name(self) -> &'static str {
        match self {
            Name::Address => "address",
            Name::Text => "text",
            Name::Number => "number",
            Name::Bool => "bool",
            Name::Date => "date",
            Name::Format => "format",
            Name::Formula => "formula",
            Name::Blank => "blank",
            Name::Markdown => "markdown",
            Name::Expect => "expect",
            Name::ExpectValue => "expect_value",
            Name::Row => "row",
            Name::Comment => "comment",
        }
    }
}

impl Names for Name {
    fn named(name: &str) -> Option<Name> {
        Name::ALL.into_iter().find(|n| n.name() == name)
    }
}

/// One member's value, as an item holds it.
enum Held<'a> {
    Str(&'a str),
    Number(&'a Number),
    Bool(bool),
    Comment(&'a SetCellsComment),
}

/// `expect`'s values, as the definition names them.
const EXPECTS: [(&str, SetCellsExpect); 7] = [
    ("empty", SetCellsExpect::Empty),
    ("blank", SetCellsExpect::Blank),
    ("text", SetCellsExpect::Text),
    ("number", SetCellsExpect::Number),
    ("bool", SetCellsExpect::Bool),
    ("error", SetCellsExpect::Error),
    ("formula", SetCellsExpect::Formula),
];

fn expect_name(expect: SetCellsExpect) -> &'static str {
    EXPECTS
        .iter()
        .find(|(_, e)| *e == expect)
        .map_or("empty", |(name, _)| name)
}

impl CellItem {
    /// The member `name` as held, if given.
    fn held(&self, name: Name) -> Option<Held<'_>> {
        fn text(t: &Option<String>) -> Option<Held<'_>> {
            t.as_deref().map(Held::Str)
        }
        match name {
            Name::Address => Some(Held::Str(&self.address)),
            Name::Text => text(&self.text),
            Name::Number => self.number.as_ref().map(Held::Number),
            Name::Bool => self.bool.map(Held::Bool),
            Name::Date => text(&self.date),
            Name::Format => text(&self.format),
            Name::Formula => text(&self.formula),
            Name::Blank => self.blank.map(Held::Bool),
            Name::Markdown => text(&self.markdown),
            Name::Expect => self.expect.map(|e| Held::Str(expect_name(e))),
            Name::ExpectValue => text(&self.expect_value),
            Name::Row => self.row.as_ref().map(Held::Number),
            Name::Comment => self.comment.as_ref().map(Held::Comment),
        }
    }

    /// Its JSON as taken: its members in the definition's order.
    fn write_json(&self, out: &mut Vec<u8>) {
        out.push(b'{');
        let mut first = true;
        for name in Name::ALL {
            let Some(held) = self.held(name) else { continue };
            if !first {
                out.push(b',');
            }
            first = false;
            out.push(b'"');
            out.extend_from_slice(name.name().as_bytes());
            out.extend_from_slice(b"\":");
            // (writing to a Vec cannot fail)
            let _ = match held {
                Held::Str(t) => serde_json::to_writer(&mut *out, t),
                Held::Number(n) => serde_json::to_writer(&mut *out, n),
                Held::Bool(b) => serde_json::to_writer(&mut *out, &b),
                Held::Comment(c) => serde_json::to_writer(&mut *out, &comment_value(c)),
            };
        }
        out.push(b'}');
    }

    /// Its canonical JSON: its members in the order of their names.
    fn canonical(&self, out: &mut Canonical) {
        out.push(b"{");
        let mut first = true;
        for name in Name::SORTED {
            let Some(held) = self.held(name) else { continue };
            if !first {
                out.push(b",");
            }
            first = false;
            out.push(b"\"");
            out.push(name.name().as_bytes());
            out.push(b"\":");
            match held {
                Held::Str(t) => out.string(t),
                Held::Number(n) => out.number(n),
                Held::Bool(true) => out.push(b"true"),
                Held::Bool(false) => out.push(b"false"),
                Held::Comment(c) => out.object(&comment_value(c)),
            }
        }
        out.push(b"}");
    }

    /// Whether a text member holds `text`.
    fn holds_text(&self, text: &str) -> bool {
        Name::ALL.into_iter().any(|name| match self.held(name) {
            Some(Held::Str(t)) => t.contains(text),
            Some(Held::Comment(c)) => c.text.contains(text) || c.author.as_deref().is_some_and(|a| a.contains(text)),
            _ => false,
        })
    }

    /// Its value as taken.
    fn to_value(&self) -> Value {
        let mut out = Map::new();
        for name in Name::ALL {
            let value = match self.held(name) {
                None => continue,
                Some(Held::Str(t)) => Value::from(t),
                Some(Held::Number(n)) => Value::Number(n.clone()),
                Some(Held::Bool(b)) => Value::Bool(b),
                Some(Held::Comment(c)) => Value::Object(comment_value(c)),
            };
            out.insert(name.name().to_owned(), value);
        }
        Value::Object(out)
    }

    /// The member `name` set to `value` as the walk takes it (`null`: not given); `false`
    /// where the walk refuses it.
    fn set(&mut self, name: Name, value: Value) -> bool {
        fn text(slot: &mut Option<String>, value: Value) -> bool {
            match value {
                Value::Null => *slot = None,
                Value::String(t) => *slot = Some(t),
                _ => return false,
            }
            true
        }
        fn flag(slot: &mut Option<bool>, value: &Value) -> bool {
            match value {
                Value::Null => *slot = None,
                Value::Bool(b) => *slot = Some(*b),
                _ => return false,
            }
            true
        }
        match name {
            // (read by [`Item`], required)
            Name::Address => return false,
            Name::Text => return text(&mut self.text, value),
            Name::Date => return text(&mut self.date, value),
            Name::Format => return text(&mut self.format, value),
            Name::Formula => return text(&mut self.formula, value),
            Name::Markdown => return text(&mut self.markdown, value),
            Name::ExpectValue => return text(&mut self.expect_value, value),
            Name::Bool => return flag(&mut self.bool, &value),
            Name::Blank => return flag(&mut self.blank, &value),
            Name::Number => match value {
                Value::Null => self.number = None,
                Value::Number(n) => self.number = Some(n),
                _ => return false,
            },
            Name::Expect => match value {
                Value::Null => self.expect = None,
                Value::String(t) => match EXPECTS.iter().find(|(name, _)| *name == t) {
                    Some((_, e)) => self.expect = Some(*e),
                    None => return false,
                },
                _ => return false,
            },
            Name::Row => match value {
                Value::Null => self.row = None,
                Value::Number(n) => match whole(n) {
                    Some(n) => self.row = Some(n),
                    None => return false,
                },
                _ => return false,
            },
            Name::Comment => match value {
                Value::Null => self.comment = None,
                Value::Object(map) => match comment_of(map) {
                    Some(c) => self.comment = Some(c),
                    None => return false,
                },
                _ => return false,
            },
        }
        true
    }
}

/// A whole number as the walk takes it: a float with no fraction as an integer (saturating, as
/// the walk does), an integer as given; `None` for any other float.
fn whole(n: Number) -> Option<Number> {
    if !n.is_f64() {
        return Some(n);
    }
    let float = n.as_f64().unwrap_or(f64::NAN);
    if float.fract() != 0.0 || !float.is_finite() {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)] // whole and finite, as the walk reads it
    let int = float as i64;
    Some(int.into())
}

/// A note as the walk takes it: `text` a string, `author` a string or `null`, no other member.
fn comment_of(map: Map<String, Value>) -> Option<SetCellsComment> {
    let mut text = None;
    let mut author = None;
    for (key, value) in map {
        match (key.as_str(), value) {
            ("text", Value::String(t)) => text = Some(t),
            ("author", Value::String(a)) => author = Some(a),
            ("text" | "author", Value::Null) => {}
            _ => return None,
        }
    }
    Some(SetCellsComment { text: text?, author })
}

/// A note as the walk's value holds it: `text`, then `author` where given.
fn comment_value(comment: &SetCellsComment) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("text".into(), Value::from(comment.text.as_str()));
    if let Some(author) = &comment.author {
        out.insert("author".into(), Value::from(author.as_str()));
    }
    out
}

impl CellsIn {
    /// `value` read as cells; `None` where the walk would refuse it.
    #[must_use]
    pub fn of_value(value: &Value) -> Option<CellsIn> {
        let items = Seed::<Items>::new().deserialize(value).ok().flatten()?;
        Some(CellsIn { items })
    }
}

impl TypedValue for CellsIn {
    fn write_json(&self, out: &mut Vec<u8>) {
        out.push(b'[');
        for (k, item) in self.items.iter().enumerate() {
            if k > 0 {
                out.push(b',');
            }
            item.write_json(out);
        }
        out.push(b']');
    }

    fn canonical(&self, out: &mut Canonical) {
        out.push(b"[");
        for (k, item) in self.items.iter().enumerate() {
            if k > 0 {
                out.push(b",");
            }
            item.canonical(out);
        }
        out.push(b"]");
    }

    fn shape(&self, depth: usize) -> Value {
        let first = || {
            shape_at(
                &self.items.first().map(CellItem::to_value).unwrap_or_default(),
                depth + 1,
            )
        };
        array_shape(first, self.items.len(), depth)
    }

    fn holds_text(&self, text: &str) -> bool {
        self.items.iter().any(|item| item.holds_text(text))
    }

    fn into_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync> {
        self
    }
}

impl FieldType for CellsIn {
    fn schema() -> Schema {
        <Vec<SetCellsCells>>::schema()
    }

    fn definition_problems() -> Vec<String> {
        <Vec<SetCellsCells>>::definition_problems()
    }

    fn reader() -> &'static dyn FieldReader {
        &Reader
    }
}

/// [`CellsIn`]' reader.
struct Reader;

impl FieldReader for Reader {
    fn take_text(&self, text: &str) -> Result<Option<Arc<dyn TypedValue>>, serde_json::Error> {
        let mut de = serde_json::Deserializer::from_str(text);
        let items = Seed::<Items>::new().deserialize(&mut de)?;
        de.end()?;
        Ok(items.map(|items| Arc::new(CellsIn { items }) as Arc<dyn TypedValue>))
    }

    fn take_value(&self, value: &Value) -> Option<Arc<dyn TypedValue>> {
        CellsIn::of_value(value).map(|cells| Arc::new(cells) as Arc<dyn TypedValue>)
    }
}

/// The items: an array of at least one item.
struct Items;
/// One item: an object of [`Name`]s.
struct Item;

impl Part for Items {
    type Out = Vec<CellItem>;

    fn of_seq<'de, A: SeqAccess<'de>>(seq: A) -> Result<Option<Self::Out>, A::Error> {
        // (`minItems` 1)
        Ok(array_of::<Item, A>(seq)?.filter(|items| !items.is_empty()))
    }
}

impl Part for Item {
    type Out = CellItem;

    fn of_map<'de, A: MapAccess<'de>>(mut map: A) -> Result<Option<CellItem>, A::Error> {
        let mut item = CellItem::default();
        // (`address` required: `null` is none given)
        let mut address = None;
        while let Some(name) = map.next_key_seed(NameSeed::<Name>::new())? {
            let taken = match name {
                Some(Name::Address) => match map.next_value()? {
                    Value::Null => {
                        address = None;
                        true
                    }
                    Value::String(t) => {
                        address = Some(t);
                        true
                    }
                    _ => false,
                },
                Some(name) => {
                    let value: Value = map.next_value()?;
                    item.set(name, value)
                }
                None => {
                    map.next_value::<serde::de::IgnoredAny>()?;
                    false
                }
            };
            if !taken {
                drain_map(map)?;
                return Ok(None);
            }
        }
        Ok(address.map(|address| CellItem { address, ..item }))
    }
}

#[cfg(test)]
#[path = "cells_in_tests.rs"]
mod tests;
