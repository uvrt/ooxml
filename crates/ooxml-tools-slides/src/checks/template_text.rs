//! Owns: the small text a template gives its slides ([`TemplateText`]): a slide number, date or footer
//! whose size its layout, its master or the presentation states. It is no text of the slide's to mend,
//! so it is told once for the deck, by a check and after a change of the template, whose text boxes with
//! such a field are told then too ([`OfTemplate`]).
//!
//! Must not: resolve a size, or find the slide's own small text (`text_facts` does, and says which of it
//! is its template's).

use super::text_facts::{drawn_elements, drawn_size, Holder, Names, SmallText};
use crate::minimum::TextMinimums;
use ooxml_slides::{Deck, SlideEntry};
use ooxml_slides_layout::resolve::{Kind, Layer as From, ResolvedSlide};
use ooxml_slides_layout::text_chain::Layer;
use serde_json::{Map, Value};

/// The small text a template gives its slides, told once for the deck and counted as no fault of
/// theirs.
pub(crate) const TEMPLATE_SMALL_TEXT: &str = "template_small_text";
const TEMPLATE_SMALL_TEXT_NOTE: &str = "template_small_text: below the minimum as the template has it, for all of these slides: nothing to mend on a slide. Where the template may change, set the size where from says.";

/// What is told of the small text a slide's template gives it: its slide number, date and footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OfTemplate {
    /// Nothing: the call changed slides, which cannot mend it.
    Nothing,
    /// That of the slide's placeholders (a check).
    Placeholders,
    /// That of the template's own text boxes too: the call changed a template.
    All,
}

impl OfTemplate {
    /// What is told of `slide`, whose placeholders have `found`.
    pub(super) fn told(
        self,
        mut found: Vec<SmallText>,
        (slide, names): (&ResolvedSlide, &Names<'_>),
        minimums: &TextMinimums,
    ) -> Vec<SmallText> {
        match (self, minimums.get("body")) {
            (OfTemplate::Nothing, _) => found.clear(),
            (OfTemplate::All, Some(minimum)) => found.extend(template_fields(slide, names, *minimum)),
            _ => {}
        }
        found
    }
}

/// The small text of the slides' templates, each with its slide's number.
#[derive(Default)]
pub(super) struct TemplateText(Vec<(usize, SmallText)>);

impl TemplateText {
    /// What the template gives the slide `entry`.
    pub(super) fn add(&mut self, deck: &Deck, entry: &SlideEntry, found: Vec<SmallText>) {
        let number = deck.slides().iter().position(|slide| slide.id == entry.id);
        let number = number.map_or(0, |at| at + 1);
        self.0.extend(found.into_iter().map(|text| (number, text)));
    }

    /// Its entries and their note, where there are any.
    pub(super) fn put(&self, out: &mut Map<String, Value>) {
        if !self.0.is_empty() {
            out.insert(TEMPLATE_SMALL_TEXT.into(), Value::from(listed(&self.0)));
            out.insert(
                format!("{TEMPLATE_SMALL_TEXT}_note"),
                Value::from(TEMPLATE_SMALL_TEXT_NOTE),
            );
        }
    }
}

/// The slide numbers and dates in text boxes of the slide's layout and master, below the `minimum` of
/// a shape's text: what its template draws of them beside its placeholders, as a change of the
/// template tells it.
fn template_fields(slide: &ResolvedSlide, names: &Names<'_>, minimum: f64) -> Vec<SmallText> {
    let mut out: Vec<SmallText> = Vec::new();
    for element in drawn_elements(slide) {
        let layer = match element.layer {
            From::Layout => Layer::Layout,
            From::Master => Layer::Master,
            _ => continue,
        };
        let Kind::Shape(look) = &element.kind else { continue };
        let Some(body) = look.text.as_ref().filter(|_| !element.info.hidden) else {
            continue;
        };
        for run in body.paragraphs.iter().flat_map(|paragraph| &paragraph.runs) {
            let kind = match run.field_type.as_deref() {
                Some("slidenum") => "sldNum",
                Some(field) if field.starts_with("datetime") => "dt",
                _ => continue,
            };
            let size = drawn_size(run.properties.font_size, body.properties.font_scale);
            if size >= minimum {
                continue;
            }
            let (sheet, _) = names.sheet(layer, None).unwrap_or_default();
            out.push(SmallText {
                address: String::new(),
                size,
                source: format!("{sheet} text box"),
                holder: Holder::Shape,
                of_template: Some(kind),
            });
        }
    }
    out
}

/// The small text of the template on each slide, by its number, as the checks list it: an entry a
/// type, size and source, for all of the slides that show it.
fn listed(found: &[(usize, SmallText)]) -> Vec<Value> {
    /// The most slides an entry lists.
    const SLIDES: usize = 12;
    let mut out: Vec<(&SmallText, Vec<usize>)> = Vec::new();
    for (slide, text) in found {
        let same = |(one, _): &&mut (&SmallText, Vec<usize>)| {
            one.of_template == text.of_template && one.size == text.size && one.source == text.source
        };
        match out.iter_mut().find(same) {
            Some((_, slides)) if slides.last() == Some(slide) => {}
            Some((_, slides)) => slides.push(*slide),
            None => out.push((text, vec![*slide])),
        }
    }
    let entry = |(text, mut slides): (&SmallText, Vec<usize>)| {
        let mut entry = Map::new();
        entry.insert("type".into(), Value::from(text.of_template));
        entry.insert("size".into(), Value::from(text.size));
        entry.insert("from".into(), Value::from(text.source.as_str()));
        let more = slides.len().saturating_sub(SLIDES);
        slides.truncate(SLIDES);
        entry.insert("slides".into(), Value::from(slides));
        if more > 0 {
            entry.insert("more_slides".into(), Value::from(more));
        }
        Value::Object(entry)
    };
    out.into_iter().map(entry).collect()
}
