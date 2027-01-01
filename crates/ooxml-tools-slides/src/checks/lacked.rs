//! Owns: the characters a slide's fonts lack, as the checks tell them (`missing_characters`,
//! decision missing-characters-2026-12-29): each character of a font once, whatever the slides, or
//! each script (East Asian, Greek, emoji ...), which PowerPoint draws in another face by design; the
//! place of the first, how many there are, and what PowerPoint does, where that was measured.
//!
//! A fact, no fault: PowerPoint draws an arrow from another font well. So `check` tells them all, a
//! changing call only one that shows in what it wrote and should not (`seen`), and a render none.
//!
//! Must not: say what a font has or what PowerPoint does ([`TableMeasurer::lacked`] does), or tell a
//! private-use character ([`super::glyphs`] does).

use super::broken::wrote_at;
use super::text_facts::{cells, flattened};
use ooxml_drawingml::layout::metrics::faces;
use ooxml_fonts::FallbackScript;
use ooxml_render::TableMeasurer;
use ooxml_slides_layout::resolve::{Kind, ResolvedSlide};
use ooxml_slides_layout::text::{ResolvedBody, ResolvedRun};
use ooxml_text::script::clusters;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The entries.
pub(crate) const NAME: &str = "missing_characters";
/// How many more there are.
pub(crate) const LEFT_OUT: &str = "missing_characters_left_out";
/// What they mean.
pub(crate) const NOTE_NAME: &str = "missing_characters_note";
/// At most this many in one reply.
const LISTED: usize = 12;

const NOTE: &str = "missing_characters: the text's font has no such character (script: nor others of that script); at: the first of count; powerpoint: what PowerPoint does instead, left out where not known. Where it draws another font, a fact, no fault";
/// Said after [`NOTE`] of a character meant to keep a line whole that does not.
const KEEPS: &str = "; U+2060 and U+FEFF do not keep a line whole in PowerPoint: write U+2011 for a hyphen (looks the same) or U+2212 for a dash, but a search for the plain one will not find it";
const JOINERS: [char; 2] = ['\u{2060}', '\u{FEFF}'];

/// A character, or a script, one font lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Lacking {
    /// The shape's or table cell's address where the first stands.
    at: String,
    ch: char,
    /// The script it stands for.
    script: Option<&'static str>,
    font: String,
    count: usize,
    powerpoint: Option<String>,
    matters: Matters,
}

/// How much an agent may have to do about it, the most first: the order of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Matters {
    /// It shows and should not.
    Seen,
    /// What PowerPoint does is not known.
    Unknown,
    /// Another font draws it.
    Drawn,
    /// Nothing is seen of it, or the font's own hyphen.
    Harmless,
}

impl Lacking {
    fn same(&self, other: &Lacking) -> bool {
        self.font == other.font && self.script == other.script && (self.script.is_some() || self.ch == other.ch)
    }

    fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("at".into(), Value::from(self.at.as_str()));
        out.insert("char".into(), Value::from(format!("U+{:04X}", u32::from(self.ch))));
        if let Some(script) = self.script {
            out.insert("script".into(), Value::from(script));
        }
        out.insert("font".into(), Value::from(self.font.as_str()));
        if self.count > 1 {
            out.insert("count".into(), Value::from(self.count));
        }
        if let Some(does) = &self.powerpoint {
            out.insert("powerpoint".into(), Value::from(does.as_str()));
        }
        Value::Object(out)
    }
}

/// The name of a script told once, not character by character.
fn as_one(script: FallbackScript) -> Option<&'static str> {
    Some(match script {
        FallbackScript::Han => "Han",
        FallbackScript::Hangul => "Hangul",
        FallbackScript::Arabic => "Arabic",
        FallbackScript::Hebrew => "Hebrew",
        FallbackScript::Thai => "Thai",
        FallbackScript::Devanagari => "Devanagari",
        FallbackScript::Greek => "Greek",
        FallbackScript::Cyrillic => "Cyrillic",
        FallbackScript::Emoji | FallbackScript::EmojiSequence | FallbackScript::EmojiFlag => "emoji",
        FallbackScript::Symbol
        | FallbackScript::TimesSymbol
        | FallbackScript::MathSymbol
        | FallbackScript::BoxLine
        | FallbackScript::MathSign => return None,
    })
}

