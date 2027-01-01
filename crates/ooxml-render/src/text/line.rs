//! Owns: one laid-out line as text spans (ooxml-common's `textbody._render_line` and what
//! it calls): a run's spans split by script with their faces and styles, chunks started at
//! tab stops and at a change to a face that may not draw the run, italic runs in a face
//! with no italic sheared out of the flow, hyperlinks, and the line's advance kept on
//! whichever span comes first; a justified line's text after its last tab spread by SVG's
//! `word-spacing` and `letter-spacing` as the layout says ([`Spread`]); a span in a face the
//! drawing lacks drawn with each glyph at the layout's advance where the rules ask
//! ([`GlyphPositions`]), and a slide's text always ([`super::eighths`]); a line's highlights; a
//! character the run's face lacks drawn in the face the layout measured it in, where the layout put it ([`by_face`]); a run's symbols as
//! [`super::symbols`] draws them.
//!
//! Must not: decide where a line breaks, where it stands or how tall it is (the layout,
//! `ooxml_drawingml::layout`, does).

use super::eighths;
use super::symbols::{self, mapped_symbol_face, symbol_pieces, symbol_properties, Cell};
use crate::context::Painter;
use crate::rules::{GlyphPositions, SyntheticBold};
use crate::units::emu_to_px;
use ooxml_drawingml::drawable::{Colour, RunProperties};
use ooxml_drawingml::layout::justify::is_space;
use ooxml_drawingml::layout::line_box::split;
use ooxml_drawingml::layout::metrics::{faces, setting, size_or};
use ooxml_drawingml::layout::{Dy, Spread};
use ooxml_drawingml::text::TabStop;
use ooxml_drawingml::units::PX_PER_PT;
use ooxml_fonts::invisible::NO_BREAK_HYPHEN;
use ooxml_fonts::symbols::{translate, FALLBACK_FAMILIES};
use ooxml_fonts::{bold_line_pt, fallback_cluster, font_family_value, CutName, FallbackScript};
use ooxml_scene::factor;
use ooxml_scene::markup::{Attr, Element, Op, Sep, Tag, Value};
use ooxml_text::script::{clusters, is_cjk, kept_joined};
use ooxml_text::{kerning_on_line, letters, widths_on_line, DrawingMeasure, Faces, Setting};

/// The shear PowerPoint gives an italic it has to fake, `dx/dy`.
const SYNTHETIC_OBLIQUE_SHEAR: f64 = 0.33984;
/// The miter limit of the line round letters thickened for bold (PowerPoint's; SVG's own is 4).
const BOLD_LINE_MITER_LIMIT: f64 = 10.0;

/// A line's advance as an attribute: `0` on the first line, else two decimals.
pub fn dy_attr(dy: Dy) -> Attr {
    let value = match dy {
        Dy::Zero => Value::Word("0".into()),
        Dy::Step(v) => Value::Fixed2(v),
    };
    Attr { name: "dy", value }
}

/// A run's text on a line, with the run's properties.
#[derive(Debug, Clone)]
pub struct Segment<'a> {
    /// The text.
    pub text: String,
    /// The run's properties.
    pub properties: &'a RunProperties,
}

impl Segment<'_> {
    /// How it is set where a run that states no size has `default` points, each times `scale`.
    fn setting(&self, default: f64, scale: f64) -> Setting<'_> {
        setting(self.properties, size_or(self.properties, default) * scale)
    }
}

/// `x`, the advance where it is owed, and `text-anchor`: a span that starts a chunk.
pub fn leading(x: f64, dy: Option<Dy>, anchor: &str) -> Vec<Attr> {
    let mut out = vec![Attr {
        name: "x",
        value: Value::Num(x),
    }];
    out.extend(dy.map(dy_attr));
    out.push(Attr {
        name: "text-anchor",
        value: Value::Word(anchor.to_owned()),
    });
    out
}

fn tspan(prefix: Vec<Attr>, styles: &[Attr], text: &str) -> Element {
    let mut e = Element::open(Tag::Tspan);
    e.attrs = prefix;
    e.attrs.extend(styles.iter().cloned());
    e.push_text(text);
    e
}

/// What a run must share with the run before it to stay in its chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Key {
    /// Nothing open yet.
    Nothing,
    /// Plain Latin text, whatever its face.
    Latin,
    /// A face (perhaps none).
    Face(Option<String>),
}

fn plain_latin(ch: char) -> bool {
    let c = u32::from(ch);
    c < 0x0370 || (0x1E00..=0x1EFF).contains(&c) || (0x2000..=0x206F).contains(&c) || (0x20A0..=0x20CF).contains(&c)
}

fn chunk_key(family: Option<&String>, text: &str) -> Key {
    if text.chars().all(plain_latin) {
        Key::Latin
    } else {
        Key::Face(family.cloned())
    }
}

/// One span of a run: its face stack, styles, text, whether it is sheared, what a justified
/// line's spread adds to its advance (its own spacing is in its width), and, where it is drawn
/// at the layout's advances, where each character stands.
pub(super) struct Span {
    family: Option<String>,
    pub(super) styles: Vec<Attr>,
    pub(super) text: String,
    oblique: bool,
    pub(super) extra: f64,
    /// Its whole advance, where it is known already ([`eighths::flow`]).
    pub(super) advance: Option<f64>,
    /// Its `letter-spacing`, px.
    pub(super) letter: f64,
    /// Whether that makes it end where the layout has it end: it starts there too.
    pub(super) stretched: bool,
    places: Places,
}

