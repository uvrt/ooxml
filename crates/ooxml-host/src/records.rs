//! Owns: a call's record ([`CallRecord`], ooxml-edit's `logs.py`): its tool, the documents it
//! named, its arguments' digest and shape -- the arguments themselves only where the host
//! logs them --, how it went, how long it took, the version it left, and the roles and
//! context it ran with; and the retry keys a session keeps ([`RetryKeys`]): a changing
//! call's `key`, by document and tool, with the reply its first call gave, so a repeat makes
//! nothing twice.
//!
//! Must not: keep a document's content, or a reply's data in a record.

use ooxml_base::sha256::Sha256;
use ooxml_tools::{Done, ToolResult};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

/// One call, as a transcript keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct CallRecord {
    /// The tool, as the host read its name.
    pub tool: String,
    /// The documents it named.
    pub docs: Vec<String>,
    /// Its arguments' digest ([`digest`]).
    pub digest: String,
    /// Its arguments' shape ([`shape`]).
    pub shape: Value,
    /// Whether it succeeded.
    pub ok: bool,
    /// Its error's code, where it failed.
    pub code: Option<String>,
    /// Its summary (its error's message, where it failed).
    pub summary: String,
    /// How long it took.
    pub duration: Duration,
    /// The version it left.
    pub version: Option<u64>,
    /// Its arguments, where the host logs them.
    pub arguments: Option<Map<String, Value>>,
    /// The roles it ran with, where narrower than its session's.
    pub roles: Option<Vec<String>>,
    /// The application's context of the call, where it has one.
    pub context: Option<Map<String, Value>>,
    /// The panic it answered as `internal`, for the log; `None` for every call that did not.
    pub panic: Option<String>,
}

/// A stable 16-hex-digit hash of `arguments`' canonical JSON (keys sorted, non-ASCII kept).
#[must_use]
pub fn digest(arguments: &Value) -> String {
    let mut text = Canonical::default();
    text.value(arguments);
    text.digest()
}

/// [`digest`] of the arguments `map` (a JSON object), without making it a [`Value`].
#[must_use]
pub fn digest_map(map: &Map<String, Value>) -> String {
    let mut text = Canonical::default();
    text.object(map);
    text.digest()
}

/// The canonical JSON text of a value, hashed as it is written: written to a small buffer,
/// the buffer added to the hash whenever it fills, so no text of the whole is kept.
#[derive(Default)]
struct Canonical {
    hash: Sha256,
    buffer: Vec<u8>,
    /// A float's text, written in place for each.
    float: String,
}

/// The bytes the buffer holds before they are hashed.
const CANONICAL_BUFFER: usize = 8 << 10;

