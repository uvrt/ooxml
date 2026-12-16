//! A tool's typed field (phase 5, A3e): one argument of many items (`xlsx_write_table`'s
//! `rows`) read from the call's JSON straight into the tool's own values, never into a
//! [`Value`] tree. The rest of the call stays a small `Value`, taken as meant by the one
//! acceptance ([`crate::ToolSpec::accept_read`]); the field is checked by its reader as it is
//! read, which takes exactly what the schema's walk would take (a differential proves it).
//!
//! A field read apart travels beside the arguments as one [`Typed`], in the call's context:
//! the single carrier from the acceptance to the tool, which reads it through
//! [`crate::ToolArgs`]'s `from_taken` by its name and type ([`TypedField`]), never by
//! looking inside it. The record writes its digest and shape, and a way out its JSON
//! ([`whole`]), from the typed value: the bytes the field as a `Value` would write.
//!
//! Owns: [`FieldReader`], [`TypedValue`], [`Typed`], [`Read`] and the reading of a call's
//! text or value into one ([`crate::ToolSpec::read_text`], [`crate::ToolSpec::read_value`]).
//!
//! Must not: word a refusal: a call the reader does not take is refused by the walk over the
//! call as given, the one source of every refusal's words.

use crate::arg_path::ArgPath;
use crate::canonical::Canonical;
use crate::schema::Schema;
use crate::spec::ToolSpec;
use crate::types::{ArgError, ArgType};
use serde::de::{DeserializeSeed, MapAccess, Visitor};
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use std::any::Any;
use std::sync::Arc;

/// How a typed field is read: from its JSON text, or from a value given as one.
pub trait FieldReader: Send + Sync + 'static {
    /// The field read from its JSON `text`: `Ok(None)` where it is not of the form the
    /// schema takes (the walk over the call as given refuses it).
    ///
    /// # Errors
    /// The text is not JSON.
    fn take_text(&self, text: &str) -> Result<Option<Arc<dyn TypedValue>>, serde_json::Error>;

    /// The field read from `value`: `None` where it is not of the form the schema takes.
    fn take_value(&self, value: &Value) -> Option<Arc<dyn TypedValue>>;
}

/// A typed field's value: what the host needs of it besides its tool.
pub trait TypedValue: Send + Sync + std::fmt::Debug + 'static {
    /// Its JSON as taken (each object's members in the schema's order), as the field's
    /// `Value` would be written.
    fn write_json(&self, out: &mut Vec<u8>);

    /// Its canonical JSON ([`Canonical`]), as the field's `Value` would be written.
    fn canonical(&self, out: &mut Canonical);

    /// Its shape at `depth` ([`crate::canonical::shape_at`] of its `Value`).
    fn shape(&self, depth: usize) -> Value;

    /// Whether any of its texts holds `text`.
    fn holds_text(&self, text: &str) -> bool;

    /// Itself, for [`TypedField`] to read as its type.
    fn into_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync>;
}

/// A property's typed reader, as its schema's intent keeps it.
#[derive(Clone, Copy)]
pub struct TypedReader(pub &'static dyn FieldReader);

impl PartialEq for TypedReader {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::addr_eq(self.0, other.0)
    }
}

impl std::fmt::Debug for TypedReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TypedReader")
    }
}

/// A call's typed field, taken: its name, where it stands among the arguments taken (the
/// schema's order), and its value.
#[derive(Clone, Debug)]
pub struct Typed {
    name: String,
    at: usize,
    value: Arc<dyn TypedValue>,
}

impl Typed {
    pub(crate) fn new(name: &str, at: usize, value: Arc<dyn TypedValue>) -> Typed {
        Typed {
            name: name.to_owned(),
            at,
            value,
        }
    }

    /// The argument's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// How many of the arguments taken stand before it.
    #[must_use]
    pub fn at(&self) -> usize {
        self.at
    }

    /// Its canonical JSON written to `out`.
    pub fn canonical(&self, out: &mut Canonical) {
        self.value.canonical(out);
    }

    /// Its shape at `depth`.
    #[must_use]
    pub fn shape(&self, depth: usize) -> Value {
        self.value.shape(depth)
    }

    /// Whether any of its texts holds `text`.
    #[must_use]
    pub fn holds_text(&self, text: &str) -> bool {
        self.value.holds_text(text)
    }

    /// Its value as JSON (a record that logs it, a way out naming it).
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut out = Vec::new();
        self.value.write_json(&mut out);
        serde_json::from_slice(&out).unwrap_or(Value::Null)
    }
}

