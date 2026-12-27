//! Owns: a slide's text in faces typed off its theme (`non_theme_fonts`; production round
//! 66, decision typed-face-fact-2026-12-15): text whose face the slide itself sets -- on a
//! run, a paragraph's defaults, the body's own list style -- or its table's style does, to a
//! face that is neither one of the theme's fonts (major or minor, any slot, a pointer such as
//! `+mn-lt` or the name it stands for) nor the face its template gives it anyway. A face a
//! layout's or master's placeholder, the master's text styles, `defaultTextStyle` or a
//! `fontRef` states is the template's choice and never listed; symbol faces (glyph text)
//! are left out, as is `a:sym`.
//!
//! The Latin face counts for any text; the East Asian face only where the run has CJK
//! characters and the complex-script face only where it has Arabic, Hebrew, Thai or
//! Devanagari ones: a face for a script the text lacks draws nothing.
//!
//! One entry per shape (or table: its cells listed), face and source, with the face the
//! template gives (`replaces`) and the `ppt_format_text` item that takes the typed face out
//! (`font: "theme"`; for a table style's Latin face, the theme pointer it stands in for, as
//! removing it from the cells would leave the style's: a table style's East Asian or
//! complex-script face, which no `font` writes over, is not weighed).
//!
//! In a deck whose theme has a default font for new text boxes or shapes
//! (`ooxml_slides::default_text`), that face is the deck's choice where the default counts: not
//! listed on a shape of its kind that is no placeholder, and what the fix gives for another
//! face typed there.
//!
//! Must not: resolve a face (the resolver's `ResolvedRun`) or change the deck.

use crate::read::sheet::{Shape, Sheet};
use ooxml_drawingml::read::theme::{FontCollection, FontScheme};
use ooxml_fonts::fallback::{fallback_script, FallbackScript};
use ooxml_fonts::OfficeTables;
use ooxml_slides::default_text::{DefaultText, Made};
use ooxml_slides::new_shapes::LINE_LIKE;
use ooxml_slides::{Deck, SlideEntry};
use ooxml_slides_layout::resolve::{Element, Kind, Layer as SheetLayer, ResolvedSlide, TableLook};
use ooxml_slides_layout::text::{complex_script_name, east_asian_name, typeface, ResolvedBody, ResolvedRun};
use ooxml_slides_layout::text_chain::{Layer, Source};
use ooxml_slides_layout::{resolve_slide, SheetContext};
use ooxml_text::script::is_cjk;
use ooxml_xml::view::{attr, child};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// Entries listed per slide; `non_theme_fonts_left_out` counts the rest.
pub(crate) const PER_SLIDE: usize = 12;
/// Cells of one table an entry lists; `more` counts the rest.
const CELLS: usize = 8;

/// Said with the entries.
const NOTE: &str = "non_theme_fonts: text in a face the slide types (source: run, paragraph, list style; or its table style) that is no theme font (+mj/+mn) and not the face its layout, master or theme gives it (replaces). Each fix is a ppt_format_text item: font theme takes the typed faces out so the text inherits again";

/// Faces that set symbols, not words: text in them is glyph text, typed on purpose.
const SYMBOL_FACES: [&str; 6] = [
    "Symbol",
    "Wingdings",
    "Wingdings 2",
    "Wingdings 3",
    "Webdings",
    "Marlett",
];

/// Added to [`NOTE`] where a fix gives the deck's default face ([`note`]).
const DEFAULT_NOTE: &str = ". Where the theme has a default font for new text boxes or shapes (describe: theme.default_text), replaces and fix give that font";

/// What is said with `entries` ([`typefaces_json`]'s).
pub(crate) fn note<'v>(entries: impl IntoIterator<Item = &'v Value>) -> String {
    let by_default = entries
        .into_iter()
        .filter_map(|entry| entry.get("fix")?.get("font")?.as_str())
        .any(|font| font != THEME && !font.starts_with('+'));
    let more = if by_default { DEFAULT_NOTE } else { "" };
    format!("{NOTE}{more}")
}

/// The fix that takes a typed face out.
const THEME: &str = "theme";

