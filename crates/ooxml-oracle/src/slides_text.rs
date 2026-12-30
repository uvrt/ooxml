//! Owns: the slide text layout's answers (`ooxml-slides-layout`'s fit over
//! `ooxml_drawingml::layout`) as JSON in the form `python/frozen_text.py` writes pptx2svg
//! 0.3.10's text layout in, and the field-by-field comparison of the two ([`compare_deck`]):
//! per shown text body (by layer and index path) and column, the box and insets, the first
//! baseline, the text's height, the default size and scale, and per line its paragraph,
//! anchor point, advance and baseline, the text of each of its runs and the size it is drawn
//! at, and its bullet; per picture bullet its place and size. How far down the lines stand is
//! written as 0.3.10 would have it of our lines ([`crate::slides_baselines`]): PowerPoint's
//! baselines are compared by `tests/integration/slides_baselines.rs`.
//!
//! Measured as the frozen reference was run: from the Office tables alone (no host or
//! embedded face), the clock pinned to the VRT's.
//!
//! Must not: be used by any library; it is a test instrument.

use crate::slides_baselines::as_0_3_10;
use crate::slides_model::{models_below, same, walk, Known};
use ooxml_drawingml::layout::stacked::Stacked;
use ooxml_drawingml::layout::{Column, Dy, LineContent, PictureBullet, TextLayout};
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_slides::Deck;
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_layout::{fit_bodies_and_tables, resolve_slide, Fitting, Layer, TextFit};
use ooxml_text::DrawingMeasure;
use serde_json::{json, Map, Value as J};
use std::collections::BTreeMap;

/// The VRT's clock (`frozen_renders.CLOCK`).
pub const CLOCK: Clock = Clock {
    year: 2026,
    month: 1,
    day: 31,
    hour: 9,
    minute: 0,
    second: 0,
};

/// The measure the frozen reference was run with, before a deck's faces: the Office tables
/// of this checkout's font bundle.
#[must_use]
pub fn measure() -> TableMeasurer {
    TableMeasurer::for_rules(&POWERPOINT, repo_office_tables())
}

/// The measure the frozen reference lays `deck` out with: its embedded faces, then the
/// recorded symbol tables, in PowerPoint's order (the host's faces not in use, no folders
/// named: `host_fonts=False`).
pub fn deck_measure(deck: &Deck) -> TableMeasurer {
    ooxml_slides_render::SlideFonts::of_deck(deck, repo_office()).measure
}

fn layer_name(layer: Layer) -> &'static str {
    match layer {
        Layer::Master => "master",
        Layer::Layout => "layout",
        Layer::Slide => "slide",
        Layer::Notes => "notes",
    }
}

/// 0.3.10's `num()`: three decimals, read back.
fn three(v: f64) -> f64 {
    format!("{v:.3}").parse().unwrap_or(v)
}

fn dy(d: Dy) -> String {
    match d {
        Dy::Zero => "0".into(),
        Dy::Step(v) => format!("{v:.2}"),
    }
}

