//! Owns: the values an outline names by reference (`{{d:x/#1/y}}`). Each code is one stand-in in the
//! Markdown while that is parsed, so that no character of the code or of its value is Markdown
//! ([`Values::hide`]). Right after, what the choice of a layout reads is settled
//! ([`Values::settle`]): the refusals, blank values, codes written as text, alternative texts. A
//! value that is not blank stands in until its run is written ([`Values::shown`]), which gives its
//! place in the shape's text; it is kept there as `ppt_add_shape` keeps one ([`Kept`]).
//!
//! Must not: read Markdown, or resolve a reference (the host has). Whoever comes to measure a
//! draft's text before it is written takes it from [`Values::shown`].

use super::outline::{Block, ItemKind, SlideDraft};
use crate::call::DeckCall;
use crate::edit::Working;
use crate::read::markdown::{normalise, Inline};
use crate::text::facts::replace_each;
use crate::text::table_text::TableText;
use crate::text::Found;
use ooxml_base::pystr::py_space;
use ooxml_slides::provenance::Cell;
use ooxml_slides::Sheet;
use ooxml_tools::references::{found, MAX_FACTS};
use ooxml_tools::written::{InMarkup, Says, Written};
use ooxml_tools::{ErrorCode, Failure, Refusal, ToolError, TryCall, WayOut};
use ooxml_xml::escape::unescape;
use serde_json::{Map, Value};
use std::borrow::Cow;

/// The argument the outline is.
const FIELD: &str = "markdown";
/// What a new line of a value is in its shape's text.
pub(super) const LINE_BREAK: char = '\u{b}';
/// A stand-in is one of `FIRST`, then one of `SECOND`: noncharacters, which no text is meant to
/// have and no entity of the Markdown gives.
const FIRST: std::ops::RangeInclusive<char> = '\u{fdd0}'..='\u{fddf}';
const SECOND: std::ops::RangeInclusive<char> = '\u{fde0}'..='\u{fdef}';
/// At most this many refusals with their reasons in one reply; the other codes are only named.
const REASONS: usize = 10;
/// At most this many values told in one reply; the others are counted.
const TOLD: usize = 50;

/// The references of one outline.
#[derive(Default)]
pub(super) struct Values<'w> {
    known: Vec<StandIn<'w>>,
}

/// A reference and what stands for it.
struct StandIn<'w> {
    mark: String,
    given: &'w InMarkup,
}

/// Values in a text of a shape: each with its first character there.
pub(super) type Placed = Vec<(usize, Written)>;

