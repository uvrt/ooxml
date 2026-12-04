//! Owns: an SVG recoloured as PowerPoint's Graphics Fill and Graphics Outline rewrite one
//! (ooxml-edit 0.130's `pictures/svg.recolor`, measured with PowerPoint for Mac 16,
//! 2026-10-15, oracle2/results.md): [`recolour`] -- every painted element (a path, basic
//! shape, text or `use`, in `defs` and `symbol` too, not in a clip path or mask) filled and
//! stroked, PowerPoint's theme classes ([`theme_class`]) in one `<style>` first in the root,
//! the SVG's own style sheet and `style` attributes carried over as presentation attributes;
//! and how an outline weight becomes a `stroke-width` at the picture's placed size
//! ([`stroke_units`]).
//!
//! Must not: draw the SVG, resolve a colour (the caller hands `#RRGGBB`), or write a
//! document's parts.

use crate::svg_picture::{native_size, parse_svg, view_box_size, SvgError, SVG_NS};
use ooxml_base::pyfmt::repr_str;
use ooxml_xml::owned::Owned;
use ooxml_xml::{Element, Node};

/// The theme slot PowerPoint names in a recoloured SVG's class, by scheme colour
/// (oracle2/results.md §1 and E1): `tx1`/`bg1`/`tx2`/`bg2` name the Text/Background slots,
/// `dk1`/`lt1`/`dk2`/`lt2` the MainDark/MainLight ones -- two classes for one colour, as in
/// PowerPoint.
const THEME_SLOTS: &[(&str, &str)] = &[
    ("dk1", "MainDark1"),
    ("lt1", "MainLight1"),
    ("dk2", "MainDark2"),
    ("lt2", "MainLight2"),
    ("accent1", "Accent1"),
    ("accent2", "Accent2"),
    ("accent3", "Accent3"),
    ("accent4", "Accent4"),
    ("accent5", "Accent5"),
    ("accent6", "Accent6"),
    ("hlink", "Hyperlink"),
    ("folHlink", "FollowedHyperlink"),
    ("tx1", "Text1"),
    ("bg1", "Background1"),
    ("tx2", "Text2"),
    ("bg2", "Background2"),
];

/// The elements a Graphics Fill or Outline paints: SVG's basic shapes, paths, text, and
/// `use` (§6).
const PAINTED: &[&str] = &[
    "path", "rect", "circle", "ellipse", "polygon", "polyline", "line", "text", "tspan", "textPath", "use",
];
/// Containers whose shapes are not drawn as themselves: a clip path's outline, a mask's
/// luminance. Their shapes keep their colours.
const NOT_DRAWN: &[&str] = &["clipPath", "mask"];
/// The stroke attributes PowerPoint writes on every painted element, in its order (§1, §2).
const STROKE: [&str; 6] = [
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
];
/// SVG's presentation attributes: what a style sheet's or a `style` attribute's
/// declarations become when PowerPoint removes them (§3).
const PRESENTATION: &[&str] = &[
    "alignment-baseline",
    "baseline-shift",
    "clip",
    "clip-path",
    "clip-rule",
    "color",
    "color-interpolation",
    "color-interpolation-filters",
    "color-rendering",
    "cursor",
    "direction",
    "display",
    "dominant-baseline",
    "fill",
    "fill-opacity",
    "fill-rule",
    "filter",
    "flood-color",
    "flood-opacity",
    "font-family",
    "font-size",
    "font-size-adjust",
    "font-stretch",
    "font-style",
    "font-variant",
    "font-weight",
    "glyph-orientation-horizontal",
    "glyph-orientation-vertical",
    "image-rendering",
    "letter-spacing",
    "lighting-color",
    "marker-end",
    "marker-mid",
    "marker-start",
    "mask",
    "opacity",
    "overflow",
    "pointer-events",
    "shape-rendering",
    "stop-color",
    "stop-opacity",
    "stroke",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
    "stroke-width",
    "text-anchor",
    "text-decoration",
    "text-rendering",
    "unicode-bidi",
    "visibility",
    "word-spacing",
    "writing-mode",
    "enable-background",
    "kerning",
    "mask-type",
    "paint-order",
    "solid-color",
    "solid-opacity",
    "vector-effect",
];

