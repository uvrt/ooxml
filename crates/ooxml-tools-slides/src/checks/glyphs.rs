//! Owns: a slide's private-use characters PowerPoint has no glyph for (round 66, T2;
//! symbol-font-sym-2026-12-15): a run's character in U+F020-U+F0FF (a symbol code's alias, as
//! Insert Symbol writes it) is drawn in the run's symbol face (`a:sym`) where it names one,
//! else in its Latin face, and nowhere else -- where that face lacks it PowerPoint draws an
//! empty box (`powerpoint/observations/symbol-font.json`), while a renderer's font fallback
//! may draw any glyph that shares the code. Listed by shape or table cell, face and
//! character, for `check` (`missing_glyphs`) and `ppt_render`'s warnings alike.
//!
//! And a slide's symbols typed as text (`latin_symbols`, latin-symbols-2026-12-16): a run
//! whose Latin face is a symbol face (Symbol, Wingdings, Wingdings 2 and 3, Webdings) and
//! that names no `a:sym`, holding characters with a symbol code (0x21-0xFF, or their
//! private-use aliases). PowerPoint draws them in that face all the same
//! (`symbol-font.json`'s `latin-w1-*` cases), but the text reads as letters (`J` for a
//! smiley), and a font change or a viewer without the face draws the letters. Listed by
//! shape or cell and face with what the codes stand for and the `ppt_format_text` items
//! (`symbol_font`) that write them as Insert Symbol does; a character `missing_glyphs`
//! lists is not listed again.
//!
//! Must not: guess about a face no Office table answers for (a deck's own icon face, a face
//! PowerPoint does not have): such characters are left out.

use super::text_facts::{cells, flattened};
use crate::read::sheet::Sheet;
use crate::text::symbol::{alias_of, as_unicode};
use ooxml_base::pyfmt::repr_str;
use ooxml_fonts::symbols::symbol_face;
use ooxml_fonts::OfficeTables;
use ooxml_slides::{Deck, SlideEntry};
use ooxml_slides_layout::resolve::{Kind, ResolvedSlide};
use ooxml_slides_layout::resolve_slide;
use ooxml_slides_layout::text::{ResolvedBody, ResolvedRun};
use ooxml_text::script::is_private_use;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// At most this many `missing_glyphs` entries a reply lists; the rest are counted.
pub(crate) const MISSING_GLYPHS_LISTED: usize = 10;

/// What `check` says beside `missing_glyphs`.
const MISSING_GLYPHS_NOTE: &str = "missing_glyphs: a private-use character (U+F0xx, a symbol font's \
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

/// `missing_glyphs` of `found` in `out`: at most [`MISSING_GLYPHS_LISTED`], their total where there
/// are more, and what it means; nothing of none.
pub(super) fn list(found: &[MissingGlyph], out: &mut Map<String, Value>) {
    if found.is_empty() {
        return;
    }
    let listed = found.iter().take(MISSING_GLYPHS_LISTED).map(MissingGlyph::json);
    out.insert("missing_glyphs".into(), Value::from(listed.collect::<Vec<_>>()));
    if found.len() > MISSING_GLYPHS_LISTED {
        out.insert("missing_glyphs_total".into(), Value::from(found.len()));
    }
    out.insert("missing_glyphs_note".into(), Value::from(MISSING_GLYPHS_NOTE));
}

/// The slide's characters PowerPoint has no glyph for, by shape or cell in the slide's
/// order, then by first occurrence; `ids` the slide's shapes' addresses by index path.
pub(crate) fn missing_glyphs(
    slide: &ResolvedSlide,
    office: &Arc<OfficeTables>,
    ids: &HashMap<Vec<usize>, String>,
) -> Vec<MissingGlyph> {
    let mut out = Vec::new();
    for element in flattened(slide) {
        let Some(id) = ids.get(&element.path) else {
            continue;
        };
        match &element.kind {
            Kind::Shape(look) => {
                if let Some(body) = &look.text {
                    body_glyphs(id, office, body, &mut out);
                }
            }
            Kind::Table(look) => {
                for (at, body) in cells(id, look) {
                    body_glyphs(&at, office, body, &mut out);
                }
            }
            _ => {}
        }
    }
    out
}

