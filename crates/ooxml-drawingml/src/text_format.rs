//! Owns: a DrawingML text body's formatting written, as pptx-agent 0.1's `edit/text.py`
//! writes it (one home for a slide shape's text and, later, a chart's and a cell's):
//! - a run's (`a:r`, `a:fld`) character properties: bold, italic, underline, strike, size,
//!   Latin face, symbol face (`a:sym`), a solid colour (`ooxml_colour::spec`) and a click hyperlink (its relationship
//!   id the caller's), each an `a:rPr` attribute or child put where the schema wants it
//!   ([`format_run`]); the sizes a paragraph or a body sets taken out ([`clear_paragraph_sizes`],
//!   [`clear_body_sizes`]), and its colours ([`clear_paragraph_colours`]); its characters replaced one for one ([`map_run_text`]: a symbol
//!   font's codes written as their private-use aliases, the mapping the caller's);
//! - a paragraph's (`a:pPr`): alignment, level, spacing before and after, line spacing, and a
//!   bullet -- none, a character (hung as PowerPoint hangs one, the amount the caller's), or
//!   a number ([`format_paragraph`]);
//! - a body's frame (`a:bodyPr`): insets, anchor, wrapping and autofit with its stored font
//!   scale ([`format_frame`]); a table cell's, whose insets and anchor are its `a:tcPr`'s
//!   margins and anchor ([`format_cell_frame`]);
//! - a paragraph's sizes, run by run, and its spacing in points, of a text made smaller
//!   ([`size_paragraph`]).
//!
//! Must not: find the body's holder (a slide's shape, a cell, a chart title: the caller's), resolve
//! what a paragraph inherits (the caller hands a bullet's hanging indent in), read a colour
//! specification (the caller parses it), or relate a hyperlink's address (the caller adds the
//! relationship and hands its id in).

use ooxml_colour::spec::ColourSpec;
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::{Order, Owned};

mod colours;
mod sizes;
pub use colours::{clear_list_style_colours, clear_paragraph_colours, clear_run_colour};
pub use sizes::size_paragraph;

/// `a:r`'s children (ooxml-schema's `ORDERS`).
const RUN: Order = &[&["rPr"], &["t"]];
/// `a:fld`'s children.
const FIELD: Order = &[&["rPr"], &["pPr"], &["t"]];
/// The members of a paragraph's bullet choice.
pub(crate) const BULLETS: [&str; 4] = ["buNone", "buChar", "buAutoNum", "buBlip"];
/// The members of a body's autofit choice.
const AUTOFITS: [&str; 3] = ["noAutofit", "normAutofit", "spAutoFit"];
/// The members of a run's fill choice (`FILL_TAGS`).
pub(crate) const FILLS: [&str; 6] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
/// The officeDocument relationships namespace (`r:id`).
pub(crate) const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// EMU per point.
const EMU_PER_POINT: f64 = 12_700.0;

/// A run's character formatting: each `None` leaves it as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunFormat {
    /// Bold (`b`).
    pub bold: Option<bool>,
    /// Italic (`i`).
    pub italic: Option<bool>,
    /// Underlined, single (`u`).
    pub underline: Option<bool>,
    /// Struck through, single (`strike`).
    pub strike: Option<bool>,
    /// The size, points (1 to 4000).
    pub size: Option<f64>,
    /// What each letter gains (`spc`), points (-4000 to 4000).
    pub spacing: Option<f64>,
    /// The Latin face (`a:latin@typeface`).
    pub font: Option<String>,
    /// The symbol face (`a:sym`) in place of the run's: the face its private-use characters
    /// are drawn in.
    pub symbol: Option<SymbolFace>,
    /// A solid text colour (`a:solidFill`), in place of any fill the run had.
    pub colour: Option<ColourSpec>,
    /// A click hyperlink (`a:hlinkClick@r:id`, the relationship's id) in place of the run's,
    /// or (`Some(None)`) the run's taken out.
    pub hyperlink: Option<Option<String>>,
}

