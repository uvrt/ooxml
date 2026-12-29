//! Owns: the slide painter's differential (phase 4, R3): each slide of a deck drawn by
//! `ooxml-slides-render` as the frozen reference drew it (the deck's own faces, the VRT's
//! clock), and compared with pptx2svg 0.3.10's SVG of it, element by element.
//!
//! A slide's two documents are equal when their bytes are, after each embedded picture is
//! written as its fingerprint ([`fingerprinted`]: a PNG's pixels, an SVG's text with its own
//! pictures fingerprinted, any other payload's bytes).
//! Where they are not, each is cut into units, compared one by one:
//! - `document`: the root's attributes;
//! - `background`: the first member when it is the background's `rect` or `image`;
//! - each member the painter drew, keyed by its layer and index path (`slide/3`, `master/0-1`)
//!   from its `data-pptx-id` prefix (`mst:`, `lay:`, the slide's id) and `data-pptx-path`
//!   (inside a hyperlink's `a` where it has one), else by its position (`#5`).
//!
//! A unit is written in a canonical form: its markup with each resource it references (`url(#..)`,
//! an `href` to `#..`) renamed in the order first met and appended, so a resource minted one
//! number later does not make every later member differ.
//!
//! Each unit is then equal; known, where the resolved model or text layout of its member (or
//! one inside it) differs from 0.3.10's only as a registered decision admits
//! (`slides_model`'s and `slides_text`'s comparisons), or where the drawing differs as a
//! painting decision admits ([`SvgKnown`], `frozen/pptx2svg/svg-known.json`): its two forms
//! equal once an eraser writes both without the decision's effect, or Rust's form of the deck
//! restated as 0.3.10 took what it leaves unstated equal to 0.3.10's ([`restate`]; or equal once
//! an eraser writes both), or, in a
//! template view, a unit the entry names for that view ([`view_differences`]); below,
//! where its member's model or text layout already differs from 0.3.10's with
//! no decision admitting it (R1's or R2's difference, not the painter's); or different.
//!
//! Must not: be used by any library; it is a test instrument.

use crate::drawing::letters_joined;
use crate::slides_attribute::LocalKnown;
use crate::slides_model::{compare_deck as compare_models, deck_json as model_json, Known};
use crate::slides_text::{compare_deck as compare_texts, deck_json as text_json, CLOCK};
use ooxml_fonts::fallback::{fallback_script, FallbackScript};
use ooxml_fonts::testing::repo_office;
use ooxml_fonts::FaceResolver;
use ooxml_slides::Deck;
use ooxml_slides_layout::{resolve_slide, Element, Kind, Layer};
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts};
use ooxml_xml::{Element as Xml, Node};
use serde_json::Value as J;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Every slide of `deck` drawn as the frozen reference drew it, in order (an empty string for
/// a slide whose part reads as nothing).
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn deck_svgs(deck: &Deck) -> Result<Vec<String>, ooxml_slides::SlidesError> {
    deck_svgs_with(deck, &RenderOptions::at(CLOCK))
}

/// [`deck_svgs`] drawn with `options` (marked for an editor, say).
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn deck_svgs_with(deck: &Deck, options: &RenderOptions) -> Result<Vec<String>, ooxml_slides::SlidesError> {
    let fonts = SlideFonts::of_deck(deck, repo_office());
    deck.slides()
        .iter()
        .map(|entry| {
            Ok(render_slide(deck, entry, &fonts, options)?
                .map(|s| s.svg)
                .unwrap_or_default())
        })
        .collect()
}

fn base64_value(c: u8) -> Option<u32> {
    Some(u32::from(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    }))
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = text.bytes().filter(|b| *b != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in bytes {
        acc = (acc << 6) | base64_value(b)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xFF).ok()?);
        }
    }
    Some(out)
}

/// `svg` ([`letters_joined`]) with every embedded `data:<mime>;base64,` payload written as
/// `data:fingerprint;<mime>,<print>`: a PNG's [`crate::pixels::png_fingerprint`], any other
/// payload the start of its SHA-256 (`frozen_renders.py`'s `fingerprinted`, which writes the
/// out-of-repository references so).
#[must_use]
pub fn fingerprinted(svg: &str) -> String {
    let svg = letters_joined(svg);
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg.as_str();
    while let Some(at) = rest.find("data:") {
        let (before, tail) = rest.split_at(at);
        out.push_str(before);
        let after = &tail[5..];
        let mime_end = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || "_.+/-".contains(c)))
            .unwrap_or(after.len());
        let (mime, more) = after.split_at(mime_end);
        let Some(payload) = more.strip_prefix(";base64,") else {
            out.push_str("data:");
            rest = after;
            continue;
        };
        let end = payload
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '='))
            .unwrap_or(payload.len());
        let (encoded, remainder) = payload.split_at(end);
        match base64_decode(encoded).filter(|_| !mime.is_empty() && end > 0) {
            Some(bytes) => {
                let mark = if mime == "image/png" {
                    crate::pixels::png_fingerprint(&bytes)
                } else {
                    crate::pixels::sha256_hex(&nested(mime, bytes))
                        .chars()
                        .take(16)
                        .collect()
                };
                out.push_str(&format!("data:fingerprint;{mime},{mark}"));
                rest = remainder;
            }
            None => {
                out.push_str("data:");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// An SVG picture with its own pictures fingerprinted (a metafile drawing's bitmaps by their
/// pixels, whichever zlib deflated them); any other payload as it is.
fn nested(mime: &str, bytes: Vec<u8>) -> Vec<u8> {
    if mime != "image/svg+xml" || !bytes.windows(7).any(|w| w == b"base64,") {
        return bytes;
    }
    match String::from_utf8(bytes) {
        Ok(text) => fingerprinted(&text).into_bytes(),
        Err(e) => e.into_bytes(),
    }
}

/// One unit of a slide's document: its key and canonical form.
/// A slide's units by member key.
pub type Units = BTreeMap<String, String>;

/// A painting difference a decision admits (`frozen/pptx2svg/svg-known.json`): the decision,
/// its observation, and how a unit is admitted under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SvgKnown {
    /// The decision (registered in `decisions.toml`).
    pub decision: String,
    /// The observation file, from the repository's root.
    pub observation: String,
    /// How a unit is admitted.
    pub admission: Admission,
}

/// How a painting decision admits a unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admission {
    /// An eraser ([`erase`], `"erase"`) writes both sides of the unit without the decision's
    /// effect; the unit is admitted where the two erased forms are equal.
    Erase(String),
    /// A restater ([`restate`], `"restate"`) states in the deck what 0.3.10 took where the deck
    /// states nothing; the unit is admitted where Rust's drawing of the restated deck equals
    /// 0.3.10's. Only the members the restatement reaches can be admitted so, and in them only
    /// what it states.
    Restate(String),
    /// A template view's units (`"view"`, `"units"`): the view named as
    /// `frozen/pptx2svg/templates` holds it (`<set>/<deck>/<part>`), and the keys ([`units`]) of
    /// the units in it that may differ from 0.3.10's under the decision ([`view_differences`]).
    View {
        /// `<set>/<deck>/<part>`.
        view: String,
        /// The units' keys.
        units: Vec<String>,
    },
    /// A slide's units (`"slide"`, `"units"`): the slide `<set>/<deck>/<number>` and the keys of
    /// the units in it drawn otherwise under the decision, where no rule says it in fewer words.
    Slide {
        /// `<set>/<deck>/<number>`.
        slide: String,
        /// The units' keys.
        units: Vec<String>,
    },
}

