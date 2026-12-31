//! Owns: a test's values written in quotes: which they are, the test of one text alone, and a
//! value read as another.
//!
//! Must not: decide which reading holds (`watch` does, over the column).

use super::{Operand, Test, LOOSENED};
use serde_json::Value;
use std::cell::OnceCell;

impl Test {
    /// The values written in quotes of a test that compares text: each with its place in the
    /// filter (`value`, `values/1`) and the text inside.
    pub(crate) fn quoted(&self) -> Vec<(String, String, String)> {
        if !LOOSENED.contains(&self.op) {
            return Vec::new();
        }
        let of = |place: String, value: &Value| {
            let text = value.as_str()?;
            Some((place, text.to_owned(), ooxml_tools::filters::unquoted(text)?.to_owned()))
        };
        match &self.operand {
            Operand::One(value) => of("value".to_owned(), value).into_iter().collect(),
            Operand::Many(items) => {
                let each = items.iter().enumerate();
                each.filter_map(|(i, v)| of(format!("values/{i}"), v)).collect()
            }
            Operand::None | Operand::True => Vec::new(),
        }
    }

    /// This test of `text` alone.
    pub(crate) fn of_one(&self, text: &str) -> Test {
        let op = match self.op {
            "in" => "eq",
            "contains_any" => "contains",
            op => op,
        };
        let operand = Operand::One(Value::from(text));
        Test::new(self.column.clone(), self.offset, op, operand, self.loose)
    }

    /// Its value `from` read as `to`.
    pub(crate) fn read_as(&mut self, from: &str, to: &str) {
        let swap = |v: &mut Value| {
            if v.as_str() == Some(from) {
                *v = Value::from(to);
            }
        };
        match &mut self.operand {
            Operand::One(value) => swap(value),
            Operand::Many(items) => items.iter_mut().for_each(swap),
            Operand::None | Operand::True => {}
        }
        self.parsed = Default::default();
        self.exact = OnceCell::new();
    }
}
