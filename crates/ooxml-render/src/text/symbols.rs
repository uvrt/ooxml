//! Owns: the symbols of a run: which of its characters are set in a symbol face of their own
//! ([`symbol_pieces`], `a:sym`), whether the drawing has that face ([`mapped_symbol_face`]), and
//! how a symbol is drawn that another face draws than the one the layout measured it in
//! ([`stand_in`], [`Cell`]; decision symbol-widths-2026-12-29).
//!
//! PowerPoint's symbols stand as far apart as they are measured
//! (`powerpoint/observations/symbol-widths.json`), so these do too, whatever face a viewer has
//! for them: each is centred on the advance the layout gave it (its `x` the middle of it), and a
//! row of them is as long as it was laid out. `data-advance` tells our raster that advance; the
//! raster knows the glyph it draws and draws one that is too wide smaller
//! (`third_party/PATCHES.md`). Where the face it was measured in is a symbol face, `data-ink`
//! tells it the box PowerPoint's glyph fills, and it draws the stand-in as large and as high
//! (decision symbol-sizes-2026-12-29); so too where the box of an upright symbol of a face PowerPoint
//! falls back to is measured (fallback-symbols-2027-01-01). Characters made to meet ([`meets`]) fill their advance instead,
//! by SVG's `textLength`.
//!
//! Must not: measure a symbol, or choose the face that draws it.

use super::line::{dy_attr, leading, num, offsets, word, Segment};
use crate::context::Painter;
use crate::rules::GlyphPositions;
use ooxml_drawingml::drawable::RunProperties;
use ooxml_drawingml::layout::{Dy, Spread};
use ooxml_drawingml::units::PX_PER_PT;
use ooxml_fonts::symbols::{fallback_ink, ink, symbol_face, translate, InkBox};
use ooxml_fonts::FallbackScript;
use ooxml_scene::markup::{Attr, Element, Tag, Value};
use ooxml_text::script::is_private_use;
use ooxml_text::{letters, DrawingMeasure, Setting};

/// The symbol face `family` names where the drawing has no copy of it
/// ([`Painter::mapped_symbol_faces`]), else `None`.
pub fn mapped_symbol_face(family: Option<&str>, painter: &Painter<'_>) -> Option<&'static str> {
    if painter.mapped_symbol_faces.is_empty() {
        return None;
    }
    let face = symbol_face(family?)?;
    painter.mapped_symbol_faces.contains(face).then_some(face)
}

/// A run's properties for its private-use characters where it names a symbol face (`a:sym`):
/// that face alone, as Latin face (so a symbol face the drawing has no copy of is drawn as the
/// Unicode it stands for, [`mapped_symbol_face`]); `None` where it names none.
pub(super) fn symbol_properties(p: &RunProperties) -> Option<RunProperties> {
    let face = p.font_family_sym.as_ref().filter(|f| !f.is_empty())?;
    Some(RunProperties {
        font_family: Some(face.clone()),
        font_family_ea: None,
        font_family_cs: None,
        font_family_sym: None,
        ..p.clone()
    })
}

/// `text` (a run's, between tabs) as segments: where the run has `symbol` properties
/// ([`symbol_properties`]), its private-use characters apart, in them -- PowerPoint draws them
/// in the symbol face and nowhere else (symbol-font-sym-2026-12-15) -- and the rest in the
/// run's own; else one segment.
pub(super) fn symbol_pieces<'a>(
    text: &str,
    own: &'a RunProperties,
    symbol: Option<&'a RunProperties>,
    out: &mut Vec<Option<Segment<'a>>>,
) {
    if text.is_empty() {
        return;
    }
    let Some(symbol) = symbol.filter(|_| text.chars().any(is_private_use)) else {
        out.push(Some(Segment {
            text: text.to_owned(),
            properties: own,
        }));
        return;
    };
    let mut start = 0;
    let mut private = None;
    for (at, ch) in text.char_indices() {
        let this = is_private_use(ch);
        if private.is_some_and(|p| p != this) {
            out.push(Some(Segment {
                text: text[start..at].to_owned(),
                properties: if private == Some(true) { symbol } else { own },
            }));
            start = at;
        }
        private = Some(this);
    }
    out.push(Some(Segment {
        text: text[start..].to_owned(),
        properties: if private == Some(true) { symbol } else { own },
    }));
}

/// Whether a character of `script` is a symbol another face draws than the one the layout
/// measured it in -- `fallback` where the run's own face `own` lacks it --: the drawing has
/// neither that face nor one with its advances. The letters of a script flow as text does.
pub(super) fn stand_in(
    script: Option<FallbackScript>,
    fallback: Option<&str>,
    own: Option<&str>,
    painter: &Painter<'_>,
) -> bool {
    let (Some(faces), GlyphPositions::AbsentFaces) = (&painter.faces, painter.rules.glyph_positions) else {
        return false;
    };
    script.is_some_and(|script| !script.writes_words())
        && match (fallback, own) {
            (Some(fallback), _) => {
                let face = faces.face(fallback);
                face.apart || !face.known()
            }
            (None, Some(own)) => faces.face(own).apart,
            (None, None) => false,
        }
}

