//! Owns: the slide inheritance resolver's (`ooxml-slides-layout`) answers as JSON in the form
//! `python/frozen_models.py` writes pptx2svg 0.3.10's resolved model in, and the field-by-field
//! comparison of the two ([`compare_deck`]): per slide its background and `showMasterSp`, per
//! shown element (by layer and index path) its kind, frame, geometry, fill, outline, effects,
//! placeholder and chain, and its text's body, paragraph and run properties.
//!
//! What 0.3.10's model does not hold is left out of the Rust side's form too: a gradient's
//! path, focus, scaling and rotation (0.3.10 does not carry them into its model), a picture
//! fill's or bullet's bytes (the painter loads them), the text itself (R2 lays it out).
//!
//! Must not: be used by any library; it is a test instrument.

use crate::dml::model::{class, num, onum, opt, ostr};
use ooxml_colour::ResolvedColour;
use ooxml_drawingml::drawable::{self, Colour, Transform};
use ooxml_drawingml::resolve::{Resolved, ResolvedEffects, ResolvedOutline, ResolvedShadow};
use ooxml_drawingml::source::{GradientKind, LineEnd};
use ooxml_drawingml::text::{Spacing, TabStop};
use ooxml_fonts::testing::repo_office;
use ooxml_slides::Deck;
use ooxml_slides_layout::text::{ResolvedBody, ResolvedParagraph};
use ooxml_slides_layout::{resolve_slide, Element, Kind, Layer, ResolvedSlide};
use serde_json::{json, Map, Value as J};
use std::collections::BTreeMap;

fn colour(c: &ResolvedColour) -> J {
    json!({"hex": c.hex(), "alpha": num(c.alpha)})
}

fn drawn_colour(c: &Colour) -> J {
    json!({"hex": c.hex, "alpha": num(c.alpha)})
}

fn fill(f: &Resolved) -> J {
    match f {
        Resolved::None => class("NoFill", vec![]),
        Resolved::Solid(c) => class("SolidFill", vec![("color", colour(c))]),
        Resolved::Pattern {
            preset,
            foreground,
            background,
        } => class(
            "PatternFill",
            vec![
                ("preset", json!(preset)),
                ("foreground_color", colour(foreground)),
                ("background_color", colour(background)),
            ],
        ),
        Resolved::Image(_) => class("ImageFill", vec![]),
        Resolved::Gradient(g) => class(
            "GradientFill",
            vec![
                (
                    "stops",
                    J::Array(
                        g.stops
                            .iter()
                            .map(|s| {
                                class(
                                    "GradientStop",
                                    vec![("position", num(s.position)), ("color", colour(&s.colour))],
                                )
                            })
                            .collect(),
                    ),
                ),
                ("angle", num(g.angle)),
                (
                    "gradient_type",
                    json!(if g.kind == GradientKind::Radial {
                        "radial"
                    } else {
                        "linear"
                    }),
                ),
                ("center_x", onum(g.centre.map(|c| c.0))),
                ("center_y", onum(g.centre.map(|c| c.1))),
                // not carried into 0.3.10's model
                ("path", J::Null),
                ("focus", J::Null),
                ("scaled", J::Null),
                ("rotate_with_shape", J::Null),
            ],
        ),
    }
}

fn line_end(e: &LineEnd) -> J {
    class(
        "ArrowEndpoint",
        vec![
            ("type", json!(e.kind)),
            ("width", json!(e.width)),
            ("length", json!(e.length)),
        ],
    )
}

fn outline(o: &ResolvedOutline) -> J {
    class(
        "Outline",
        vec![
            ("width", num(o.width)),
            ("fill", opt(o.fill.as_ref(), fill)),
            ("dash_style", json!(o.dash)),
            (
                "custom_dash",
                opt(o.custom_dash.as_ref(), |d| crate::dml::model::nums(d)),
            ),
            ("line_cap", ostr(o.cap.as_ref())),
            ("line_join", ostr(o.join.as_ref())),
            ("head_end", opt(o.head.as_ref(), line_end)),
            ("tail_end", opt(o.tail.as_ref(), line_end)),
            ("compound", ostr(o.compound.as_ref())),
        ],
    )
}