impl Canonical {
    fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
        if self.buffer.len() >= CANONICAL_BUFFER {
            self.hash.update(&self.buffer);
            self.buffer.clear();
        }
    }

    /// `text` as a JSON string, escaped.
    fn string(&mut self, text: &str) {
        // (writing to a Vec cannot fail)
        let _ = serde_json::to_writer(&mut self.buffer, text);
        self.push(&[]);
    }

    /// A string, boolean or null as JSON text.
    fn scalar(&mut self, value: &Value) {
        let _ = serde_json::to_writer(&mut self.buffer, value);
        self.push(&[]);
    }

    fn object(&mut self, map: &Map<String, Value>) {
        // (an object of one member, as a cell is, needs no sorting)
        if map.len() <= 1 {
            self.push(b"{");
            if let Some((key, item)) = map.iter().next() {
                self.string(key);
                self.push(b":");
                self.value(item);
            }
            self.push(b"}");
            return;
        }
        let mut keys: Vec<&String> = map.keys().collect();
        keys.sort();
        self.push(b"{");
        for (index, key) in keys.into_iter().enumerate() {
            if index > 0 {
                self.push(b",");
            }
            self.string(key);
            self.push(b":");
            if let Some(item) = map.get(key) {
                self.value(item);
            }
        }
        self.push(b"}");
    }

    fn value(&mut self, value: &Value) {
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

    /// A number as Python prints it ([`ooxml_tools::pyfmt::number`]), written in place.
    fn number(&mut self, n: &serde_json::Number) {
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

    fn digest(mut self) -> String {
        self.hash.update(&self.buffer);
        let mut out = String::with_capacity(16);
        for byte in &self.hash.finish()[..8] {
            let _ = write!(out, "{byte:02x}");
        }
        out
    }
}

/// `value`'s shape with the content left out: `{"text": "str[42]", "n": "int"}`.
#[must_use]
pub fn shape(value: &Value) -> Value {
    shape_at(value, 0)
}

/// [`shape`] of the arguments `map` (a JSON object), without making it a [`Value`].
#[must_use]
pub fn shape_map(map: &Map<String, Value>) -> Value {
    Value::Object(map.iter().map(|(k, v)| (k.clone(), shape_at(v, 1))).collect())
}

fn shape_at(value: &Value, depth: usize) -> Value {
    match value {
        Value::Object(map) if depth >= 3 => Value::from(format!("object[{}]", map.len())),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), shape_at(v, depth + 1))).collect()),
        Value::Array(items) => match items.first() {
            Some(first) if depth < 3 => Value::Array(vec![
                shape_at(first, depth + 1),
                Value::from(format!("x{}", items.len())),
            ]),
            _ => Value::from(format!("array[{}]", items.len())),
        },
        Value::String(text) => Value::from(format!("str[{}]", text.chars().count())),
        Value::Bool(_) => Value::from("bool"),
        Value::Null => Value::from("null"),
        Value::Number(n) if n.is_f64() => Value::from("float"),
        Value::Number(_) => Value::from("int"),
    }
}

/// A call's arguments as its record keeps them: their digest and shape, and the arguments
/// themselves only where the host logs them -- made once, when the call has them, so the
/// call keeps no copy of its arguments for its record.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RecordedArguments {
    /// [`digest`].
    pub(crate) digest: String,
    /// [`shape`].
    pub(crate) shape: Value,
    /// The arguments, where the host logs them.
    pub(crate) arguments: Option<Map<String, Value>>,
}

impl RecordedArguments {
    /// The record of the arguments `map`; `logged`: with the arguments.
    pub(crate) fn of(map: &Map<String, Value>, logged: bool) -> RecordedArguments {
        RecordedArguments {
            digest: digest_map(map),
            shape: shape_map(map),
            arguments: logged.then(|| map.clone()),
        }
    }

    /// The record of arguments as given: `raw`, the text of arguments that were no JSON
    /// object (kept as `{"raw": text}`), else `map`.
    pub(crate) fn given(map: Option<&Map<String, Value>>, raw: Option<&str>, logged: bool) -> RecordedArguments {
        match (raw, map) {
            (Some(raw), _) => {
                let mut map = Map::new();
                map.insert("raw".into(), Value::from(raw));
                RecordedArguments::of(&map, logged)
            }
            (None, Some(map)) => RecordedArguments::of(map, logged),
            (None, None) => RecordedArguments::of(&Map::new(), logged),
        }
    }
}

/// A changing call's retry keys, by document, tool and key: the reply its first call gave.
#[derive(Debug, Default)]
pub struct RetryKeys(BTreeMap<(String, String, String), Box<Done<Value>>>);

impl RetryKeys {
    /// The reply a call of `tool` with `key` on `doc` made before, as a repeat answers:
    /// "already done", nothing new made, what it made then said again.
    #[must_use]
    pub fn repeat(&self, doc: &str, tool: &str, key: &str) -> Option<ToolResult<Value>> {
        let kept = self.0.get(&(doc.to_owned(), tool.to_owned(), key.to_owned()))?;
        let mut done = Done::new(format!(
            "already done with key {}: nothing new was made",
            ooxml_tools::pyfmt::repr_str(key)
        ));
        done.created.clone_from(&kept.created);
        done.changed.clone_from(&kept.changed);
        done.refs.clone_from(&kept.refs);
        done.data.clone_from(&kept.data);
        Some(ToolResult::done(done))
    }

