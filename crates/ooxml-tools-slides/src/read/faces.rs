//! Owns: the faces a shape's text asks for (round 63, R5) -- its runs' Latin face where they
//! hold text outside the East Asian ranges, their East Asian face where they hold East Asian
//! text (the ranges the drawing splits a run by, `ooxml_text::script::is_cjk`), their complex
//! script face where they hold Arabic, Hebrew, Thai or Devanagari, their symbol face (`a:sym`)
//! where they hold private-use characters, a drawn bullet's face --
//! and how this server draws each ([`Drawing`]): `installed` where the session's raster (or the
//! deck's embedded faces) holds the face, `substituted: <face>` where the face's `font-family`
//! stack (`ooxml_fonts::font_family_names`, the mapping the slide drawing writes it with)
//! reaches another face first, `missing` where it reaches none but its generic family.
//!
//! Must not: choose a face (the raster's database does), or lay text out.

use ooxml_drawingml::drawable::{Bullet, RunProperties};
use ooxml_fonts::fallback::{fallback_script, FallbackScript};
use ooxml_fonts::substitutes::family_key;
use ooxml_fonts::{font_family_names, FontMapping};
use ooxml_raster::FontSet;
use ooxml_slides::Deck;
use ooxml_slides_layout::faces::deck_faces;
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_slides_layout::{Element as Resolution, Kind};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

use crate::checks::Measuring;

/// A text's slot a face is asked for, as geometry's `faces` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Slot {
    Latin,
    EastAsian,
    Complex,
    Symbol,
    Bullet,
}

impl Slot {
    fn name(self) -> &'static str {
        match self {
            Slot::Latin => "latin",
            Slot::EastAsian => "east_asian",
            Slot::Complex => "complex",
            Slot::Symbol => "symbol",
            Slot::Bullet => "bullet",
        }
    }
}

/// How this server draws a face.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Drawn {
    /// In the face itself.
    Installed,
    /// In another face its stack names.
    Substituted(String),
    /// In none its stack names: in its generic family's face (`None`: no face at all).
    Missing(Option<String>),
}

impl Drawn {
    fn text(&self) -> String {
        match self {
            Drawn::Installed => "installed".into(),
            Drawn::Substituted(face) => format!("substituted: {face}"),
            Drawn::Missing(_) => "missing".into(),
        }
    }
}

/// What a deck's text is drawn with: the session raster's faces and the deck's embedded
/// families, the font mapping the drawing writes stacks with.
pub(crate) struct Drawing<'a> {
    fonts: &'a FontSet,
    embedded: BTreeSet<String>,
    mapping: FontMapping,
}

impl<'a> Drawing<'a> {
    /// `deck` drawn with `fonts` (the session raster's), its embedded faces as `measuring`
    /// keeps them.
    pub(crate) fn of(deck: &Deck, fonts: &'a FontSet, measuring: &Measuring<'_>) -> Drawing<'a> {
        let tables = match measuring.faces {
            Some(memo) => memo.tables(deck),
            None => deck_faces(deck, None).tables(),
        };
        Drawing {
            fonts,
            embedded: tables.keys().cloned().collect(),
            mapping: FontMapping::office_default(),
        }
    }

    /// How `face` is drawn.
    pub(crate) fn drawn(&self, face: &str) -> Drawn {
        if self.embedded.contains(&family_key(face)) {
            return Drawn::Installed;
        }
        let names = font_family_names(&[face], &self.mapping);
        let Some((generic, named)) = names.split_last() else {
            return Drawn::Missing(None);
        };
        let named: Vec<&str> = named.iter().map(String::as_str).collect();
        let own = [Some(face), ooxml_fonts::css::typographic_family(face)];
        match self.fonts.drawn_family(&named) {
            Some(found) if own.iter().flatten().any(|o| o.eq_ignore_ascii_case(&found)) => Drawn::Installed,
            Some(found) => Drawn::Substituted(found),
            None => Drawn::Missing(self.fonts.drawn_family(&[generic.as_str()])),
        }
    }
}