fn shadow(s: &ResolvedShadow, outer: bool) -> J {
    let mut fields = vec![
        ("blur_radius", num(s.blur)),
        ("distance", num(s.distance)),
        ("direction", num(s.direction)),
        ("color", colour(&s.colour)),
    ];
    if outer {
        fields.push(("alignment", json!(s.align)));
        fields.push(("rotate_with_shape", json!(s.rotate_with_shape)));
    }
    class(if outer { "OuterShadow" } else { "InnerShadow" }, fields)
}

fn effects(e: &ResolvedEffects) -> J {
    class(
        "EffectList",
        vec![
            ("outer_shadow", opt(e.outer_shadow.as_ref(), |s| shadow(s, true))),
            ("inner_shadow", opt(e.inner_shadow.as_ref(), |s| shadow(s, false))),
            (
                "glow",
                opt(e.glow.as_ref(), |(r, c)| {
                    class("Glow", vec![("radius", num(*r)), ("color", colour(c))])
                }),
            ),
            (
                "soft_edge",
                opt(e.soft_edge.as_ref(), |r| class("SoftEdge", vec![("radius", num(*r))])),
            ),
        ],
    )
}

fn transform(t: &Transform) -> J {
    class(
        "Transform",
        vec![
            ("offset_x", num(t.offset_x)),
            ("offset_y", num(t.offset_y)),
            ("extent_width", num(t.extent_width)),
            ("extent_height", num(t.extent_height)),
            ("rotation", num(t.rotation)),
            ("flip_h", json!(t.flip_h)),
            ("flip_v", json!(t.flip_v)),
        ],
    )
}

fn geometry(g: &ooxml_drawingml::source::Geometry) -> J {
    use ooxml_drawingml::source::Geometry;
    match g {
        Geometry::Preset { name, adjust } => class(
            "PresetGeometry",
            vec![
                ("preset", json!(name)),
                (
                    "adjust_values",
                    json!({"{}": adjust.iter().map(|(k, v)| json!([k, num(*v)])).collect::<Vec<_>>()}),
                ),
            ],
        ),
        Geometry::Custom(paths) => class(
            "CustomGeometry",
            vec![(
                "paths",
                J::Array(
                    paths
                        .iter()
                        .map(|p| {
                            class(
                                "CustomGeometryPath",
                                vec![
                                    ("width", num(p.width)),
                                    ("height", num(p.height)),
                                    ("commands", json!(p.commands)),
                                ],
                            )
                        })
                        .collect(),
                ),
            )],
        ),
    }
}

fn spacing(s: &Spacing) -> J {
    match s {
        Spacing::Points(v) => class("PointsSpacing", vec![("value", num(*v))]),
        Spacing::Percent(v) => class("PercentSpacing", vec![("value", num(*v))]),
    }
}

fn tab(t: &TabStop) -> J {
    class(
        "TabStop",
        vec![("position", num(t.position)), ("alignment", json!(t.align))],
    )
}

fn bullet(p: &ResolvedParagraph) -> J {
    if p.picture_bullet.is_some() {
        return class("BlipBullet", vec![]);
    }
    opt(p.properties.bullet.as_ref(), |b| match b {
        drawable::Bullet::None => class("NoBullet", vec![]),
        drawable::Bullet::Char(c) => class("CharBullet", vec![("char", json!(c))]),
        drawable::Bullet::AutoNumber { scheme, start } => class(
            "AutoNumBullet",
            vec![("scheme", json!(scheme)), ("start_at", json!(start))],
        ),
        drawable::Bullet::Picture { .. } => class("BlipBullet", vec![]),
    })
}

fn paragraph_properties(p: &ResolvedParagraph) -> J {
    let q = &p.properties;
    class(
        "ParagraphProperties",
        vec![
            ("alignment", ostr(q.alignment.as_ref())),
            ("line_spacing", opt(q.line_spacing.as_ref(), spacing)),
            ("space_before", spacing(&q.space_before)),
            ("space_after", spacing(&q.space_after)),
            ("level", json!(q.level)),
            ("bullet", bullet(p)),
            ("bullet_font", ostr(q.bullet_font.as_ref())),
            ("bullet_color", opt(q.bullet_colour.as_ref(), drawn_colour)),
            ("bullet_size_pct", onum(q.bullet_size_percent)),
            ("bullet_size_points", onum(q.bullet_size_points)),
            ("margin_left", onum(q.margin_left)),
            ("indent", onum(q.indent)),
            ("tab_stops", J::Array(q.tab_stops.iter().map(tab).collect())),
        ],
    )
}