impl PartialEq for Typed {
    /// The same name and place, and the same JSON.
    fn eq(&self, other: &Self) -> bool {
        let json = |typed: &Typed| {
            let mut out = Vec::new();
            typed.value.write_json(&mut out);
            out
        };
        self.name == other.name && self.at == other.at && json(self) == json(other)
    }
}

/// The arguments `map` with their typed field written in where it was taken: the call's
/// arguments as one map, for what needs them whole (a logged record, a way out, a panic's).
#[must_use]
pub fn whole(map: &Map<String, Value>, typed: Option<&Typed>) -> Map<String, Value> {
    let mut out = map.clone();
    if let Some(typed) = typed {
        out.shift_insert(typed.at.min(out.len()), typed.name.clone(), typed.to_value());
    }
    out
}

/// [`whole`]'s JSON text, written without making the field a `Value`.
#[must_use]
pub fn whole_text(map: &Map<String, Value>, typed: Option<&Typed>) -> String {
    let Some(typed) = typed else {
        return serde_json::to_string(map).unwrap_or_default();
    };
    let mut out = vec![b'{'];
    let mut first = true;
    let mut member = |out: &mut Vec<u8>, key: &str| {
        if !first {
            out.push(b',');
        }
        first = false;
        let _ = serde_json::to_writer(&mut *out, key);
        out.push(b':');
    };
    for (index, (key, value)) in map.iter().enumerate() {
        if index == typed.at {
            member(&mut out, &typed.name);
            typed.value.write_json(&mut out);
        }
        member(&mut out, key);
        let _ = serde_json::to_writer(&mut out, value);
    }
    if typed.at >= map.len() {
        member(&mut out, &typed.name);
        typed.value.write_json(&mut out);
    }
    out.push(b'}');
    String::from_utf8(out).unwrap_or_default()
}

/// A typed field's type: its schema and its reader.
pub trait FieldType: TypedValue + Sized {
    /// Its schema (what the definition shows).
    fn schema() -> Schema;

    /// The problems of its schema's attributes ([`ArgType::definition_problems`]).
    #[must_use]
    fn definition_problems() -> Vec<String> {
        Vec::new()
    }

    /// Its reader.
    fn reader() -> &'static dyn FieldReader;
}

/// A typed field as a tool's arguments hold it ([`crate::ToolArgs`]'s `from_taken` reads it
/// from the call's [`Typed`]).
#[derive(Debug, Clone)]
pub struct TypedField<T>(Arc<T>);

impl<T> std::ops::Deref for TypedField<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> PartialEq for TypedField<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl<T: FieldType> ArgType for TypedField<T> {
    fn schema() -> Schema {
        T::schema()
    }

    fn definition_problems() -> Vec<String> {
        T::definition_problems()
    }

    fn typed_reader() -> Option<TypedReader> {
        Some(TypedReader(T::reader()))
    }

    fn from_arg_at(_value: &Value, at: ArgPath<'_>) -> Result<Self, ArgError> {
        // (the field is read apart, never left in the arguments)
        Err(ArgError::new(at, "read apart, as a typed field"))
    }

    fn from_typed(typed: &Typed, at: ArgPath<'_>) -> Result<Self, ArgError> {
        Arc::clone(&typed.value)
            .into_any()
            .downcast::<T>()
            .map(TypedField)
            .map_err(|_| ArgError::new(at, "the field's own type"))
    }
}

/// A call's arguments as read for their tool, before they are taken as meant.
#[derive(Debug)]
pub enum Read {
    /// As given, its typed field (if any) in it: the tool has none, the call gives none,
    /// or its reader does not take it (the walk refuses it), or the arguments are no object.
    Whole(Value),
    /// The arguments but the typed field `name`, and the field read.
    Apart {
        /// The other arguments, in the order given.
        rest: Map<String, Value>,
        /// The field's name.
        name: String,
        /// The field.
        value: Arc<dyn TypedValue>,
    },
}

impl Read {
    /// The arguments as one value, a field read apart written back in last.
    #[must_use]
    pub fn into_value(self) -> Value {
        match self {
            Read::Whole(value) => value,
            Read::Apart { mut rest, name, value } => {
                let typed = Typed::new(&name, rest.len(), value);
                rest.insert(name, typed.to_value());
                Value::Object(rest)
            }
        }
    }
}