/// The class PowerPoint writes for theme colour `scheme` (`accent2`, `tx1`) on a Graphics
/// Fill (`stroke` false) or Outline (`stroke`); `None` for any other (`phClr`).
#[must_use]
pub fn theme_class(scheme: &str, stroke: bool) -> Option<String> {
    let part = if stroke { "Stroke" } else { "Fill" };
    THEME_SLOTS
        .iter()
        .find(|(s, _)| *s == scheme)
        .map(|(_, slot)| format!("MsftOfcThm_{slot}_{part}_v2"))
}

/// A colour a recolour paints with: `#RRGGBB`, PowerPoint's theme class where it keeps a
/// theme link, and its opacity (0 to 1).
#[derive(Debug, Clone, PartialEq)]
pub struct Paint {
    /// `#RRGGBB`.
    pub colour: String,
    /// `MsftOfcThm_..._v2`, where a theme colour keeps its link.
    pub class: Option<String>,
    /// Its opacity, 1 for an opaque colour.
    pub opacity: f64,
}

/// What a recolour paints: a Graphics Fill, a Graphics Outline colour and weight (in the
/// SVG's user units), and the outline a weight alone draws shapes with that had none
/// (PowerPoint's default, Text 1, with its class).
#[derive(Debug, Clone, PartialEq)]
pub struct Recolour {
    /// The fill, where one is given.
    pub fill: Option<Paint>,
    /// The outline colour, where one is given.
    pub stroke: Option<Paint>,
    /// The outline weight in user units, where one is given.
    pub stroke_width: Option<f64>,
    /// The colour and class of a stroke a weight alone adds.
    pub default_stroke: (String, Option<String>),
}