/// Whether `c` is a character whose face 0.3.10 chooses by what is installed
/// (ooxml-common's `text/measure.is_cjk`).
fn is_cjk(c: char) -> bool {
    matches!(u32::from(c), 0x3000..=0x9FFF | 0xF900..=0xFAFF | 0xFF01..=0xFF60 | 0x20000..=0x2A6DF)
}

fn run(r: &drawable::RunProperties, text: Option<&str>) -> J {
    let mut fields = vec![
        ("font_size", onum(r.font_size)),
        ("font_family", ostr(r.font_family.as_ref())),
        ("font_family_cs", ostr(r.font_family_cs.as_ref())),
        ("bold", json!(r.bold)),
        ("italic", json!(r.italic)),
        ("underline", json!(r.underline)),
        ("underline_style", ostr(r.underline_style.as_ref())),
        ("strikethrough", json!(r.strikethrough)),
        ("color", opt(r.colour.as_ref(), drawn_colour)),
        ("baseline", num(r.baseline)),
        (
            "hyperlink",
            opt(r.hyperlink.as_ref(), |h| {
                class(
                    "Hyperlink",
                    vec![("url", json!(h.url)), ("tooltip", ostr(h.tooltip.as_ref()))],
                )
            }),
        ),
        (
            "outline",
            opt(r.outline.as_ref(), |o| {
                class(
                    "TextOutline",
                    vec![("width", num(o.width)), ("color", drawn_colour(&o.colour))],
                )
            }),
        ),
        ("highlight", opt(r.highlight.as_ref(), drawn_colour)),
    ];
    if !text.is_some_and(|t| t.chars().any(is_cjk)) {
        fields.push(("font_family_ea", ostr(r.font_family_ea.as_ref())));
    }
    class("RunProperties", fields)
}

fn body(b: &ResolvedBody) -> J {
    let p = &b.properties;
    json!({
        "properties": class("BodyProperties", vec![
            ("anchor", json!(p.anchor)),
            ("margin_left", num(p.margin_left)),
            ("margin_right", num(p.margin_right)),
            ("margin_top", num(p.margin_top)),
            ("margin_bottom", num(p.margin_bottom)),
            ("wrap", json!(p.wrap)),
            ("auto_fit", json!(p.auto_fit)),
            ("font_scale", num(p.font_scale)),
            ("ln_spc_reduction", num(p.line_reduction)),
            ("num_col", json!(p.columns)),
            ("vert", json!(p.vert)),
            ("rotation", num(p.rotation)),
            ("default_tab_size", num(p.default_tab_size)),
        ]),
        "paragraphs": b.paragraphs.iter().map(|p| json!({
            "properties": paragraph_properties(p),
            // the runs' fields as 0.3.10 resolves them (its field text needs the clock: R2)
            "runs": p.runs.iter().map(|r| run(&r.properties, Some(&r.text))).collect::<Vec<_>>(),
            "end": opt(p.end.as_ref(), |e| run(e, None)),
        })).collect::<Vec<_>>(),
    })
}

fn layer_name(layer: Layer) -> &'static str {
    match layer {
        Layer::Master => "master",
        Layer::Layout => "layout",
        Layer::Slide => "slide",
        Layer::Notes => "notes",
    }
}

fn index(i: Option<usize>) -> J {
    i.map_or(J::Null, |i| json!(i))
}

