//! What a call's caller cannot know from the call itself ([`News`]): the ids the library drew,
//! the sizes and places it computed, what does not fit, what it left as it was. A tool says it
//! beside its whole answer ([`crate::Done::news`]); a batch's short reply is made of it (in the
//! host), and a call on its own answers whole.
//!
//! Owns: the type, and that a field that says nothing (null, an empty list or object) is no
//! news.
//!
//! Must not: take anything out of the whole answer, or know a tool.

use serde_json::{Map, Value};

/// What of a call's answer its caller could not say itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct News {
    /// The ids it made, in order, but those its data names.
    pub created: Vec<String>,
    /// Ids it changed that the call did not name.
    pub changed: Vec<String>,
    /// Ids it removed that the call did not name.
    pub removed: Vec<String>,
    /// The fields of its data that are news, each under the name and in the form the whole
    /// answer gives it; a size the whole answer tells only in its summary, or not at all, under
    /// a name of its own.
    pub data: Map<String, Value>,
    /// What holds for everything it made of one kind, for a batch to tell once: the field, the
    /// kind's name and the facts (`layouts`, `Title Only`, its content area).
    pub shared: Vec<(&'static str, String, Value)>,
}

impl News {
    /// News of the ids `created`.
    #[must_use]
    pub fn made(created: &[String]) -> News {
        News {
            created: created.to_vec(),
            ..News::default()
        }
    }

    /// With `field`, unless `value` says nothing.
    #[must_use]
    pub fn with(mut self, field: &str, value: impl Into<Value>) -> News {
        let value = value.into();
        let empty = match &value {
            Value::Null => true,
            Value::Array(items) => items.is_empty(),
            Value::Object(map) => map.is_empty(),
            _ => false,
        };
        if !empty {
            self.data.insert(field.to_owned(), value);
        }
        self
    }

    /// With those of `fields` that `answer`, the call's data, has.
    #[must_use]
    pub fn of(self, answer: &Value, fields: &[&str]) -> News {
        fields.iter().fold(self, |news, field| {
            news.with(field, answer.get(*field).cloned().unwrap_or_default())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_says_nothing_is_no_news() {
        let answer = json!({"fits": {}, "rows": [], "note": null, "h": 0, "kept": false, "cut": 13});
        let news = News::made(&["256.3".to_owned()]).of(&answer, &["fits", "rows", "note", "h", "kept", "gone"]);
        assert_eq!(Value::Object(news.data), json!({"h": 0, "kept": false}));
        assert_eq!(news.created, ["256.3"]);
    }
}