impl<'w> Values<'w> {
    /// `markdown` with a stand-in for each reference `markup` has, and what they stand for.
    pub(super) fn hide<'m>(markdown: &'m str, markup: &'w [InMarkup]) -> (Cow<'m, str>, Values<'w>) {
        let mut values = Values::default();
        if markup.is_empty() || !markdown.contains("{{") {
            return (Cow::Borrowed(markdown), values);
        }
        let mut free = FIRST
            .flat_map(|a| SECOND.map(move |b| String::from_iter([a, b])))
            .filter(|mark| !markdown.contains(mark.as_str()));
        let chars: Vec<char> = markdown.chars().collect();
        let part = |from: usize, to: usize| chars.get(from..to).unwrap_or_default().iter();
        let mut out = String::with_capacity(markdown.len());
        let mut from = 0;
        for reference in found(&chars) {
            let code = unescape(&part(reference.start, reference.end).collect::<String>());
            let Some(given) = markup.iter().find(|m| m.field == FIELD && m.code == code) else {
                continue;
            };
            if !values.known.iter().any(|s| std::ptr::eq(s.given, given)) {
                let Some(mark) = free.next() else { continue };
                values.known.push(StandIn { mark, given });
            }
            let Some(stands) = values.known.iter().find(|s| std::ptr::eq(s.given, given)) else {
                continue;
            };
            out.extend(part(from, reference.start));
            out.push_str(&stands.mark);
            from = reference.end;
        }
        out.extend(part(from, chars.len()));
        (Cow::Owned(out), values)
    }

    /// The first stand-in in `text`: where it begins, where it ends, what it stands for.
    fn next(&self, text: &str) -> Option<(usize, usize, &StandIn<'w>)> {
        if self.known.is_empty() {
            return None;
        }
        let at = text.find(|c| FIRST.contains(&c))?;
        let here = |at: usize| {
            let rest = text.get(at..)?;
            let stands = self.known.iter().find(|s| rest.starts_with(&s.mark))?;
            Some((at, at + stands.mark.len(), stands))
        };
        // (a noncharacter the Markdown had itself is passed over)
        here(at).or_else(|| {
            text.char_indices()
                .skip_while(|(k, _)| *k <= at)
                .find_map(|(k, _)| here(k))
        })
    }

    /// `text` with each stand-in replaced by what `says` gives for it.
    fn replaced<'v, 't>(&'v self, text: &'t str, mut says: impl FnMut(&'v StandIn<'w>) -> String) -> Cow<'t, str> {
        let mut rest = text;
        let mut out = String::new();
        while let Some((start, end, stands)) = self.next(rest) {
            out.push_str(rest.get(..start).unwrap_or_default());
            out.push_str(&says(stands));
            rest = rest.get(end..).unwrap_or_default();
        }
        if rest.len() == text.len() {
            return Cow::Borrowed(text);
        }
        out.push_str(rest);
        Cow::Owned(out)
    }

    /// The codes themselves back in `text`, which is no text of a slide.
    fn coded(&self, text: &mut String) {
        if let Cow::Owned(given) = self.replaced(text, |s| s.given.code.clone()) {
            *text = given;
        }
    }

    /// The drafts as the choice of their layouts reads them; the values their texts name, each once.
    ///
    /// # Errors
    /// One refusal of every reference in a text that names no value, and of every one in the
    /// address of a link or a picture.
    pub(super) fn settle(&self, drafts: &mut [SlideDraft], call: &DeckCall<'_>) -> Result<Vec<&'w Written>, ToolError> {
        if self.known.is_empty() {
            return Ok(Vec::new());
        }
        let mut settling = Settling {
            values: self,
            seen: Vec::new(),
            told: Vec::new(),
            refused: Vec::new(),
            recoded: false,
        };
        for draft in drafts.iter_mut() {
            settling.inline(&mut draft.heading);
            for item in &mut draft.items {
                settling.blocks(&mut item.blocks);
                let kind = item.hint.as_mut().and_then(|h| h.placeholder.as_mut());
                if let Some(kind) = kind.and_then(|(kind, _)| kind.as_mut()) {
                    self.coded(kind);
                }
            }
            draft
                .items
                .retain(|i| i.kind != ItemKind::Text || i.hint.is_some() || !i.blocks.is_empty());
            settling.blocks(&mut draft.notes);
            if let Some(layout) = &mut draft.layout {
                self.coded(layout);
            }
        }
        settling.finish(call)
    }

    /// `text` of a run as its shape shows it, and the values in it.
    pub(super) fn shown(&self, text: &str) -> (String, Placed) {
        let mut rest = text;
        let (mut out, mut length, mut placed) = (String::new(), 0, Placed::new());
        while let Some((start, end, stands)) = self.next(rest) {
            let before = rest.get(..start).unwrap_or_default();
            out.push_str(before);
            length += before.chars().count();
            // (a reference refused is refused before anything is written)
            if let Says::Value(value) = &stands.given.says {
                let mut value = (**value).clone();
                let lines = value.text.replace("\r\n", "\n");
                let breaks = ['\n', '\r', LINE_BREAK];
                value.text = lines.trim_matches(breaks).replace(breaks, &LINE_BREAK.to_string());
                value.record.insert("text".into(), Value::from(value.text.as_str()));
                out.push_str(&value.text);
                let at = length;
                length += value.text.chars().count();
                placed.push((at, value));
            }
            rest = rest.get(end..).unwrap_or_default();
        }
        out.push_str(rest);
        (out, placed)
    }
}

