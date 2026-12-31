//! Owns: values put in a drawing's text where the SVG has a reference to one: before white space
//! is collapsed and text measured, so that a value is text as if it had been typed there and never
//! markup; where each stands in a run ([`Span`]), through its white space and `text-transform`;
//! what an element's `title` and `desc` say, theirs put in ([`Reader::alt`]);
//! and the attributes and styles that are read, which take none ([`in_attributes`]).
//!
//! Must not: know what a reference looks like or resolve one (the caller's [`Values`] does).

use super::style::Document;
use super::{picture, unread, Alt, Reader, Run};
use crate::svg_picture::SvgError;
use std::ops::Range;

/// A text of the SVG with the values its references name; `None` where it has none.
pub type Values<'t> = &'t dyn Fn(&str) -> Option<Filled>;

/// A text with values put in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filled {
    /// The text.
    pub text: String,
    /// The values in it, in order.
    pub values: Vec<Span>,
}

/// Where a value stands in a text, in characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// Its characters.
    pub at: Range<usize>,
    /// Which one it is: what the caller called it. One broken over lines has a span in each.
    pub id: usize,
}

/// The parts of `spans` in `within`, counted from its start, each end where `place` puts it.
pub(super) fn cut(spans: &[Span], within: &Range<usize>, place: impl Fn(usize) -> usize) -> Vec<Span> {
    let one = |span: &Span| {
        let start = span.at.start.max(within.start);
        let end = span.at.end.min(within.end);
        let at = (start < end).then(|| place(start - within.start)..place(end - within.start))?;
        (!at.is_empty()).then_some(Span { at, id: span.id })
    };
    spans.iter().filter_map(one).collect()
}

impl Run {
    /// Its text without white space at its end, and its values in what is left.
    pub(super) fn trim_end(&mut self) {
        self.text.truncate(self.text.trim_end().len());
        self.values = cut(&self.values, &(0..self.text.chars().count()), |at| at);
    }
}

impl Reader<'_, '_> {
    /// `text` with the values its references name.
    pub(super) fn with_values(&self, text: &str) -> Filled {
        let filled = text.contains("{{").then(|| (self.values)(text)).flatten();
        filled.unwrap_or_else(|| Filled {
            text: text.to_owned(),
            values: Vec::new(),
        })
    }

    /// What the `title` and `desc` in `at` say, white space as one space.
    pub(super) fn alt(&mut self, at: usize) -> Alt {
        let mut alt = Alt::default();
        let children = self
            .document
            .node(at)
            .map(|n| n.children.as_slice())
            .unwrap_or_default();
        for child in children.iter().filter_map(|c| self.document.node(*c)) {
            let own = match child.tag() {
                "title" => &mut alt.title,
                "desc" => &mut alt.desc,
                _ => continue,
            };
            let text = child.element.text_content();
            self.letters += text.len();
            let text = self.with_values(&text).text;
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if own.is_none() && !text.is_empty() {
                *own = Some(text);
            }
        }
        if alt == Alt::default() {
            let words = self.document.node(at).and_then(picture::words);
            alt.title = words.map(|words| self.with_values(&words).text);
            self.letters += alt.title.as_ref().map_or(0, String::len);
        }
        alt
    }
}

/// # Errors
/// A reference in an attribute that is read, or in a style.
pub(super) fn in_attributes(document: &Document<'_>, values: Values<'_>) -> Result<(), SvgError> {
    let refers = |text: &str| text.contains("{{") && values(text).is_some_and(|f| !f.values.is_empty());
    let refused = |place: &str| {
        Err(SvgError(format!(
            "a reference in {place}: only the text of a text, tspan, title or desc takes one; write the value itself \
             there"
        )))
    };
    for node in (0..document.len()).filter_map(|at| document.node(at)) {
        let tag = node.tag();
        if tag == "style" && refers(&node.element.text_content()) {
            return refused("a style element");
        }
        let mut names: Vec<&str> = node.names().filter(|name| unread::reads(tag, name)).collect();
        names.sort_unstable();
        for name in names {
            if node.get(name).is_some_and(refers) {
                return refused(&format!("the {name} of a {tag}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
