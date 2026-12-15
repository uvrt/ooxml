//! Text as outlines: a drawing's SVG with every `<text>` written as the paths of the glyphs
//! resvg draws it with, so a viewer needs none of its fonts.
//!
//! The SVG is parsed as [`crate::rasterise`] parses it -- the same font set, the same faces
//! chosen for texts a drawing plan draws without some files ([`Withheld`]) -- and each
//! text's glyphs are taken from usvg's own layout: the faces, fallbacks, shaping, positions,
//! decorations and paint resvg draws, by construction. Each glyph is defined once, in font
//! units, and drawn by reference (`<use href="#g…">`) under an id made of its outline
//! ([`GlyphSet`]); a span with a stroke, a translucent fill or a gradient is one path, as
//! resvg makes it. The definitions go into a `<defs data-outline-glyphs="">` first in the
//! document, or into a set shared by a document's pages ([`glyph_sheet`], [`embed_glyphs`]).
//!
//! Owns: the outlined SVG ([`outline_text`], [`Outlined`]) and the texts left as text, with
//! why ([`KeptText`]): a colour (emoji) or bitmap glyph, a pattern paint, an id two elements
//! share, and a text usvg draws nothing for though it has characters. A text holding a link
//! keeps its source, transparent, over its outlines (the link stays clickable), as every
//! text does where `selectable` asks.
//!
//! Must not: change anything but the texts (the rest of the document is copied as it is),
//! choose a face, shape or place a glyph itself, or write a font file into the SVG.

mod glyphs;
mod paint;
pub(crate) mod source;
mod write;

pub use glyphs::{embed_glyphs, glyph_sheet, GlyphSet, ID_DIGITS};

use crate::budget::Ledger;
use crate::fonts::FontSet;
use crate::raster::{parse, RasterOptions};
use crate::{RasterError, Withheld};
use glyphs::{glyph_data, has_optical_size, outline, path_data, DEFS_MARK};
use ooxml_xml::escape::attribute as escape;
use paint::{Paints, PatternPaint};
use source::{without, Lookup, SourceText, Texts};
use std::collections::{HashMap, HashSet};
use usvg::tiny_skia_path::{PathBuilder, Transform};
use usvg::{FontOpticalSizing, FontVariation, Node, PaintOrder, TextRendering};
use write::{joined, Piece};

/// A `<text>` left as text: why, the family it names and its first characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptText {
    /// Why.
    pub reason: String,
    /// The first family its `font-family` names.
    pub family: String,
    /// Its first eight characters, trimmed.
    pub sample: String,
}

impl KeptText {
    /// The note docx2svg's `text-not-outlined` warning says.
    #[must_use]
    pub fn message(&self) -> String {
        let family = if self.family.is_empty() { "text" } else { &self.family };
        format!("{family}: {} ('{}' kept as text)", self.reason, self.sample)
    }
}

/// The SVG with its text as outlines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outlined {
    /// The document.
    pub svg: String,
    /// The texts left as text, in document order.
    pub kept: Vec<KeptText>,
    /// Texts drawn as outlines.
    pub outlined: usize,
    /// The ids of the glyph definitions the document uses, in the order of their first use.
    pub glyphs: Vec<String>,
}

/// Attributes of a text that its outlines replace, or that its group states itself.
#[rustfmt::skip]
const DROPPED: [&str; 50] = [
    "x", "y", "dx", "dy", "rotate", "textLength", "lengthAdjust", "font-family", "font-size", "font-weight",
    "font-style", "font-stretch", "font-variant", "font-kerning", "font-variation-settings", "font-optical-sizing",
    "font-feature-settings", "font", "text-anchor", "letter-spacing", "word-spacing", "text-decoration",
    "text-decoration-style", "text-decoration-line", "text-decoration-color", "baseline-shift", "dominant-baseline",
    "alignment-baseline", "kerning", "writing-mode", "direction", "unicode-bidi", "text-rendering", "white-space",
    "font-synthesis", "glyph-orientation-vertical", "xml:space", "id",
    // paint: each span states its own
    "fill", "fill-opacity", "fill-rule", "stroke", "stroke-width", "stroke-opacity", "stroke-linejoin",
    "stroke-linecap", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset", "paint-order",
];
/// Attributes the group writes itself.
const WRITTEN: [&str; 4] = ["color", "shape-rendering", "aria-hidden", "data-text-layer"];

fn dropped(name: &str) -> bool {
    DROPPED.contains(&name) || WRITTEN.contains(&name)
}