fn element(e: &Element, out: &mut Map<String, J>) {
    let path: Vec<String> = e.path.iter().map(ToString::to_string).collect();
    let key = format!("{}/{}", layer_name(e.layer), path.join("-"));
    let chain = json!([index(e.chain.layout), index(e.chain.master)]);
    let mut fields = Map::new();
    fields.insert("transform".into(), transform(&e.transform));
    let kind = match &e.kind {
        Kind::Shape(look) => {
            fields.insert("geometry".into(), geometry(&look.geometry));
            fields.insert("fill".into(), opt(look.fill.as_ref(), |p| fill(&p.fill)));
            fields.insert("outline".into(), opt(look.outline.as_ref(), outline));
            fields.insert("effects".into(), opt(e.effects.as_ref(), effects));
            let (kind, idx) = e
                .placeholder
                .as_ref()
                .map_or((J::Null, J::Null), |(k, i)| (json!(k), i.map_or(J::Null, |i| json!(i))));
            fields.insert("placeholder".into(), json!([kind, idx]));
            fields.insert("chain".into(), chain);
            fields.insert("text".into(), opt(look.text.as_ref(), body));
            "shape".to_owned()
        }
        Kind::Connector {
            geometry: g,
            outline: o,
            ..
        } => {
            fields.insert("geometry".into(), geometry(g));
            fields.insert("outline".into(), opt(o.as_ref(), outline));
            fields.insert("effects".into(), opt(e.effects.as_ref(), effects));
            "connector".to_owned()
        }
        Kind::Picture { outline: o, .. } => {
            fields.insert("chain".into(), chain);
            fields.insert("outline".into(), opt(o.as_ref(), outline));
            fields.insert("effects".into(), opt(e.effects.as_ref(), effects));
            "picture".to_owned()
        }
        Kind::Group { child, children } => {
            fields.insert("child_transform".into(), transform(child));
            fields.insert("effects".into(), opt(e.effects.as_ref(), effects));
            for c in children {
                element(c, out);
            }
            "group".to_owned()
        }
        Kind::Table(_) => "table".to_owned(),
        // 0.3.10's frozen model keeps a diagram's frame as its node's kind; its drawing's
        // shapes are the painter's
        Kind::Diagram(_) => "frame:diagram".to_owned(),
        Kind::Frame(what) => format!("frame:{what}"),
    };
    fields.insert("kind".into(), json!(kind));
    out.insert(key, J::Object(fields));
}

/// One shown member's fields in the frozen form (a group's members left out).
pub(crate) fn element_json(e: &Element) -> J {
    let mut out = Map::new();
    element(e, &mut out);
    let key = format!(
        "{}/{}",
        layer_name(e.layer),
        e.path.iter().map(ToString::to_string).collect::<Vec<_>>().join("-")
    );
    out.remove(&key).unwrap_or(J::Null)
}

/// A resolved slide in `frozen_models.py`'s form (`number` is its 1-based position).
#[must_use]
pub fn slide_json(slide: &ResolvedSlide, number: usize) -> J {
    let mut elements = Map::new();
    for e in &slide.elements {
        element(e, &mut elements);
    }
    json!({
        "number": number,
        "id": slide.id,
        "show_master_sp": slide.show_master_shapes,
        "background": opt(slide.background.as_ref(), |p| fill(&p.fill)),
        "elements": elements,
    })
}

/// Every slide of `deck` resolved, in the frozen form.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn deck_json(deck: &Deck) -> Result<J, ooxml_slides::SlidesError> {
    let mut slides = Vec::new();
    for (number, entry) in deck.slides().iter().enumerate() {
        if let Some(slide) = resolve_slide(deck, repo_office(), entry)? {
            slides.push(slide_json(&slide, number + 1));
        }
    }
    Ok(json!({ "slides": slides }))
}