/// Where a span's characters stand.
enum Places {
    /// Where the face it is drawn in puts them.
    Flowing,
    /// Symbols another face draws than the one they were measured in ([`symbols`]), not placed yet.
    Symbols,
    /// Each at an offset from the span's start.
    Offsets(Vec<f64>),
    /// Each symbol on the advance the layout gave it.
    Cells(Vec<Cell>),
}

impl Span {
    /// Another span of its run, `text`, set alike.
    pub(super) fn with_text(&self, text: String) -> Span {
        Span {
            family: self.family.clone(),
            styles: self.styles.clone(),
            text,
            places: Places::Flowing,
            ..*self
        }
    }

    /// Its advance made `by` px wider: what follows it starts there.
    pub(super) fn widen(&mut self, by: f64) {
        match &mut self.advance {
            Some(advance) => *advance += by,
            None => self.extra += by,
        }
    }

    /// Whether it stands where the layout put it: its characters one by one, or its ends. Its
    /// line is then drawn from its left edge.
    fn placed(&self) -> bool {
        self.stretched || matches!(self.places, Places::Offsets(_) | Places::Cells(_))
    }
}

/// A spacing written to ten significant digits, not the drawing's three decimals: each
/// character adds the value again, and a line's glyphs stand where the layout put them only if
/// the rounding does not add up along it.
fn exact(name: &'static str, value: f64) -> Option<Attr> {
    (value != 0.0).then(|| Attr {
        name,
        value: Value::Word(factor(value)),
    })
}

/// `letter-spacing`, px; none for 0.
pub(super) fn letter_spacing(value: f64) -> Option<Attr> {
    exact("letter-spacing", value)
}

/// `spans` given their run's `spacing` between letters and what the line's `spread` adds to it
/// and to the spaces, and the advance the spread adds.
fn space_spans(spans: &mut [Span], spacing: f64, spread: Option<Spread>) {
    let (space, letter) = spread.map_or((0.0, 0.0), |s| (s.space, s.letter));
    for span in spans {
        span.styles.extend(exact("word-spacing", space));
        span.letter = spacing + letter;
        span.styles.extend(letter_spacing(span.letter));
        span.extra = spread.map_or(0.0, |s| s.extra(&span.text));
    }
}

/// The last of `spans` cut before its last letter where a decoration is drawn under it and the
/// line's `spread` widens its gaps: the last letter, at the line's end, has none after it, and
/// a viewer would draw the line on under it. A letter that joins the one before is not cut off
/// (it is drawn without a gap).
fn end_decoration(spans: &mut Vec<Span>, p: &RunProperties, spacing: f64, spread: Spread) {
    let ends_joined = |s: &Span| s.text.chars().next_back().is_some_and(kept_joined);
    let uncut = |s: &Span| ends_joined(s) || matches!(s.places, Places::Symbols);
    if spread.letter == 0.0 || !(p.underline || p.strikethrough) || spans.last().is_none_or(uncut) {
        return;
    }
    let Some(mut span) = spans.pop() else { return };
    let at = letters(&span.text)
        .last()
        .map_or(0, |last| span.text.len() - last.len());
    let text = span.text.split_off(at);
    let mut last = span.with_text(text);
    last.styles.retain(|a| a.name != "letter-spacing");
    last.styles.extend(letter_spacing(spacing));
    (last.extra, last.letter) = (0.0, spacing);
    span.extra = spread.extra(&span.text);
    if !span.text.is_empty() {
        spans.push(span);
    }
    spans.push(last);
}

/// Whether the drawing spaces `segment`'s letters: some are of a script whose letters it does
/// not keep joined.
fn drawn_spaced(segment: &Segment<'_>) -> bool {
    segment.properties.spacing != 0.0
        && !segment.text.is_empty()
        && !segment.text.chars().all(|c| c == ' ' || kept_joined(c))
}

/// Each segment's text after the line's last tab: what a spread widens.
fn spread_parts<'s>(segments: &'s [Segment<'_>]) -> Vec<&'s str> {
    let mut out = vec![""; segments.len()];
    for (i, s) in segments.iter().enumerate().rev() {
        if let Some(k) = s.text.rfind('\t') {
            if let Some(part) = out.get_mut(i) {
                *part = s.text.get(k + 1..).unwrap_or("");
            }
            break;
        }
        if let Some(part) = out.get_mut(i) {
            *part = &s.text;
        }
    }
    out
}

fn needs_script_split(p: &RunProperties) -> bool {
    matches!((&p.font_family, &p.font_family_ea), (Some(a), Some(b)) if a != b)
}

fn split_by_script(text: &str) -> Vec<(String, bool)> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut kind: Option<bool> = None;
    for ch in text.chars() {
        let ea = is_cjk(ch);
        if kind.is_some_and(|k| k != ea) {
            parts.push((std::mem::take(&mut current), kind.unwrap_or(false)));
        }
        kind = Some(ea);
        current.push(ch);
    }
    if let (false, Some(k)) = (current.is_empty(), kind) {
        parts.push((current, k));
    }
    parts
}

fn slants_italic(family: Option<&str>) -> bool {
    family
        .and_then(ooxml_fonts::substitutes::substitution_for)
        .is_some_and(|row| !row.has_italic_cut)
}