/// Why a text is left as text.
struct Keep(String);

impl From<PatternPaint> for Keep {
    fn from(_: PatternPaint) -> Keep {
        Keep("a pattern paint server".to_owned())
    }
}

/// `svg` with every `<text>` drawn as the outlines resvg draws it with `fonts` (the texts
/// `withheld` names chosen without its files), each text also kept, transparent, over its
/// outlines where `selectable`; the glyph definitions into `shared` where given, else into
/// the document.
///
/// # Errors
/// The SVG is not XML, or usvg cannot read it.
pub fn outline_text(
    svg: &str,
    fonts: &FontSet,
    withheld: Option<&Withheld>,
    selectable: bool,
    shared: Option<&mut GlyphSet>,
) -> Result<Outlined, RasterError> {
    let plain = |svg: &str| Outlined {
        svg: svg.to_owned(),
        kept: Vec::new(),
        outlined: 0,
        glyphs: Vec::new(),
    };
    if !svg.contains("<text") {
        return Ok(plain(svg));
    }
    let texts = Texts::read(svg).ok_or_else(|| RasterError::Xml("the SVG is not well-formed XML".to_owned()))?;
    if texts.texts.is_empty() {
        return Ok(plain(svg));
    }
    let options = RasterOptions {
        withheld: withheld.cloned(),
        ..RasterOptions::default()
    };
    let tree = parse(&texts.tagged(svg), None, &Ledger::default(), fonts, &options)?;
    let found = laid_texts(&tree);
    let standalone = shared.is_none();
    let mut own = GlyphSet::default();
    let set = match shared {
        Some(set) => set,
        None => &mut own,
    };
    let mut outliner = Outliner {
        database: tree.fontdb(),
        glyphs: set,
        used: Vec::new(),
        seen: HashSet::new(),
        paints: Paints::default(),
        cache: HashMap::new(),
        ids: HashMap::new(),
        opsz: HashMap::new(),
    };
    let (out, kept, outlined) = replaced(svg, &texts, &found, &mut outliner, selectable);
    let Outliner {
        glyphs: set,
        used,
        paints,
        ..
    } = outliner;
    let mut definitions = String::new();
    if standalone {
        for id in &used {
            if let Some(d) = set.definitions.get(id) {
                definitions.push_str(d);
            }
        }
    }
    for (_, d) in &paints.definitions {
        definitions.push_str(d);
    }
    let head = &svg[..texts.root_end];
    let svg = if definitions.is_empty() {
        format!("{head}{out}")
    } else {
        format!("{head}{DEFS_MARK}{definitions}</defs>{out}")
    };
    Ok(Outlined {
        svg,
        kept,
        outlined,
        glyphs: used,
    })
}

/// Every laid-out text by its id: the tree's, and its clip paths', masks' and patterns'.
fn laid_texts(tree: &usvg::Tree) -> HashMap<&str, &usvg::Text> {
    let mut found = HashMap::new();
    collect(tree.root(), &mut found);
    for clip in tree.clip_paths() {
        collect(clip.root(), &mut found);
    }
    for mask in tree.masks() {
        collect(mask.root(), &mut found);
    }
    for pattern in tree.patterns() {
        collect(pattern.root(), &mut found);
    }
    found
}

/// `svg` after its root's start tag, each text `found` laid out replaced by its outlines
/// (and its transparent layer where asked or where it holds a link); the texts kept, and
/// how many were outlined.
fn replaced(
    svg: &str,
    texts: &Texts,
    found: &HashMap<&str, &usvg::Text>,
    outliner: &mut Outliner<'_>,
    selectable: bool,
) -> (String, Vec<KeptText>, usize) {
    let mut kept = Vec::new();
    let mut outlined = 0;
    let mut out = String::with_capacity(svg.len());
    let mut done = texts.root_end;
    for text in &texts.texts {
        let keep = |reason: &str| KeptText {
            reason: reason.to_owned(),
            family: text.family.clone(),
            sample: text.sample.clone(),
        };
        let laid = match &text.lookup {
            Lookup::Own(id) | Lookup::Given(id) => found.get(id.as_str()).copied(),
            Lookup::Shared => {
                kept.push(keep("its id is another element's too"));
                continue;
            }
        };
        let Some(laid) = laid else {
            if !(text.in_definition || text.hidden || text.sample.is_empty()) {
                kept.push(keep(
                    "the rasteriser draws nothing for it (no face answers its font-family)",
                ));
            }
            continue;
        };
        let source = &svg[text.range.clone()];
        match outliner.text(laid) {
            Ok(drawn) => {
                let layer = (selectable && !text.in_definition) || text.has_link;
                out.push_str(&svg[done..text.range.start]);
                out.push_str(&group(text, laid, &drawn, layer));
                if layer {
                    out.push_str(&transparent(source));
                }
                done = text.range.end;
                outlined += 1;
            }
            Err(Keep(reason)) => kept.push(keep(&reason)),
        }
    }
    out.push_str(&svg[done..]);
    (out, kept, outlined)
}