/// A number as PowerPoint writes one: `1`, `0.5` (four decimals at most).
fn number(value: f64) -> String {
    let text = format!("{value:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// The SVG's user units per EMU at the picture's placed size: how an outline weight in EMU
/// becomes a `stroke-width` (§2: 3 pt at 192 px placed over a 24-unit viewBox is 0.5). The
/// viewBox's `meet` scale, else the root's own size's.
///
/// # Errors
/// The SVG cannot be read, or states no size.
pub fn stroke_units(data: &[u8], width_emu: i64, height_emu: i64) -> Result<f64, SvgError> {
    let tree = parse_svg(data)?;
    let root = tree.root();
    let size = view_box_size(root.attribute(None, "viewBox")).or_else(|| native_size(root));
    let Some((w, h)) = size.filter(|_| width_emu > 0 && height_emu > 0) else {
        return Err(SvgError(
            "the SVG states no size (width, height or viewBox) to scale an outline weight by".to_owned(),
        ));
    };
    #[allow(clippy::cast_precision_loss)]
    let pixels_per_unit = (width_emu as f64 / 9525.0 / w).min(height_emu as f64 / 9525.0 / h);
    Ok(1.0 / (pixels_per_unit * 9525.0))
}

// -- the style sheet ------------------------------------------------------------------------

/// One compound selector: its tag (`None`: any), classes and ids.
#[derive(Debug, Clone)]
struct Compound {
    tag: Option<String>,
    classes: Vec<String>,
    ids: Vec<String>,
}

/// A selector, left to right: each compound with the combinator before it (`' '` or `'>'`).
type Steps = Vec<(char, Compound)>;

/// One selector of one rule: its text, steps, specificity and declarations.
struct Rule {
    text: String,
    steps: Steps,
    specificity: (usize, usize, usize),
    declarations: Vec<(String, String, bool)>,
}

/// Python's `\w`: a letter, digit or underscore (Unicode).
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `token` as ooxml-edit's `_COMPOUND` reads it
/// (`^(\*|[A-Za-z][\w-]*)?((?:[.#][A-Za-z_][\w-]*)*)$`).
fn compound(token: &str) -> Option<Compound> {
    let chars: Vec<char> = token.chars().collect();
    let mut at = 0;
    let mut tag = None;
    if chars.first() == Some(&'*') {
        at = 1;
    } else if chars.first().is_some_and(char::is_ascii_alphabetic) {
        let end = chars.iter().skip(1).take_while(|c| word(**c) || **c == '-').count() + 1;
        tag = Some(chars.get(..end)?.iter().collect::<String>());
        at = end;
    }
    let (mut classes, mut ids) = (Vec::new(), Vec::new());
    while at < chars.len() {
        let kind = *chars.get(at)?;
        if kind != '.' && kind != '#' {
            return None;
        }
        let first = chars.get(at + 1)?;
        if !(first.is_ascii_alphabetic() || *first == '_') {
            return None;
        }
        let length = chars
            .iter()
            .skip(at + 2)
            .take_while(|c| word(**c) || **c == '-')
            .count()
            + 1;
        let name: String = chars.get(at + 1..at + 1 + length)?.iter().collect();
        if kind == '.' {
            classes.push(name);
        } else {
            ids.push(name);
        }
        at += 1 + length;
    }
    Some(Compound { tag, classes, ids })
}

/// A selector's steps and specificity.
///
/// # Errors
/// Anything beyond tags, classes, ids and descendant or child combinators; no step.
fn selector(text: &str) -> Result<(Steps, (usize, usize, usize)), SvgError> {
    let spaced = text.replace('>', " > ");
    let mut steps = Vec::new();
    let (mut combinator, mut specificity) = (' ', (0, 0, 0));
    for token in spaced.split_whitespace() {
        if token == ">" {
            combinator = '>';
            continue;
        }
        let Some(found) = compound(token) else {
            return Err(SvgError(format!(
                "the SVG's style sheet has the selector {}: only tags, classes, ids and descendant or child \
                 selectors can be carried over when a recolour replaces the style sheet; simplify the SVG's \
                 styles first",
                repr_str(text.trim())
            )));
        };
        specificity.0 += found.ids.len();
        specificity.1 += found.classes.len();
        specificity.2 += usize::from(found.tag.is_some());
        steps.push((combinator, found));
        combinator = ' ';
    }
    if steps.is_empty() {
        return Err(SvgError(format!(
            "the SVG's style sheet has an empty selector in {}",
            repr_str(text)
        )));
    }
    Ok((steps, specificity))
}

/// `(property, value, important)` for each declaration of a block.
fn declarations(text: &str) -> Vec<(String, String, bool)> {
    let mut found = Vec::new();
    for declaration in text.split(';') {
        let Some((name, value)) = declaration.split_once(':') else {
            continue;
        };
        let (name, mut value) = (name.trim().to_lowercase(), value.trim().to_owned());
        if name.is_empty() {
            continue;
        }
        let important = value.to_lowercase().ends_with("!important");
        if important {
            let keep = value.chars().count() - "!important".len();
            value = value.chars().take(keep).collect::<String>().trim().to_owned();
        }
        found.push((name, value, important));
    }
    found
}

/// `text` with its `/* ... */` comments taken out.
fn without_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        let Some(end) = rest.get(start + 2..).and_then(|r| r.find("*/")) else {
            break;
        };
        out.push_str(rest.get(..start).unwrap_or_default());
        rest = rest.get(start + 2 + end + 2..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// A `<style>`'s rules, one per selector of each rule.
///
/// # Errors
/// An at-rule, text that is not a rule, or a selector [`selector`] refuses.
fn style_sheet(text: &str) -> Result<Vec<Rule>, SvgError> {
    let text = without_comments(text).replace("<!--", "").replace("-->", "");
    if text.contains('@') {
        return Err(SvgError(
            "the SVG's style sheet has an at-rule (@media, @import, @font-face...), which cannot be carried over \
             when a recolour replaces the style sheet; simplify the SVG's styles first"
                .to_owned(),
        ));
    }
    let mut rules = Vec::new();
    for block in text.split('}') {
        let Some((selectors, body)) = block.split_once('{') else {
            if !block.trim().is_empty() {
                let near: String = block.trim().chars().take(40).collect();
                return Err(SvgError(format!(
                    "the SVG's style sheet cannot be read near {}",
                    repr_str(&near)
                )));
            }
            continue;
        };
        let declared = declarations(body);
        for one in selectors.split(',') {
            let (steps, specificity) = selector(one)?;
            rules.push(Rule {
                text: one.trim().to_owned(),
                steps,
                specificity,
                declarations: declared.clone(),
            });
        }
    }
    Ok(rules)
}

/// What a selector reads of an element: its local name, classes and id.
#[derive(Debug, Clone)]
struct Selected {
    local: String,
    classes: Vec<String>,
    id: Option<String>,
}

impl Selected {
    fn of(element: &Owned) -> Selected {
        Selected {
            local: element.local().to_owned(),
            classes: element
                .attr("class")
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
            id: element.attr("id").map(str::to_owned),
        }
    }

    fn matches(&self, compound: &Compound) -> bool {
        compound.tag.as_ref().is_none_or(|t| *t == self.local)
            && compound.classes.iter().all(|c| self.classes.contains(c))
            && compound.ids.iter().all(|i| self.id.as_deref() == Some(i.as_str()))
    }
}

/// Whether the element `own` under `ancestors` (root first) is what `steps` selects, read
/// right to left.
fn matches(own: &Selected, ancestors: &[Visited], steps: &Steps) -> bool {
    let Some((_, last)) = steps.last() else {
        return false;
    };
    if !own.matches(last) {
        return false;
    }
    // the ancestors not yet matched: a step's compound is looked for among them, nearest first
    let mut above = ancestors;
    for pair in steps.windows(2).rev() {
        let [(_, wanted), (combinator, _)] = pair else {
            return false;
        };
        if *combinator == '>' {
            match above.split_last() {
                Some((parent, rest)) if parent.selected.matches(wanted) => above = rest,
                _ => return false,
            }
        } else {
            loop {
                let Some((nearest, rest)) = above.split_last() else {
                    return false;
                };
                above = rest;
                if nearest.selected.matches(wanted) {
                    break;
                }
            }
        }
    }
    true
}

// -- the rewrite ----------------------------------------------------------------------------

/// An element on the way down: what selectors read of it (as the SVG had it), its
/// attributes as rewritten (what `_stated` reads), and whether it is a clip path or mask.
struct Visited {
    selected: Selected,
    attributes: Vec<(String, String)>,
    not_drawn: bool,
}

impl Visited {
    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

/// What `_stated` reads of `element`: its stroke attributes and `fill-opacity`.
fn plain(element: &Owned) -> Vec<(String, String)> {
    STROKE
        .iter()
        .chain(["fill-opacity"].iter())
        .filter_map(|name| element.attr(name).map(|v| ((*name).to_owned(), v.to_owned())))
        .collect()
}

/// The value of inherited property `name` the element or an ancestor states, else `None`
/// (`inherit` passes it up).
fn stated(own: &Owned, ancestors: &[Visited], name: &str) -> Option<String> {
    let given = |value: &str| {
        let value = value.trim();
        (!value.eq_ignore_ascii_case("inherit")).then(|| value.to_owned())
    };
    if let Some(found) = own.attr(name).and_then(given) {
        return Some(found);
    }
    ancestors.iter().rev().find_map(|a| a.attribute(name).and_then(given))
}

/// What the rewrite works with as it walks the SVG.
struct Walk<'a> {
    given: &'a Recolour,
    rules: &'a [Rule],
    had_sheet: bool,
    /// PowerPoint's classes and their rules, in order.
    kept: &'a [(String, String)],
    width: Option<String>,
    used: Vec<String>,
}

impl Walk<'_> {
    /// `element`'s style sheet and `style` attribute declarations, as presentation
    /// attributes, in CSS's cascade order; the `style` attribute removed.
    ///
    /// # Errors
    /// A property with no presentation attribute.
    fn carry(&self, element: &mut Owned, own: &Selected, ancestors: &[Visited]) -> Result<(), SvgError> {
        type Key = (bool, u8, (usize, usize, usize), usize);
        let mut candidates: Vec<(Key, String, String)> = Vec::new();
        for (order, rule) in self.rules.iter().enumerate() {
            if matches(own, ancestors, &rule.steps) {
                for (name, value, important) in &rule.declarations {
                    candidates.push(((*important, 0, rule.specificity, order), name.clone(), value.clone()));
                }
            }
        }
        if let Some(inline) = element.attr("style").map(str::to_owned) {
            element.remove_attr("style");
            for (name, value, important) in declarations(&inline) {
                candidates.push(((important, 1, (0, 0, 0), 0), name, value));
            }
        }
        let mut winners: Vec<(String, Key, String)> = Vec::new();
        for (key, name, value) in candidates {
            match winners.iter_mut().find(|(n, _, _)| *n == name) {
                Some(found) if key >= found.1 => {
                    found.1 = key;
                    found.2 = value;
                }
                Some(_) => {}
                None => winners.push((name, key, value)),
            }
        }
        for (name, _, value) in winners {
            if !PRESENTATION.contains(&name.as_str()) {
                return Err(SvgError(format!(
                    "the SVG's styles set {}, which has no presentation attribute to carry it over when a recolour \
                     replaces the styles; simplify the SVG's styles first",
                    repr_str(&name)
                )));
            }
            element.set_attr(&name, &value);
        }
        Ok(())
    }

    /// The classes a painted element keeps and is given: its own that a kept rule names (a
    /// stroke class dropped where it is given a new stroke), then the fill's and the
    /// stroke's theme classes, the stroke's last; each noted as used.
    fn classes(&mut self, element: &Owned, new_stroke: bool, new_class: Option<String>) -> Vec<String> {
        let kept = |c: &str| self.kept.iter().any(|(k, _)| k == c);
        let mut classes: Vec<String> = element
            .attr("class")
            .unwrap_or_default()
            .split_whitespace()
            .filter(|c| kept(c) && !(new_stroke && c.ends_with("_Stroke_v2")))
            .map(str::to_owned)
            .collect();
        let fill_class = self.given.fill.as_ref().and_then(|f| f.class.clone());
        for added in [fill_class, new_class].into_iter().flatten() {
            if !classes.contains(&added) {
                classes.push(added);
            }
        }
        classes.sort_by_key(|c| c.ends_with("_Stroke_v2"));
        for class in &classes {
            if !self.used.contains(class) {
                self.used.push(class.clone());
            }
        }
        classes
    }

    /// A painted element filled and stroked (ooxml-edit's loop over `painted`).
    fn paint(&mut self, element: &mut Owned, own_stroke: bool, ancestors: &[Visited]) {
        let given = self.given;
        let values: Vec<Option<String>> = STROKE.iter().map(|n| stated(element, ancestors, n)).collect();
        let value = |name: &str| {
            STROKE
                .iter()
                .position(|n| *n == name)
                .and_then(|i| values.get(i).cloned().flatten())
        };
        let stroked = value("stroke").is_some_and(|s| !s.eq_ignore_ascii_case("none"));
        // E2: an outline colour strokes only what has a stroke; a weight gives every shape
        // one, in the colour given, else the default outline colour (Text 1).
        let (mut new_stroke, mut new_class) = (None, None);
        if let Some(stroke) = given.stroke.as_ref().filter(|_| stroked || self.width.is_some()) {
            new_stroke = Some(stroke.colour.clone());
            new_class = stroke.class.clone();
        } else if self.width.is_some() && !stroked {
            new_stroke = Some(given.default_stroke.0.clone());
            new_class = given.default_stroke.1.clone();
        }
        let classes = self.classes(element, new_stroke.is_some(), new_class);
        let fill_opacity = stated(element, ancestors, "fill-opacity");
        let own_fill = element.attr("fill").map(str::to_owned);
        for name in ["class"]
            .iter()
            .chain(STROKE.iter())
            .chain(["fill", "fill-opacity"].iter())
        {
            element.remove_attr(name);
        }
        if !classes.is_empty() {
            element.set_attr("class", &classes.join(" "));
        }
        if let Some(stroke) = &new_stroke {
            element.set_attr("stroke", stroke);
        } else if let Some(stroke) = value("stroke") {
            element.set_attr("stroke", &stroke);
        } else if !self.had_sheet {
            element.set_attr("stroke", "none");
        }
        let width = self.width.clone().or_else(|| value("stroke-width"));
        element.set_attr("stroke-width", width.as_deref().unwrap_or("1"));
        if own_stroke {
            if let Some(cap) = value("stroke-linecap") {
                element.set_attr("stroke-linecap", &cap);
            }
        } else {
            element.set_attr("stroke-linecap", value("stroke-linecap").as_deref().unwrap_or("butt"));
        }
        element.set_attr(
            "stroke-linejoin",
            value("stroke-linejoin").as_deref().unwrap_or("miter"),
        );
        element.set_attr(
            "stroke-miterlimit",
            value("stroke-miterlimit").as_deref().unwrap_or("4"),
        );
        let stroke_opacity = given.stroke.as_ref().map_or(1.0, |s| s.opacity);
        if new_stroke.is_some() && (own_stroke || (stroke_opacity - 1.0).abs() > 0.0) {
            element.set_attr("stroke-opacity", &number(stroke_opacity)); // E3
        } else if own_stroke || value("stroke-opacity").is_some() {
            element.set_attr("stroke-opacity", value("stroke-opacity").as_deref().unwrap_or("1"));
        }
        if let Some(fill) = &given.fill {
            element.set_attr("fill", &fill.colour);
            element.set_attr("fill-opacity", &number(fill.opacity));
        } else {
            if let Some(own) = &own_fill {
                element.set_attr("fill", own);
            }
            // E2: a shape with no stroke of its own gets its fill-opacity stated.
            if !own_stroke || fill_opacity.is_some() {
                element.set_attr("fill-opacity", fill_opacity.as_deref().unwrap_or("1"));
            }
        }
    }

    /// `element` and everything under it rewritten: style sheets dropped, styles carried,
    /// painted elements painted, in document order.
    fn visit(&mut self, element: &mut Owned, ancestors: &mut Vec<Visited>) -> Result<(), SvgError> {
        let svg = element.name().namespace() == Some(SVG_NS);
        let selected = Selected::of(element);
        let own_stroke = element
            .attr("stroke")
            .map(|s| s.trim().to_lowercase())
            .is_some_and(|s| !s.is_empty() && s != "none" && s != "inherit");
        self.carry(element, &selected, ancestors)?;
        let local = element.local().to_owned();
        let hidden = ancestors.iter().any(|a| a.not_drawn);
        if svg && PAINTED.contains(&local.as_str()) && !hidden {
            self.paint(element, own_stroke, ancestors);
        }
        ancestors.push(Visited {
            selected,
            attributes: plain(element),
            not_drawn: svg && NOT_DRAWN.contains(&local.as_str()),
        });
        let mut place = 0;
        while place < element.len() {
            if element
                .name_at(place)
                .is_some_and(|n| n.local() == "style" && n.namespace() == Some(SVG_NS))
            {
                element.remove_with_space(place);
                continue;
            }
            if let Some(child) = element.at(place) {
                self.visit(child, ancestors)?;
            }
            place += 1;
        }
        ancestors.pop();
        Ok(())
    }
}

/// The text of the `<style>` elements in `root`, in document order (lxml's `.text`: what
/// comes before a child element).
fn style_texts(root: &Element, out: &mut Vec<String>) {
    for node in root.children().iter() {
        if let Node::Element(child) = node {
            if child.name().local() == "style" && child.name().namespace() == Some(SVG_NS) {
                let mut text = String::new();
                for inner in child.children().iter() {
                    match inner {
                        Node::Text(t) => text.push_str(t),
                        _ => break,
                    }
                }
                out.push(text);
            }
            style_texts(child, out);
        }
    }
}

/// Whether anything in `element` is painted (an SVG path, basic shape, text or `use` outside
/// a clip path or mask).
fn paints(element: &Element, hidden: bool) -> bool {
    element.child_elements().any(|child| {
        let svg = child.name().namespace() == Some(SVG_NS);
        let local = child.name().local();
        (svg && !hidden && PAINTED.contains(&local)) || paints(child, hidden || (svg && NOT_DRAWN.contains(&local)))
    })
}

/// Whether `name` is one of PowerPoint's classes (`MsftOfcThm_<slot>_(Fill|Stroke)_v2`).
fn ours(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("MsftOfcThm_") else {
        return false;
    };
    ["_Fill_v2", "_Stroke_v2"].iter().any(|end| {
        rest.strip_suffix(end)
            .is_some_and(|slot| !slot.is_empty() && slot.chars().all(word))
    })
}

/// Set `name` to `rule` in `kept`: in its place where it is there, last otherwise.
fn keep(kept: &mut Vec<(String, String)>, name: &str, rule: String) {
    match kept.iter_mut().find(|(n, _)| n == name) {
        Some(found) => found.1 = rule,
        None => kept.push((name.to_owned(), rule)),
    }
}

/// `data` recoloured as `given` says, as PowerPoint rewrites an SVG (ooxml-edit 0.130's
/// `recolor`, whose notes give each measurement): the root written alone, as lxml's
/// `tostring` writes it.
///
/// # Errors
/// The SVG cannot be read, has nothing to recolour, or has styles that cannot be carried
/// over (a selector beyond tags, classes, ids and descendant or child combinators, an
/// at-rule, a property with no presentation attribute).
pub fn recolour(data: &[u8], given: &Recolour) -> Result<Vec<u8>, SvgError> {
    let tree = parse_svg(data)?;
    let root = tree.root();
    let mut kept: Vec<(String, String)> = Vec::new();
    let mut rules = Vec::new();
    let mut had_sheet = false;
    let mut texts = Vec::new();
    style_texts(root, &mut texts);
    for text in &texts {
        for rule in style_sheet(text)? {
            let name = rule.text.strip_prefix('.').unwrap_or_default();
            if ours(name) {
                let body: String = rule
                    .declarations
                    .iter()
                    .map(|(p, v, _)| format!("\n {p}:{v}; \n"))
                    .collect();
                keep(&mut kept, name, body);
            } else {
                rules.push(rule);
                had_sheet = true;
            }
        }
    }
    if !paints(root, false) {
        return Err(SvgError(
            "the SVG has no shape to recolour (no path, basic shape, text or use element outside a clip path or mask)"
                .to_owned(),
        ));
    }
    for (stroke, paint) in [(false, &given.fill), (true, &given.stroke)] {
        if let Some(paint) = paint {
            let part = if stroke { "_Stroke_v2" } else { "_Fill_v2" };
            kept.retain(|(name, _)| !name.ends_with(part));
            if let Some(class) = &paint.class {
                let property = if stroke { "stroke" } else { "fill" };
                keep(&mut kept, class, format!("\n {property}:{}; \n", paint.colour));
            }
        }
    }
    if let (Some(_), None, (colour, Some(class))) = (given.stroke_width, &given.stroke, &given.default_stroke) {
        keep(&mut kept, class, format!("\n stroke:{colour}; \n"));
    }
    let mut walk = Walk {
        given,
        rules: &rules,
        had_sheet,
        kept: &kept,
        width: given.stroke_width.map(number),
        used: Vec::new(),
    };
    let mut owned = Owned::open(root);
    walk.visit(&mut owned, &mut Vec::new())?;
    let used = walk.used;
    let mut kept: Vec<(String, String)> = kept.into_iter().filter(|(n, _)| used.contains(n)).collect();
    if !kept.is_empty() {
        kept.sort_by_key(|(n, _)| n.ends_with("_Stroke_v2"));
        let text: String = kept.iter().map(|(n, r)| format!(".{n} {{{r}}}\n")).collect();
        let style = Owned::like(owned.name(), "style").with_text(&format!("\n{text}"));
        // first among the root's children, after its own text, its tail a line feed
        let at = owned.first_after_text();
        owned.insert_text(at, "\n");
        owned.insert(at, style);
    }
    Ok(owned.close().write())
}

#[cfg(test)]
#[path = "svg_recolour_tests.rs"]
mod tests;
