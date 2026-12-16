//! A call's arguments as its record keeps them without their content: their canonical JSON
//! hashed as it is written ([`Canonical`]: keys sorted, non-ASCII kept, numbers as Python
//! prints them) and their shape ([`shape_at`]). Here, not in the host, so a typed field
//! ([`crate::typed::TypedValue`]) writes its own part of both, byte for byte what its value
//! as JSON would write.
//!
//! Owns: the canonical text and the shape.
//!
//! Must not: keep the text: it is hashed as it is written.

use ooxml_base::sha256::Sha256;
use serde_json::{Map, Number, Value};
use std::fmt::Write as _;

/// The canonical JSON text of a value, hashed as it is written: written to a small buffer,
/// the buffer added to the hash whenever it fills, so no text of the whole is kept.
#[derive(Default)]
pub struct Canonical {
    hash: Sha256,
    buffer: Vec<u8>,
    /// A float's text, written in place for each.
    float: String,
}

/// The bytes the buffer holds before they are hashed.
const CANONICAL_BUFFER: usize = 8 << 10;

/// One more member of an object: its key and what writes its value.
pub type Extra<'a> = (&'a str, &'a dyn Fn(&mut Canonical));

impl Canonical {
    /// `bytes`, written as they are (JSON punctuation, or a key known to need no escape).
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
        if self.buffer.len() >= CANONICAL_BUFFER {
            self.hash.update(&self.buffer);
            self.buffer.clear();
        }
    }

    /// `text` as a JSON string, escaped.
    pub fn string(&mut self, text: &str) {
        // (writing to a Vec cannot fail)
        let _ = serde_json::to_writer(&mut self.buffer, text);
        self.push(&[]);
    }

    /// A string, boolean or null as JSON text.
    fn scalar(&mut self, value: &Value) {
        let _ = serde_json::to_writer(&mut self.buffer, value);
        self.push(&[]);
    }

    /// An object, its keys sorted.
    pub fn object(&mut self, map: &Map<String, Value>) {
        self.object_with(map, None);
    }

    /// An object: `map`'s members and, where given, one more (`(key, write)`, a key `map`
    /// does not hold), all in the order of their keys.
    pub fn object_with(&mut self, map: &Map<String, Value>, more: Option<Extra<'_>>) {
        // (an object of one member, as a cell is, needs no sorting)
        if map.len() <= 1 && more.is_none() {
            self.push(b"{");
            if let Some((key, item)) = map.iter().next() {
                self.string(key);
                self.push(b":");
                self.value(item);
            }
            self.push(b"}");
            return;
        }
        let mut keys: Vec<&str> = map.keys().map(String::as_str).chain(more.map(|(key, _)| key)).collect();
        keys.sort_unstable();
        self.push(b"{");
        for (index, key) in keys.into_iter().enumerate() {
            if index > 0 {
                self.push(b",");
            }
            self.string(key);
            self.push(b":");
            match (map.get(key), more) {
                (Some(item), _) => self.value(item),
                (None, Some((_, write))) => write(self),
                (None, None) => {}
            }
        }
        self.push(b"}");
    }

    /// Any value.
    pub fn value(&mut self, value: &Value) {
        match value {
            Value::Object(map) => self.object(map),
            Value::Array(items) => {
                self.push(b"[");
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        self.push(b",");
                    }
                    self.value(item);
                }
                self.push(b"]");
            }
            Value::Number(n) => self.number(n),
            other => self.scalar(other),
        }
    }

    /// A number as Python prints it ([`crate::pyfmt::number`]), written in place.
    pub fn number(&mut self, n: &Number) {
        if n.is_f64() {
            self.float.clear();
            ooxml_base::pyfmt::write_repr_float(&mut self.float, n.as_f64().unwrap_or(0.0));
            self.buffer.extend_from_slice(self.float.as_bytes());
        } else {
            // (writing to a Vec cannot fail)
            let _ = std::io::Write::write_fmt(&mut self.buffer, format_args!("{n}"));
        }
        self.push(&[]);
    }

    /// The first 16 hex digits of the text's SHA-256.
    #[must_use]
    pub fn digest(mut self) -> String {
        self.hash.update(&self.buffer);
        let mut out = String::with_capacity(16);
        for byte in &self.hash.finish()[..8] {
            let _ = write!(out, "{byte:02x}");
        }
        out
    }
}

/// `value`'s shape at `depth` (`0`: the arguments themselves), the content left out:
/// `{"text": "str[42]", "n": "int"}`; an array its first item's shape and its length, an
/// object past depth 3 its size.
#[must_use]
pub fn shape_at(value: &Value, depth: usize) -> Value {
    match value {
        Value::Object(map) if depth >= 3 => Value::from(format!("object[{}]", map.len())),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), shape_at(v, depth + 1))).collect()),
        Value::Array(items) => match items.first() {
            Some(first) => array_shape(|| shape_at(first, depth + 1), items.len(), depth),
            None => array_shape(|| Value::Null, 0, depth),
        },
        Value::String(text) => Value::from(format!("str[{}]", text.chars().count())),
        Value::Bool(_) => Value::from("bool"),
        Value::Null => Value::from("null"),
        Value::Number(n) if n.is_f64() => Value::from("float"),
        Value::Number(_) => Value::from("int"),
    }
}

/// The shape of an array of `len` items at `depth`, `first` its first item's shape.
#[must_use]
pub fn array_shape(first: impl FnOnce() -> Value, len: usize, depth: usize) -> Value {
    if len > 0 && depth < 3 {
        Value::Array(vec![first(), Value::from(format!("x{len}"))])
    } else {
        Value::from(format!("array[{len}]"))
    }
}
