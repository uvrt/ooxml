//! Owns: a reply's data ([`Data`]): JSON as a tree, or JSON already written as text by the
//! tool that made it (a large reply written straight from its records, never held as a
//! tree: round 70 B2), and the one way to read either as a tree ([`Data::to_value`]).
//!
//! Must not: change what the data says: written or a tree, the envelope's text is the same.

use serde::{Serialize, Serializer};
use serde_json::value::RawValue;
use serde_json::Value;
use std::borrow::Cow;
use std::io;

/// A reply's data.
#[derive(Debug, Clone)]
pub enum Data {
    /// A tree of JSON values.
    Json(Value),
    /// JSON text, written compactly as `serde_json` writes a value: the envelope takes it
    /// as it is.
    Written(Box<RawValue>),
}

impl Data {
    /// `text`, compact JSON as `serde_json` writes it, as data.
    ///
    /// # Errors
    /// Where `text` is not JSON (or nests deeper than `serde_json` reads).
    pub fn written(text: String) -> Result<Data, serde_json::Error> {
        RawValue::from_string(text).map(Data::Written)
    }

    /// The data as a tree: borrowed where it is one, read from its text where written.
    #[must_use]
    pub fn to_value(&self) -> Cow<'_, Value> {
        match self {
            Data::Json(value) => Cow::Borrowed(value),
            Data::Written(raw) => Cow::Owned(serde_json::from_str(raw.get()).unwrap_or(Value::Null)),
        }
    }

    /// The data as a tree, owned.
    #[must_use]
    pub fn into_value(self) -> Value {
        match self {
            Data::Json(value) => value,
            written @ Data::Written(_) => written.to_value().into_owned(),
        }
    }

    /// The data as a tree to change in place (written data is read into one first).
    pub fn json_mut(&mut self) -> &mut Value {
        if let Data::Written(raw) = self {
            let value = serde_json::from_str(raw.get()).unwrap_or(Value::Null);
            *self = Data::Json(value);
        }
        match self {
            Data::Json(value) => value,
            // (made a tree just above)
            Data::Written(_) => unreachable!("written data was read into a tree"),
        }
    }

    /// The data as compact JSON into `out`.
    ///
    /// # Errors
    /// `out`'s.
    pub fn write_to(&self, out: &mut impl io::Write) -> io::Result<()> {
        match self {
            Data::Json(value) => serde_json::to_writer(out, value).map_err(io::Error::other),
            Data::Written(raw) => out.write_all(raw.get().as_bytes()),
        }
    }
}

impl From<Value> for Data {
    fn from(value: Value) -> Self {
        Data::Json(value)
    }
}

impl PartialEq for Data {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Data::Written(a), Data::Written(b)) => a.get() == b.get(),
            _ => self.to_value() == other.to_value(),
        }
    }
}

impl PartialEq<Value> for Data {
    fn eq(&self, other: &Value) -> bool {
        *self.to_value() == *other
    }
}

impl Serialize for Data {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Data::Json(value) => value.serialize(serializer),
            Data::Written(raw) => raw.serialize(serializer),
        }
    }
}
