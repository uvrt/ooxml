//! Owns: a deck's field key (main's ruling on the CSL3 follow-up): the date fields the deck's
//! slides, layouts and masters draw (a layout's or master's placeholders are not drawn on a
//! slide), by (field type, run language) per part
//! ([`DeckFields`], carried from version to version with only the changed parts read again),
//! and what they show at an ask's date and in its language ([`DeckFields::key`]: the
//! evaluated strings, a run with no stated language evaluated in the ask's), hashed short
//! for the deck feed's token (`<nonce>-<seq>~<hash>`). Two asks whose dates and languages
//! show the same strings have one key: a clock that moved without changing what the deck
//! shows paints nothing again.
//!
//! Must not: paint, read a part that did not change, or look at notes (the feed draws none).

use ooxml_drawingml::text::TextBody;
use ooxml_drawingml::tree::Node;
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

/// The date fields of one version's slides, layouts and masters, by part (a part with none
/// left out).
#[derive(Debug, Clone, Default)]
pub(crate) struct DeckFields {
    parts: HashMap<String, Arc<BTreeSet<Field>>>,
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
        let mut found = BTreeSet::new();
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
        if !found.is_empty() {
            self.parts.insert(part.to_owned(), Arc::new(found));
        }
        Ok(())
    }

    /// Whether slide `entry` may show a date field: its part, its layout or its master
    /// holds one.
    pub(crate) fn shows(&self, entry: &SlideEntry) -> bool {
        [Some(&entry.part), entry.layout.as_ref(), entry.master.as_ref()]
            .into_iter()
            .flatten()
            .any(|part| self.parts.contains_key(part))
    }

    /// The key of a painting under `options`: each date field's text at its date, in its
    /// run's language (else `options`'), hashed short.
    pub(crate) fn key(&self, options: &RenderOptions) -> String {
        self.key_at(options.now, language_of(options))
    }

    fn key_at(&self, now: Clock, language: &str) -> String {
        let at = FieldContext {
            slide_number: None,
            now,
            language: Some(language),
        };
        let fields: BTreeSet<&Field> = self.parts.values().flat_map(|f| f.iter()).collect();
        let mut written = String::new();
        for (kind, lang) in fields {
            let text = evaluate(Some(kind), "", lang.as_deref(), &at);
            written.push_str(&format!("{kind}\u{1}{}\u{1}{text}\n", lang.as_deref().unwrap_or("")));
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

fn node_fields(node: &Node, out: &mut BTreeSet<Field>) {
    match node {
        Node::Shape(shape) => body_fields(shape.text.as_ref(), out),
        Node::Table(table) => {
            for cell in table.rows.iter().flat_map(|r| &r.cells) {
                body_fields(cell.text.as_ref(), out);
            }
        }
        Node::Group(group) => {
            for child in &group.children {
                node_fields(child, out);
            }
        }
        Node::Connector(_) | Node::Picture(_) | Node::Frame(_) => {}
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
        let set: BTreeSet<Field> = found
            .iter()
            .map(|(k, l)| ((*k).to_owned(), l.map(str::to_owned)))
            .collect();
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
        assert_eq!(dated.key_at(at(4, 9), "de-DE"), dated.key_at(at(4, 17), "de-DE"));
        assert_ne!(dated.key_at(at(4, 9), "de-DE"), dated.key_at(at(5, 9), "de-DE"));
        assert_ne!(dated.key_at(at(4, 9), "de-DE"), dated.key_at(at(4, 9), "fr-FR"));
        // a run of its own language does not follow the ask's
        let own = fields(&[("datetime4", Some("de-DE"))]);
        assert_eq!(own.key_at(at(4, 9), "de-DE"), own.key_at(at(4, 9), "fr-FR"));
        // no date field: one key whatever the ask
        let none = DeckFields::default();
        assert_eq!(none.key_at(at(4, 9), "de-DE"), none.key_at(at(9, 1), "fr-FR"));
        assert_eq!(none.key_at(at(4, 9), "de-DE").len(), HASH_DIGITS);
    }
}