/// How a deck compares: elements equal, and each difference by the field it is in.
#[derive(Debug, Default, Clone)]
pub struct Comparison {
    /// Slides compared.
    pub slides: usize,
    /// Elements in both and equal.
    pub equal: usize,
    /// Elements in both.
    pub compared: usize,
    /// Each difference: `(field, where, python, rust)`.
    pub differences: Vec<(String, String, J, J)>,
    /// Elements in both that differ only as known differences admit, by decision.
    pub known: BTreeMap<String, usize>,
    /// Each of them with a decision that admits it: `("slide N key", decision)` (the slide
    /// painter's differential attributes an element's drawing to them).
    pub known_at: Vec<(String, String)>,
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

pub(crate) fn same(a: &J, b: &J) -> bool {
    match (a, b) {
        (J::Number(x), J::Number(y)) => x.as_f64() == y.as_f64(),
        (J::Array(x), J::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b)),
        (J::Object(x), J::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

/// The field a difference is counted under: the path with indices and keys of runs and
/// paragraphs folded (`text.paragraphs.runs.color`).
fn fold(path: &[String]) -> String {
    path.iter()
        .filter(|p| p.parse::<usize>().is_err())
        .cloned()
        .collect::<Vec<_>>()
        .join(".")
}

pub(crate) fn walk(py: &J, rs: &J, path: &mut Vec<String>, at: &str, out: &mut Vec<(String, String, J, J)>) {
    match (py, rs) {
        (J::Object(a), J::Object(b)) if a.get("@") == b.get("@") => {
            let keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            for k in keys {
                path.push(k.clone());
                walk(
                    a.get(k).unwrap_or(&J::Null),
                    b.get(k).unwrap_or(&J::Null),
                    path,
                    at,
                    out,
                );
                path.pop();
            }
        }
        (J::Array(a), J::Array(b)) if a.len() == b.len() => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                path.push(i.to_string());
                walk(x, y, path, at, out);
                path.pop();
            }
        }
        _ if same(py, rs) => {}
        _ => out.push((fold(path), format!("{at} {}", path.join(".")), py.clone(), rs.clone())),
    }
}

/// A difference from 0.3.10 a decision admits (`frozen/pptx2svg/models-known.json`,
/// `text-known.json`, `scene-known.json`, `chart-known.json`): a field's value (`field`,
/// `python`, `rust`), every field of an element whose layout placeholder Rust matched where
/// 0.3.10 matched none (`chain`), or a scene or chart golden drawn as the SVG `golden`
/// (repository-relative) holds in place of 0.3.10's (`case`).
#[derive(Debug, Clone)]
pub struct Known {
    /// The decision id (registered in `decisions.toml`).
    pub decision: String,
    /// The observation file that measured it.
    pub observation: String,
    /// The field (folded, as [`Comparison::by_field`] names it) and its two values.
    pub value: Option<(String, J, J)>,
    /// Whether it admits an element whose chain only Rust matched.
    pub chain: bool,
    /// The scene or chart case (`<name>-<rules>`) and the SVG it is drawn as in place of 0.3.10's.
    pub case: Option<(String, String)>,
}

impl Known {
    /// The entries of a `models-known.json`.
    ///
    /// # Errors
    /// An entry without a decision or observation, or with neither a value nor a chain.
    pub fn read(text: &str) -> Result<Vec<Known>, String> {
        let entries: Vec<J> = serde_json::from_str(text).map_err(|e| e.to_string())?;
        entries
            .iter()
            .map(|e| {
                let text = |k: &str| e[k].as_str().map(str::to_owned).ok_or(format!("{k} missing in {e}"));
                let value = e["field"]
                    .as_str()
                    .map(|f| (f.to_owned(), e["python"].clone(), e["rust"].clone()));
                let chain = e.get("chain").is_some();
                let case = match (e["case"].as_str(), e["golden"].as_str()) {
                    (Some(c), Some(g)) => Some((c.to_owned(), g.to_owned())),
                    (None, None) => None,
                    _ => return Err(format!("a case needs its golden: {e}")),
                };
                if value.is_none() && !chain && case.is_none() {
                    return Err(format!("neither a field, a chain nor a case: {e}"));
                }
                Ok(Known {
                    decision: text("decision")?,
                    observation: text("observation")?,
                    value,
                    chain,
                    case,
                })
            })
            .collect()
    }

