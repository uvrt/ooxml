//! Owns: a deck's field key (main's ruling on the CSL3 follow-up): the date fields the deck's
//! slides, layouts and masters draw (a layout's or master's placeholders are not drawn on a
//! slide), by (field type, run language) per part
//! ([`DeckFields`], carried from version to version with only the changed parts read again),
//! whether a chart is among what the part draws; and what they show at an ask's date and in its language ([`DeckFields::key`]: the
//! evaluated strings, a run with no stated language evaluated in the ask's), hashed short
//! for the deck feed's token (`<nonce>-<seq>~<hash>`). Two asks whose dates and languages
//! show the same strings have one key (with a chart, two asks whose locales write numbers and
//! dates alike; en-US's is the key of a deck without one): a clock that moved without changing what the deck
//! shows paints nothing again.
//!
//! Must not: paint, read a part that did not change, or look at notes (the feed draws none).

use ooxml_drawingml::text::TextBody;
use ooxml_drawingml::tree::Node;
use ooxml_numfmt::{Locale, EN_US};
use ooxml_slides::{Deck, PartKind, SlideEntry};
use ooxml_slides_layout::fields::{date_format_index, evaluate, Clock, FieldContext};
use ooxml_slides_render::RenderOptions;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// A date field as the key counts it: its type, its run's stated language.
type Field = (String, Option<String>);

/// How many hexadecimal digits of the key's digest a token carries.
const HASH_DIGITS: usize = 12;

/// The language a painting under `options` writes a run of no stated language in.
pub(crate) fn language_of(options: &RenderOptions) -> &str {
    options.language.as_deref().unwrap_or("en-US")
}

/// What of a part's drawing follows the ask: its date fields, and whether it draws a chart.
#[derive(Debug, Default)]
struct Shown {
    dates: BTreeSet<Field>,
    chart: bool,
}

/// What follows the ask in one version's slides, layouts and masters, by part (a part with
/// nothing of it left out).
#[derive(Debug, Clone, Default)]
pub(crate) struct DeckFields {
    parts: HashMap<String, Arc<Shown>>,
}

impl DeckFields {
    /// Every slide's, layout's and master's date fields in `deck`.
    pub(crate) fn of(deck: &Deck) -> Result<DeckFields, ooxml_slides::SlidesError> {
        let mut out = DeckFields::default();
        for kind in [PartKind::Slide, PartKind::Layout, PartKind::Master] {
            for part in deck.parts(kind) {
                out.read(deck, part, kind)?;
            }
        }
        Ok(out)
    }

    /// These fields carried to `now`: the parts in `changed` read again, those gone dropped.
    pub(crate) fn advanced(
        &self,
        now: &Deck,
        changed: &HashSet<String>,
    ) -> Result<DeckFields, ooxml_slides::SlidesError> {
        let mut out = DeckFields {
            parts: self
                .parts
                .iter()
                .filter(|(part, _)| !changed.contains(*part) && now.kind_of(part).is_some())
                .map(|(part, fields)| (part.clone(), Arc::clone(fields)))
                .collect(),
        };
        for part in changed {
            if let Some(kind @ (PartKind::Slide | PartKind::Layout | PartKind::Master)) = now.kind_of(part) {
                out.read(now, part, kind)?;
            }
        }
        Ok(out)
    }

    fn read(&mut self, deck: &Deck, part: &str, kind: PartKind) -> Result<(), ooxml_slides::SlidesError> {
        let mut found = Shown::default();
        // a layout's or master's placeholder is never drawn on a slide
        let template = kind != PartKind::Slide;
        let mut walk = |shapes: &[Node]| {
            shapes
                .iter()
                .filter(|n| !(template && placeholder(n)))
                .for_each(|n| node_fields(n, &mut found));
        };
        match kind {
            PartKind::Slide => deck.slide_part(part)?.iter().for_each(|p| walk(&p.sheet.shapes)),
            PartKind::Layout => deck.layout(part)?.iter().for_each(|p| walk(&p.sheet.shapes)),
            _ => deck.master(part)?.iter().for_each(|p| walk(&p.sheet.shapes)),
        }
        if found.chart || !found.dates.is_empty() {
            self.parts.insert(part.to_owned(), Arc::new(found));
        }
        Ok(())
    }

    /// Whether slide `entry` may show a date field or a chart: its part, its layout or its
    /// master holds one.
    pub(crate) fn shows(&self, entry: &SlideEntry) -> bool {
        [Some(&entry.part), entry.layout.as_ref(), entry.master.as_ref()]
            .into_iter()
            .flatten()
            .any(|part| self.parts.contains_key(part))
    }

    /// The key of a painting under `options`: each date field's text at its date, in its
    /// run's language (else `options`'), and for a chart the locale where it is not en-US,
    /// hashed short.
    pub(crate) fn key(&self, options: &RenderOptions) -> String {
        self.key_at(options.now, language_of(options), &options.numbers)
    }