fn underline_style(style: Option<&str>) -> Option<&'static str> {
    Some(match style? {
        "dbl" | "wavyDbl" => "double",
        "wavy" | "wavyHeavy" => "wavy",
        "dotted" | "dottedHeavy" | "dotDash" | "dotDashHeavy" | "dotDotDash" | "dotDotDashHeavy" => "dotted",
        "dash" | "dashHeavy" | "dashLong" | "dashLongHeavy" => "dashed",
        _ => return None,
    })
}

pub(super) fn word(name: &'static str, value: &str) -> Attr {
    Attr {
        name,
        value: Value::Word(value.to_owned()),
    }
}

pub(super) fn num(name: &'static str, value: f64) -> Attr {
    Attr {
        name,
        value: Value::Num(value),
    }
}

pub(super) fn colour_attrs(out: &mut Vec<Attr>, name: &'static str, opacity: &'static str, c: &Colour) {
    out.push(word(name, &c.hex));
    if c.alpha < 1.0 {
        out.push(num(opacity, c.alpha));
    }
}

/// A run's style attributes: size, faces, weight, slant, colour, decoration, baseline and
/// outline; `thickened`: bold drawn as a line round the letters ([`bold_line_pt`]).
fn style_attrs(
    p: &RunProperties,
    scale: f64,
    (family, cut): (Option<String>, Option<CutName>),
    default: f64,
    thickened: bool,
    painter: &Painter<'_>,
) -> Vec<Attr> {
    let mut styles = Vec::new();
    let size = p.set_size(size_or(p, default));
    if size != 0.0 {
        let mut drawn = size * scale;
        if let Some(grid) = painter.rules.text_size_grid {
            let grid = f64::from(grid);
            drawn = (drawn * grid / 72.0).round_ties_even().max(1.0) * 72.0 / grid;
        }
        styles.push(num("font-size", drawn * PX_PER_PT));
    }
    if let Some(family) = family {
        styles.push(Attr {
            name: "font-family",
            value: Value::Text(family),
        });
    }
    let weight = cut.map_or(if p.bold && !thickened { 700 } else { 400 }, |c| c.weight);
    styles.extend(weight_attr(weight));
    if let Some(stretch) = cut.map(|c| c.stretch).filter(|s| *s != "normal") {
        styles.push(word("font-stretch", stretch));
    }
    if p.italic || cut.is_some_and(|c| c.italic) {
        styles.push(word("font-style", "italic"));
    }
    if let Some(c) = &p.colour {
        colour_attrs(&mut styles, "fill", "fill-opacity", c);
    }
    let line = if thickened {
        bold_line_pt(size * scale) * PX_PER_PT
    } else {
        0.0
    };
    if thickened && p.outline.is_none() {
        styles.push(word("stroke", p.colour.as_ref().map_or("#000000", |c| c.hex.as_str())));
        styles.push(num("stroke-width", line));
        styles.push(num("stroke-miterlimit", BOLD_LINE_MITER_LIMIT));
        if let Some(c) = p.colour.as_ref().filter(|c| c.alpha < 1.0) {
            styles.push(num("stroke-opacity", c.alpha));
        }
    }
    // letters with no fill keep the outline they state
    let rise = rise(p, default, scale);
    decorations(p, rise, if p.colour.is_some() { line } else { 0.0 }, &mut styles);
    styles
}

/// A CSS weight as an attribute; none for the regular.
pub(super) fn weight_attr(weight: u16) -> Option<Attr> {
    match weight {
        400 => None,
        700 => Some(word("font-weight", "bold")),
        other => Some(word("font-weight", &other.to_string())),
    }
}

/// How far a run's letters stand above its line's baseline, px: superscript, below for subscript.
fn rise(p: &RunProperties, default: f64, scale: f64) -> f64 {
    p.raised()
        .map_or(0.0, |share| share * size_or(p, default) * scale * PX_PER_PT)
}

/// The decoration, the letters' `rise` above the baseline and the outline, `wider` px wider than
/// stated: a thickened letter's outer edge.
fn decorations(p: &RunProperties, rise: f64, wider: f64, styles: &mut Vec<Attr>) {
    let mut lines = Vec::new();
    if p.underline {
        lines.push("underline");
    }
    if p.strikethrough {
        lines.push("line-through");
    }
    if !lines.is_empty() {
        styles.push(word("text-decoration", &lines.join(" ")));
    }
    if let (true, Some(style)) = (p.underline, underline_style(p.underline_style.as_deref())) {
        styles.push(word("text-decoration-style", style));
    }
    // a number, user units: `super` and `sub` are the face's own shifts
    if rise != 0.0 {
        styles.push(num("baseline-shift", rise));
    }
    if let Some(o) = &p.outline {
        styles.push(word("stroke", &o.colour.hex));
        styles.push(num("stroke-width", emu_to_px(o.width) + wider));
        if o.colour.alpha < 1.0 {
            styles.push(num("stroke-opacity", o.colour.alpha));
        }
        styles.push(word("paint-order", "stroke"));
    }
}

/// The text a span's width is measured from: its own, except a symbol face drawn as
/// Unicode, whose one span is laid out at the face's advances for the codes it was
/// written in.
fn measured<'a>(segment: &'a Segment<'_>, text: &'a str, painter: &Painter<'_>) -> &'a str {
    if mapped_symbol_face(segment.properties.font_family.as_deref(), painter).is_some() {
        &segment.text
    } else {
        text
    }
}