/// A run's symbol face (`a:sym`), as Insert Symbol writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolFace {
    /// The face (`typeface`).
    pub typeface: String,
    /// `charset="2"` (a symbol character set), as PowerPoint writes it for a symbol face.
    pub symbol_charset: bool,
}

impl RunFormat {
    /// Whether it changes nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == RunFormat::default()
    }
}

/// A bullet as a paragraph is given one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BulletFormat {
    /// No bullet (`a:buNone`), whatever the list style says.
    None,
    /// A `•` bullet; `hanging` the indent it hangs by, EMU (`marL` = h, `indent` = -h), where
    /// the paragraph does not hang already.
    Char {
        /// The hanging indent, EMU.
        hanging: Option<i64>,
    },
    /// Arabic numbers with a period (`a:buAutoNum type="arabicPeriod"`).
    Number,
}

/// A paragraph's formatting: each `None` leaves it as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParagraphFormat {
    /// `algn`: `l`, `ctr`, `r` or `just`.
    pub align: Option<&'static str>,
    /// The outline level, 0-8.
    pub level: Option<i64>,
    /// Space before, points.
    pub space_before: Option<f64>,
    /// Space after, points.
    pub space_after: Option<f64>,
    /// Line spacing, times single.
    pub line_spacing: Option<f64>,
    /// The bullet.
    pub bullet: Option<BulletFormat>,
}

/// How text fits its shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutofitMode {
    /// `a:noAutofit`.
    None,
    /// `a:normAutofit`: shrink on overflow.
    Normal,
    /// `a:spAutoFit`: the shape grows to its text.
    Shape,
}

impl AutofitMode {
    fn tag(self) -> &'static str {
        match self {
            AutofitMode::None => "noAutofit",
            AutofitMode::Normal => "normAutofit",
            AutofitMode::Shape => "spAutoFit",
        }
    }
}

/// A body's frame formatting: each `None` leaves it as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameFormat {
    /// Left, top, right, bottom, EMU.
    pub insets: Option<[i64; 4]>,
    /// `anchor`: `t`, `ctr` or `b`.
    pub anchor: Option<&'static str>,
    /// Whether lines wrap (`square`) or run on (`none`).
    pub wrap: Option<bool>,
    /// The autofit, a stored scale kept for `Normal`.
    pub autofit: Option<AutofitMode>,
    /// A stored shrink (0.25-1): autofit `Normal` with this scale.
    pub font_scale: Option<f64>,
}

impl FrameFormat {
    /// Whether it changes nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == FrameFormat::default()
    }
}

/// Python's `round` of a float to an integer (half to even).
#[must_use]
pub fn py_round(value: f64) -> i64 {
    value.round_ties_even() as i64
}

/// `flag` as 0.1 writes a boolean attribute.
fn flag(value: bool) -> &'static str {
    if value {
        "1"
    } else {
        "0"
    }
}

/// The places of a paragraph's runs (`a:r` and `a:fld`; a line break is none), in order.
#[must_use]
pub fn run_places(paragraph: &Owned) -> Vec<usize> {
    paragraph
        .elements()
        .into_iter()
        .filter(|(_, name)| name == "r" || name == "fld")
        .map(|(at, _)| at)
        .collect()
}

/// The places of a body's paragraphs, in order.
#[must_use]
pub fn paragraph_places(body: &Owned) -> Vec<usize> {
    body.places("p")
}

/// `run`'s `a:rPr`, made where it has none.
fn run_properties(run: &mut Owned) -> &mut Owned {
    let order = if run.local() == "fld" { FIELD } else { RUN };
    let like = run.name().clone();
    run.sub(&like, "rPr", Some(order))
}

