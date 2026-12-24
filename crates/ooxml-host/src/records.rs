//! Owns: a call's record ([`CallRecord`], ooxml-edit's `logs.py`): its tool, the documents it
//! named, its arguments' digest and shape -- the arguments themselves only where the host
//! logs them --, how it went, how long it took, the version it left, and the roles and
//! context it ran with; and the retry keys a session keeps ([`RetryKeys`]): a changing
//! call's `key`, by document and tool, with the reply its first call gave, so a repeat makes
//! nothing twice.
//!
//! Must not: keep a document's content, or a reply's data in a record.

use ooxml_tools::canonical::{shape_at, Canonical};
use ooxml_tools::typed::Typed;
use ooxml_tools::{Done, ToolResult};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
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

/// [`digest`] of the arguments `map` (a JSON object) and their typed field, without making
/// them a [`Value`].
#[must_use]
pub fn digest_map(map: &Map<String, Value>, typed: Option<&Typed>) -> String {
    let mut text = Canonical::default();
    let write = |out: &mut Canonical| {
        if let Some(typed) = typed {
            typed.canonical(out);
        }
    };
    text.object_with(map, typed.map(|t| (t.name(), &write as &dyn Fn(&mut Canonical))));
    text.digest()
}

/// `value`'s shape with the content left out: `{"text": "str[42]", "n": "int"}`.
#[must_use]
pub fn shape(value: &Value) -> Value {
    shape_at(value, 0)
}

/// [`shape`] of the arguments `map` (a JSON object) and their typed field, in the order
/// taken, without making them a [`Value`].
#[must_use]
pub fn shape_map(map: &Map<String, Value>, typed: Option<&Typed>) -> Value {
    let mut out: Map<String, Value> = map.iter().map(|(k, v)| (k.clone(), shape_at(v, 1))).collect();
    if let Some(typed) = typed {
        out.shift_insert(typed.at().min(out.len()), typed.name().to_owned(), typed.shape(1));
    }
    Value::Object(out)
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
    /// The record of the arguments `map` and their typed field; `logged`: with the
    /// arguments (the typed field written into them where it was taken).
    pub(crate) fn of(map: &Map<String, Value>, typed: Option<&Typed>, logged: bool) -> RecordedArguments {
        RecordedArguments {
            digest: digest_map(map, typed),
            shape: shape_map(map, typed),
            arguments: logged.then(|| ooxml_tools::typed::whole(map, typed)),
        }
    }

    /// The record of arguments as given: `raw`, the text of arguments that were no JSON
    /// object (kept as `{"raw": text}`), else `map`.
    pub(crate) fn given(map: Option<&Map<String, Value>>, raw: Option<&str>, logged: bool) -> RecordedArguments {
        match (raw, map) {
            (Some(raw), _) => {
                let mut map = Map::new();
                map.insert("raw".into(), Value::from(raw));
                RecordedArguments::of(&map, None, logged)
            }
            (None, Some(map)) => RecordedArguments::of(map, None, logged),
            (None, None) => RecordedArguments::of(&Map::new(), None, logged),
        }
    }
}

/// A changing call's retry keys, by document, tool and key: the reply its first call gave.
#[derive(Debug, Default)]
pub struct RetryKeys(BTreeMap<(String, String, String), Box<Done>>);

impl RetryKeys {
    /// The reply a call of `tool` with `key` on `doc` made before, as a repeat answers:
    /// "already done", nothing new made, what it made then said again.
    #[must_use]
    pub fn repeat(&self, doc: &str, tool: &str, key: &str) -> Option<ToolResult> {
        let kept = self.0.get(&(doc.to_owned(), tool.to_owned(), key.to_owned()))?;
        let mut done = Done::new(format!(
            "already done with key {}: nothing new was made",
            ooxml_tools::pyfmt::repr_str(key)
        ));
        done.created.clone_from(&kept.created);
        done.changed.clone_from(&kept.changed);
        done.unchanged.clone_from(&kept.unchanged);
        done.refs.clone_from(&kept.refs);
        done.data.clone_from(&kept.data);
        Some(ToolResult::done(done))
    }

    /// Keep what a call of `tool` with `key` on `doc` made (a success only).
    pub fn keep(&mut self, doc: &str, tool: &str, key: &str, result: &ToolResult) {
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
                assert_eq!(digest_map(map, None), digest(value));
                assert_eq!(shape_map(map, None), shape(value));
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