/// Whether a line holding `ch` is ordered from right to left somewhere: its letters are placed
/// by the viewer, so it is not cut into chunks.
pub(super) fn right_to_left(ch: char) -> bool {
    matches!(u32::from(ch), 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
}

/// What letters of a text have in common: the face they are measured in where the run's own
/// lacks them ([`DrawingMeasure::fallback_face`]), and whether they are symbols another face
/// draws ([`symbols::stand_in`]).
pub(super) type Drawn = (Option<&'static str>, bool);

/// `text`, set in `faces`, cut where the face its letters are measured in, or drawn by, changes;
/// East Asian text is left whole, its run names the face it falls back to
/// (`ooxml_slides_render::lower::faces`).
pub(super) fn by_face(text: &str, faces: Faces<'_>, painter: &Painter<'_>) -> Vec<(Drawn, String)> {
    let mut out: Vec<(Drawn, String)> = Vec::new();
    for letter in letters(text) {
        let cluster = clusters(letter).next().unwrap_or_default();
        let script = fallback_cluster(cluster);
        let face = match script {
            Some(FallbackScript::Han | FallbackScript::Hangul) => None,
            _ => painter.measurer.fallback_face(cluster, faces),
        };
        let drawn = (face, symbols::stand_in(script, face, faces.latin, painter));
        match out.last_mut() {
            Some((last, piece)) if *last == drawn => piece.push_str(letter),
            _ => out.push((drawn, letter.to_owned())),
        }
    }
    out
}

/// A piece of a run: the names it falls back through, its text, and whether it is symbols another
/// face draws than the one they were measured in.
type Piece<'a> = (Vec<Option<&'a str>>, String, bool);

/// The pieces of `text` by the face that draws them ([`by_face`]), each with the names it falls
/// back through: the face it is measured in ahead of `chain`.
fn pieces_by_face<'a>(
    chain: Vec<Option<&'a str>>,
    text: String,
    p: &RunProperties,
    painter: &Painter<'_>,
) -> Vec<Piece<'a>> {
    if text.chars().all(plain_latin) {
        return vec![(chain, text, false)];
    }
    by_face(&text, faces(p), painter)
        .into_iter()
        .map(|((face, stand_in), piece)| {
            let own = chain.iter().copied();
            (face.map(Some).into_iter().chain(own).collect(), piece, stand_in)
        })
        .collect()
}

/// `text` as it is drawn: PowerPoint draws the face's own hyphen for a no-break one, as it is measured
/// (decision no-room-characters-2026-12-29).
fn as_drawn(text: &str, painter: &Painter<'_>) -> String {
    match painter.rules.glyph_fallback {
        Some(_) => text.replace(NO_BREAK_HYPHEN, "-"),
        None => text.to_owned(),
    }
}

/// `segment`'s spans; `whole`: its line is not cut where a face lacks a character
/// ([`right_to_left`]).
fn spans(segment: &Segment<'_>, scale: f64, painter: &Painter<'_>, default: f64, whole: bool) -> Vec<Span> {
    let p = segment.properties;
    let jpan = painter.jpan_fallback_font.as_deref();
    let stood_for = mapped_symbol_face(p.font_family.as_deref(), painter).is_some();
    let chains: Vec<(Option<Vec<Option<&str>>>, String)> =
        if let Some(face) = mapped_symbol_face(p.font_family.as_deref(), painter) {
            // A symbol face the drawing has no copy of: the characters it stands for, in faces
            // that have them (the layout measured the face's own advances).
            let fallbacks = FALLBACK_FAMILIES.iter().map(|f| Some(*f)).collect();
            vec![(Some(fallbacks), translate(face, &segment.text).0)]
        } else if needs_script_split(p) {
            split_by_script(&as_drawn(&segment.text, painter))
                .into_iter()
                .map(|(text, ea)| {
                    let mut chain = if ea {
                        vec![p.font_family_ea.as_deref(), jpan, p.font_family.as_deref()]
                    } else {
                        vec![p.font_family.as_deref(), p.font_family_ea.as_deref()]
                    };
                    chain.push(p.font_family_cs.as_deref());
                    (Some(chain), text)
                })
                .collect()
        } else {
            vec![(None, as_drawn(&segment.text, painter))]
        };
    let own = [
        p.font_family.as_deref(),
        p.font_family_ea.as_deref(),
        p.font_family_cs.as_deref(),
    ];
    chains
        .into_iter()
        .map(|(fonts, text)| (fonts.unwrap_or_else(|| own.to_vec()), text))
        .flat_map(|(chain, text)| {
            if stood_for || whole {
                vec![(chain, text, stood_for && !whole)]
            } else {
                pieces_by_face(chain, text, p, painter)
            }
        })
        .map(|(chain, text, stand_in)| {
            let names: Vec<&str> = chain.iter().flatten().copied().collect();
            let family = if stood_for {
                font_family_value(&names, &painter.font_mapping)
            } else {
                painter.font_family(&names)
            };
            let first = names.iter().copied().find(|n| !n.is_empty() && !n.starts_with('+'));
            let cut = painter.cut(first.filter(|_| !stood_for), p.bold, p.italic);
            // the faces that stand for a symbol face are thickened as the face is
            let thickened = painter.rules.synthetic_bold == SyntheticBold::Stroke
                && p.bold
                && (stood_for || cut.is_some_and(|c| c.thickened));
            let mut styles = style_attrs(p, scale, (family.clone(), cut), default, thickened, painter);
            let drawn = chain
                .iter()
                .flatten()
                .copied()
                .find(|n| ooxml_fonts::substitutes::substitution_for(n).is_some());
            let oblique = p.italic && (slants_italic(drawn) || cut.is_some_and(|c| c.slanted));
            if oblique {
                if let Some(at) = styles.iter().skip(1).position(|a| a.name == "font-style") {
                    styles.remove(at + 1);
                }
            }
            styles.extend(super::ligatures::kept(&text, &painter.rules));
            Span {
                family,
                styles,
                text,
                oblique,
                extra: 0.0,
                advance: None,
                letter: 0.0,
                stretched: false,
                places: if stand_in { Places::Symbols } else { Places::Flowing },
            }
        })
        .collect()
}

