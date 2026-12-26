//! Owns: the faces a shape's text asks for (round 63, R5) -- its runs' Latin face where they
//! hold text outside the East Asian ranges, their East Asian face where they hold East Asian
//! text (the ranges the drawing splits a run by, `ooxml_text::script::is_cjk`), their complex
//! script face where they hold Arabic, Hebrew, Thai or Devanagari, their symbol face (`a:sym`)
//! where they hold private-use characters, a drawn bullet's face --
//! and how this server draws each ([`Drawing`]), by the answer its text is laid out and drawn
//! with (`ooxml_fonts::FaceResolver`): `installed` where that is the face itself,
//! `substituted: <face>` where it is another, `missing` where the family is not known. And the
//! line a render and a check say of the faces drawn in a stand-in ([`stand_ins_said`]); and the
//! faces with no bold that bold text is in ([`boldless`]).
//!
//! Must not: choose a face (the resolver does), or lay text out.

use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::drawable::{Bullet, RunProperties};
use ooxml_fonts::fallback::{fallback_script, FallbackScript};
use ooxml_fonts::substitutes::generic_family;
use ooxml_fonts::{FaceResolver, Standing};
use ooxml_raster::FontSet;
use ooxml_slides::Deck;
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_slides_layout::{Element as Resolution, Kind};
use serde_json::{Map, Value};
use std::sync::Arc;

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
    /// In a stand-in's, or its generic family's (`None`: no face at all).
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

/// What a deck's text is drawn with: the session raster's faces, and what answers a face name
/// for its layout and its drawing.
pub(crate) struct Drawing<'a> {
    fonts: &'a FontSet,
    faces: Arc<FaceResolver>,
}

impl<'a> Drawing<'a> {
    /// `deck` drawn with `fonts` (the session raster's), its face names answered as `measuring`
    /// measures them.
    pub(crate) fn of(deck: &Deck, fonts: &'a FontSet, measuring: &Measuring<'_>) -> Drawing<'a> {
        Drawing {
            fonts,
            faces: measuring.resolver(deck),
        }
    }

    /// How `face` is drawn.
    pub(crate) fn drawn(&self, face: &str) -> Drawn {
        let named = self.faces.face(face);
        let names: Vec<&str> = named.names.iter().map(String::as_str).collect();
        let found = self.fonts.drawn_family(&names);
        match (named.standing, found) {
            (Standing::Own, _) => Drawn::Installed,
            (Standing::Missing, found) => Drawn::Missing(found),
            (_, Some(found)) if found.eq_ignore_ascii_case(face) => Drawn::Installed,
            (_, Some(found)) => Drawn::Substituted(found),
            (_, None) => Drawn::Missing(self.fonts.drawn_family(&[generic_family(face).name()])),
        }
    }

    /// What `face` is drawn as where that is a stand-in: not itself, nor the substitute the
    /// Office table names for it.
    fn stand_in(&self, face: &str) -> Option<StandIn> {
        let named = self.faces.face(face);
        let drawn = match self.drawn(face) {
            Drawn::Missing(drawn) => drawn,
            Drawn::Substituted(drawn) if named.standing != Standing::Substitute => Some(drawn),
            _ => return None,
        };
        Some(StandIn {
            face: face.to_owned(),
            drawn,
            measured: named.known(),
        })
    }
}

/// A face this server draws in another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StandIn {
    pub face: String,
    /// What it is drawn as (`None`: its text is not drawn).
    pub drawn: Option<String>,
    /// Whether its own widths are known, so that its text wraps as in PowerPoint.
    pub measured: bool,
}

impl StandIn {
    fn said(&self) -> String {
        match (&self.drawn, self.measured) {
            (Some(drawn), true) => format!("drawn as {drawn}"),
            (Some(drawn), false) => format!("measured and drawn as {drawn}"),
            (None, _) => "its text is not drawn".to_owned(),
        }
    }
}

/// The stand-ins one line names; it counts the rest.
const STAND_INS: usize = 4;

/// The one line a render and a check say of the stand-ins `found` (none: nothing).
pub(crate) fn stand_ins_said(found: &[StandIn]) -> Option<String> {
    if let [one] = found {
        return Some(format!(
            "face {} is not on this server: {}",
            repr_str(&one.face),
            one.said()
        ));
    }
    let named = found.iter().take(STAND_INS);
    let mut said: Vec<String> = named.map(|s| format!("{} ({})", repr_str(&s.face), s.said())).collect();
    if found.len() > STAND_INS {
        said.push(format!("{} more", found.len() - STAND_INS));
    }
    (!said.is_empty()).then(|| format!("faces not on this server: {}", said.join(", ")))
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
/// server draws in a stand-in, each once in order of use.
pub(crate) fn stand_ins_in(elements: &[Resolution], drawing: &Drawing<'_>, out: &mut Vec<StandIn>) {
    for element in elements {
        match &element.kind {
            Kind::Group { children, .. } => stand_ins_in(children, drawing, out),
            Kind::Diagram(look) => stand_ins_in(&look.children, drawing, out),
            _ => {
                for (_, face) in asked(element) {
                    if !out.iter().any(|s| s.face == face) {
                        out.extend(drawing.stand_in(&face));
                    }
                }
            }
        }
    }
}

/// The faces the bold text of `resolved` is in that have no bold of their own, whose letters
/// PowerPoint draws a little thicker (decision bold-without-cut-2026-12-25), each once. A face not
/// known is none of them, nor one as heavy as a bold already.
pub(crate) fn boldless(resolved: &Resolution, faces: &FaceResolver) -> Vec<String> {
    let bodies: Vec<&ResolvedBody> = match &resolved.kind {
        Kind::Shape(look) => look.text.iter().collect(),
        Kind::Table(table) => {
            let cells = table.rows.iter().flat_map(|r| &r.cells);
            cells.filter_map(|c| c.text.as_ref()).collect()
        }
        _ => Vec::new(),
    };
    let mut asked = Vec::new();
    for run in bodies.iter().flat_map(|b| &b.paragraphs).flat_map(|p| &p.runs) {
        if run.properties.bold {
            run_faces(&run.properties, &run.text, &mut asked);
        }
    }
    let mut out: Vec<String> = Vec::new();
    for (slot, face) in asked {
        if slot != Slot::Symbol && !out.contains(&face) && faces.face(&face).cut(true, false).thickened {
            out.push(face);
        }
    }
    out
}

/// [`boldless`] of `elements` and of those in them, each face once.
pub(crate) fn boldless_in(elements: &[Resolution], faces: &FaceResolver, out: &mut Vec<String>) {
    for element in elements {
        match &element.kind {
            Kind::Group { children, .. } => boldless_in(children, faces, out),
            Kind::Diagram(look) => boldless_in(&look.children, faces, out),
            _ => {
                for face in boldless(element, faces) {
                    if !out.contains(&face) {
                        out.push(face);
                    }
                }
            }
        }
    }
}

/// The one line a render says of the faces `found` with no bold (none: nothing).
pub(crate) fn boldless_said(found: &[String]) -> Option<String> {
    let mut named: Vec<String> = found.iter().take(STAND_INS).map(|f| repr_str(f)).collect();
    if found.len() > STAND_INS {
        named.push(format!("{} more", found.len() - STAND_INS));
    }
    let one = found.len() == 1;
    let (has, them) = if one { ("has", "it") } else { ("have", "them") };
    (!named.is_empty()).then(|| {
        format!(
            "{} {has} no bold: bold text in {them} is drawn in its own letters, a little thicker, as in PowerPoint",
            named.join(", ")
        )
    })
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