/// [`missing_glyphs`] of slide `entry` of `deck`, its shapes addressed as `check` addresses
/// them; none where it cannot be resolved.
pub(crate) fn slide_missing_glyphs(deck: &Deck, office: &Arc<OfficeTables>, entry: &SlideEntry) -> Vec<MissingGlyph> {
    let (Ok(Some(slide)), Ok(sheet)) = (resolve_slide(deck, office, entry), Sheet::of(deck, &entry.part)) else {
        return Vec::new();
    };
    let ids = sheet.addresses(entry.id);
    missing_glyphs(&slide, office, &ids)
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

fn body_glyphs(at: &str, office: &Arc<OfficeTables>, body: &ResolvedBody, out: &mut Vec<MissingGlyph>) {
    for run in body.paragraphs.iter().flat_map(|p| &p.runs) {
        let p = &run.properties;
        let symbol = p.font_family_sym.as_deref().filter(|f| !f.is_empty());
        for ch in run.text.chars().filter(|c| is_private_use(*c)) {
            let (face, slot) = match (symbol, p.font_family.as_deref()) {
                (Some(face), _) => (face, "symbol"),
                (None, Some(face)) => (face, "latin"),
                (None, None) => continue,
            };
            if office.has_symbol_code(face, ch) != Some(false) {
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

/// At most this many `latin_symbols` entries a reply lists; the rest are counted.
pub(crate) const LATIN_SYMBOLS_LISTED: usize = 10;
/// At most this many characters an entry shows, and items its fix lists.
const SHOWN: usize = 12;

/// What `check` says beside `latin_symbols`.
pub(crate) const LATIN_SYMBOLS_NOTE: &str = "latin_symbols: text in a symbol font set as its latin font \
(no a:sym): PowerPoint draws the symbols, but the text reads as letters (as) and a font change turns them into \
letters. Each fix is ppt_format_text items: symbol_font writes them as Insert Symbol does. If the text was meant as \
words, use font theme instead.";

/// A shape's or cell's runs typed in a symbol face as their Latin face, without `a:sym`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LatinSymbols {
    /// The shape's or table cell's address.
    pub at: String,
    /// The symbol face.
    pub face: String,
    /// The runs (`p0/r1`), or none where they are all of its text.
    pub runs: Vec<String>,
    /// The characters with a symbol code, each once, in the order met.
    pub chars: Vec<char>,
}

impl LatinSymbols {
    /// `check`'s entry.
    pub(crate) fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("at".into(), Value::from(self.at.as_str()));
        out.insert("face".into(), Value::from(self.face.as_str()));
        let shown = self.chars.iter().take(SHOWN);
        out.insert("text".into(), Value::from(shown.clone().collect::<String>()));
        let unicode: String = shown.filter_map(|c| as_unicode(&self.face, *c)).collect();
        if !unicode.is_empty() {
            out.insert("as".into(), Value::from(unicode));
        }
        let item = |target: String| json!({"target": target, "symbol_font": self.face});
        let fix: Vec<Value> = if self.runs.is_empty() {
            vec![item(self.at.clone())]
        } else {
            self.runs
                .iter()
                .take(SHOWN)
                .map(|run| item(format!("{}/{run}", self.at)))
                .collect()
        };
        out.insert("fix".into(), Value::from(fix));
        if self.runs.len() > SHOWN {
            out.insert("more_runs".into(), Value::from(self.runs.len() - SHOWN));
        }
        Value::Object(out)
    }
}

/// The slide's runs typed in a symbol face without `a:sym`, by shape or cell in the slide's
/// order, then by face; `ids` the slide's shapes' addresses by index path.
pub(crate) fn latin_symbols(
    slide: &ResolvedSlide,
    office: &Arc<OfficeTables>,
    ids: &HashMap<Vec<usize>, String>,
) -> Vec<LatinSymbols> {
    let mut out = Vec::new();
    for element in flattened(slide) {
        let Some(id) = ids.get(&element.path) else {
            continue;
        };
        match &element.kind {
            Kind::Shape(look) => {
                if let Some(body) = &look.text {
                    body_latin_symbols(id, office, body, &mut out);
                }
            }
            Kind::Table(look) => {
                for (at, body) in cells(id, look) {
                    body_latin_symbols(&at, office, body, &mut out);
                }
            }
            _ => {}
        }
    }
    out
}

/// The symbol face `run` draws its symbol codes in from its Latin face alone, and those
/// codes (each once; one `missing_glyphs` lists left out); `None` where it names `a:sym`,
/// its Latin face is no symbol face, or it has no such code.
fn typed_symbols<'r>(run: &'r ResolvedRun, office: &OfficeTables) -> Option<(&'r str, Vec<char>)> {
    let p = &run.properties;
    if p.font_family_sym.as_deref().is_some_and(|f| !f.is_empty()) || run.field_type.is_some() {
        return None;
    }
    let face = p.font_family.as_deref().filter(|f| symbol_face(f).is_some())?;
    let mut chars: Vec<char> = Vec::new();
    for ch in run.text.chars().filter(|c| !c.is_whitespace()) {
        let Some(alias) = alias_of(ch) else {
            continue;
        };
        if office.has_symbol_code(face, alias) != Some(false) && !chars.contains(&ch) {
            chars.push(ch);
        }
    }
    (!chars.is_empty()).then_some((face, chars))
}

fn body_latin_symbols(at: &str, office: &Arc<OfficeTables>, body: &ResolvedBody, out: &mut Vec<LatinSymbols>) {
    let first = out.len();
    // runs with text that are no symbols typed so: where there are none, a face's fix is the
    // whole shape or cell
    let mut other_text = false;
    for (p, paragraph) in body.paragraphs.iter().enumerate() {
        // a run's place among the paragraph's `a:r` and `a:fld` (a line break is none), as
        // ppt_format_text counts them
        let runs = paragraph
            .runs
            .iter()
            .filter(|run| !(run.field_type.is_none() && run.text == "\n"));
        for (r, run) in runs.enumerate() {
            let Some((face, chars)) = typed_symbols(run, office) else {
                other_text |= !run.text.trim().is_empty();
                continue;
            };
            let step = format!("p{p}/r{r}");
            match out.iter_mut().skip(first).find(|m| m.face == face) {
                Some(found) => {
                    found.runs.push(step);
                    for ch in chars {
                        if !found.chars.contains(&ch) {
                            found.chars.push(ch);
                        }
                    }
                }
                None => out.push(LatinSymbols {
                    at: at.to_owned(),
                    face: face.to_owned(),
                    runs: vec![step],
                    chars,
                }),
            }
        }
    }
    if !other_text && out.len() == first + 1 {
        if let Some(only) = out.last_mut() {
            only.runs.clear();
        }
    }
}