/// `run` (`a:r` or `a:fld`) given `format` (0.1's `Run.format`, its keys in order).
pub fn format_run(run: &mut Owned, format: &RunFormat) {
    if format.is_empty() {
        return;
    }
    // a link taken out of a run with no properties makes none (0.1's `remove_hyperlink`)
    let unlinked_only = format.hyperlink == Some(None)
        && RunFormat {
            hyperlink: None,
            ..format.clone()
        }
        .is_empty();
    if unlinked_only && run.child("rPr").is_none() {
        return;
    }
    let properties = run_properties(run);
    if let Some(bold) = format.bold {
        properties.set_attr("b", flag(bold));
    }
    if let Some(italic) = format.italic {
        properties.set_attr("i", flag(italic));
    }
    if let Some(underline) = format.underline {
        properties.set_attr("u", if underline { "sng" } else { "none" });
    }
    if let Some(strike) = format.strike {
        properties.set_attr("strike", if strike { "sngStrike" } else { "noStrike" });
    }
    if let Some(size) = format.size {
        properties.set_attr("sz", &py_round(size * 100.0).to_string());
    }
    if let Some(spacing) = format.spacing {
        properties.set_attr("spc", &py_round(spacing * 100.0).to_string());
    }
    if let Some(font) = &format.font {
        let like = properties.name().clone();
        properties
            .sub(&like, "latin", Some(schema::RUN_PROPERTIES))
            .set_attr("typeface", font);
    }
    if let Some(symbol) = &format.symbol {
        let like = properties.name().clone();
        let mut node = Owned::like(&like, "sym").with_attr("typeface", &symbol.typeface);
        if symbol.symbol_charset {
            node.set_attr("charset", "2");
        }
        replace_choice(properties, &["sym"], Some(node), schema::RUN_PROPERTIES);
    }
    if let Some(colour) = &format.colour {
        let like = properties.name().clone();
        let fill = Owned::like(&like, "solidFill").with(colour_element(&like, colour));
        replace_choice(properties, &FILLS, Some(fill), schema::RUN_PROPERTIES);
    }
    if let Some(link) = &format.hyperlink {
        let like = properties.name().clone();
        let node = link.as_ref().map(|id| {
            let mut node = Owned::like(&like, "hlinkClick");
            node.set_ns_attr(("r", R_NS), "id", id);
            node
        });
        replace_choice(properties, &["hlinkClick"], node, schema::RUN_PROPERTIES);
    }
}

/// `colour`'s element (`a:schemeClr`, `a:srgbClr`) in `like`'s namespace, its modifiers in
/// order (0.1's `Color.to_element`).
pub fn colour_element(like: &ooxml_xml::Name, colour: &ColourSpec) -> Owned {
    let mut out = Owned::like(like, colour.kind().tag()).with_attr("val", colour.value());
    for (name, value) in colour.modifiers() {
        let modifier = Owned::like(like, name);
        out.push(match value {
            Some(value) => modifier.with_attr("val", &value.to_string()),
            None => modifier,
        });
    }
    out
}

/// The sizes `paragraph` sets taken out: its `a:defRPr`'s, its runs' and its end mark's
/// (0.1's `_clear_sizes`).
pub fn clear_paragraph_sizes(paragraph: &mut Owned) {
    for (at, name) in paragraph.elements() {
        let Some(child) = paragraph.at(at) else {
            continue;
        };
        match name.as_str() {
            "pPr" => {
                if let Some(defaults) = child.child("defRPr") {
                    defaults.remove_attr("sz");
                }
            }
            "r" | "fld" => {
                if let Some(properties) = child.child("rPr") {
                    properties.remove_attr("sz");
                }
            }
            "endParaRPr" => child.remove_attr("sz"),
            _ => {}
        }
    }
}

/// Every size `body` sets taken out: each paragraph's and its own list style's levels'
/// (0.1's `TextFrame.clear_size`).
pub fn clear_body_sizes(body: &mut Owned) {
    for at in paragraph_places(body) {
        if let Some(paragraph) = body.at(at) {
            clear_paragraph_sizes(paragraph);
        }
    }
    clear_list_style_sizes(body);
}

/// The sizes `body`'s own list style's levels set taken out.
pub fn clear_list_style_sizes(body: &mut Owned) {
    if let Some(styles) = body.child("lstStyle") {
        clear_default_sizes(styles);
    }
}