/// A symbol drawn by a stand-in: a character, or the sequence that makes one (an emoji with what
/// modifies it, a keycap, a flag).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Cell {
    /// What is drawn.
    text: String,
    /// Where its advance starts, px from the start of its run's text.
    at: f64,
    /// Its advance as the layout measured it, px, without the run's spacing.
    advance: f64,
    /// What the glyph of the face it was measured in draws, px from the start of its
    /// advance on the baseline, y down: left, top, right, bottom.
    ink: Option<[f64; 4]>,
}

/// Whether `text` is block elements or box drawing, made to fill its advance and meet the next:
/// PowerPoint draws bars and rules of them without a gap (`symbol-widths.json`, `meeting`).
fn meets(text: &str) -> bool {
    text.chars().all(|ch| ('\u{2500}'..='\u{259F}').contains(&ch))
}

impl Cell {
    /// Whether `next` is drawn in one span with it: those that meet, where they do and are as
    /// wide (a viewer stretches them alike); any others where a viewer counts one place for one
    /// character of the text (no sequence, nor a character past U+FFFF).
    fn shares_span(&self, next: &Cell) -> bool {
        let single = |cell: &Cell| {
            let mut chars = cell.text.chars();
            chars.next().is_some_and(|ch| u32::from(ch) <= 0xFFFF) && chars.next().is_none()
        };
        match (meets(&self.text), meets(&next.text)) {
            (true, true) => self.advance == next.advance && (self.at + self.advance - next.at).abs() < 1e-6,
            (false, false) => single(self) && single(next) && self.ink.is_some() == next.ink.is_some(),
            _ => false,
        }
    }
}

/// The symbols of `text`, set as `set` says and spread by `spread`, each where the layout
/// measured it; `face`: the symbol face they are codes of ([`mapped_symbol_face`]), drawn as the
/// Unicode they stand for.
pub(super) fn cells(
    text: &str,
    set: &Setting<'_>,
    spread: Option<Spread>,
    measure: &dyn DrawingMeasure,
    face: Option<&str>,
) -> Vec<Cell> {
    let em = set.size * PX_PER_PT;
    let place = |b: InkBox| [b.left * em, -b.top * em, b.right * em, -b.bottom * em];
    let ink_of = |letter: &str| {
        let ch = letter.chars().next()?;
        let found = match face {
            Some(face) => ink(face, ch),
            None if set.style.italic => None,
            None => fallback_ink(measure.fallback_face(letter, set.faces)?, ch),
        };
        found.map(place)
    };
    letters(text)
        .zip(offsets(letters(text), set, spread, measure))
        .map(|(letter, at)| Cell {
            text: face.map_or_else(|| letter.to_owned(), |face| translate(face, letter).0),
            at,
            advance: set.unspaced(letter, measure),
            ink: ink_of(letter),
        })
        .collect()
}

/// `cells`, whose run's text starts at `left`, as spans in `styles`; the line's advance `dy` on
/// the first.
pub(super) fn tspans(cells: &[Cell], left: f64, mut dy: Option<Dy>, styles: &[Attr]) -> Vec<Element> {
    cells
        .chunk_by(Cell::shares_span)
        .filter_map(|group| {
            let (first, last) = (group.first()?, group.last()?);
            let mut span = Element::open(Tag::Tspan);
            if meets(&first.text) {
                span.attrs = leading(left + first.at, dy.take(), "start");
                span.attrs.push(num("textLength", last.at + last.advance - first.at));
                span.attrs.push(word("lengthAdjust", "spacingAndGlyphs"));
            } else {
                let middles = group.iter().map(|c| left + c.at + c.advance / 2.0).collect();
                let alike = group.iter().all(|c| c.advance == first.advance && c.ink == first.ink);
                let advances = group.iter().take(if alike { 1 } else { group.len() });
                let inks: Vec<f64> = advances.clone().filter_map(|c| c.ink).flatten().collect();
                let advances = advances.map(|c| c.advance).collect();
                let numbers = |name, values| Attr {
                    name,
                    value: Value::Nums(values),
                };
                span.attrs.push(numbers("x", middles));
                span.attrs.extend(dy.take().map(dy_attr));
                span.attrs.push(word("text-anchor", "middle"));
                span.attrs.push(numbers("data-advance", advances));
                if !inks.is_empty() {
                    span.attrs.push(numbers("data-ink", inks));
                }
            }
            span.attrs.extend(styles.iter().cloned());
            span.push_text(&group.iter().map(|c| c.text.as_str()).collect::<String>());
            Some(span)
        })
        .collect()
}