impl ToolSpec {
    /// The typed field of this tool, if it has one: its name and reader.
    #[must_use]
    pub fn typed_field(&self) -> Option<(&str, &'static dyn FieldReader)> {
        self.arguments
            .properties()
            .iter()
            .find_map(|p| p.intent.typed.map(|reader| (p.name.as_str(), reader.0)))
    }

    /// `arguments` read for this tool: its typed field read apart where its reader takes it.
    #[must_use]
    pub fn read_value(&self, arguments: Value) -> Read {
        let Some((name, reader)) = self.typed_field() else {
            return Read::Whole(arguments);
        };
        let Value::Object(mut map) = arguments else {
            return Read::Whole(arguments);
        };
        let read = match map.get(name) {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => from_string(reader, text),
            Some(value) => reader.take_value(value),
        };
        match read {
            Some(value) => {
                map.shift_remove(name);
                Read::Apart {
                    rest: map,
                    name: name.to_owned(),
                    value,
                }
            }
            None => Read::Whole(Value::Object(map)),
        }
    }

    /// The arguments' JSON `text` read for this tool, its typed field never made a `Value`:
    /// what [`ToolSpec::read_value`] reads of the text's value.
    ///
    /// # Errors
    /// The text is not JSON.
    pub fn read_text(&self, text: &str) -> Result<Read, serde_json::Error> {
        let Some((name, reader)) = self.typed_field().filter(|_| text.trim_start().starts_with('{')) else {
            return serde_json::from_str(text).map(Read::Whole);
        };
        let mut de = serde_json::Deserializer::from_str(text);
        let (mut map, raw) = Root { name }.deserialize(&mut de)?;
        de.end()?;
        let Some(raw) = raw else {
            return Ok(Read::Whole(Value::Object(map)));
        };
        let field = raw.get();
        let read = match field.as_bytes().first() {
            Some(b'n') => None,
            Some(b'"') => from_string(reader, &serde_json::from_str::<String>(field)?),
            _ => reader.take_text(field)?,
        };
        Ok(match read {
            Some(value) => {
                map.shift_remove(name);
                Read::Apart {
                    rest: map,
                    name: name.to_owned(),
                    value,
                }
            }
            None => {
                // (in place of the placeholder that kept its position)
                map.insert(name.to_owned(), serde_json::from_str(field)?);
                Read::Whole(Value::Object(map))
            }
        })
    }
}

/// A typed field given as a string holding its JSON, as the acceptance reads an array given
/// so (`json_strings`, an unescaped `\v` read as U+000B where the text alone is no JSON).
fn from_string(reader: &dyn FieldReader, text: &str) -> Option<Arc<dyn TypedValue>> {
    let text = text.trim();
    if !text.starts_with('[') {
        return None;
    }
    match reader.take_text(text) {
        Ok(read) => read,
        Err(_) => reader.take_text(&crate::intent::vertical_tabs(text)).ok().flatten(),
    }
}

/// The arguments object read with the member `name` kept as its text, a null in its place
/// (so the members keep the order a `Value` gives them, a repeated name the last value).
struct Root<'n> {
    name: &'n str,
}

impl<'de> DeserializeSeed<'de> for Root<'_> {
    type Value = (Map<String, Value>, Option<&'de RawValue>);

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Root<'_> {
    type Value = (Map<String, Value>, Option<&'de RawValue>);

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
        let mut map = Map::new();
        let mut raw = None;
        while let Some(key) = access.next_key::<String>()? {
            if key == self.name {
                raw = Some(access.next_value::<&'de RawValue>()?);
                map.insert(key, Value::Null);
            } else {
                let value = access.next_value()?;
                map.insert(key, value);
            }
        }
        Ok((map, raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The client's text, kept as given by the host's [`crate::Given`], reads back as the
    /// value the binding read: a repeated name its last value in its first place, numbers in
    /// any form as the same numbers.
    #[test]
    fn a_text_read_back_is_the_value_read() {
        let text = r#"{"b": 1, "a": 2.50, "b": 3E2, "c": [1.0e0, -0, 9007199254740993, 1e-7], "a": "x"}"#;
        let value: Value = serde_json::from_str(text).unwrap_or_default();
        let given = crate::Given::of_text("t", text.to_owned());
        assert_eq!(Value::Object(given.arguments().clone()), value);
        assert_eq!(
            serde_json::to_string(&value).unwrap_or_default(),
            r#"{"b":300.0,"a":"x","c":[1.0,-0.0,9007199254740993,1e-7]}"#
        );
    }
}