/// The face the theme's default gives each new shape of `sheet` (slide `entry`'s) of its kind,
/// by index path: none where the theme states none, or a pointer to a font of its own.
fn default_faces(deck: &Deck, sheet: &Sheet, entry: &SlideEntry) -> HashMap<Vec<usize>, String> {
    let theme = entry.master.as_deref().and_then(|master| deck.theme_of(master));
    let Some(Ok(Some(theme))) = theme.map(|theme| deck.package().tree(theme)) else {
        return HashMap::new();
    };
    let face = |made| {
        DefaultText::of(theme.root(), made)
            .face
            .filter(|face| !face.starts_with('+'))
    };
    let (text_box, shape) = (face(Made::TextBox), face(Made::Shape));
    if text_box.is_none() && shape.is_none() {
        return HashMap::new();
    }
    let given = |s: &Shape<'_>| {
        let boxed = child(s.element, "nvSpPr")
            .and_then(|n| child(n, "cNvSpPr"))
            .is_some_and(|p| matches!(attr(p, "txBox"), Some("1" | "true")));
        if boxed {
            text_box.clone()
        } else if s.preset().is_some_and(|preset| LINE_LIKE.contains(&preset)) {
            // (inserted as a line, which takes no default for shapes)
            None
        } else {
            shape.clone()
        }
    };
    sheet
        .shapes()
        .iter()
        .filter(|s| s.kind() == "sp" && s.placeholder.is_none())
        .filter_map(|s| Some((s.path.clone(), given(s)?)))
        .collect()
}

/// One typed face found: where (the shape's address; a table's cell), the face, where it is
/// set, what the template gives, and the font its fix writes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Typed {
    pub shape: String,
    pub cell: Option<String>,
    /// The cells of its table with text (0 for a shape's text).
    pub of: usize,
    pub face: String,
    pub source: String,
    pub replaces: Option<String>,
    pub fix: String,
}

/// A slot of a run's faces.
#[derive(Debug, Clone, Copy)]
enum Slot {
    Latin,
    EastAsian,
    Complex,
}

/// The text in typed faces of slide `entry` (none where it cannot be resolved).
pub(crate) fn slide_typefaces(deck: &Deck, office: &Arc<OfficeTables>, entry: &SlideEntry) -> Vec<Typed> {
    let (Ok(Some(slide)), Ok(Some(context)), Ok(sheet)) = (
        resolve_slide(deck, office, entry),
        SheetContext::new(deck, office, &entry.part),
        Sheet::of(deck, &entry.part),
    ) else {
        return Vec::new();
    };
    let ids: HashMap<Vec<usize>, String> = sheet
        .shapes()
        .into_iter()
        .filter_map(|s| Some((s.path.clone(), format!("{}.{}", entry.id, s.local?))))
        .collect();
    typefaces((deck, entry, &sheet), &slide, context.fonts(), &ids)
}

/// The text in typed faces of `slide`'s own shapes and tables (`ids` their addresses by
/// index path), in the slide's order, each found once per shape or cell, face and source.
pub(crate) fn typefaces(
    (deck, entry, sheet): (&Deck, &SlideEntry, &Sheet),
    slide: &ResolvedSlide,
    fonts: Option<&FontScheme>,
    ids: &HashMap<Vec<usize>, String>,
) -> Vec<Typed> {
    let defaults = default_faces(deck, sheet, entry);
    let mut out: Vec<Typed> = Vec::new();
    let mut elements = Vec::new();
    walk(&slide.elements, &mut elements);
    for element in elements.into_iter().filter(|e| e.layer == SheetLayer::Slide) {
        let Some(id) = ids.get(&element.path) else {
            continue;
        };
        match &element.kind {
            Kind::Shape(look) => {
                if let Some(body) = &look.text {
                    let default = defaults.get(&element.path).map(String::as_str);
                    body_typefaces(body, (fonts, default), (id, 0), None, &mut out);
                }
            }
            Kind::Table(look) => {
                let cells = cells(look);
                let of = cells.iter().filter(|(_, body)| has_text(body)).count();
                for (cell, body) in cells {
                    body_typefaces(body, (fonts, None), (id, of), Some(cell), &mut out);
                }
            }
            _ => {}
        }
    }
    out
}