    fn key_at(&self, now: Clock, language: &str, numbers: &Locale) -> String {
        let at = FieldContext {
            slide_number: None,
            now,
            language: Some(language),
        };
        let fields: BTreeSet<&Field> = self.parts.values().flat_map(|f| f.dates.iter()).collect();
        let mut written = String::new();
        for (kind, lang) in fields {
            let text = evaluate(Some(kind), "", lang.as_deref(), &at);
            written.push_str(&format!("{kind}\u{1}{}\u{1}{text}\n", lang.as_deref().unwrap_or("")));
        }
        if *numbers != EN_US && self.parts.values().any(|f| f.chart) {
            written.push_str(&format!("chart\u{1}{numbers:?}\n"));
        }
        ooxml_base::sha1::hex_prefix(written.as_bytes(), HASH_DIGITS)
    }
}

fn placeholder(node: &Node) -> bool {
    match node {
        Node::Shape(shape) => shape.placeholder.is_some(),
        Node::Table(table) => table.placeholder.is_some(),
        Node::Picture(picture) => picture.placeholder.is_some(),
        Node::Connector(_) | Node::Group(_) | Node::Frame(_) => false,
    }
}

fn node_fields(node: &Node, out: &mut Shown) {
    match node {
        Node::Shape(shape) => body_fields(shape.text.as_ref(), &mut out.dates),
        Node::Table(table) => {
            for cell in table.rows.iter().flat_map(|r| &r.cells) {
                body_fields(cell.text.as_ref(), &mut out.dates);
            }
        }
        Node::Group(group) => {
            for child in &group.children {
                node_fields(child, out);
            }
        }
        Node::Frame(frame) => out.chart |= frame.what == "chart",
        Node::Connector(_) | Node::Picture(_) => {}
    }
}

fn body_fields(body: Option<&TextBody>, out: &mut BTreeSet<Field>) {
    for run in body.iter().flat_map(|b| &b.paragraphs).flat_map(|p| &p.runs) {
        if let Some(kind) = run.field_type.as_deref().filter(|k| date_format_index(k).is_some()) {
            let lang = run.properties.as_ref().and_then(|p| p.lang.clone());
            out.insert((kind.to_owned(), lang));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(found: &[(&str, Option<&str>)]) -> DeckFields {
        let dates = found
            .iter()
            .map(|(k, l)| ((*k).to_owned(), l.map(str::to_owned)))
            .collect();
        let set = Shown { dates, chart: false };
        DeckFields {
            parts: HashMap::from([("ppt/slides/slide1.xml".to_owned(), Arc::new(set))]),
        }
    }

    fn at(day: u32, hour: u32) -> Clock {
        Clock {
            year: 2026,
            month: 3,
            day,
            hour,
            minute: 0,
            second: 0,
        }
    }

    #[test]
    fn the_key_follows_what_the_fields_show_not_the_clock() {
        let dated = fields(&[("datetime4", None)]);
        // a date-only field: the hour does not show
        assert_eq!(
            dated.key_at(at(4, 9), "de-DE", &EN_US),
            dated.key_at(at(4, 17), "de-DE", &EN_US)
        );
        assert_ne!(
            dated.key_at(at(4, 9), "de-DE", &EN_US),
            dated.key_at(at(5, 9), "de-DE", &EN_US)
        );
        assert_ne!(
            dated.key_at(at(4, 9), "de-DE", &EN_US),
            dated.key_at(at(4, 9), "fr-FR", &EN_US)
        );
        // a run of its own language does not follow the ask's
        let own = fields(&[("datetime4", Some("de-DE"))]);
        assert_eq!(
            own.key_at(at(4, 9), "de-DE", &EN_US),
            own.key_at(at(4, 9), "fr-FR", &EN_US)
        );
        // no date field: one key whatever the ask
        let none = DeckFields::default();
        assert_eq!(
            none.key_at(at(4, 9), "de-DE", &EN_US),
            none.key_at(at(9, 1), "fr-FR", &EN_US)
        );
        assert_eq!(none.key_at(at(4, 9), "de-DE", &EN_US).len(), HASH_DIGITS);
    }

    #[test]
    fn a_charts_key_follows_the_locale() {
        let dutch = Locale::new(',', '.', "dmy", "nl-NL", ';').unwrap();
        let key = |chart: bool, numbers: &Locale| {
            let shown = Shown {
                chart,
                ..Shown::default()
            };
            let parts = HashMap::from([("ppt/slides/slide1.xml".to_owned(), Arc::new(shown))]);
            DeckFields { parts }.key_at(at(4, 9), "en-US", numbers)
        };
        assert_ne!(key(true, &dutch), key(true, &EN_US));
        assert_eq!(key(false, &dutch), key(false, &EN_US));
        // en-US: the key it had before charts were counted
        assert_eq!(key(true, &EN_US), key(false, &EN_US));
    }
}