/// The drafts being settled.
struct Settling<'v, 'w> {
    values: &'v Values<'w>,
    /// The stand-ins met.
    seen: Vec<&'v str>,
    told: Vec<&'w Written>,
    /// Each code refused, why, and the host's refusal of it.
    refused: Vec<(&'w str, &'w str, Option<&'w ToolError>)>,
    /// A link's domain was recoded: a stand-in in it is not to be found.
    recoded: bool,
}

impl<'v, 'w> Settling<'v, 'w> {
    fn blocks(&mut self, blocks: &mut Vec<Block>) {
        blocks.retain_mut(|block| {
            match block {
                // (a paragraph of blank values only is none, as one typed blank)
                Block::P(inline, _) => {
                    self.inline(inline);
                    return !inline.is_empty();
                }
                Block::H(_, inline) => self.inline(inline),
                Block::Code(text) => self.text(text),
                Block::Quote(inner) => self.blocks(inner),
                Block::List { items, .. } => items.iter_mut().for_each(|item| self.blocks(item)),
                Block::Table(header, rows) => {
                    for cell in header.iter_mut().chain(rows.iter_mut().flatten()) {
                        self.inline(cell);
                    }
                }
                Block::Comment(_) | Block::Html | Block::Hr => {}
            }
            true
        });
    }

    fn inline(&mut self, inline: &mut Vec<Inline>) {
        for item in inline.iter_mut() {
            match item {
                Inline::Text(text, _, href) => {
                    self.text(text);
                    href.iter().for_each(|href| self.address(href));
                }
                Inline::Img(alt, src, _) => {
                    self.text(alt);
                    // (an alternative text is in no run: its values go in here)
                    let values = self.values;
                    if let Cow::Owned(whole) = values.replaced(alt, |s| match &s.given.says {
                        Says::Value(value) => value.text.clone(),
                        Says::Literal(_) | Says::Refused(_) | Says::Address { .. } => String::new(),
                    }) {
                        *alt = whole;
                    }
                    self.address(src);
                }
                Inline::Br | Inline::Html(_) => {}
            }
        }
        *inline = normalise(inline);
    }

    fn text(&mut self, text: &mut String) {
        let values = self.values;
        let settled = values.replaced(text, |stands| {
            self.seen.push(&stands.mark);
            match &stands.given.says {
                Says::Literal(text) => return text.clone(),
                // (a shape's, in an SVG: no reference in a text is one)
                Says::Address { .. } => return stands.given.code.clone(),
                Says::Refused(error) => self.refuse(stands.given, error.message(), Some(error)),
                Says::Value(value) => {
                    if !self.told.iter().any(|told| std::ptr::eq(*told, &**value)) {
                        self.told.push(value);
                    }
                    if value.text.chars().all(py_space) {
                        return String::new();
                    }
                }
            }
            stands.mark.clone()
        });
        if let Cow::Owned(settled) = settled {
            *text = settled;
        }
    }

    /// The address of a link or a picture, as the Markdown was read: percent-encoded.
    fn address(&mut self, address: &str) {
        self.recoded |= address.contains("xn--");
        for stands in &self.values.known {
            let coded: String = stands.mark.bytes().map(|b| format!("%{b:02X}")).collect();
            if address.contains(&coded) {
                self.refuse_address(stands);
            }
        }
    }

    fn refuse_address(&mut self, stands: &'v StandIn<'w>) {
        self.seen.push(&stands.mark);
        let why = "no value is put in the address of a link or a picture: write the address itself";
        self.refuse(stands.given, why, None);
    }

    fn refuse(&mut self, given: &'w InMarkup, why: &'w str, error: Option<&'w ToolError>) {
        if !self
            .refused
            .iter()
            .any(|(code, said, _)| (*code, *said) == (given.code.as_str(), why))
        {
            self.refused.push((&given.code, why, error));
        }
    }

