//! Owns: a slide's private-use characters PowerPoint has no glyph for (round 66, T2;
//! symbol-font-sym-2026-12-15): a run's character in U+F020-U+F0FF (a symbol code's alias, as
//! Insert Symbol writes it) is drawn in the run's symbol face (`a:sym`) where it names one,
//! else in its Latin face, and nowhere else -- where that face lacks it PowerPoint draws an
//! empty box (`powerpoint/observations/symbol-font.json`), while a renderer's font fallback
//! may draw any glyph that shares the code. Listed by shape or table cell, face and
//! character, for `check` (`missing_glyphs`) and `ppt_render`'s warnings alike.
//!
//! Must not: guess about a face no Office table answers for (a deck's own icon face, a face
//! PowerPoint does not have): such characters are left out.

use super::text_facts::{cells, flattened};
use crate::read::sheet::Sheet;
use ooxml_base::pyfmt::repr_str;
use ooxml_fonts::symbols::has_symbol_code;
use ooxml_slides::{Deck, SlideEntry};
use ooxml_slides_layout::resolve::{Kind, ResolvedSlide};
use ooxml_slides_layout::resolve_slide;
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_text::script::is_private_use;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// At most this many `missing_glyphs` entries a reply lists; the rest are counted.
pub(crate) const MISSING_GLYPHS_LISTED: usize = 10;

/// What `check` says beside `missing_glyphs`.
pub(crate) const MISSING_GLYPHS_NOTE: &str = "missing_glyphs: a private-use character (U+F0xx, a symbol font's \
code) whose face has no glyph for it: PowerPoint draws it in the run's symbol font (a:sym), else its latin font, \
and nowhere else, so it shows an empty box. Give the run the symbol font the character was written in (e.g. \
Wingdings 2 for a circle at U+F098).";

/// A character a shape's or cell's runs hold that their face has no glyph for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MissingGlyph {
    /// The shape's or table cell's address (`256.7`, `256.7/cell1,2`).
    pub at: String,
    /// The character.
    pub ch: char,
    /// The face PowerPoint draws it in.
    pub face: String,
    /// `symbol` (the run's `a:sym`) or `latin`.
    pub slot: &'static str,
    /// How many times it occurs there.
    pub count: usize,
}

impl MissingGlyph {
    /// The character as `U+F098`.
    fn code(&self) -> String {
        format!("U+{:04X}", u32::from(self.ch))
    }

    /// `check`'s entry.
    pub(crate) fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("at".into(), Value::from(self.at.as_str()));
        out.insert("char".into(), Value::from(self.code()));
        out.insert("face".into(), Value::from(self.face.as_str()));
        out.insert("slot".into(), Value::from(self.slot));
        if self.count > 1 {
            out.insert("count".into(), Value::from(self.count));
        }
        Value::Object(out)
    }

    /// `ppt_render`'s warning.
    pub(crate) fn warning(&self) -> String {
        let times = if self.count > 1 {
            format!(", {}x", self.count)
        } else {
            String::new()
        };
        format!(
            "{} at {}{times} has no glyph in {} (its {} font): PowerPoint draws an empty box; this render may \
             draw another face's glyph",
            self.code(),
            self.at,
            repr_str(&self.face),
            self.slot,
        )
    }
}

/// The slide's characters PowerPoint has no glyph for, by shape or cell in the slide's
/// order, then by first occurrence; `ids` the slide's shapes' addresses by index path.
pub(crate) fn missing_glyphs(slide: &ResolvedSlide, ids: &HashMap<Vec<usize>, String>) -> Vec<MissingGlyph> {
    let mut out = Vec::new();
    for element in flattened(slide) {
        let Some(id) = ids.get(&element.path) else {
            continue;
        };
        match &element.kind {
            Kind::Shape(look) => {
                if let Some(body) = &look.text {
                    body_glyphs(id, body, &mut out);
                }
            }
            Kind::Table(look) => {
                for (at, body) in cells(id, look) {
                    body_glyphs(&at, body, &mut out);
                }
            }
            _ => {}
        }
    }
    out
}

/// [`missing_glyphs`] of slide `entry` of `deck`, its shapes addressed as `check` addresses
/// them; none where it cannot be resolved.
pub(crate) fn slide_missing_glyphs(deck: &Deck, entry: &SlideEntry) -> Vec<MissingGlyph> {
    let (Ok(Some(slide)), Ok(sheet)) = (resolve_slide(deck, entry), Sheet::of(deck, &entry.part)) else {
        return Vec::new();
    };
    let ids: HashMap<Vec<usize>, String> = sheet
        .shapes()
        .into_iter()
        .filter_map(|s| Some((s.path.clone(), format!("{}.{}", entry.id, s.local?))))
        .collect();
    missing_glyphs(&slide, &ids)
}

/// `ppt_render`'s warnings for `missing`: at most [`MISSING_GLYPHS_LISTED`], then how many more.
pub(crate) fn warnings(missing: &[MissingGlyph]) -> Vec<String> {
    let mut out: Vec<String> = missing
        .iter()
        .take(MISSING_GLYPHS_LISTED)
        .map(MissingGlyph::warning)
        .collect();
    if missing.len() > MISSING_GLYPHS_LISTED {
        out.push(format!(
            "and {} more characters without a glyph: check lists them (missing_glyphs)",
            missing.len() - MISSING_GLYPHS_LISTED
        ));
    }
    out
}

fn body_glyphs(at: &str, body: &ResolvedBody, out: &mut Vec<MissingGlyph>) {
    for run in body.paragraphs.iter().flat_map(|p| &p.runs) {
        let p = &run.properties;
        let symbol = p.font_family_sym.as_deref().filter(|f| !f.is_empty());
        for ch in run.text.chars().filter(|c| is_private_use(*c)) {
            let (face, slot) = match (symbol, p.font_family.as_deref()) {
                (Some(face), _) => (face, "symbol"),
                (None, Some(face)) => (face, "latin"),
                (None, None) => continue,
            };
            if has_symbol_code(face, ch) != Some(false) {
                continue;
            }
            match out.iter_mut().find(|m| m.at == at && m.ch == ch && m.face == face) {
                Some(found) => found.count += 1,
                None => out.push(MissingGlyph {
                    at: at.to_owned(),
                    ch,
                    face: face.to_owned(),
                    slot,
                    count: 1,
                }),
            }
        }
    }
}