/// `run`'s text (`a:t`) with each character `map` gives another for replaced by it (a
/// symbol's code by its private-use alias, the caller's rule); whether any was.
pub fn map_run_text(run: &mut Owned, mut map: impl FnMut(char) -> Option<char>) -> bool {
    let Some(place) = run.place("t") else {
        return false;
    };
    let Some(before) = run.read(place).map(|t| ooxml_xml::view::text(&t)) else {
        return false;
    };
    let after: String = before.chars().map(|ch| map(ch).unwrap_or(ch)).collect();
    if after == before {
        return false;
    }
    let like = run.name().clone();
    run.remove(place);
    run.insert(place, Owned::like(&like, "t").with_text(&after));
    true
}

/// `run`'s first character taken out of it, as a run of its own formatted alike; `None` where it has
/// no more than that one.
pub fn first_apart(run: &mut Owned) -> Option<Owned> {
    let text = run.read_child("t").map(|t| ooxml_xml::view::text(&t))?;
    let rest: String = text.chars().skip(1).collect();
    let first = text.chars().next().filter(|_| !rest.is_empty())?;
    let mut apart = run.clone();
    for (run, text) in [(run, rest), (&mut apart, first.to_string())] {
        let (at, like) = (run.place("t")?, run.name().clone());
        run.remove(at);
        run.insert(at, Owned::like(&like, "t").with_text(&text));
    }
    Some(apart)
}

/// The faces a run's properties type for its text, taken out: `a:latin`, `a:ea` and `a:cs`
/// (not `a:sym`, a symbol's face), so the text takes them from below again.
pub fn clear_run_faces(properties: &mut Owned) {
    let mut places: Vec<usize> = properties
        .elements()
        .into_iter()
        .filter(|(_, name)| matches!(name.as_str(), "latin" | "ea" | "cs"))
        .map(|(at, _)| at)
        .collect();
    places.reverse();
    for at in places {
        properties.remove_with_space(at);
    }
}

/// The faces `paragraph` types taken out: its `a:defRPr`'s, its runs' and its end mark's
/// ([`clear_run_faces`]).
pub fn clear_paragraph_faces(paragraph: &mut Owned) {
    for (at, name) in paragraph.elements() {
        let Some(child) = paragraph.at(at) else {
            continue;
        };
        match name.as_str() {
            "pPr" => {
                if let Some(defaults) = child.child("defRPr") {
                    clear_run_faces(defaults);
                }
            }
            "r" | "fld" => {
                if let Some(properties) = child.child("rPr") {
                    clear_run_faces(properties);
                }
            }
            "endParaRPr" => clear_run_faces(child),
            _ => {}
        }
    }
}

/// The faces `body`'s own list style's levels type taken out.
pub fn clear_list_style_faces(body: &mut Owned) {
    fn walk(element: &mut Owned) {
        for (at, name) in element.elements() {
            if let Some(child) = element.at(at) {
                if name == "defRPr" {
                    clear_run_faces(child);
                } else {
                    walk(child);
                }
            }
        }
    }
    if let Some(styles) = body.child("lstStyle") {
        walk(styles);
    }
}

/// Every `a:defRPr@sz` below `element` taken out.
fn clear_default_sizes(element: &mut Owned) {
    for (at, name) in element.elements() {
        if let Some(child) = element.at(at) {
            if name == "defRPr" {
                child.remove_attr("sz");
            }
            clear_default_sizes(child);
        }
    }
}

/// `paragraph`'s `a:pPr`, made where it has none.
fn paragraph_properties(paragraph: &mut Owned) -> &mut Owned {
    let like = paragraph.name().clone();
    paragraph.sub(&like, "pPr", Some(schema::PARAGRAPH))
}

/// The members of `choices` taken out of `parent`, and `new` put in where the schema wants it
/// (ooxml-edit's `replace_choice`).
pub(crate) fn replace_choice(parent: &mut Owned, choices: &[&str], new: Option<Owned>, order: Order) {
    while let Some(at) = parent
        .elements()
        .into_iter()
        .find(|(_, name)| choices.contains(&name.as_str()))
        .map(|(at, _)| at)
    {
        parent.remove(at);
    }
    if let Some(new) = new {
        parent.insert_ordered(Some(order), new);
    }
}