    fn finish(mut self, call: &DeckCall<'_>) -> Result<Vec<&'w Written>, ToolError> {
        if self.recoded {
            for stands in &self.values.known {
                if !self.seen.contains(&stands.mark.as_str()) {
                    self.refuse_address(stands);
                }
            }
        }
        match self.refused.as_slice() {
            [] => Ok(self.told),
            [(_, _, Some(error))] => Err((*error).clone()),
            refused => Err(refusal(refused, call)),
        }
    }
}

/// One refusal of all of `refused`: each code, and why the first of them are.
fn refusal(refused: &[(&str, &str, Option<&ToolError>)], call: &DeckCall<'_>) -> ToolError {
    let (first, others) = refused.split_at(refused.len().min(REASONS));
    let reasons: Vec<String> = first.iter().map(|(code, why, _)| format!("{code}: {why}")).collect();
    let mut message = format!(
        "{} reference(s) cannot be filled in: {}",
        refused.len(),
        reasons.join("; ")
    );
    if !others.is_empty() {
        let codes: Vec<&str> = others.iter().map(|(code, ..)| *code).collect();
        message.push_str("; and ");
        message.push_str(&codes.join(", "));
    }
    let errors = || first.iter().filter_map(|(_, _, error)| *error);
    let code = errors().find_map(|error| match error.code() {
        ErrorCode::Refusal(code) => Some(code),
        ErrorCode::Failure(_) => None,
    });
    let mut options: Vec<Value> = Vec::new();
    for option in errors().filter_map(ToolError::way_out).flat_map(WayOut::valid_options) {
        if options.len() < REASONS && !options.contains(option) {
            options.push(option.clone());
        }
    }
    let again = TryCall {
        tool: call.tool.to_owned(),
        arguments: call.arguments.clone(),
        fill: vec![FIELD.to_owned()],
    };
    let way_out = WayOut::options(options).map_or_else(|| WayOut::call(again.clone()), |o| o.and_call(again.clone()));
    ToolError::refusal(code.unwrap_or(Refusal::InvalidArguments), message, way_out).at(FIELD)
}

/// The values `told` in a reply's `data`, and what is to be said of their rows.
pub(super) fn tell(told: &[&Written], data: &mut Map<String, Value>, warnings: &mut Vec<String>) {
    if told.is_empty() {
        return;
    }
    warnings.extend(told.iter().filter_map(|value| value.note.clone()));
    let facts = told.iter().take(TOLD).map(|value| Value::Object(value.brief.clone()));
    data.insert("facts".into(), facts.collect());
    if told.len() > TOLD {
        data.insert("facts_left_out".into(), Value::from(told.len() - TOLD));
    }
}

/// The values of one slide's shapes, to keep on them once they are on it.
#[derive(Default)]
pub(super) struct Kept {
    shapes: Vec<(String, Placed)>,
    cells: Vec<(String, Cell, Placed)>,
}

impl Kept {
    /// The values `placed` in the text of the shape `local`, or of its table's `cell`.
    ///
    /// # Errors
    /// As [`few`].
    pub(super) fn add(&mut self, local: &str, cell: Option<Cell>, placed: Placed) -> Result<(), ToolError> {
        few(&placed)?;
        if !placed.is_empty() {
            match cell {
                Some(cell) => self.cells.push((local.to_owned(), cell, placed)),
                None => self.shapes.push((local.to_owned(), placed)),
            }
        }
        Ok(())
    }

    /// The values kept on their shapes, which are in `part` now.
    ///
    /// # Errors
    /// As [`replace_each`].
    pub(super) fn keep(self, working: &mut Working, part: &str, slide: u32) -> Result<(), ToolError> {
        let shapes: Vec<(&str, Vec<(usize, &Written)>)> = self
            .shapes
            .iter()
            .map(|(local, placed)| (local.as_str(), lent(placed)))
            .collect();
        if !shapes.is_empty() {
            replace_each(working, part, &shapes)?;
        }
        for table in self.cells.chunk_by(|a, b| a.0 == b.0) {
            let Some((local, ..)) = table.first() else { continue };
            let found = Found {
                part: part.to_owned(),
                sheet: Sheet::Slide(slide),
                local: local.clone(),
            };
            let mut text = TableText::of(&found);
            for (_, cell, placed) in table {
                text.wrote(working, *cell, Some(""), &lent(placed))?;
            }
            text.finish(working)?;
        }
        Ok(())
    }
}

fn lent(placed: &Placed) -> Vec<(usize, &Written)> {
    placed.iter().map(|(at, value)| (*at, value)).collect()
}

/// # Errors
/// `limit`: more than [`MAX_FACTS`] values in one text, as in any other.
pub(super) fn few(placed: &Placed) -> Result<(), ToolError> {
    if placed.len() <= MAX_FACTS {
        return Ok(());
    }
    let message = format!("more than {MAX_FACTS} references in one text");
    let refused = ToolError::failure(Failure::Limit, message).with_detail("limit", Value::from(MAX_FACTS));
    Err(refused.at(FIELD))
}