    /// Keep what a call of `tool` with `key` on `doc` made (a success only).
    pub fn keep(&mut self, doc: &str, tool: &str, key: &str, result: &ToolResult<Value>) {
        if let ooxml_tools::Outcome::Done(done) = &result.outcome {
            self.0
                .insert((doc.to_owned(), tool.to_owned(), key.to_owned()), done.clone());
        }
    }

    /// Forget the keys of `doc` (closed).
    pub fn forget(&mut self, doc: &str) {
        self.0.retain(|(d, _, _), _| d != doc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_record_keeps_the_shape_and_a_digest_never_the_content() {
        let arguments = json!({"text": "héllo", "n": 3, "x": 1.5, "items": [{"a": [1, 2]}], "flag": true});
        assert_eq!(
            shape(&arguments),
            json!({"text": "str[5]", "n": "int", "x": "float", "items": [{"a": "array[2]"}, "x1"], "flag": "bool"})
        );
        // Python: hashlib.sha256(json.dumps({"b": 1, "a": "é"}, sort_keys=True,
        // ensure_ascii=False, separators=(",", ":")).encode()).hexdigest()[:16]
        assert_eq!(digest(&json!({"b": 1, "a": "é"})).len(), 16);
        assert_eq!(digest(&json!({"b": 1, "a": "é"})), digest(&json!({"a": "é", "b": 1})));
    }

    /// The canonical text as it was written before the digest streamed it (phase 5, A1).
    fn canonical_text(value: &Value, out: &mut String) {
        match value {
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                out.push('{');
                for (index, key) in keys.into_iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push_str(&Value::from(key.as_str()).to_string());
                    out.push(':');
                    canonical_text(&map[key], out);
                }
                out.push('}');
            }
            Value::Array(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    canonical_text(item, out);
                }
                out.push(']');
            }
            Value::Number(n) => out.push_str(&ooxml_tools::pyfmt::number(n)),
            other => out.push_str(&other.to_string()),
        }
    }

    fn digest_of_text(value: &Value) -> String {
        let mut text = String::new();
        canonical_text(value, &mut text);
        ooxml_base::sha256::sha256(text.as_bytes())[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// The streamed digest is the digest of the canonical text, on values small and past the
    /// buffer (escapes, non-ASCII, floats, nesting), and a map's digest and shape are its
    /// object's.
    #[test]
    fn the_streamed_digest_is_the_texts() {
        let rows: Vec<Value> = (0..2_000)
            .map(|k| json!([{"number": k}, {"text": format!("Kunde \"{k}\" — ü\n")}, {"number": 1.5 * f64::from(k)}, {"bool": k % 2 == 0}, null]))
            .collect();
        let cases = [
            json!({}),
            json!({"b": 1, "a": "é", "z": [true, false, null], "q": {"y": 1e300, "x": -0.0, "w": 3.0}}),
            json!({"doc": "d1", "at": "Sheet1!A1", "rows": rows, "headers": ["id", "naam\t\u{1}"]}),
            json!("text"),
            json!([1, {"b": 2, "a": 1}]),
        ];
        for value in &cases {
            assert_eq!(digest(value), digest_of_text(value), "{value:.80}");
            if let Value::Object(map) = value {
                assert_eq!(digest_map(map), digest(value));
                assert_eq!(shape_map(map), shape(value));
            }
        }
    }

    /// A record of arguments as given: a map as itself, text that was no object as
    /// `{"raw": text}`, with the arguments only where logged.
    #[test]
    fn arguments_as_given_are_recorded_as_before() {
        let map = json!({"doc": "d1", "n": 2}).as_object().cloned().unwrap();
        let kept = RecordedArguments::given(Some(&map), None, true);
        assert_eq!(kept.digest, digest(&json!({"doc": "d1", "n": 2})));
        assert_eq!(kept.arguments.as_ref(), Some(&map));
        let raw = RecordedArguments::given(Some(&Map::new()), Some("\"not json\""), false);
        assert_eq!(raw.digest, digest(&json!({"raw": "\"not json\""})));
        assert_eq!(raw.shape, json!({"raw": "str[10]"}));
        assert_eq!(raw.arguments, None);
    }
}