/// `more` counted among `found`.
pub(super) fn add_all(found: &mut Vec<Lacking>, more: &[Lacking]) {
    for item in more {
        match found.iter_mut().find(|known| known.same(item)) {
            Some(known) => known.count += item.count,
            None => found.push(item.clone()),
        }
    }
}

/// What the fonts of `slide`'s own shapes and tables lack (`ids` their addresses by index path), in
/// the slide's order; of a call that `wrote` something, what shows in that.
pub(super) fn of_slide(
    slide: &ResolvedSlide,
    measure: &TableMeasurer,
    ids: &HashMap<Vec<usize>, String>,
    wrote: Option<&[String]>,
) -> Vec<Lacking> {
    let mut out = Vec::new();
    let mut body = |at: &str, body: &ResolvedBody| {
        if wrote.is_none_or(|wrote| wrote_at(wrote, at)) {
            for run in body.paragraphs.iter().flat_map(|p| &p.runs) {
                of_run(run, at, measure, wrote.is_some(), &mut out);
            }
        }
    };
    for element in flattened(slide) {
        let Some(id) = ids.get(&element.path) else {
            continue;
        };
        match &element.kind {
            Kind::Shape(look) => {
                if let Some(text) = &look.text {
                    body(id, text);
                }
            }
            Kind::Table(look) => cells(id, look).into_iter().for_each(|(at, text)| body(&at, text)),
            _ => {}
        }
    }
    out
}

/// What `run`'s fonts lack of its text; `seen`: only what shows and should not.
fn of_run(run: &ResolvedRun, at: &str, measure: &TableMeasurer, seen: bool, out: &mut Vec<Lacking>) {
    if run.text.is_ascii() {
        return;
    }
    let faces = faces(&run.properties);
    let mut within_script = false;
    for cluster in clusters(&run.text) {
        let Some(ch) = cluster.chars().next() else { continue };
        // a joiner within words of a script is that script's
        if within_script && matches!(ch, '\u{200C}' | '\u{200D}') {
            continue;
        }
        within_script = ooxml_fonts::fallback_script(ch).is_some_and(FallbackScript::writes_words);
        let Some(lacked) = measure.lacked(cluster, faces) else {
            continue;
        };
        let matters = match (lacked.does, lacked.drawn_in) {
            (Some(does), _) if does.seen => Matters::Seen,
            (Some(_), _) => Matters::Harmless,
            (None, Some(_)) => Matters::Drawn,
            (None, None) => Matters::Unknown,
        };
        if seen && matters != Matters::Seen {
            continue;
        }
        let drawn = || lacked.drawn_in.map(|face| format!("drawn in {face}"));
        let item = Lacking {
            at: at.to_owned(),
            ch,
            script: lacked.script.and_then(as_one),
            font: lacked.font.to_owned(),
            count: 1,
            powerpoint: lacked.does.map(|does| does.does.to_owned()).or_else(drawn),
            matters,
        };
        add_all(out, std::slice::from_ref(&item));
    }
}

/// `missing_characters` of `found` in `out`: what matters most first ([`Matters`]), else in the slides'
/// order, at most [`LISTED`], how many more there are, and what
/// it means; nothing of none.
pub(super) fn list(found: &[Lacking], out: &mut Map<String, Value>) {
    if found.is_empty() {
        return;
    }
    let mut found: Vec<&Lacking> = found.iter().collect();
    found.sort_by_key(|item| item.matters);
    let listed: Vec<Value> = found.iter().take(LISTED).map(|item| item.json()).collect();
    out.insert(NAME.into(), Value::from(listed));
    if found.len() > LISTED {
        out.insert(LEFT_OUT.into(), Value::from(found.len() - LISTED));
    }
    let keeps = found.iter().take(LISTED).any(|item| JOINERS.contains(&item.ch));
    let note = format!("{NOTE}{}", if keeps { KEEPS } else { "" });
    out.insert(NOTE_NAME.into(), Value::from(note));
}

#[cfg(test)]
mod tests;