    pub(crate) fn admits(&self, difference: &(String, String, J, J)) -> bool {
        self.value
            .as_ref()
            .is_some_and(|(f, py, rs)| *f == difference.0 && same(py, &difference.2) && same(rs, &difference.3))
    }
}

/// Whether Rust matched a layout placeholder for an element where 0.3.10 matched none.
fn chain_only_rust(python: &J, rust: &J) -> bool {
    let layout = |side: &J| side["chain"].get(0).is_none_or(J::is_null);
    layout(python) && !layout(rust)
}

/// `rust` (from [`deck_json`]) compared with `python` (a frozen model), field by field, each
/// difference `known` admits counted under its decision instead.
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
    for (py, rs) in py_slides.iter().zip(rs_slides) {
        out.slides += 1;
        let at = format!("slide {}", py["number"]);
        for field in ["id", "show_master_sp", "background"] {
            let mut path = vec![field.to_owned()];
            walk(&py[field], &rs[field], &mut path, &at, &mut out.differences);
        }
        let none = Map::new();
        let a = py["elements"].as_object().unwrap_or(&none);
        let b = rs["elements"].as_object().unwrap_or(&none);
        for (key, pe) in a {
            let Some(re) = b.get(key) else {
                out.differences.push((
                    "element only in 0.3.10".into(),
                    format!("{at} {key}"),
                    pe["kind"].clone(),
                    J::Null,
                ));
                continue;
            };
            out.compared += 1;
            let mut found = Vec::new();
            if pe.get("drawn_as").is_some() {
                // a picture 0.3.10 draws as a box: its frame and chain only
                for field in ["transform", "chain"] {
                    let mut path = vec![field.to_owned()];
                    walk(&pe[field], &re[field], &mut path, &format!("{at} {key}"), &mut found);
                }
            } else {
                walk(pe, re, &mut Vec::new(), &format!("{at} {key}"), &mut found);
            }
            if found.is_empty() {
                out.equal += 1;
                continue;
            }
            let whole = known.iter().find(|k| k.chain && chain_only_rust(pe, re));
            let mut admitted: Vec<&str> = Vec::new();
            found.retain(|d| match whole.or_else(|| known.iter().find(|k| k.admits(d))) {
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
                    out.known_at.push((format!("{at} {key}"), decision.to_owned()));
                }
            }
            out.differences.extend(found);
        }
        for (key, re) in b {
            if !a.contains_key(key) {
                let what = format!("element only in Rust: {}", re["kind"].as_str().unwrap_or(""));
                out.differences
                    .push((what, format!("{at} {key}"), J::Null, re["kind"].clone()));
            }
        }
    }
    out
}

/// What comparing a folder of frozen models gave: per deck its comparison, or why the deck
/// was not compared (0.3.10 could not resolve it, or Rust could not open it).
#[derive(Debug, Default)]
pub struct Summary {
    /// Each deck compared, by its name (the model's path below the folder, no extension).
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

    /// Elements admitted as known differences, by decision, over all decks.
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

    /// `(slides, elements compared, elements equal)` over all decks.
    #[must_use]
    pub fn totals(&self) -> (usize, usize, usize) {
        self.decks
            .values()
            .fold((0, 0, 0), |(s, c, e), d| (s + d.slides, c + d.compared, e + d.equal))
    }
}

pub(crate) fn models_below(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            models_below(&path, out);
        } else if path.extension().is_some_and(|e| e == "json") {
            out.push(path);
        }
    }
}

/// Every model below `models` compared with the deck of the same name below `decks`
/// (`<name>.pptx`), resolved by the Rust resolver.
#[must_use]
pub fn compare_tree(models: &std::path::Path, decks: &std::path::Path, known: &[Known]) -> Summary {
    let mut found = Vec::new();
    models_below(models, &mut found);
    let mut summary = Summary::default();
    for path in found {
        let name = path
            .strip_prefix(models)
            .unwrap_or(&path)
            .with_extension("")
            .to_string_lossy()
            .into_owned();
        let frozen: J = match std::fs::read_to_string(&path).map(|t| serde_json::from_str(&t)) {
            Ok(Ok(v)) => v,
            _ => {
                summary.skipped.insert(name, "unreadable model".into());
                continue;
            }
        };
        if let Some(error) = frozen.get("error") {
            summary
                .skipped
                .insert(name, format!("0.3.10: {}", error.as_str().unwrap_or("")));
            continue;
        }
        let deck_path = decks.join(format!("{name}.pptx"));
        let rust = std::fs::read(&deck_path).map_err(|e| e.to_string()).and_then(|bytes| {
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