/// The faces `resolved`'s text asks for, by slot, each once, in slot order then first use.
pub(crate) fn asked(resolved: &Resolution) -> Vec<(Slot, String)> {
    let mut out = Vec::new();
    match &resolved.kind {
        Kind::Shape(look) => body(look.text.as_ref(), &mut out),
        Kind::Table(table) => {
            for cell in table.rows.iter().flat_map(|r| &r.cells) {
                body(cell.text.as_ref(), &mut out);
            }
        }
        _ => {}
    }
    out.sort_by_key(|(slot, _)| *slot);
    out
}

fn add(out: &mut Vec<(Slot, String)>, slot: Slot, face: Option<&str>) {
    if let Some(face) = face.filter(|f| !f.is_empty() && !f.starts_with('+')) {
        if !out.iter().any(|(s, f)| *s == slot && f == face) {
            out.push((slot, face.to_owned()));
        }
    }
}

fn body(body: Option<&ResolvedBody>, out: &mut Vec<(Slot, String)>) {
    for paragraph in body.map_or(&[][..], |b| &b.paragraphs[..]) {
        let first = paragraph.runs.iter().find(|r| !r.text.is_empty());
        let mut any = false;
        for run in paragraph.runs.iter().filter(|r| !r.text.is_empty()) {
            any = true;
            run_faces(&run.properties, &run.text, out);
        }
        let numbered = matches!(
            paragraph.properties.bullet,
            Some(Bullet::Char(_) | Bullet::AutoNumber { .. })
        );
        if any && numbered {
            let face = paragraph
                .properties
                .bullet_font
                .as_deref()
                .or_else(|| first.and_then(|r| r.properties.font_family.as_deref()));
            add(out, Slot::Bullet, face);
        }
    }
}

fn run_faces(p: &RunProperties, text: &str, out: &mut Vec<(Slot, String)>) {
    let (mut latin, mut east_asian, mut complex, mut symbol) = (false, false, false, false);
    let sym = p.font_family_sym.as_deref().filter(|f| !f.is_empty());
    for ch in text.chars().filter(|c| !c.is_whitespace()) {
        if sym.is_some() && ooxml_text::script::is_private_use(ch) {
            symbol = true;
        } else if ooxml_text::script::is_cjk(ch) {
            east_asian = true;
        } else if matches!(
            fallback_script(ch),
            Some(FallbackScript::Arabic | FallbackScript::Hebrew | FallbackScript::Thai | FallbackScript::Devanagari)
        ) {
            complex = true;
        } else {
            latin = true;
        }
    }
    if latin {
        add(out, Slot::Latin, p.font_family.as_deref());
    }
    if east_asian {
        add(
            out,
            Slot::EastAsian,
            p.font_family_ea.as_deref().or(p.font_family.as_deref()),
        );
    }
    if complex {
        add(
            out,
            Slot::Complex,
            p.font_family_cs.as_deref().or(p.font_family.as_deref()),
        );
    }
    if symbol {
        add(out, Slot::Symbol, sym);
    }
}

/// The faces `elements` (a drawn view's, groups and diagrams walked) ask for that this
/// server draws as missing, each once in order of use, with the face each is drawn as.
pub(crate) fn missing_in(elements: &[Resolution], drawing: &Drawing<'_>, out: &mut Vec<(String, Option<String>)>) {
    for element in elements {
        match &element.kind {
            Kind::Group { children, .. } => missing_in(children, drawing, out),
            Kind::Diagram(look) => missing_in(&look.children, drawing, out),
            _ => {
                for (_, face) in asked(element) {
                    if out.iter().any(|(f, _)| *f == face) {
                        continue;
                    }
                    if let Drawn::Missing(drawn) = drawing.drawn(&face) {
                        out.push((face, drawn));
                    }
                }
            }
        }
    }
}

/// Geometry's `faces` of `asked`: by slot, each face with how it is drawn.
pub(crate) fn faces_json(asked: &[(Slot, String)], drawing: &Drawing<'_>) -> Option<Value> {
    if asked.is_empty() {
        return None;
    }
    let mut out = Map::new();
    for (slot, face) in asked {
        let entry = out.entry(slot.name()).or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(map) = entry {
            map.insert(face.clone(), Value::from(drawing.drawn(face).text()));
        }
    }
    Some(Value::Object(out))
}