/// Whether `family`'s text is drawn at the layout's advances: in a face with others than those
/// it was laid out with ([`ooxml_fonts::NamedFace::apart`]).
pub(super) fn drawn_apart(family: &str, painter: &Painter<'_>) -> bool {
    painter.faces.as_ref().is_some_and(|faces| faces.face(family).apart)
}

/// Whether `span` of `segment` is drawn at the layout's advances ([`GlyphPositions`]).
fn positioned(segment: &Segment<'_>, span: &Span, painter: &Painter<'_>) -> bool {
    let p = segment.properties;
    painter.rules.glyph_positions == GlyphPositions::AbsentFaces
        && !p.underline
        && !p.strikethrough
        && !span.text.is_empty()
        && span.text.chars().all(plain_latin)
        && clusters(&span.text).all(|c| c.chars().nth(1).is_none())
        && mapped_symbol_face(p.font_family.as_deref(), painter).is_none()
        && p.font_family.as_deref().is_some_and(|f| drawn_apart(f, painter))
}

/// Whether `span` of `segment` is drawn letter by letter because its spacing takes a letter's
/// whole advance: the layout stops at none, where a viewer draws the letters after it further
/// back (or leaves it out).
fn stopped(segment: &Segment<'_>, span: &Span, line: &LineContext<'_>, painter: &Painter<'_>) -> bool {
    let p = segment.properties;
    p.spacing < 0.0
        && span.text.chars().all(plain_latin)
        && clusters(&span.text).all(|c| c.chars().nth(1).is_none())
        && setting(p, size_or(p, line.default_size) * line.scale).swallows(&span.text, painter.measurer)
}

/// The offset of each of `pieces`, a run's text cut into its characters, from the start of the
/// text, px, as the layout measured the run set as `set` says: the advances before it, the
/// kerning up to it (summed in the measure's order), and what `spread` adds after each piece
/// before it.
pub(super) fn offsets<'t>(
    pieces: impl Iterator<Item = &'t str>,
    set: &Setting<'_>,
    spread: Option<Spread>,
    measure: &dyn DrawingMeasure,
) -> Vec<f64> {
    let (mut total, mut added) = (0.0, 0.0);
    let mut previous: Option<&str> = None;
    let mut out = Vec::new();
    for piece in pieces {
        if let Some(previous) = previous {
            total += set.kern(previous, piece, measure);
        }
        out.push(total + added);
        total += set.width(piece, measure);
        if let Some(spread) = spread {
            added += spread.letter + if piece.chars().all(is_space) { spread.space } else { 0.0 };
        }
        previous = Some(piece);
    }
    out
}

/// `span` drawn at the layout's advances where the rules ask, and its symbols where another face
/// draws them: each character's place, its spread's `word-spacing` and `letter-spacing` dropped
/// (the places carry them); any other as [`eighths::flow`] has it flow; `after`: the kerning to the
/// text after it.
fn position(
    segment: &Segment<'_>,
    mut span: Span,
    line: &LineContext<'_>,
    after: f64,
    (spread, whole): (Option<Spread>, bool),
    painter: &Painter<'_>,
) -> Vec<Span> {
    let p = segment.properties;
    let set = segment.setting(line.default_size, line.scale);
    span.places = if matches!(span.places, Places::Symbols) {
        let face = mapped_symbol_face(p.font_family.as_deref(), painter);
        let text = measured(segment, &span.text, painter);
        Places::Cells(symbols::cells(text, &set, spread, painter.measurer, face))
    } else if positioned(segment, &span, painter) || stopped(segment, &span, line, painter) {
        Places::Offsets(offsets(clusters(&span.text), &set, spread, painter.measurer))
    } else {
        return eighths::flow(p, span, &set, after, (spread, whole), painter);
    };
    span.widen(after);
    span.styles
        .retain(|a| a.name != "word-spacing" && a.name != "letter-spacing");
    vec![span]
}

/// A positioned span's attributes: an `x` for each character from `left`, the advance where
/// it is owed, `text-anchor` `start`.
fn placed(left: f64, offsets: &[f64], dy: Option<Dy>) -> Vec<Attr> {
    let mut out = vec![Attr {
        name: "x",
        value: Value::Nums(offsets.iter().map(|o| left + o).collect()),
    }];
    out.extend(dy.map(dy_attr));
    out.push(word("text-anchor", "start"));
    out
}

fn link(content: Vec<Element>, p: &RunProperties, painter: &Painter<'_>, even_empty: bool) -> Vec<Element> {
    match (&p.hyperlink, painter.hyperlinks) {
        (Some(h), true) if even_empty || !content.is_empty() => {
            vec![Element::open(Tag::A)
                .with("href", Value::Text(h.url.clone()))
                .holding(content)]
        }
        _ => content,
    }
}

/// The width of `text` in a segment's run, px, its spacing included.
pub fn text_width(text: &str, p: &RunProperties, default: f64, scale: f64, painter: &Painter<'_>) -> f64 {
    setting(p, size_or(p, default) * scale).width(text, painter.measurer)
}

