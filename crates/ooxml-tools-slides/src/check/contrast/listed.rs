//! Owns: the texts `check`'s `contrast` lists of all its slides, so many a slide, the rest counted ([`Listed`]).
//!
//! Must not: weigh a text, or word a note.

use super::Contrast;
use serde_json::{Map, Value};

/// Texts listed, and how many more there are.
#[derive(Default)]
pub(super) struct Listed {
    pub entries: Vec<Value>,
    left_out: usize,
}

impl Listed {
    /// The first `most` of a slide's `found`, the rest counted.
    pub fn add(&mut self, found: &[Contrast], most: usize) {
        self.left_out += found.len().saturating_sub(most);
        self.entries
            .extend(found.iter().take(most).map(|c| Value::Object(c.to_json())));
    }

    /// Into `out` under `name`, with how many are left out and `note`; nothing where none is
    /// listed.
    pub fn give(self, name: &str, note: String, out: &mut Map<String, Value>) {
        if self.entries.is_empty() {
            return;
        }
        out.insert(name.to_owned(), Value::from(self.entries));
        if self.left_out > 0 {
            out.insert(format!("{name}_left_out"), Value::from(self.left_out));
        }
        out.insert(format!("{name}_note"), Value::from(note));
    }
}