/// Every text in `group` and below by its id, the first of an id kept.
fn collect<'t>(group: &'t usvg::Group, out: &mut HashMap<&'t str, &'t usvg::Text>) {
    for child in group.children() {
        match child {
            Node::Group(g) => collect(g, out),
            Node::Text(t) if !t.id().is_empty() => {
                out.entry(t.id()).or_insert(t);
            }
            _ => {}
        }
    }
}

/// The group a text's outlines are drawn in: the text's own attributes but the ones the
/// outlines replace (its transform, filter, clip, opacity, id kept), `fill-rule` non-zero
/// and no stroke but the spans' own.
fn group(text: &SourceText, laid: &usvg::Text, drawn: &str, layer: bool) -> String {
    let mut attributes: Vec<String> = Vec::new();
    if let Some((_, id)) = text.attributes.iter().find(|(name, _)| name == "id") {
        attributes.push(format!("id=\"{}\"", escape(id)));
    }
    for (name, value) in &text.attributes {
        if name == "style" {
            let kept: Vec<&str> = value
                .split(';')
                .filter(|d| !d.trim().is_empty() && !dropped(d.split(':').next().unwrap_or("").trim()))
                .collect();
            if !kept.is_empty() {
                attributes.push(format!("style=\"{}\"", escape(&kept.join(";"))));
            }
        } else if !dropped(name) {
            attributes.push(format!("{name}=\"{}\"", escape(value)));
        }
    }
    if laid.rendering_mode() == TextRendering::OptimizeSpeed {
        attributes.push("shape-rendering=\"crispEdges\"".to_owned());
    }
    attributes.push("fill-rule=\"nonzero\" stroke=\"none\"".to_owned());
    if layer {
        attributes.push("aria-hidden=\"true\"".to_owned());
    }
    format!("<g {}>{drawn}</g>", attributes.join(" "))
}

/// The text, transparent, to select, search and follow its links: its own and its spans'
/// `fill-opacity` and `stroke-opacity` dropped and zero on the text, its filter dropped (a
/// shadow of nothing still floods some filters).
fn transparent(source: &str) -> String {
    let end = source.find('>').unwrap_or(source.len());
    let (head, rest) = source.split_at(end);
    let mut head = without(&without(&without(head, "fill-opacity"), "stroke-opacity"), "filter");
    let rest = without(&without(rest, "fill-opacity"), "stroke-opacity");
    if head.ends_with('/') {
        head.pop();
    }
    format!("{head} fill-opacity=\"0\" stroke-opacity=\"0\" data-text-layer=\"\"{rest}")
}

/// A glyph's outline cache key: face, glyph and variations.
type GlyphKey = (usvg::fontdb::ID, u32, Vec<([u8; 4], u32)>);

struct Outliner<'a> {
    database: &'a usvg::fontdb::Database,
    glyphs: &'a mut GlyphSet,
    used: Vec<String>,
    seen: HashSet<String>,
    paints: Paints,
    /// Each glyph's outline (y up, font units).
    cache: HashMap<GlyphKey, Option<usvg::tiny_skia_path::Path>>,
    /// Each glyph's definition id, made where it is drawn by reference.
    ids: HashMap<GlyphKey, String>,
    opsz: HashMap<usvg::fontdb::ID, bool>,
}