fn column(layout: &TextLayout<'_>, c: &Column, measure: &dyn DrawingMeasure) -> J {
    let stood = as_0_3_10(layout, c, measure);
    let size_of = |paragraph: usize, run: usize| {
        let stated = layout
            .run(paragraph, run)
            .and_then(|p| p.font_size)
            .filter(|s| *s != 0.0);
        stated.unwrap_or(c.default_size) * c.scale
    };
    let lines: Vec<J> = c
        .lines
        .iter()
        .zip(&stood.lines)
        .map(|(l, (step, baseline))| {
            let (runs, bullet) = match &l.content {
                LineContent::Blank => (J::Null, J::Null),
                LineContent::Text { segments, bullet } => (
                    J::Array(
                        segments
                            .iter()
                            .map(|s| json!([s.run, s.text, size_of(l.paragraph, s.run)]))
                            .collect(),
                    ),
                    bullet
                        .as_ref()
                        .map_or(J::Null, |b| json!({"text": b.text, "x": b.x, "size": b.text_size})),
                ),
            };
            let mut line = json!({"paragraph": l.paragraph, "x": l.x, "anchor": l.anchor.svg(), "dy": dy(*step),
                   "baseline": baseline, "runs": runs, "bullet": bullet});
            // a justified line's spread, where it has one (none on most lines: left out)
            if let (Some(s), Some(fields)) = (l.spread, line.as_object_mut()) {
                fields.insert("spread".into(), json!({"space": s.space, "letter": s.letter}));
            }
            line
        })
        .collect();
    // (a picture bullet stands on its paragraph's first line)
    let beside = |p: &PictureBullet| {
        let line = c.lines.iter().position(|l| l.paragraph == p.paragraph);
        line.and_then(|at| stood.lines.get(at))
            .map_or(p.baseline, |(_, baseline)| *baseline)
    };
    let d = &c.dims;
    json!({
        "box": [d.width, d.height, d.left, d.right, d.top, d.bottom],
        "y": three(stood.first),
        "text_height": c.text_height,
        "size": c.default_size,
        "scale": c.scale,
        "lines": lines,
        "pictures": c.pictures.iter().map(|p| json!({"paragraph": p.paragraph, "x": p.x,
            "baseline": beside(p), "width": p.shape.width, "height": p.shape.height, "raised": p.shape.raised})).collect::<Vec<_>>(),
    })
}

/// A `wordArtVert` body stacked: per line its paragraph, left edge, width and characters
/// (each `[run, text, baseline, cell]`).
fn stacked(s: &Stacked) -> J {
    let d = &s.dims;
    json!({
        "box": [d.width, d.height, d.left, d.right, d.top, d.bottom],
        "text_height": s.text_height,
        "text_width": s.text_width,
        "lines": s.lines.iter().map(|l| json!({"paragraph": l.paragraph, "x": l.x, "width": l.width, "height": l.height,
            "glyphs": l.glyphs.iter().map(|g| json!([g.run, g.text, g.baseline, g.cell])).collect::<Vec<_>>()}))
            .collect::<Vec<_>>(),
    })
}

/// One body's fit in the frozen form (a stacked `wordArtVert` body as its stack: 0.3.10 turned
/// it, PowerPoint stacks it).
pub fn body_json(fit: &TextFit, measure: &dyn DrawingMeasure) -> J {
    if let Some(s) = &fit.layout.stacked {
        return json!({"stacked": stacked(s)});
    }
    json!({"columns": fit.layout.columns.iter().map(|c| column(&fit.layout, c, measure)).collect::<Vec<_>>()})
}

/// The key a body is recorded under: its layer and index path.
pub fn key(fit: &TextFit) -> String {
    path_key(fit.layer, &fit.path)
}

/// The key a body or a table is recorded under: its layer and index path.
fn path_key(layer: Layer, path: &[usize]) -> String {
    let path: Vec<String> = path.iter().map(ToString::to_string).collect();
    format!("{}/{}", layer_name(layer), path.join("-"))
}

/// Every slide of `deck`, its text bodies fitted, in the frozen form.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn deck_json(deck: &Deck) -> Result<J, ooxml_slides::SlidesError> {
    deck_json_with(deck, &deck_measure(deck))
}

/// [`deck_json`] with the text measured by `measure` (the slide-svg attribution lays a deck
/// out with one measuring rule undone at a time).
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn deck_json_with(deck: &Deck, measure: &TableMeasurer) -> Result<J, ooxml_slides::SlidesError> {
    let mut slides = Vec::new();
    for entry in deck.slides() {
        let Some(slide) = resolve_slide(deck, repo_office(), entry)? else {
            continue;
        };
        let fitting = Fitting::new(deck, entry, CLOCK, measure, repo_office());
        let (fits, tables) = fit_bodies_and_tables(&fitting, &slide);
        let mut bodies = Map::new();
        for fit in fits {
            bodies.insert(key(&fit), body_json(&fit, measure));
        }
        let mut slide = Map::new();
        slide.insert("number".into(), json!(slides.len() + 1));
        slide.insert("bodies".into(), J::Object(bodies));
        if !tables.is_empty() {
            let found = J::Object(
                tables
                    .iter()
                    .map(|t| {
                        (
                            path_key(t.layer, &t.path),
                            json!(t.row_heights.iter().map(|h| three(*h)).collect::<Vec<_>>()),
                        )
                    })
                    .collect(),
            );
            slide.insert("tables".into(), found);
        }
        slides.push(J::Object(slide));
    }
    Ok(json!({ "slides": slides }))
}