/// The erasers [`SvgKnown`] may name.
pub const ERASERS: &[&str] = &[
    "bold-line-limit",
    "east-asian-fallback",
    "alternate-choice",
    "glyph-positions",
    "letter-places",
    "letter-places-anchored",
    "custom-path-scale",
    "line-corners",
];

/// The restaters [`SvgKnown`] may name.
pub const RESTATERS: &[&str] = &["unstated-chart-line-width"];

impl SvgKnown {
    /// The entries of an `svg-known.json`: each names an eraser (`"erase"`), a restater
    /// (`"restate"`), or a template view or a slide and its units (`"view"` or `"slide"`,
    /// `"units"`).
    ///
    /// # Errors
    /// Text that is not such a list, or an entry naming none or more than one, an eraser or
    /// restater not in [`ERASERS`] or [`RESTATERS`], or a view with no units.
    pub fn read(text: &str) -> Result<Vec<SvgKnown>, String> {
        let entries: Vec<J> = serde_json::from_str(text).map_err(|e| e.to_string())?;
        entries
            .iter()
            .map(|e| {
                let field = |k: &str| e[k].as_str().map(str::to_owned).ok_or(format!("{k} missing in {e}"));
                let units: Vec<String> = e["units"]
                    .as_array()
                    .map(|a| a.iter().filter_map(J::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                if let (Ok(slide), false) = (field("slide"), units.is_empty()) {
                    return Ok(SvgKnown {
                        decision: field("decision")?,
                        observation: field("observation")?,
                        admission: Admission::Slide { slide, units },
                    });
                }
                let admission = match (field("erase"), field("restate"), field("view")) {
                    (Ok(name), Err(_), Err(_)) if ERASERS.contains(&name.as_str()) => Admission::Erase(name),
                    (Err(_), Ok(name), Err(_)) if RESTATERS.contains(&name.as_str()) => Admission::Restate(name),
                    (Err(_), Err(_), Ok(view)) if !units.is_empty() => Admission::View { view, units },
                    _ => return Err(format!("no single known eraser, restater or view with units: {e}")),
                };
                Ok(SvgKnown {
                    decision: field("decision")?,
                    observation: field("observation")?,
                    admission,
                })
            })
            .collect()
    }
}

/// 0.3.10's width of a chart line that states none: 1 pt, in EMU.
const UNSTATED_CHART_LINE_0_3_10: &str = "12700";

/// `deck` with what the restater `name` states, as 0.3.10 took it where the deck states
/// nothing; `None` where the deck holds nothing it states (or `name` is no restater):
/// - `unstated-chart-line-width`: each line of a chart part that states no width (a `c:spPr`'s
///   `a:ln` without `w`) given 0.3.10's 1 pt. PowerPoint draws such a line 0.75 pt
///   (chart-line-default-width-2026-12-08), as the chart's lowering does; restated, Rust
///   draws those lines, and only those, as 0.3.10 did.
#[must_use]
pub fn restate(name: &str, deck: &Deck) -> Option<Deck> {
    if name != "unstated-chart-line-width" {
        return None;
    }
    let package = deck.package();
    let types = package.content_types().ok()?;
    let mut restated = package.clone();
    let mut changed = false;
    for part in package.part_names() {
        if types.of(&part) != Some(ooxml_chart::edit::create::CHART_CONTENT_TYPE) {
            continue;
        }
        let Ok(Some(tree)) = package.tree(&part) else {
            continue;
        };
        if let Some(root) = stated_chart_lines(tree.root()) {
            restated = restated.with_tree(&part, tree.with_root(Arc::new(root))).ok()?;
            changed = true;
        }
    }
    if changed {
        Deck::read(restated).ok()
    } else {
        None
    }
}

/// `element` with each chart line in it that states no width (`c:spPr/a:ln` without `w`)
/// stating 0.3.10's; `None` where it holds none.
fn stated_chart_lines(element: &Xml) -> Option<Xml> {
    let shape = element.name().is(Some(ooxml_schema::c::NS_C), "spPr");
    let mut changed = false;
    let children = element
        .children()
        .iter()
        .map(|node| {
            let Node::Element(child) = node else {
                return node.clone();
            };
            let unstated =
                shape && child.name().is(Some(ooxml_schema::a::NS_A), "ln") && child.attribute(None, "w").is_none();
            let restated = if unstated {
                let mut head = (**child.head()).clone();
                let mut attributes = head.attributes.into_vec();
                attributes.insert(
                    0,
                    ooxml_xml::Attribute {
                        name: Arc::new(ooxml_xml::QName::new(None, "w", None)),
                        value: UNSTATED_CHART_LINE_0_3_10.into(),
                    },
                );
                head.attributes = attributes.into();
                Some(child.with_head(head))
            } else {
                stated_chart_lines(child)
            };
            match restated {
                Some(e) => {
                    changed = true;
                    Node::Element(Arc::new(e))
                }
                None => node.clone(),
            }
        })
        .collect();
    changed.then(|| element.with_children(children))
}

/// A text element's characters (its markup's text, not its attributes').
fn characters(element: &str) -> impl Iterator<Item = char> + '_ {
    element
        .split('>')
        .filter_map(|piece| piece.split('<').next())
        .flat_map(str::chars)
}

/// Whether `element` draws a character of `script`s.
fn draws(element: &str, scripts: impl Fn(FallbackScript) -> bool) -> bool {
    characters(element).any(|c| fallback_script(c).is_some_and(&scripts))
}

/// The erasers' patterns: a text element; the Japanese face of a font stack (the face the
/// stack names just before the bundle's Japanese face, which the font mapping puts behind
/// every Japanese face); a stack's generic; a span's position; where a slanted span turns
/// about; emboldening; a picture's label and payload; a stack's first face; a span's anchor
/// and spread; a path; a path's own scale. A span's line with PowerPoint's miter limit.
struct Patterns {
    text: regex::Regex,
    bold_line: regex::Regex,
    japanese: regex::Regex,
    generic: regex::Regex,
    x: regex::Regex,
    slant: regex::Regex,
    bold: regex::Regex,
    label: regex::Regex,
    href: regex::Regex,
    family: regex::Regex,
    flow: regex::Regex,
    path: regex::Regex,
    scale: regex::Regex,
    corners: regex::Regex,
    unkerned: regex::Regex,
    span: regex::Regex,
    places: regex::Regex,
}

fn patterns() -> &'static Patterns {
    static PATTERNS: std::sync::OnceLock<Patterns> = std::sync::OnceLock::new();
    PATTERNS.get_or_init(|| {
        let re = |p: &str| regex::Regex::new(p).unwrap_or_else(|e| unreachable!("{e}"));
        Patterns {
            text: re(r"(?s)<text\b.*?</text>"),
            bold_line: re(r#"(<tspan\b[^>]*) stroke-miterlimit="10""#),
            japanese: re(r#"(="|, )[^",]+, 'Noto Sans JP'"#),
            generic: re(r#", (sans-serif|serif)""#),
            x: re(r#"(<tspan|<text) x="[^"]*""#),
            slant: re(r"translate\((-?)[0-9.]+,"),
            bold: re(r#" (font-weight="bold"|stroke="[^"]*"|stroke-width="[^"]*")"#),
            label: re(r#"( aria-label=| data-pptx-id=)"[^"]*""#),
            href: re(r#"(<image href=)"[^"]*""#),
            family: re(r#"font-family="'?([^"',]+)"#),
            flow: re(r#" (text-anchor|word-spacing|letter-spacing)="[^"]*""#),
            path: re(r#"<path\b[^>]*>"#),
            scale: re(r#" transform="scale\(([0-9.]+),? ([0-9.]+)\)""#),
            corners: re(r#" (stroke-linejoin="round"|stroke-miterlimit="[0-9.]+")"#),
            unkerned: re(r#" style="(?:font-variant-ligatures:normal;)?font-kerning:none""#),
            span: re(r"<tspan\b[^>]*>"),
            places: re(r#" x="([^" ]*)[^"]*""#),
        }
    })
}

/// `unit` with each text element that `applies` to rewritten by `rewrite`.
fn each_text(unit: &str, applies: impl Fn(&str) -> bool, rewrite: impl Fn(&str) -> String) -> String {
    patterns()
        .text
        .replace_all(unit, |m: &regex::Captures<'_>| {
            if applies(&m[0]) {
                rewrite(&m[0])
            } else {
                m[0].to_owned()
            }
        })
        .into_owned()
}

/// `element` without its spans' positions (`x`, and where a slanted span turns about).
fn unplaced(element: &str) -> String {
    let p = patterns();
    let element = p.x.replace_all(element, "$1");
    p.slant.replace_all(&element, "translate(${1}x,").into_owned()
}

/// What answers a face name with no deck's faces and no folder's.
fn faces() -> &'static FaceResolver {
    static FACES: OnceLock<FaceResolver> = OnceLock::new();
    FACES.get_or_init(|| FaceResolver::new([].into(), Arc::clone(repo_office()), None))
}

/// Whether a span of `element` is in a face whose text the painter positions glyph by glyph
/// where the drawing lacks it (`ooxml_fonts::NamedFace::apart`): what the
/// `glyph-positions` eraser rewrites, in either drawing.
fn names_a_face_measured_apart(element: &str) -> bool {
    patterns()
        .family
        .captures_iter(element)
        .any(|c| faces().face(&c[1]).apart)
}

/// `element`, its positions erased ([`unplaced`]), without its spans' anchors and spreads (the
/// `glyph-positions` eraser).
fn flowed(element: &str) -> String {
    patterns().flow.replace_all(element, "").into_owned()
}

/// `element` with one place a line, its first span's (the one with a line advance), and no word of
/// its kerning.
fn one_place_a_line(element: &str) -> String {
    let p = patterns();
    let element = p.unkerned.replace_all(element, "");
    p.span
        .replace_all(&element, |m: &regex::Captures<'_>| {
            if m[0].contains(" dy=") {
                p.places.replace(&m[0], " x=\"$1\"").into_owned()
            } else {
                p.places.replace(&m[0], "").replace(" text-anchor=\"start\"", "")
            }
        })
        .into_owned()
}

/// `unit` without the effect of the eraser `name`:
/// - `bold-line-limit`: the miter limit of 10 on the line round a span's letters left out; the
///   line, its width and its colour stay compared.
/// - `east-asian-fallback`: in each `text` element that draws Han, kana or Hangul, the face its
///   font stacks name for them written as one name, the stack's generic as one, and the span
///   positions and emboldening (a bold cut's `font-weight`, a synthetic `stroke`) left out:
///   the face, its advances and its bold are what the decision changes; the text, sizes,
///   colours and lines stay compared.
/// - `glyph-positions`: in each `text` element with a span in a face the painter positions
///   glyph by glyph where the drawing lacks it (Aptos, Trebuchet MS), every span's position,
///   anchor and spread (`word-spacing`, `letter-spacing`) left out: where each glyph stands is
///   what the decision changes (a span that flowed on from the one before it now starts at its
///   own `x`); the spans, their text, faces, sizes, colours and line advances stay compared.
/// - `letter-places`: every text line's places but its first, and that it is not kerned, left out:
///   what the decision changes; where a line starts stays compared.
/// - `letter-places-anchored`: a centred, right-aligned or underlined line's places, anchor and
///   spread left out: `slides_text` compares where it stands.
/// - `alternate-choice`: a unit that is one picture (a `g` holding one `image` and no text)
///   written without its label, its `data-pptx-id` and its picture's payload: which
///   `mc:AlternateContent` member is drawn is what the decision changes; the frame, size,
///   geometry and the rest stay compared.
/// - `custom-path-scale`: a custom path's own `scale()` (0.3.10's) multiplied into its
///   coordinates, and its `fill-rule` (ours) left out, the two
///   compared within a hundredth of a pixel ([`near`]): its outline's width and what its overlaps are filled with are what the decision
///   changes; where the path runs, its stated width, colours and dashes stay compared.
/// - `line-corners`: a line's round join and a mitred one's limit left out: 0.3.10 wrote no join
///   where none is stated and no limit; a bevelled or mitred join stays compared.
///
/// Any other unit as it is.
#[must_use]
pub fn erase(name: &str, unit: &str) -> String {
    let p = patterns();
    match name {
        "bold-line-limit" => p.bold_line.replace_all(unit, "$1").into_owned(),
        "east-asian-fallback" => each_text(
            unit,
            |e| draws(e, |s| matches!(s, FallbackScript::Han | FallbackScript::Hangul)),
            |e| {
                let e = p.japanese.replace_all(e, "${1}'japanese', 'Noto Sans JP'");
                let e = p.generic.replace_all(&e, ", generic\"");
                p.bold.replace_all(&unplaced(&e), "").into_owned()
            },
        ),
        "glyph-positions" => each_text(unit, names_a_face_measured_apart, |e| flowed(&unplaced(e))),
        "letter-places" => each_text(unit, |_| true, one_place_a_line),
        "letter-places-anchored" => each_text(unit, |_| true, |e| flowed(&unplaced(&one_place_a_line(e)))),
        "alternate-choice" => one_picture(unit),
        "custom-path-scale" => p
            .path
            .replace_all(unit, |m: &regex::Captures<'_>| unscaled(&m[0]))
            .into_owned(),
        "line-corners" => p.corners.replace_all(unit, "").into_owned(),
        _ => unit.to_owned(),
    }
}

/// A path's markup without its own `scale()` or its `fill-rule`, its absolute lines and curves
/// written out (the `custom-path-scale` eraser); any other path as it is.
fn unscaled(path: &str) -> String {
    const RULE: &str = " fill-rule=\"evenodd\"";
    let scale = patterns().scale.captures(path);
    let Some((before, rest)) = path.split_once(" d=\"") else {
        return path.to_owned();
    };
    let Some((data, after)) = rest.split_once('"') else {
        return path.to_owned();
    };
    if (scale.is_none() && !path.contains(RULE)) || data.contains(|c: char| c.is_alphabetic() && !"MLCZ".contains(c)) {
        return path.to_owned();
    }
    let by = |n: usize| {
        scale
            .as_ref()
            .and_then(|s| s.get(n)?.as_str().parse().ok())
            .unwrap_or(1.0)
    };
    let mut factors = [by(1), by(2)].into_iter().cycle();
    let written: Vec<String> = data
        .split_whitespace()
        .map(|token| match token.parse::<f64>() {
            Ok(value) => (value * factors.next().unwrap_or(1.0)).to_string(),
            Err(_) => token.to_owned(),
        })
        .collect();
    let path = format!("{before} d=\"{}\"{after}", written.join(" "));
    patterns().scale.replace(&path, "").replace(RULE, "")
}

/// `unit` without its label, id and picture payload, where it is one picture (the
/// `alternate-choice` eraser).
fn one_picture(unit: &str) -> String {
    let p = patterns();
    let is_one = unit.starts_with("<g ") && unit.matches("<image ").count() == 1 && !unit.contains("<text");
    if !is_one {
        return unit.to_owned();
    }
    let unit = p.label.replace_all(unit, "${1}\"\"");
    p.href.replace(&unit, "${1}\"\"").into_owned()
}

/// Whether `python` and `rust` differ only in where spans of a text element that draws a
/// character the measurer measures per glyph (`ooxml_fonts::fallback`: Greek, Cyrillic,
/// symbols, the complex scripts) start: their advances are the measurer's, measured in
/// PowerPoint where 0.3.10 took its tables' (R2b), and the text layout's comparison holds
/// lines, not spans.
fn only_glyph_advances(python: &str, rust: &str) -> bool {
    let per_glyph = |e: &str| draws(e, |s| !matches!(s, FallbackScript::Han | FallbackScript::Hangul));
    each_text(python, per_glyph, unplaced) == each_text(rust, per_glyph, unplaced)
}

/// The resource a value references: `url(#id)`'s id, or an `href`'s `#id`.
fn references(name: &str, value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = value;
    while let Some(at) = rest.find("url(#") {
        let after = &rest[at + 5..];
        let end = after.find(')').unwrap_or(after.len());
        out.push(after[..end].to_owned());
        rest = &after[end..];
    }
    if name.ends_with("href") {
        if let Some(id) = value.strip_prefix('#') {
            out.push(id.to_owned());
        }
    }
    out
}

/// A unit's canonical writer: resources renamed in the order first met.
struct Canon<'d> {
    defs: &'d BTreeMap<String, Arc<Xml>>,
    names: BTreeMap<String, String>,
    order: Vec<String>,
}

impl Canon<'_> {
    fn name(&mut self, id: &str) -> String {
        if let Some(n) = self.names.get(id) {
            return n.clone();
        }
        let n = format!("r{}", self.names.len());
        self.names.insert(id.to_owned(), n.clone());
        self.order.push(id.to_owned());
        n
    }

    fn value(&mut self, name: &str, value: &str) -> String {
        let mut out = value.to_owned();
        for id in references(name, value) {
            let local = self.name(&id);
            out = out.replace(&format!("#{id})"), &format!("#{local})"));
            if out == format!("#{id}") {
                out = format!("#{local}");
            }
        }
        out
    }

    fn write(&mut self, element: &Xml, out: &mut String, at_root: bool) {
        out.push('<');
        out.push_str(element.name().qualified());
        for attribute in element.attributes() {
            let name = attribute.name.qualified();
            if at_root && name == "id" {
                continue;
            }
            let value = self.value(name, &attribute.value);
            out.push_str(&format!(" {name}=\"{}\"", ooxml_xml::escape::attribute(&value)));
        }
        out.push('>');
        for child in element.children().iter() {
            match child {
                Node::Element(e) => self.write(e, out, false),
                Node::Text(t) => out.push_str(&ooxml_xml::escape::attribute(t)),
                _ => {}
            }
        }
        out.push_str("</");
        out.push_str(element.name().qualified());
        out.push('>');
    }

    /// `element`, then each resource it references (and they in turn), as `#rN=` entries.
    fn unit(mut self, element: &Xml) -> String {
        let mut out = String::new();
        self.write(element, &mut out, false);
        let mut done = 0;
        while let Some(id) = self.order.get(done).cloned() {
            done += 1;
            let local = self.name(&id);
            out.push_str(&format!("\n#{local}="));
            match self.defs.get(&id).cloned() {
                Some(def) => self.write(&def, &mut out, true),
                None => out.push_str("(missing)"),
            }
        }
        out
    }
}

fn attribute<'e>(element: &'e Xml, name: &str) -> Option<&'e str> {
    element
        .attributes()
        .iter()
        .find(|a| a.name.qualified() == name)
        .map(|a| &*a.value)
}

/// A drawn member's key: its layer and path (`slide/3`), from its own attributes or those of
/// the element a hyperlink's `a` holds.
fn member_key(element: &Xml) -> Option<String> {
    let marked = if element.name().local() == "a" {
        element.child_elements().next().map(|e| &**e)?
    } else {
        element
    };
    let id = attribute(marked, "data-pptx-id")?;
    let path = attribute(marked, "data-pptx-path")?;
    let layer = if id.starts_with("mst:") {
        "master"
    } else if id.starts_with("lay:") {
        "layout"
    } else {
        "slide"
    };
    Some(format!("{layer}/{path}"))
}

/// A slide's document cut into units.
///
/// # Errors
/// A document that does not parse.
pub fn units(svg: &str) -> Result<Units, String> {
    let tree = ooxml_xml::parse(svg.as_bytes(), &ooxml_xml::Limits::default()).map_err(|e| e.to_string())?;
    let root = tree.root();
    let mut defs = BTreeMap::new();
    for e in root.child_elements().filter(|e| e.name().local() == "defs") {
        for def in e.child_elements() {
            if let Some(id) = attribute(def, "id") {
                defs.insert(id.to_owned(), Arc::clone(def));
            }
        }
    }
    let mut out = Units::new();
    let mut head = String::new();
    for a in root.attributes() {
        head.push_str(&format!(
            " {}=\"{}\"",
            a.name.qualified(),
            ooxml_xml::escape::attribute(&a.value)
        ));
    }
    out.insert("document".into(), head);
    let members = root.child_elements().filter(|e| e.name().local() != "defs");
    for (index, member) in members.enumerate() {
        let canon = Canon {
            defs: &defs,
            names: BTreeMap::new(),
            order: Vec::new(),
        };
        let written = canon.unit(member);
        let key = match member_key(member) {
            Some(key) => key,
            None if index == 0 && matches!(member.name().local(), "rect" | "image") => "background".into(),
            None => format!("#{index}"),
        };
        let key = if out.contains_key(&key) {
            format!("{key}#{index}")
        } else {
            key
        };
        out.insert(key, written);
    }
    Ok(out)
}

/// Whether `python`'s unit and `rust`'s are equal, or differ only as a painting decision's
/// eraser admits (a restater needs the deck: [`restated`]).
#[must_use]
pub fn same_unit(painting: &[SvgKnown], python: &str, rust: &str) -> bool {
    python == rust || erased_equal(painting, python, rust).is_some()
}

/// The keys of each slide's members of `deck` that are or hold a table or a diagram: the
/// members whose text the text differential does not lay out (a table's cells, compared there
/// by row heights alone; a diagram's text boxes, which 0.3.10's text recorder leaves out), so
/// only their drawing compares it.
#[must_use]
pub fn drawn_keys(deck: &Deck) -> Vec<BTreeSet<String>> {
    fn holds(e: &Element) -> bool {
        match &e.kind {
            Kind::Table(_) | Kind::Diagram(_) => true,
            Kind::Group { children, .. } => children.iter().any(holds),
            _ => false,
        }
    }
    deck.slides()
        .iter()
        .map(|entry| {
            let Ok(Some(slide)) = resolve_slide(deck, repo_office(), entry) else {
                return BTreeSet::new();
            };
            slide.elements.iter().filter(|e| holds(e)).map(unit_key).collect()
        })
        .collect()
}

/// The unit key of a slide's member: its layer and index path (`slide/3`).
fn unit_key(e: &Element) -> String {
    let layer = match e.layer {
        Layer::Master => "master",
        Layer::Layout => "layout",
        Layer::Slide => "slide",
        Layer::Notes => "notes",
    };
    let path: Vec<String> = e.path.iter().map(ToString::to_string).collect();
    format!("{layer}/{}", path.join("-"))
}

/// How a deck's slides compare.
#[derive(Debug, Default, Clone)]
pub struct Comparison {
    /// Slides compared.
    pub slides: usize,
    /// Slides equal byte for byte (pictures fingerprinted).
    pub slides_equal: usize,
    /// Units equal.
    pub equal: usize,
    /// Units that differ only as a decision admits, by decision.
    pub known: BTreeMap<String, usize>,
    /// Units whose member's resolved model or text layout already differs from 0.3.10's with
    /// no decision admitting it (`model`, `text`), or whose spans start elsewhere only for the
    /// measurer's per-glyph advances (`glyph advances`): a difference below the painter.
    pub below: BTreeMap<String, usize>,
    /// Each unit that differs: `(slide, key, where they part)`.
    pub differences: Vec<(usize, String, String)>,
}

impl Comparison {
    /// Units compared: equal, known, below and different.
    #[must_use]
    pub fn units(&self) -> usize {
        self.equal + self.known.values().sum::<usize>() + self.below.values().sum::<usize>() + self.differences.len()
    }
}

/// Where two canonical units first part, with some context.
fn parting(python: &str, rust: &str) -> String {
    let at = python
        .char_indices()
        .zip(rust.chars())
        .find(|((_, a), b)| a != b)
        .map_or(python.len().min(rust.len()), |((i, _), _)| i);
    let from = python[..at].char_indices().rev().nth(60).map_or(0, |(i, _)| i);
    let snip = |s: &str| s.get(from..).unwrap_or("").chars().take(160).collect::<String>();
    format!("0.3.10: {}\n    rust:   {}", snip(python), snip(rust))
}

/// Whether two units are the same but for numbers a hundredth of a pixel apart: 0.3.10 wrote a
/// custom path's points to four decimals before their scale, ours are written after it.
fn near(python: &str, rust: &str) -> bool {
    let tokens = |unit: &'_ str| -> Vec<String> { unit.split([' ', '"']).map(str::to_owned).collect() };
    let (python, rust) = (tokens(python), tokens(rust));
    python.len() == rust.len()
        && python.iter().zip(&rust).all(|(p, r)| {
            let apart = || Some((p.parse::<f64>().ok()? - r.parse::<f64>().ok()?).abs());
            p == r || apart().is_some_and(|d| d <= 0.01)
        })
}

/// The painting decision whose eraser makes `python` and `rust` equal, where one does; or the
/// first of the fewest, three at most, whose erasers together do (a unit each decision moves).
fn erased_equal<'k>(painting: &'k [SvgKnown], python: &str, rust: &str) -> Option<&'k SvgKnown> {
    let erasers: Vec<(&SvgKnown, &str)> = painting
        .iter()
        .filter_map(|k| match &k.admission {
            Admission::Erase(name) => Some((k, name.as_str())),
            Admission::Restate(_) | Admission::View { .. } | Admission::Slide { .. } => None,
        })
        .collect();
    (1..=3).find_map(|count| equal_by(&erasers, count, python, rust, false))
}

/// The first of `count` erasers of `erasers` that together make the units equal; `scaled` where
/// one that wrote them compares by [`near`].
fn equal_by<'k>(
    erasers: &[(&'k SvgKnown, &str)],
    count: usize,
    python: &str,
    rust: &str,
    scaled: bool,
) -> Option<&'k SvgKnown> {
    erasers.iter().enumerate().find_map(|(n, (known, name))| {
        let (p, r) = (erase(name, python), erase(name, rust));
        let scaled = scaled || *name == "custom-path-scale";
        let equal = match count {
            1 => p == r || (scaled && near(&p, &r)),
            _ => erasers
                .get(n + 1..)
                .and_then(|rest| equal_by(rest, count - 1, &p, &r, scaled))
                .is_some(),
        };
        equal.then_some(*known)
    })
}

/// A template view `view` (`<set>/<deck>/<part>`) as 0.3.10 painted it (`python`) and as Rust
/// paints it (`rust`), both fingerprinted: the keys of the units that differ with no
/// [`Admission::View`] entry of `painting` for `view` naming them and no eraser admitting them,
/// and the entries that admit a unit that differs (an entry for `view` not among them is
/// stale).
///
/// # Errors
/// A document that does not parse.
pub fn view_differences<'k>(
    painting: &'k [SvgKnown],
    view: &str,
    python: &str,
    rust: &str,
) -> Result<(Vec<String>, Vec<&'k SvgKnown>), String> {
    let (python, rust) = (units(python)?, units(rust)?);
    let keys: BTreeSet<&String> = python.keys().chain(rust.keys()).collect();
    let mut different = Vec::new();
    let mut used: Vec<&'k SvgKnown> = Vec::new();
    for key in keys.into_iter().filter(|k| python.get(*k) != rust.get(*k)) {
        let admitting = painting
            .iter()
            .find(|k| matches!(&k.admission, Admission::View { view: v, units } if v == view && units.contains(key)));
        // else a unit an eraser admits, as on a slide
        let erased = || match (python.get(key), rust.get(key)) {
            (Some(p), Some(r)) => erased_equal(painting, p, r),
            _ => None,
        };
        match admitting.or_else(erased) {
            Some(known) => {
                if !used.iter().any(|u| std::ptr::eq(*u, known)) {
                    used.push(known);
                }
            }
            None => different.push(key.clone()),
        }
    }
    Ok((different, used))
}

/// A deck's slides drawn by Rust restated as a painting decision's restater states it
/// ([`restate`]), each slide's document fingerprinted and cut into units.
#[derive(Debug)]
pub struct Restated<'k> {
    /// The decision.
    pub known: &'k SvgKnown,
    /// Each slide's units, in order.
    pub slides: Vec<Units>,
}

/// `deck` drawn restated by each restater of `painting` that states something in it.
#[must_use]
pub fn restated<'k>(deck: &Deck, painting: &'k [SvgKnown]) -> Vec<Restated<'k>> {
    painting
        .iter()
        .filter_map(|known| {
            let Admission::Restate(name) = &known.admission else {
                return None;
            };
            let svgs = deck_svgs(&restate(name, deck)?).ok()?;
            let slides = svgs
                .iter()
                .map(|s| units(&fingerprinted(s)).unwrap_or_default())
                .collect();
            Some(Restated { known, slides })
        })
        .collect()
}

/// The keys of members whose model or text layout differs from 0.3.10's, by slide: `(slide,
/// key) -> ` the decisions that admit it, or `"model"` or `"text"` where none does (a
/// difference below the painter, R1's or R2's to answer for).
type KnownAt = BTreeMap<(usize, String), BTreeSet<String>>;

/// What `known` holds for the member `key` of slide `slide` or a member inside it (`slide/3`
/// for `slide/3-1`): an unadmitted difference first.
fn known_for(known: &KnownAt, slide: usize, key: &str) -> Option<BTreeSet<String>> {
    let found: BTreeSet<String> = known
        .range((slide, key.to_owned())..)
        .take_while(|((s, k), _)| *s == slide && (k == key || k.starts_with(&format!("{key}-"))))
        .flat_map(|(_, d)| d.iter().cloned())
        .collect();
    let below: BTreeSet<String> = found.iter().filter(|d| BELOW.contains(&d.as_str())).cloned().collect();
    match (below.is_empty(), found.is_empty()) {
        (false, _) => Some(below),
        (true, false) => Some(found),
        (true, true) => None,
    }
}

/// The marks of a member whose model or text layout differs with no decision admitting it.
const BELOW: [&str; 2] = ["model", "text"];

/// Slide `slides` of a deck (0.3.10's, fingerprinted) compared with Rust's, and with Rust's of
/// the deck restated by each restater ([`restated`]).
#[must_use]
pub fn compare_slides(
    python: &[String],
    rust: &[String],
    known: &KnownAt,
    painting: &[SvgKnown],
    restated: &[Restated<'_>],
) -> Comparison {
    let mut out = Comparison::default();
    for (index, (py, rs)) in python.iter().zip(rust).enumerate() {
        let number = index + 1;
        out.slides += 1;
        let rs = fingerprinted(rs);
        let (a, b) = match (units(py), units(&rs)) {
            (Ok(a), Ok(b)) => (a, b),
            (a, b) => {
                out.differences.push((
                    number,
                    "document".into(),
                    format!("unreadable: {:?} {:?}", a.err(), b.err()),
                ));
                continue;
            }
        };
        if *py == rs {
            out.slides_equal += 1;
        }
        let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
        for key in keys {
            let (p, r) = (a.get(key), b.get(key));
            if p.is_some() && p == r {
                out.equal += 1;
            } else if let Some(decisions) = known_for(known, number, key) {
                // a decision the repository's lists admit is not counted again from a local file
                let names: Vec<&str> = decisions
                    .iter()
                    .map(String::as_str)
                    .filter(|d| d.strip_prefix("local: ").is_none_or(|own| !decisions.contains(own)))
                    .collect();
                let into = if names.first().is_some_and(|n| BELOW.contains(n)) {
                    &mut out.below
                } else {
                    &mut out.known
                };
                *into.entry(names.join("+")).or_default() += 1;
            } else if let Some(k) = p.zip(r).and_then(|(p, r)| erased_equal(painting, p, r)) {
                *out.known.entry(k.decision.clone()).or_default() += 1;
            } else if let Some(k) = p.and_then(|p| {
                // the restated drawing equal, or equal once an eraser writes both (a unit a
                // second painting decision also moves)
                restated.iter().find(|d| {
                    d.slides
                        .get(index)
                        .and_then(|u| u.get(key))
                        .is_some_and(|u| u == p || erased_equal(painting, p, u).is_some())
                })
            }) {
                *out.known.entry(k.known.decision.clone()).or_default() += 1;
            } else if p.zip(r).is_some_and(|(p, r)| only_glyph_advances(p, r)) {
                *out.below.entry("glyph advances".to_owned()).or_default() += 1;
            } else {
                let detail = match (p, r) {
                    (Some(p), Some(r)) => parting(p, r),
                    (Some(_), None) => "only in 0.3.10".into(),
                    _ => "only in Rust".into(),
                };
                out.differences.push((number, key.clone(), detail));
            }
        }
    }
    if python.len() != rust.len() {
        out.differences.push((
            0,
            "slides".into(),
            format!("0.3.10: {} slides, Rust: {}", python.len(), rust.len()),
        ));
    }
    out
}

/// The frozen layouts (one `<name>.json` per deck below a folder) a comparison attributes
/// known differences from, with the decisions that admit them.
#[derive(Debug, Clone, Copy)]
pub struct Frozen<'a> {
    /// The folder.
    pub folder: &'a Path,
    /// The decisions.
    pub known: &'a [Known],
}

/// The members of `deck` whose model or text layout differs from the frozen `models` and
/// `texts` (where given) only as their decisions admit.
fn known_at(
    deck: &Deck,
    models: Option<(&J, &[Known])>,
    texts: Option<(&J, &[Known])>,
    local: Option<(&LocalKnown, &str)>,
) -> KnownAt {
    let mut out = KnownAt::new();
    let mut add = |pairs: Vec<(String, String)>| {
        for (at, decision) in pairs {
            // `at` is "slide N key", perhaps with the field after it
            let mut words = at.split(' ');
            let (Some(_), Some(n), Some(key)) = (words.next(), words.next(), words.next()) else {
                continue;
            };
            if let Ok(n) = n.parse::<usize>() {
                out.entry((n, key.to_owned())).or_default().insert(decision);
            }
        }
    };
    // an unadmitted difference a local file lists follows its decisions there
    let unadmitted = |differences: Vec<(String, String, J, J)>, what: &str| {
        let mut out = Vec::new();
        for (_, at, ..) in differences {
            match local.and_then(|(l, name)| l.get(name, &at)) {
                Some(decisions) => out.extend(decisions.iter().map(|d| (at.clone(), format!("local: {d}")))),
                None => out.push((at, what.to_owned())),
            }
        }
        out
    };
    if let Some((py, known)) = models {
        if let Ok(rs) = model_json(deck) {
            let c = compare_models(py, &rs, known);
            add(c.known_at);
            add(unadmitted(c.differences, "model"));
        }
    }
    if let Some((py, known)) = texts {
        if let Ok(rs) = text_json(deck) {
            let c = compare_texts(py, &rs, known);
            add(c.known_at);
            add(unadmitted(c.differences, "text"));
        }
    }
    // a table's cells' text and a diagram's are compared by their drawing alone: the local
    // file lists the decisions such a unit follows (`slides_attribute::attribute_drawn`)
    if let Some((l, name)) = local {
        let tables = drawn_keys(deck);
        let listed = l.decks.get(name).into_iter().flatten();
        add(listed
            .filter(|(at, _)| {
                let mut words = at.split(' ').skip(1);
                let (n, key) = (words.next().and_then(|n| n.parse::<usize>().ok()), words.next());
                n.zip(key)
                    .is_some_and(|(n, key)| tables.get(n.wrapping_sub(1)).is_some_and(|t| t.contains(key)))
            })
            .flat_map(|(at, decisions)| decisions.iter().map(|d| (at.clone(), format!("local: {d}"))))
            .collect());
    }
    out
}

/// What comparing a folder of 0.3.10's SVGs gave: per deck its comparison, or why the deck was
/// not compared.
#[derive(Debug, Default)]
pub struct Summary {
    /// Each deck compared, by name.
    pub decks: BTreeMap<String, Comparison>,
    /// Each deck not compared, with why.
    pub skipped: BTreeMap<String, String>,
}

impl Summary {
    /// `(slides, slides equal, units, units equal, differences)` over all decks.
    #[must_use]
    pub fn totals(&self) -> (usize, usize, usize, usize, usize) {
        self.decks.values().fold((0, 0, 0, 0, 0), |t, c| {
            (
                t.0 + c.slides,
                t.1 + c.slides_equal,
                t.2 + c.units(),
                t.3 + c.equal,
                t.4 + c.differences.len(),
            )
        })
    }

    /// Units admitted as known, by decision, over all decks.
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

    /// Units whose member differs below the painter, by where, over all decks.
    #[must_use]
    pub fn below(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for c in self.decks.values() {
            for (k, n) in &c.below {
                *out.entry(k.clone()).or_default() += n;
            }
        }
        out
    }
}

/// The folders below `root` that hold a deck's SVGs (`slide-NN.svg`) or 0.3.10's failure
/// (`error.txt`).
fn deck_folders(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    let holds = paths.iter().any(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "error.txt" || (n.starts_with("slide-") && n.ends_with(".svg")))
    });
    if holds {
        out.push(root.to_path_buf());
    }
    for p in paths.into_iter().filter(|p| p.is_dir()) {
        deck_folders(&p, out);
    }
}