/// The stop a tab at `x` advances to and how the text after it stands: the line's next stated
/// stop, or its hang's stop where that comes first, else the default grid's.
fn next_tab(x: f64, line: &LineContext<'_>, hang: Option<f64>) -> (f64, &'static str) {
    let (origin, default_size) = (line.origin, line.default_tab);
    let hang = hang.filter(|h| *h > x + 0.01);
    for stop in line.stops {
        let position = origin + emu_to_px(stop.position);
        if position > x + 0.01 {
            if let Some(h) = hang.filter(|h| *h < position) {
                return (h, "start");
            }
            let anchor = match stop.align.as_str() {
                "ctr" => "middle",
                "r" | "dec" => "end",
                _ => "start",
            };
            return (position, anchor);
        }
    }
    if let Some(h) = hang {
        return (h, "start");
    }
    let grid = emu_to_px(default_size);
    let step = if grid == 0.0 { 1.0 } else { grid };
    let steps = ((x - origin) / step).trunc() + 1.0;
    (origin + steps * step, "start")
}

fn chunk_end(start: f64, width: f64, anchor: &str) -> f64 {
    match anchor {
        "end" => start,
        "middle" => start + width / 2.0,
        _ => start + width,
    }
}

/// A sheared italic run, drawn as its own `text` after the body's.
#[derive(Debug, Clone)]
pub struct Oblique {
    x: f64,
    /// Each character's x where it is drawn at the layout's advances.
    positions: Option<Vec<f64>>,
    baseline: f64,
    spans: Vec<Element>,
}

impl Oblique {
    /// The run as an element, the body's first baseline at `y_start`.
    pub fn element(&self, y_start: f64) -> Element {
        let y = y_start + self.baseline;
        let shear = -SYNTHETIC_OBLIQUE_SHEAR.atan().to_degrees();
        let x = match &self.positions {
            Some(positions) => Value::Nums(positions.clone()),
            None => Value::Num(self.x),
        };
        let mut text = Element::open(Tag::Text)
            .with("x", x)
            .num("y", y)
            .with(
                "transform",
                Value::Transform(vec![
                    Op::Translate(self.x, y, Sep::Comma),
                    Op::SkewX(shear),
                    Op::Translate(-self.x, -y, Sep::Comma),
                ]),
            )
            .word("xml:space", "preserve");
        for span in &self.spans {
            text.push(span.clone());
        }
        text
    }
}

/// `span` of `segment`, which starts at `x`, sheared about its own baseline.
fn oblique(segment: &Segment<'_>, span: &Span, x: f64, line: &LineContext<'_>) -> Oblique {
    let styles = span.styles.iter().filter(|a| a.name != "baseline-shift");
    let styles: Vec<Attr> = styles.cloned().collect();
    let (positions, spans) = match &span.places {
        Places::Cells(cells) => (None, symbols::tspans(cells, x, None, &styles)),
        Places::Offsets(offsets) => (Some(offsets), vec![tspan(Vec::new(), &styles, &span.text)]),
        _ => (None, vec![tspan(Vec::new(), &styles, &span.text)]),
    };
    Oblique {
        x,
        positions: positions.map(|o| o.iter().map(|o| x + o).collect()),
        baseline: line.baseline - rise(segment.properties, line.default_size, line.scale),
        spans,
    }
}

/// What a line is drawn with beyond its segments.
pub struct LineContext<'a> {
    /// The line's anchor point.
    pub x: f64,
    /// `start`, `middle` or `end`.
    pub anchor: &'static str,
    /// The left inset tab stops are measured from.
    pub origin: f64,
    /// The paragraph's tab stops.
    pub stops: &'a [TabStop],
    /// `a:bodyPr@defTabSz`, EMU.
    pub default_tab: f64,
    /// The stop a tab reaches before the default grid's ([`ooxml_drawingml::layout::LaidLine::tab_hang`]).
    pub tab_hang: Option<f64>,
    /// The body's default size, points.
    pub default_size: f64,
    /// The font scale.
    pub scale: f64,
    /// The line's baseline below the body's first.
    pub baseline: f64,
    /// How its text after its last tab is spread (a justified line).
    pub spread: Option<Spread>,
}

