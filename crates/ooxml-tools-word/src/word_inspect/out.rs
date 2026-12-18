//! Owns: `word_inspect`'s reply written as JSON text straight from the records, in one
//! buffer, as `serde_json` writes it compactly (round 70 B2: no JSON value tree, no copy of
//! it): the containers' commas, a key, a value by `Serialize`, and the places where blocks'
//! placements go once the layout answers (`pending`, filled by [`Out::spliced`]).
//!
//! Must not: know the reply's shape (the block writer does).

use serde::Serialize;
use serde_json::{Map, Value};

/// The byte that opens and closes a pending placement's number: a control character, which
/// `serde_json` never writes raw (it escapes it in a string), so it marks nothing else.
const PENDING: u8 = 0x01;

/// JSON text being written.
#[derive(Default)]
pub(super) struct Out {
    buf: Vec<u8>,
    /// For each open object or array: whether nothing is written in it yet.
    first: Vec<bool>,
    /// Whether a pending placement was written.
    pending: bool,
}

impl Out {
    /// Open an object (`{`) or an array (`[`).
    pub(super) fn open(&mut self, bracket: u8) {
        self.buf.push(bracket);
        self.first.push(true);
    }

    /// Close what [`Out::open`] opened (`}` or `]`).
    pub(super) fn close(&mut self, bracket: u8) {
        self.buf.push(bracket);
        self.first.pop();
    }

    /// The comma before an item, but the first.
    pub(super) fn item(&mut self) {
        if let Some(first) = self.first.last_mut() {
            if *first {
                *first = false;
            } else {
                self.buf.push(b',');
            }
        }
    }

    /// An object's key, its value to follow.
    pub(super) fn key(&mut self, key: &str) {
        self.item();
        self.value(key);
        self.buf.push(b':');
    }

    /// A value.
    pub(super) fn value<T: Serialize + ?Sized>(&mut self, value: &T) {
        // Writing to a Vec cannot fail, nor serialising these values (no maps with
        // non-string keys).
        let _ = serde_json::to_writer(&mut self.buf, value);
    }

    /// A key and its value.
    pub(super) fn field<T: Serialize + ?Sized>(&mut self, key: &str, value: &T) {
        self.key(key);
        self.value(value);
    }

    /// The place of the `n`th placements asked: the answer's keys go here.
    pub(super) fn pending(&mut self, n: usize) {
        self.pending = true;
        self.buf.push(PENDING);
        self.buf.extend_from_slice(n.to_string().as_bytes());
        self.buf.push(PENDING);
    }

    /// JSON already written (a value, after its key or as an item).
    pub(super) fn raw(&mut self, written: &[u8]) {
        self.buf.extend_from_slice(written);
    }

    /// The text written.
    pub(super) fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    /// The bytes written so far.
    pub(super) fn len(&self) -> usize {
        self.buf.len()
    }

    /// Whether nothing but an empty array or object was written.
    pub(super) fn is_empty_container(&self) -> bool {
        self.buf.len() <= 2
    }

    /// `part`'s text written here as a value, each pending placement replaced by the keys
    /// of its answer (none where `answers` has none for it).
    pub(super) fn spliced(&mut self, part: Out, answers: &[Map<String, Value>]) {
        if !part.pending {
            self.buf.extend_from_slice(&part.buf);
            return;
        }
        let to = &mut self.buf;
        let mut pieces = part.buf.split(|b| *b == PENDING);
        if let Some(head) = pieces.next() {
            to.extend_from_slice(head);
        }
        while let (Some(number), Some(text)) = (pieces.next(), pieces.next()) {
            let n = std::str::from_utf8(number).ok().and_then(|n| n.parse::<usize>().ok());
            if let Some(answer) = n.and_then(|n| answers.get(n)) {
                for (key, value) in answer {
                    to.push(b',');
                    let _ = serde_json::to_writer(&mut *to, key);
                    to.push(b':');
                    let _ = serde_json::to_writer(&mut *to, value);
                }
            }
            to.extend_from_slice(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Out;
    use serde_json::{json, Map, Value};

    #[test]
    fn an_answer_takes_its_place_with_the_keys_after_it_after_it() {
        // [{"id":"p:1",<1>,"xml":"x","text_boxes":[{"blocks":[{"id":"p:2",<0>}]}]}]
        let mut part = Out::default();
        part.open(b'[');
        part.item();
        part.open(b'{');
        part.field("id", "p:1");
        part.pending(1);
        part.field("xml", "x");
        part.key("text_boxes");
        part.open(b'[');
        part.item();
        part.open(b'{');
        part.key("blocks");
        part.open(b'[');
        part.item();
        part.open(b'{');
        part.field("id", "p:2");
        part.pending(0);
        part.close(b'}');
        part.close(b']');
        part.close(b'}');
        part.close(b']');
        part.close(b'}');
        part.close(b']');
        let answer = |v: Value| -> Map<String, Value> { v.as_object().cloned().unwrap_or_default() };
        let answers = [
            answer(json!({"unknown": {"reason": "not-drawn", "after_page": null}})),
            answer(json!({"placements": [{"page": 1}]})),
        ];
        let mut out = Out::default();
        out.spliced(part, &answers);
        assert_eq!(
            String::from_utf8(out.into_bytes()).unwrap_or_default(),
            r#"[{"id":"p:1","placements":[{"page":1}],"xml":"x","text_boxes":[{"blocks":[{"id":"p:2","unknown":{"reason":"not-drawn","after_page":null}}]}]}]"#
        );
    }

    #[test]
    fn text_with_the_pending_byte_is_written_escaped() {
        let mut out = Out::default();
        out.value("a\u{1}b");
        let text = String::from_utf8(out.into_bytes()).unwrap_or_default();
        assert_eq!(text, r#""a\u0001b""#);
    }
}