impl Outliner<'_> {
    /// The variations a glyph is drawn at: the span's, and `opsz` at the size where the span
    /// sizes optically and the face has the axis (usvg's rule).
    fn variations(&mut self, span: &usvg::layout::Span, glyph: &usvg::layout::PositionedGlyph) -> Vec<FontVariation> {
        let mut variations = span.variations.clone();
        if span.font_optical_sizing == FontOpticalSizing::Auto && !variations.iter().any(|v| &v.tag == b"opsz") {
            let database = self.database;
            let has = *self
                .opsz
                .entry(glyph.font)
                .or_insert_with(|| has_optical_size(database, glyph.font));
            if has {
                variations.push(FontVariation::new(*b"opsz", glyph.font_size()));
            }
        }
        variations
    }

    /// A glyph's outline (font units, y up) and its key, `None` for a glyph with none (a
    /// space).
    fn glyph(
        &mut self,
        span: &usvg::layout::Span,
        glyph: &usvg::layout::PositionedGlyph,
    ) -> Option<(usvg::tiny_skia_path::Path, GlyphKey)> {
        let variations = self.variations(span, glyph);
        let key: GlyphKey = (
            glyph.font,
            glyph.id.0,
            variations.iter().map(|v| (v.tag, v.value.to_bits())).collect(),
        );
        let database = self.database;
        let path = self
            .cache
            .entry(key.clone())
            .or_insert_with(|| outline(database, glyph.font, glyph.id, &variations))
            .clone()?;
        Some((path, key))
    }

    /// The id of a glyph's definition, added to the set and marked used.
    fn reference(&mut self, key: GlyphKey, path: &usvg::tiny_skia_path::Path) -> String {
        let id = match self.ids.get(&key) {
            Some(id) => id.clone(),
            None => {
                let id = self.glyphs.id_of(&glyph_data(path));
                self.ids.insert(key, id.clone());
                id
            }
        };
        if self.seen.insert(id.clone()) {
            self.used.push(id.clone());
        }
        id
    }

    /// A decoration (underline, overline, line-through) as a path.
    fn decoration(&mut self, path: &usvg::Path) -> Result<String, Keep> {
        if !path.is_visible() {
            return Ok(String::new());
        }
        let fill = self.paints.fill(path.fill())?;
        let stroke = self.paints.stroke(path.stroke())?;
        let order = order(path.paint_order(), path.stroke().is_some());
        Ok(format!(
            "<path d=\"{}\"{fill}{stroke}{order}/>",
            path_data(path.data(), Transform::identity())
        ))
    }

    /// A laid-out text's outlines.
    fn text(&mut self, text: &usvg::Text) -> Result<String, Keep> {
        if text.flattened().children().iter().any(|n| !matches!(n, Node::Path(_))) {
            return Err(Keep("colour (emoji) or bitmap glyphs".to_owned()));
        }
        let mut pieces = Vec::new();
        for span in text.layouted() {
            if !span.visible {
                continue;
            }
            for line in [&span.overline, &span.underline].into_iter().flatten() {
                pieces.push(Piece::Markup(self.decoration(line)?));
            }
            if span.fill.is_some() || span.stroke.is_some() {
                pieces.push(self.glyphs_of(span)?);
            }
            if let Some(line) = &span.line_through {
                pieces.push(Piece::Markup(self.decoration(line)?));
            }
        }
        Ok(joined(pieces))
    }

    /// A span's glyphs: one path where it has a stroke, a translucent fill or a gradient
    /// (resvg paints the run once); else references to their definitions.
    fn glyphs_of(&mut self, span: &usvg::layout::Span) -> Result<Piece, Keep> {
        let fill = self.paints.fill(span.fill.as_ref())?;
        let merged = span.stroke.is_some()
            || span
                .fill
                .as_ref()
                .is_some_and(|f| f.opacity().get() < 1.0 || !matches!(f.paint(), usvg::Paint::Color(_)));
        if merged {
            let stroke = self.paints.stroke(span.stroke.as_ref())?;
            let mut joined_path = PathBuilder::new();
            for glyph in &span.positioned_glyphs {
                if let Some((path, _)) = self.glyph(span, glyph) {
                    if let Some(placed) = path.transform(glyph.outline_transform()) {
                        joined_path.push_path(&placed);
                    }
                }
            }
            let Some(path) = joined_path.finish() else {
                return Ok(Piece::Markup(String::new()));
            };
            let order = order(span.paint_order, span.stroke.is_some());
            return Ok(Piece::Markup(format!(
                "<path d=\"{}\"{fill}{stroke}{order}/>",
                path_data(&path, Transform::identity())
            )));
        }
        let mut placed = Vec::new();
        for glyph in &span.positioned_glyphs {
            if let Some((path, key)) = self.glyph(span, glyph) {
                let id = self.reference(key, &path);
                placed.push((id, glyph.transform()));
            }
        }
        Ok(Piece::Run { paint: fill, placed })
    }
}

/// `paint-order` where the stroke is painted first.
fn order(order: PaintOrder, stroked: bool) -> &'static str {
    if stroked && order == PaintOrder::StrokeAndFill {
        " paint-order=\"stroke\""
    } else {
        ""
    }
}