/// How a deck compares: bodies equal, and each difference by the field it is in.
#[derive(Debug, Default, Clone)]
pub struct Comparison {
    /// Slides compared.
    pub slides: usize,
    /// Bodies in both.
    pub compared: usize,
    /// Bodies in both and equal.
    pub equal: usize,
    /// Lines in bodies compared (0.3.10's).
    pub lines: usize,
    /// Each difference: `(field, where, python, rust)`.
    pub differences: Vec<(String, String, J, J)>,
    /// Bodies that differ only as known differences admit, by decision.
    pub known: BTreeMap<String, usize>,
    /// Each of them with a decision that admits it: `("slide N key", decision)` (the slide
    /// painter's differential attributes an element's drawing to them).
    pub known_at: Vec<(String, String)>,
    /// Tables in both, tables whose every row height is equal, and rows compared (0.3.10's).
    pub tables: [usize; 3],
}

impl Comparison {
    /// The differences counted by field.
    #[must_use]
    pub fn by_field(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for (field, ..) in &self.differences {
            *out.entry(field.clone()).or_default() += 1;
        }
        out
    }
}

/// `rust` (from [`deck_json`]) compared with `python` (a frozen text layout), field by field,
/// each difference `known` admits counted under its decision instead.
#[must_use]
pub fn compare_deck(python: &J, rust: &J, known: &[Known]) -> Comparison {
    let mut out = Comparison::default();
    let empty = Vec::new();
    let py_slides = python["slides"].as_array().unwrap_or(&empty);
    let rs_slides = rust["slides"].as_array().unwrap_or(&empty);
    if py_slides.len() != rs_slides.len() {
        out.differences.push((
            "slides".into(),
            "deck".into(),
            json!(py_slides.len()),
            json!(rs_slides.len()),
        ));
    }
    let none = Map::new();
    for (py, rs) in py_slides.iter().zip(rs_slides) {
        out.slides += 1;
        let at = format!("slide {}", py["number"]);
        let a = py["bodies"].as_object().unwrap_or(&none);
        let b = rs["bodies"].as_object().unwrap_or(&none);
        for (k, pb) in a {
            let Some(rb) = b.get(k) else {
                out.differences
                    .push(("body only in 0.3.10".into(), format!("{at} {k}"), J::Null, J::Null));
                continue;
            };
            out.compared += 1;
            out.lines += pb["columns"]
                .as_array()
                .map_or(0, |c| c.iter().map(|c| c["lines"].as_array().map_or(0, Vec::len)).sum());
            if same(pb, rb) {
                out.equal += 1;
                continue;
            }
            let mut found = Vec::new();
            walk(pb, rb, &mut Vec::new(), &format!("{at} {k}"), &mut found);
            let mut admitted: Vec<&str> = Vec::new();
            found.retain(|d| match known.iter().find(|k| k.admits(d)) {
                Some(k) => {
                    admitted.push(&k.decision);
                    false
                }
                None => true,
            });
            if found.is_empty() {
                admitted.sort_unstable();
                admitted.dedup();
                for decision in admitted {
                    *out.known.entry(decision.to_owned()).or_default() += 1;
                    out.known_at.push((format!("{at} {k}"), decision.to_owned()));
                }
            }
            out.differences.extend(found);
        }
        for k in b.keys().filter(|k| !a.contains_key(*k)) {
            out.differences
                .push(("body only in Rust".into(), format!("{at} {k}"), J::Null, J::Null));
        }
        compare_tables(py, rs, &at, &mut out);
    }
    out
}

