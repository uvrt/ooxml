//! Owns: the values a drawing's text names by reference: put in as the SVG is read ([`Values`]),
//! kept on the shape whose text each ended in, as `ppt_add_shape` keeps them, and told in the reply.
//!
//! Must not: read SVG, or resolve a reference (the host has).

use super::{every, Kind, Node};
use crate::edit::Working;
use crate::text::facts::replace_each;
use ooxml_drawingml::svg_design::{Filled, Span, TextBlock};
use ooxml_tools::references::MAX_FACTS;
use ooxml_tools::written::{filled, InMarkup, Written};
use ooxml_tools::{Failure, ToolError};
use serde_json::{json, Value};
use std::cell::RefCell;

/// What a new line of a text is in its shape's text.
const LINE_BREAK: char = '\u{b}';

/// The values of one drawing.
pub(super) struct Values<'w> {
    markup: &'w [InMarkup],
    field: &'static str,
    /// Each value put in, by the id its span has: one each time a text is read.
    put: RefCell<Vec<&'w Written>>,
    failed: RefCell<Option<ToolError>>,
}

impl<'w> Values<'w> {
    pub(super) fn of(markup: &'w [InMarkup], field: &'static str) -> Values<'w> {
        Values {
            markup,
            field,
            put: RefCell::default(),
            failed: RefCell::default(),
        }
    }

    /// `text` of the SVG with its values; `None` where it has none, or one is refused.
    pub(super) fn put_in(&self, text: &str) -> Option<Filled> {
        let found = filled(self.markup, self.field, text).unwrap_or_else(|error| {
            self.failed.borrow_mut().get_or_insert(error);
            None
        })?;
        let mut put = self.put.borrow_mut();
        let spans = found.values.iter().map(|(start, end, value)| {
            put.push(value);
            let id = put.len() - 1;
            Span { at: *start..*end, id }
        });
        let values = spans.collect();
        Some(Filled {
            text: found.text,
            values,
        })
    }

    /// # Errors
    /// The first refusal of a reference in a text that was read.
    pub(super) fn refused(&self) -> Result<(), ToolError> {
        self.failed.take().map_or(Ok(()), Err)
    }

    /// The values in the texts of `nodes`, which are on the slide `part`, kept on their shapes.
    ///
    /// # Errors
    /// `limit`: more than [`MAX_FACTS`] in one text, as in any other; as [`replace_each`].
    pub(super) fn keep(&self, working: &mut Working, part: &str, nodes: &[Node]) -> Result<(), ToolError> {
        if self.put.borrow().is_empty() {
            return Ok(());
        }
        let mut all = Vec::new();
        every(nodes, &mut all);
        let texts = all.iter().filter_map(|node| match &node.kind {
            Kind::Shape(_, Some(words)) | Kind::Text(words) => Some((node.id.to_string(), self.shown(&words.block))),
            _ => None,
        });
        let texts: Vec<(String, Vec<(usize, Written)>)> = texts.filter(|(_, values)| !values.is_empty()).collect();
        if texts.iter().any(|(_, values)| values.len() > MAX_FACTS) {
            let message = format!("more than {MAX_FACTS} references in one text; draw it as several text elements");
            let refused = ToolError::failure(Failure::Limit, message).with_detail("limit", Value::from(MAX_FACTS));
            return Err(refused.at(self.field));
        }
        let placed: Vec<(&str, Vec<(usize, &Written)>)> = texts
            .iter()
            .map(|(id, values)| (id.as_str(), values.iter().map(|(at, value)| (*at, value)).collect()))
            .collect();
        replace_each(working, part, &placed).map(drop)
    }

    /// The values in `block`, each where it begins in the shape's text and as it is shown there: its
    /// white space and its capitals are those of the drawing.
    fn shown(&self, block: &TextBlock) -> Vec<(usize, Written)> {
        let mut text: Vec<char> = Vec::new();
        let mut spans: Vec<Span> = Vec::new();
        for (n, line) in block.lines.iter().enumerate() {
            if n > 0 {
                text.push(LINE_BREAK);
            }
            for run in line {
                for span in &run.values {
                    let at = text.len() + span.at.start..text.len() + span.at.end;
                    match spans.last_mut().filter(|last| last.id == span.id) {
                        Some(last) => last.at.end = at.end,
                        None => spans.push(Span { at, id: span.id }),
                    }
                }
                text.extend(run.text.chars());
            }
        }
        let put = self.put.borrow();
        let value = |span: Span| {
            let mut value = (*put.get(span.id)?).clone();
            value.text = text.get(span.at.clone())?.iter().collect();
            value.record.insert("text".into(), Value::from(value.text.as_str()));
            Some((span.at.start, value))
        };
        spans.into_iter().filter_map(value).collect()
    }

    /// The values put in, each once, in the reply `out`, with what is to be said of their rows.
    pub(super) fn tell(&self, out: &mut Value) {
        let mut told: Vec<&Written> = Vec::new();
        for value in self.put.borrow().iter() {
            if !told.iter().any(|t| std::ptr::eq(*t, *value)) {
                told.push(value);
            }
        }
        if told.is_empty() {
            return;
        }
        if let Some(warnings) = out.get_mut("warnings").and_then(Value::as_array_mut) {
            warnings.extend(told.iter().filter_map(|value| value.note.as_deref()).map(Value::from));
        }
        out["facts"] = json!(told.iter().map(|value| &value.brief).collect::<Vec<_>>());
    }
}