fn read_json(path: &Path) -> Option<J> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Every deck's SVGs below `svgs` (`<name>/slide-NN.svg`) compared with the deck
/// `<decks>/<name>.pptx` drawn by Rust; known differences from the frozen models and text
/// layouts (`<name>.json`), where given. Each Rust document is written to
/// `out/<name>/slide-NN.svg` where asked.
#[must_use]
pub fn compare_tree(
    svgs: &Path,
    decks: &Path,
    models: Option<Frozen<'_>>,
    texts: Option<Frozen<'_>>,
    painting: &[SvgKnown],
    local: Option<&LocalKnown>,
    out: Option<&Path>,
) -> Summary {
    let mut folders = Vec::new();
    deck_folders(svgs, &mut folders);
    let mut summary = Summary::default();
    for folder in folders {
        let name = folder
            .strip_prefix(svgs)
            .unwrap_or(&folder)
            .to_string_lossy()
            .into_owned();
        if let Ok(error) = std::fs::read_to_string(folder.join("error.txt")) {
            summary.skipped.insert(name, format!("0.3.10: {}", error.trim()));
            continue;
        }
        let mut python = Vec::new();
        for number in 1.. {
            match std::fs::read_to_string(folder.join(format!("slide-{number:02}.svg"))) {
                Ok(text) => python.push(fingerprinted(&text)),
                Err(_) => break,
            }
        }
        let opened = std::fs::read(decks.join(format!("{name}.pptx")))
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                let package = ooxml_opc::Package::open(Arc::from(bytes), &ooxml_opc::Limits::default())
                    .map_err(|e| e.to_string())?;
                Deck::read(package).map_err(|e| e.to_string())
            });
        let deck = match opened {
            Ok(deck) => deck,
            Err(error) => {
                summary.skipped.insert(name, format!("Rust: {error}"));
                continue;
            }
        };
        let rust = match deck_svgs(&deck) {
            Ok(rust) => rust,
            Err(error) => {
                summary.skipped.insert(name, format!("Rust: {error}"));
                continue;
            }
        };
        if let Some(out) = out {
            for (number, svg) in rust.iter().enumerate() {
                let path = out.join(&name).join(format!("slide-{:02}.svg", number + 1));
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(path, svg);
            }
        }
        let file = format!("{name}.json");
        let model = models.and_then(|f| read_json(&f.folder.join(&file)));
        let text = texts.and_then(|f| read_json(&f.folder.join(&file)));
        let mut known = known_at(
            &deck,
            model.as_ref().zip(models.map(|f| f.known)),
            text.as_ref().zip(texts.map(|f| f.known)),
            local.map(|l| (l, name.as_str())),
        );
        for entry in painting {
            let Admission::Slide { slide, units } = &entry.admission else {
                continue;
            };
            let number = slide
                .strip_prefix(&name)
                .and_then(|n| n.strip_prefix('/')?.parse().ok());
            for unit in number.iter().flat_map(|_| units) {
                let at = (number.unwrap_or(0), unit.clone());
                known.entry(at).or_default().insert(entry.decision.clone());
            }
        }
        let restated = restated(&deck, painting);
        summary
            .decks
            .insert(name, compare_slides(&python, &rust, &known, painting, &restated));
    }
    summary
}