/// `tag` (`spcBef`, `spcAft`, `lnSpc`) set to `value` in hundredths of a point (`spcPts`) or
/// thousandths of a percent (`spcPct`).
fn set_spacing(properties: &mut Owned, tag: &str, child: &str, value: i64) {
    let like = properties.name().clone();
    let node = Owned::like(&like, tag).with(Owned::like(&like, child).with_attr("val", &value.to_string()));
    replace_choice(properties, &[tag], Some(node), schema::PARAGRAPH_PROPERTIES);
}

/// Points as `a:spcPts` stores them, as 0.1 converts them: to EMU (`Pt`), then hundredths of
/// a point.
fn spacing_points(points: f64) -> i64 {
    let emu = (points * EMU_PER_POINT).round_ties_even();
    py_round(emu / 127.0)
}

/// `paragraph` given `format`, in 0.1's order: alignment, level, spacing, line spacing,
/// bullet.
pub fn format_paragraph(paragraph: &mut Owned, format: &ParagraphFormat) {
    if let Some(align) = format.align {
        paragraph_properties(paragraph).set_attr("algn", align);
    }
    if let Some(level) = format.level {
        let stated = paragraph
            .read_child("pPr")
            .is_some_and(|p| p.attribute(None, "lvl").is_some());
        // level 0 is the default: no a:pPr made just to say so
        if level != 0 || stated {
            paragraph_properties(paragraph).set_attr("lvl", &level.to_string());
        }
    }
    if let Some(points) = format.space_before {
        set_spacing(
            paragraph_properties(paragraph),
            "spcBef",
            "spcPts",
            spacing_points(points),
        );
    }
    if let Some(points) = format.space_after {
        set_spacing(
            paragraph_properties(paragraph),
            "spcAft",
            "spcPts",
            spacing_points(points),
        );
    }
    if let Some(multiple) = format.line_spacing {
        set_spacing(
            paragraph_properties(paragraph),
            "lnSpc",
            "spcPct",
            py_round(multiple * 100_000.0),
        );
    }
    if let Some(bullet) = format.bullet {
        let properties = paragraph_properties(paragraph);
        let like = properties.name().clone();
        let node = match bullet {
            BulletFormat::None => Owned::like(&like, "buNone"),
            BulletFormat::Char { .. } => Owned::like(&like, "buChar").with_attr("char", "\u{2022}"),
            BulletFormat::Number => Owned::like(&like, "buAutoNum").with_attr("type", "arabicPeriod"),
        };
        replace_choice(properties, &BULLETS, Some(node), schema::PARAGRAPH_PROPERTIES);
        if let BulletFormat::Char { hanging: Some(amount) } = bullet {
            properties.set_attr("marL", &amount.to_string());
            properties.set_attr("indent", &(-amount).to_string());
        }
    }
}

/// `shape`'s (`p:sp`'s) text body; made where it has none and `create` holds, with the
/// `a:bodyPr` and `a:lstStyle` a body starts with (0.1's `Shape._text_body(True)`).
pub fn shape_body(shape: &mut Owned, create: bool) -> Option<&mut Owned> {
    if !create {
        return shape.child("txBody");
    }
    let like = shape.name().clone();
    let body = shape.child_or_insert("txBody", Some(schema::SHAPE), || {
        Owned::like(&like, "txBody")
            .with(Owned::named(Some("a"), "bodyPr", Some(crate::text_edit::A)))
            .with(Owned::named(Some("a"), "lstStyle", Some(crate::text_edit::A)))
    });
    Some(body)
}

/// `cell`'s (`a:tc`'s) text body; made where it has none and `create` holds, with the
/// `a:bodyPr`, `a:lstStyle` and empty paragraph a cell's body starts with (0.1's
/// `TableCell._text_body(True)`).
pub fn cell_body(cell: &mut Owned, create: bool) -> Option<&mut Owned> {
    if !create {
        return cell.child("txBody");
    }
    let like = cell.name().clone();
    let body = cell.child_or_insert("txBody", Some(schema::TABLE_CELL), || {
        Owned::like(&like, "txBody")
            .with(Owned::like(&like, "bodyPr"))
            .with(Owned::like(&like, "lstStyle"))
            .with(Owned::like(&like, "p"))
    });
    Some(body)
}