pub(super) fn walk<'s>(elements: &'s [Element], out: &mut Vec<&'s Element>) {
    for element in elements {
        out.push(element);
        if let Kind::Group { children, .. } = &element.kind {
            walk(children, out);
        }
    }
}

/// A table's cells with text, a position a merge covers left out: `cell<r>,<c>` and its body.
fn cells(look: &TableLook) -> Vec<(String, &ResolvedBody)> {
    let mut out = Vec::new();
    for (r, row) in look.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            if cell.h_merge || cell.v_merge {
                continue;
            }
            if let Some(body) = &cell.text {
                out.push((format!("cell{r},{c}"), body));
            }
        }
    }
    out
}

/// Whether `body` has any text but white space.
fn has_text(body: &ResolvedBody) -> bool {
    body.paragraphs
        .iter()
        .flat_map(|p| &p.runs)
        .any(|r| r.text.chars().any(|c| !c.is_whitespace()))
}

/// The typed faces of `body`, held by `shape` (its address and its table's cells with text)
/// or one of its cells; `default`: the face the deck gives new shapes of its kind.
fn body_typefaces(
    body: &ResolvedBody,
    (fonts, default): (Option<&FontScheme>, Option<&str>),
    (shape, of): (&str, usize),
    cell: Option<String>,
    out: &mut Vec<Typed>,
) {
    for run in body.paragraphs.iter().flat_map(|p| &p.runs) {
        for slot in [Slot::Latin, Slot::EastAsian, Slot::Complex] {
            let Some(found) = typed(run, slot, fonts, default) else {
                continue;
            };
            let typed = Typed {
                shape: shape.to_owned(),
                cell: cell.clone(),
                of,
                face: found.0,
                source: found.1,
                replaces: found.2,
                fix: found.3,
            };
            if !out.contains(&typed) {
                out.push(typed);
            }
        }
    }
}

/// `run`'s face in `slot` where the slide or its table style types it off the theme: the
/// face, its source's name, what the template gives (as `+mn-lt Aptos` for a pointer) and
/// the font its fix writes; `default`, where the deck has one for it, in the template's place.
fn typed(
    run: &ResolvedRun,
    slot: Slot,
    fonts: Option<&FontScheme>,
    default: Option<&str>,
) -> Option<(String, String, Option<String>, String)> {
    let p = &run.properties;
    let t = &run.template_faces;
    let (source, face, template, drawn) = match slot {
        Slot::Latin => (
            run.sources.latin,
            p.font_family.as_deref(),
            t.latin.as_deref().map(|raw| (raw, typeface(fonts, Some(raw)))),
            run.text.chars().any(|c| !c.is_whitespace()),
        ),
        Slot::EastAsian => (
            run.sources.east_asian,
            p.font_family_ea.as_deref(),
            t.east_asian.as_deref().map(|raw| {
                (
                    raw,
                    east_asian_name(fonts, Some(raw), p.lang.as_deref(), p.alt_lang.as_deref()),
                )
            }),
            run.text.chars().any(is_cjk),
        ),
        Slot::Complex => (
            run.sources.complex_script,
            p.font_family_cs.as_deref(),
            t.complex_script
                .as_deref()
                .map(|raw| (raw, complex_script_name(fonts, Some(raw), p.lang.as_deref()))),
            run.text.chars().any(is_complex),
        ),
    };
    let source = source?;
    // a table style's face is weighed in the Latin slot, the one a fix can write over it
    let table_style = matches!((source, slot), (Source::Layer(Layer::TableStyle, _), Slot::Latin));
    let typed_here = matches!(
        source,
        Source::Run | Source::Paragraph | Source::Layer(Layer::ListStyle, _)
    );
    if !(drawn && (typed_here || table_style)) {
        return None;
    }
    let face = face.filter(|f| !f.is_empty())?;
    let same = |other: &str| other.eq_ignore_ascii_case(face);
    if is_theme_face(face, fonts) || SYMBOL_FACES.iter().any(|s| same(s)) {
        return None;
    }
    if template.as_ref().and_then(|(_, f)| f.as_deref()).is_some_and(same) {
        return None;
    }
    if let (Some(default), Slot::Latin, true) = (default, slot, typed_here) {
        let said = || default.to_owned();
        return (!same(default)).then(|| (face.to_owned(), source.source_name(), Some(said()), said()));
    }
    let replaces = template.as_ref().map(|(raw, expanded)| match expanded {
        Some(name) if raw.starts_with('+') => format!("{raw} {name}"),
        _ => (*raw).to_owned(),
    });
    let fix = if table_style {
        let pointer = template
            .as_ref()
            .map(|(raw, _)| *raw)
            .filter(|raw| raw.starts_with('+'));
        pointer.unwrap_or("+mn-lt").to_owned()
    } else {
        THEME.to_owned()
    };
    Some((face.to_owned(), source.source_name(), replaces, fix))
}