/// A slide's tables' row heights, 0.3.10's at its three decimals.
fn compare_tables(py: &J, rs: &J, at: &str, out: &mut Comparison) {
    let none = Map::new();
    let a = py.get("tables").and_then(J::as_object).unwrap_or(&none);
    let b = rs.get("tables").and_then(J::as_object).unwrap_or(&none);
    for (k, heights) in a {
        let Some(rust) = b.get(k) else {
            out.differences.push((
                "table only in 0.3.10".into(),
                format!("{at} {k}"),
                heights.clone(),
                J::Null,
            ));
            continue;
        };
        let python: Vec<J> = heights
            .as_array()
            .map(|h| h.iter().map(|v| json!(three(v.as_f64().unwrap_or(f64::NAN)))).collect())
            .unwrap_or_default();
        out.tables[0] += 1;
        out.tables[2] += python.len();
        if json!(python) == *rust {
            out.tables[1] += 1;
        } else {
            out.differences.push((
                "tables.row_heights".into(),
                format!("{at} {k}"),
                json!(python),
                rust.clone(),
            ));
        }
    }
    for (k, rust) in b.iter().filter(|(k, _)| !a.contains_key(*k)) {
        out.differences
            .push(("table only in Rust".into(), format!("{at} {k}"), J::Null, rust.clone()));
    }
}

/// What comparing a folder of frozen text layouts gave.
#[derive(Debug, Default)]
pub struct Summary {
    /// Each deck compared, by name.
    pub decks: BTreeMap<String, Comparison>,
    /// Each deck not compared, with why.
    pub skipped: BTreeMap<String, String>,
}

impl Summary {
    /// Every difference counted by field, over all decks.
    #[must_use]
    pub fn by_field(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for c in self.decks.values() {
            for (k, n) in c.by_field() {
                *out.entry(k).or_default() += n;
            }
        }
        out
    }

    /// Bodies admitted as known differences, by decision.
    #[must_use]
    pub fn known(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for c in self.decks.values() {
            for (k, n) in &c.known {
                *out.entry(k.clone()).or_default() += n;
            }
        }
        out
    }

    /// `(tables compared, tables equal, rows)` over all decks.
    #[must_use]
    pub fn table_totals(&self) -> (usize, usize, usize) {
        self.decks.values().fold((0, 0, 0), |(t, e, r), d| {
            (t + d.tables[0], e + d.tables[1], r + d.tables[2])
        })
    }

    /// `(slides, bodies compared, bodies equal, lines)` over all decks.
    #[must_use]
    pub fn totals(&self) -> (usize, usize, usize, usize) {
        self.decks.values().fold((0, 0, 0, 0), |(s, c, e, l), d| {
            (s + d.slides, c + d.compared, e + d.equal, l + d.lines)
        })
    }
}

/// Every frozen text layout below `texts` compared with the deck of the same name below
/// `decks`, fitted by Rust.
#[must_use]
pub fn compare_tree(texts: &std::path::Path, decks: &std::path::Path, known: &[Known]) -> Summary {
    let mut found = Vec::new();
    models_below(texts, &mut found);
    let mut summary = Summary::default();
    for path in found {
        let name = path
            .strip_prefix(texts)
            .unwrap_or(&path)
            .with_extension("")
            .to_string_lossy()
            .into_owned();
        let frozen: J = match std::fs::read_to_string(&path).map(|t| serde_json::from_str(&t)) {
            Ok(Ok(v)) => v,
            _ => {
                summary.skipped.insert(name, "unreadable layout".into());
                continue;
            }
        };
        if let Some(error) = frozen.get("error") {
            summary
                .skipped
                .insert(name, format!("0.3.10: {}", error.as_str().unwrap_or("")));
            continue;
        }
        let rust = std::fs::read(decks.join(format!("{name}.pptx")))
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                let package = ooxml_opc::Package::open(std::sync::Arc::from(bytes), &ooxml_opc::Limits::default())
                    .map_err(|e| e.to_string())?;
                let deck = Deck::read(package).map_err(|e| e.to_string())?;
                deck_json(&deck).map_err(|e| e.to_string())
            });
        match rust {
            Ok(rust) => {
                summary.decks.insert(name, compare_deck(&frozen, &rust, known));
            }
            Err(error) => {
                summary.skipped.insert(name, format!("Rust: {error}"));
            }
        }
    }
    summary
}