/// `cell` (an `a:tc`) given `format`, in 0.1's order: insets as its `a:tcPr` margins, anchor as
/// its `a:tcPr`'s, then autofit and font scale on its body's `a:bodyPr`. A cell always
/// wraps: `wrap` is the caller's to refuse, and is not written.
pub fn format_cell_frame(cell: &mut Owned, format: &FrameFormat) {
    let like = cell.name().clone();
    if let Some(insets) = format.insets {
        let properties = cell.sub(&like, "tcPr", Some(schema::TABLE_CELL));
        for (name, value) in ["marL", "marT", "marR", "marB"].into_iter().zip(insets) {
            properties.set_attr(name, &value.to_string());
        }
    }
    if let Some(anchor) = format.anchor {
        cell.sub(&like, "tcPr", Some(schema::TABLE_CELL))
            .set_attr("anchor", anchor);
    }
    let body_format = FrameFormat {
        autofit: format.autofit,
        font_scale: format.font_scale,
        ..FrameFormat::default()
    };
    if !body_format.is_empty() {
        if let Some(body) = cell_body(cell, true) {
            format_frame(body, &body_format);
        }
    }
}

/// `body`'s `a:bodyPr`, made where it has none.
fn body_properties(body: &mut Owned) -> &mut Owned {
    let like = Owned::named(Some("a"), "bodyPr", Some(crate::text_edit::A));
    body.child_or_insert("bodyPr", Some(schema::TEXT_BODY), || like)
}

/// `body`'s own autofit set (0.1's `effective.write_autofit`): `scale` the stored shrink for
/// `Normal` (none at full size); where none is given and `keep` holds, the scale and line
/// reduction already stored are kept.
fn write_autofit(body: &mut Owned, mode: AutofitMode, scale: Option<f64>, keep: bool) {
    let properties = body_properties(body);
    let old = properties.read_child("normAutofit");
    let like = properties.name().clone();
    let mut node = Owned::like(&like, mode.tag());
    if mode == AutofitMode::Normal {
        let kept = |name: &str| {
            old.as_ref()
                .and_then(|o| o.attribute(None, name).filter(|v| !v.is_empty()).map(str::to_owned))
        };
        match scale {
            Some(scale) => {
                let stored = py_round(scale * 100_000.0);
                if stored != 100_000 {
                    node.set_attr("fontScale", &stored.to_string());
                }
                if let (true, Some(reduction)) = (keep, kept("lnSpcReduction")) {
                    node.set_attr("lnSpcReduction", &reduction);
                }
            }
            None if keep => {
                for name in ["fontScale", "lnSpcReduction"] {
                    if let Some(value) = kept(name) {
                        node.set_attr(name, &value);
                    }
                }
            }
            None => {}
        }
    }
    replace_choice(properties, &AUTOFITS, Some(node), schema::BODY_PROPERTIES);
}

/// `body` (a shape's `p:txBody`) given `format`, in 0.1's order: insets, anchor, wrap,
/// autofit, font scale.
pub fn format_frame(body: &mut Owned, format: &FrameFormat) {
    if let Some(insets) = format.insets {
        let properties = body_properties(body);
        for (name, value) in ["lIns", "tIns", "rIns", "bIns"].into_iter().zip(insets) {
            properties.set_attr(name, &value.to_string());
        }
    }
    if let Some(anchor) = format.anchor {
        body_properties(body).set_attr("anchor", anchor);
    }
    if let Some(wrap) = format.wrap {
        body_properties(body).set_attr("wrap", if wrap { "square" } else { "none" });
    }
    if let Some(mode) = format.autofit {
        write_autofit(body, mode, None, true);
    }
    if let Some(scale) = format.font_scale {
        write_autofit(body, AutofitMode::Normal, Some(scale), false);
    }
}

#[cfg(test)]
mod tests;
