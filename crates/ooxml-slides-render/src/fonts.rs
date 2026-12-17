//! Owns: the faces a render has -- the measure its text is laid out and drawn with, and the
//! families it holds a copy of -- and, from them, the symbol faces it draws as the Unicode
//! their codes stand for (pptx2svg 0.3.10's `symbols.absent_faces`: Symbol, Wingdings and the
//! like, when the render has no copy).
//!
//! Must not: measure a line, choose between faces (the lookup order is `ooxml_fonts`'), or
//! read a face anywhere but the deck.

use ooxml_drawingml::drawable::{Bullet, Element, TextBody};
use ooxml_fonts::substitutes::family_key;
use ooxml_fonts::symbols::symbol_face;
use ooxml_fonts::{layered_tables, OfficeTables, SourceTables, POWERPOINT_LOOKUP};
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_slides::Deck;
use ooxml_slides_layout::faces::{deck_faces, FaceTables};
use ooxml_text::script::is_private_use;
use std::collections::BTreeSet;
use std::sync::Arc;

/// The faces a render measures and draws with.
#[derive(Debug, Clone)]
pub struct SlideFonts {
    /// The measure: the deck's faces, then the recorded symbol tables, then the Office tables,
    /// in PowerPoint's order.
    pub measure: TableMeasurer,
    /// The families the render holds a copy of, by family key.
    pub families: BTreeSet<String>,
}

impl SlideFonts {
    /// The faces `deck` carries and nothing else: no face of the host's, no folder's (as the
    /// frozen 0.3.10 renders were made); then the bundle's and the Office tables (`office`).
    #[must_use]
    pub fn of_deck(deck: &Deck, office: &Arc<OfficeTables>) -> SlideFonts {
        SlideFonts::of_tables(deck_faces(deck, None).tables(), office)
    }

    /// [`SlideFonts::of_deck`] from the deck's embedded faces' measure tables, read already
    /// (`ooxml_slides_layout::faces::FaceMemo`).
    #[must_use]
    pub fn of_tables(embedded: FaceTables, office: &Arc<OfficeTables>) -> SlideFonts {
        let families = embedded.keys().cloned().collect();
        let tables = SourceTables {
            embedded,
            bundle: office.bundle_faces().clone(),
            recorded_symbols: true,
            ..SourceTables::default()
        };
        SlideFonts {
            measure: TableMeasurer::for_rules(&POWERPOINT, Arc::clone(office))
                .with_tables(Arc::new(layered_tables(&POWERPOINT_LOOKUP, &tables))),
            families,
        }
    }

    /// The symbol faces `elements` draw text or a character bullet in that the render holds no
    /// copy of, by [`symbol_face`] name.
    #[must_use]
    pub fn absent_symbol_faces(&self, elements: &[Element]) -> BTreeSet<String> {
        let mut used = Vec::new();
        for element in elements {
            symbol_families(element, &mut used);
        }
        used.into_iter()
            .filter(|family| !self.families.contains(&family_key(family)))
            .filter_map(|family| symbol_face(&family).map(str::to_owned))
            .collect()
    }
}

/// The families of `element`'s text (a run's symbol face where it holds private-use
/// characters) and character bullets that name a symbol face.
fn symbol_families(element: &Element, out: &mut Vec<String>) {
    match element {
        Element::Shape(s) => body_families(s.text.as_ref(), out),
        Element::Table(t) => {
            for cell in t.rows.iter().flat_map(|r| &r.cells) {
                body_families(cell.text.as_ref(), out);
            }
        }
        Element::Group(g) => {
            for child in &g.children {
                symbol_families(child, out);
            }
        }
        Element::Connector(_) | Element::Image(_) => {}
    }
}

fn body_families(body: Option<&TextBody>, out: &mut Vec<String>) {
    let mut note = |family: Option<&str>, text: &str| {
        if let Some(family) = family.filter(|f| !text.is_empty() && symbol_face(f).is_some()) {
            out.push(family.to_owned());
        }
    };
    for paragraph in body.map_or(&[][..], |b| &b.paragraphs[..]) {
        let p = &paragraph.properties;
        if let Some(Bullet::Char(c)) = &p.bullet {
            let first = paragraph.runs.iter().find(|r| !r.text.is_empty());
            let family = p
                .bullet_font
                .as_deref()
                .or_else(|| first.and_then(|r| r.properties.font_family.as_deref()));
            note(family, c);
        }
        for run in &paragraph.runs {
            note(run.properties.font_family.as_deref(), &run.text);
            // its private-use characters are drawn in its symbol face (`a:sym`)
            if run.text.chars().any(is_private_use) {
                note(run.properties.font_family_sym.as_deref(), &run.text);
            }
        }
    }
}