/// One line's spans, starting a chunk at every tab and at a change of face.
pub fn render_line(
    segments: &[Segment<'_>],
    dy: Option<Dy>,
    line: &LineContext<'_>,
    painter: &Painter<'_>,
    obliques: &mut Vec<Oblique>,
) -> Vec<Element> {
    let symbols: Vec<Option<RunProperties>> = segments.iter().map(|s| symbol_properties(s.properties)).collect();
    let mut pieces: Vec<Option<Segment<'_>>> = Vec::new();
    for (s, symbol) in segments.iter().zip(&symbols) {
        if s.text.is_empty() {
            pieces.push(Some(s.clone()));
            continue;
        }
        for (i, part) in s.text.split('\t').enumerate() {
            if i > 0 {
                pieces.push(None);
            }
            symbol_pieces(part, s.properties, symbol.as_ref(), &mut pieces);
        }
    }
    let honour_tabs = line.anchor == "start" && pieces.iter().any(Option::is_none);
    let last_tab = pieces.iter().rposition(Option::is_none);
    let end = pieces.len().saturating_sub(1);
    let whole = segments.iter().any(|s| s.text.chars().any(right_to_left));
    // the kerning over the edge that follows each piece; none over a tab, a piece of its own here
    let kerning: Vec<f64> = pieces
        .split_inclusive(Option::is_none)
        .flat_map(|part| {
            let texts = part.iter().flatten();
            let set = texts.map(|s| (s.setting(line.default_size, line.scale), s.text.as_str()));
            let mut kerning = kerning_on_line(set, painter.measurer);
            kerning.resize(part.len(), 0.0);
            kerning
        })
        .collect();
    let planned: Vec<Option<(Segment<'_>, Vec<Span>)>> = pieces
        .into_iter()
        .zip(kerning)
        .enumerate()
        .map(|(k, (p, kern))| {
            p.map(|s| {
                let mut sp = spans(&s, line.scale, painter, line.default_size, whole);
                let spread = line.spread.filter(|_| last_tab.is_none_or(|t| k > t));
                let spacing = s.properties.letter_spacing();
                space_spans(&mut sp, spacing, spread);
                if let Some(spread) = spread.filter(|_| k == end) {
                    end_decoration(&mut sp, s.properties, spacing, spread);
                }
                let last = sp.len().saturating_sub(1);
                let place = |(i, span)| {
                    let after = if i == last { kern } else { 0.0 };
                    position(&s, span, line, after, (spread, whole), painter)
                };
                let sp = sp.into_iter().enumerate().flat_map(place).collect();
                (s, sp)
            })
        })
        .collect();
    let all = || {
        planned
            .iter()
            .flatten()
            .flat_map(|(s, sp)| sp.iter().map(move |x| (s, x)))
    };
    let mut keys: Vec<Key> = Vec::new();
    for (_, span) in all() {
        let key = chunk_key(span.family.as_ref(), &span.text);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let any_oblique = all().any(|(_, s)| s.oblique);
    let any_positioned = all().any(|(_, s)| s.placed());
    // Viewers part on whether a centred or right-aligned line's last letter keeps its spacing
    // (browsers count it, resvg does not): a spaced one starts at its left edge.
    let spaced = line.anchor != "start" && planned.iter().flatten().any(|(s, _)| drawn_spaced(s));
    if keys.len() <= 1 && !honour_tabs && !any_oblique && !any_positioned && !spaced {
        return flowing(&planned, dy, line, painter);
    }
    let left = if honour_tabs {
        line.x
    } else {
        let total: f64 = all().map(|(s, span)| span_width(s, span, line, painter)).sum();
        match line.anchor {
            "middle" => line.x - total / 2.0,
            "end" => line.x - total,
            _ => line.x,
        }
    };
    chunked(&planned, dy, left, line, painter, obliques)
}

/// A span's advance as the layout measured it, its spread's included.
fn span_width(segment: &Segment<'_>, span: &Span, line: &LineContext<'_>, painter: &Painter<'_>) -> f64 {
    if let Some(advance) = span.advance {
        return advance;
    }
    text_width(
        measured(segment, &span.text, painter),
        segment.properties,
        line.default_size,
        line.scale,
        painter,
    ) + span.extra
}

/// The advance of the chunk that starts at `planned[from]`: up to the next tab.
fn chunk_advance(
    planned: &[Option<(Segment<'_>, Vec<Span>)>],
    from: usize,
    line: &LineContext<'_>,
    painter: &Painter<'_>,
) -> f64 {
    planned
        .get(from..)
        .unwrap_or_default()
        .iter()
        .map_while(Option::as_ref)
        .flat_map(|(s, spans)| spans.iter().map(move |span| (s, span)))
        .map(|(s, span)| span_width(s, span, line, painter))
        .sum()
}

fn flowing(
    planned: &[Option<(Segment<'_>, Vec<Span>)>],
    dy: Option<Dy>,
    line: &LineContext<'_>,
    painter: &Painter<'_>,
) -> Vec<Element> {
    let mut out = Vec::new();
    let mut first = true;
    for (segment, spans) in planned.iter().flatten() {
        let content: Vec<Element> = spans
            .iter()
            .enumerate()
            .map(|(i, span)| {
                let prefix = if first && i == 0 {
                    leading(line.x, dy, line.anchor)
                } else {
                    Vec::new()
                };
                tspan(prefix, &span.styles, &span.text)
            })
            .collect();
        let linked = link(content, segment.properties, painter, true);
        first = first && linked.is_empty();
        out.extend(linked);
    }
    out
}

fn chunked(
    planned: &[Option<(Segment<'_>, Vec<Span>)>],
    dy: Option<Dy>,
    left: f64,
    line: &LineContext<'_>,
    painter: &Painter<'_>,
    obliques: &mut Vec<Oblique>,
) -> Vec<Element> {
    let mut out = Vec::new();
    let (mut cursor, mut chunk_start, mut chunk_width) = (left, left, 0.0);
    let mut chunk_anchor = "start";
    let mut previous = Key::Nothing;
    let mut pending: Option<(f64, &str)> = Some((left, "start"));
    let mut advance = dy;
    // a line with a span drawn at the layout's advances, or spaced, starts every chunk at its
    // left edge, from the layout's widths: a centred or right tab's chunk too
    let positioned = planned
        .iter()
        .flatten()
        .any(|(segment, spans)| drawn_spaced(segment) || spans.iter().any(Span::placed));
    for (k, entry) in planned.iter().enumerate() {
        let Some((segment, spans)) = entry else {
            cursor = chunk_end(chunk_start, chunk_width, chunk_anchor);
            let (mut stop, mut anchor) = next_tab(cursor, line, line.tab_hang);
            if positioned && anchor != "start" {
                let width = chunk_advance(planned, k + 1, line, painter);
                stop -= if anchor == "end" { width } else { width / 2.0 };
                anchor = "start";
            }
            chunk_anchor = anchor;
            pending = Some((stop, anchor));
            cursor = stop;
            chunk_start = stop;
            chunk_width = 0.0;
            previous = Key::Nothing;
            continue;
        };
        let mut content = Vec::new();
        for span in spans {
            let width = span_width(segment, span, line, painter);
            let sheared = span.oblique && chunk_anchor == "start";
            if sheared {
                obliques.push(oblique(segment, span, cursor, line));
            } else if let Places::Cells(cells) = &span.places {
                content.extend(symbols::tspans(cells, cursor, advance.take(), &span.styles));
            }
            if sheared || matches!(span.places, Places::Cells(_)) {
                // what follows starts a chunk of its own
                pending = None;
                previous = Key::Nothing;
                cursor += width;
                chunk_width += width;
                continue;
            }
            let key = chunk_key(span.family.as_ref(), &span.text);
            let prefix = if let (Places::Offsets(offsets), "start") = (&span.places, chunk_anchor) {
                // its own x for each glyph, and for the span after it
                pending = None;
                previous = Key::Nothing;
                placed(cursor, offsets, advance.take())
            } else if let Some((x, anchor)) = pending.take() {
                previous = key;
                leading(x, advance.take(), anchor)
            } else if key != previous || (span.stretched && chunk_anchor == "start") {
                previous = key;
                if chunk_anchor == "start" {
                    leading(cursor, advance.take(), "start")
                } else {
                    advance.take().map(dy_attr).into_iter().collect()
                }
            } else {
                advance.take().map(dy_attr).into_iter().collect()
            };
            content.push(tspan(prefix, &span.styles, &span.text));
            cursor += width;
            chunk_width += width;
        }
        out.extend(link(content, segment.properties, painter, false));
    }
    if let Some(dy) = advance {
        let mut spacer = Element::open(Tag::Tspan);
        spacer.attrs = leading(left, Some(dy), "start");
        spacer.push_text(" ");
        out.insert(0, spacer);
    }
    out
}

/// A run's highlight, positioned against the body's first baseline.
#[derive(Debug, Clone)]
pub struct Highlight {
    x: f64,
    baseline: f64,
    width: f64,
    ascent: f64,
    descent: f64,
    colour: Colour,
}

impl Highlight {
    /// The highlight as a rectangle.
    pub fn element(&self, y_start: f64) -> Element {
        let y = y_start + self.baseline - self.ascent;
        let mut r = Element::empty(Tag::Rect)
            .num("x", self.x)
            .num("y", y)
            .num("width", self.width)
            .num("height", self.ascent + self.descent)
            .word("fill", &self.colour.hex);
        if self.colour.alpha < 1.0 {
            r = r.num("fill-opacity", self.colour.alpha);
        }
        r
    }
}

/// Rectangles behind the highlighted runs of a line anchored at `x`, `spread` widening its
/// text after its last tab (the last character's gap, past the line's end, left out).
pub fn line_highlights(
    segments: &[Segment<'_>],
    (x, anchor): (f64, &str),
    baseline: f64,
    sizes: (f64, f64),
    spread: Option<Spread>,
    painter: &Painter<'_>,
) -> Vec<Highlight> {
    if !segments.iter().any(|s| s.properties.highlight.is_some()) {
        return Vec::new();
    }
    let (default, scale) = sizes;
    let parts = spread_parts(segments);
    let last = segments.len().saturating_sub(1);
    let on_line = segments.iter().map(|s| (s.setting(default, scale), s.text.as_str()));
    let widths: Vec<f64> = widths_on_line(on_line, painter.measurer)
        .into_iter()
        .zip(&parts)
        .enumerate()
        .map(|(i, (width, part))| {
            let extra = spread.map_or(0.0, |spread| {
                let trailing = if i == last && !part.is_empty() {
                    spread.letter
                } else {
                    0.0
                };
                spread.extra(part) - trailing
            });
            width + extra
        })
        .collect();
    let total: f64 = widths.iter().sum();
    let mut left = match anchor {
        "middle" => x - total / 2.0,
        "end" => x - total,
        _ => x,
    };
    let extent = |p: &RunProperties| {
        let size = p.line_size(size_or(p, default)) * scale * PX_PER_PT;
        let (above, below) = split(
            faces(p),
            p.style(),
            painter.rules.line_heights.share(),
            painter.measurer,
        );
        (size * above, size * below)
    };
    let mut out = Vec::new();
    for (s, width) in segments.iter().zip(widths) {
        if let (Some(colour), true) = (&s.properties.highlight, width > 0.0) {
            // superscript's and subscript's is as high as the line, where it is
            // (powerpoint/observations/text-superscript.json, `mark-highlight-30000`)
            let (ascent, descent) = if s.properties.raised().is_some() {
                segments
                    .iter()
                    .map(|s| extent(s.properties))
                    .fold((0.0, 0.0), |(a, d), (b, e)| (f64::max(a, b), f64::max(d, e)))
            } else {
                extent(s.properties)
            };
            out.push(Highlight {
                x: left,
                baseline,
                width,
                ascent,
                descent,
                colour: colour.clone(),
            });
        }
        left += width;
    }
    out
}