/// Whether `face` is one of the theme's fonts: a pointer, or a name its scheme gives (major
/// or minor, any slot or script).
fn is_theme_face(face: &str, fonts: Option<&FontScheme>) -> bool {
    if face.starts_with('+') {
        return true;
    }
    let Some(fonts) = fonts else {
        return false;
    };
    let named = |c: &FontCollection| {
        [&c.latin, &c.east_asian, &c.complex_script, &c.east_asian_script]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .chain(c.scripts.iter().map(|(_, f)| f.as_str()))
            .any(|f| f.trim().eq_ignore_ascii_case(face.trim()))
    };
    named(&fonts.major) || named(&fonts.minor)
}

/// Whether `ch` is drawn in a run's complex-script face.
fn is_complex(ch: char) -> bool {
    matches!(
        fallback_script(ch),
        Some(FallbackScript::Arabic | FallbackScript::Hebrew | FallbackScript::Thai | FallbackScript::Devanagari)
    )
}

/// `non_theme_fonts` as a reply lists it: one entry per shape (a table's cells together),
/// face, source and template face, in the order found, at most `limit`; with how many more
/// there are.
pub(crate) fn typefaces_json(found: &[Typed], limit: usize) -> (Vec<Value>, usize) {
    // (entry key, cells) in the order found
    let mut grouped: Vec<(&Typed, Vec<&str>)> = Vec::new();
    for item in found {
        let same = |g: &&Typed| {
            g.shape == item.shape && g.face == item.face && g.source == item.source && g.replaces == item.replaces
        };
        match grouped.iter_mut().find(|(g, _)| same(g)) {
            Some((_, cells)) => cells.extend(item.cell.as_deref()),
            None => grouped.push((item, item.cell.as_deref().into_iter().collect())),
        }
    }
    let left_out = grouped.len().saturating_sub(limit);
    let entries = grouped
        .into_iter()
        .take(limit)
        .map(|(item, cells)| {
            let mut entry = Map::new();
            entry.insert("at".into(), Value::from(item.shape.as_str()));
            if !cells.is_empty() && cells.len() == item.of {
                entry.insert("cells".into(), Value::from("all"));
            } else if !cells.is_empty() {
                entry.insert(
                    "cells".into(),
                    Value::from(cells.iter().take(CELLS).map(|c| Value::from(*c)).collect::<Vec<_>>()),
                );
                if cells.len() > CELLS {
                    entry.insert("more".into(), Value::from(cells.len() - CELLS));
                }
            }
            entry.insert("face".into(), Value::from(item.face.as_str()));
            entry.insert("source".into(), Value::from(item.source.as_str()));
            if let Some(replaces) = &item.replaces {
                entry.insert("replaces".into(), Value::from(replaces.as_str()));
            }
            let mut fix = Map::new();
            fix.insert("target".into(), Value::from(item.shape.as_str()));
            fix.insert("font".into(), Value::from(item.fix.as_str()));
            entry.insert("fix".into(), Value::Object(fix));
            Value::Object(entry)
        })
        .collect();
    (entries, left_out)
}

#[cfg(test)]
mod tests;
