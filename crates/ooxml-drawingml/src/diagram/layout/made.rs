//! Owns: a diagram's drawing made from its laid-out presentation tree, shaped as the
//! `dsp:drawing` PowerPoint caches, for a diagram whose file has none (T6d's edits drop it):
//! one `dsp:sp` per node with a shape, in z-order, its box and text box from the geometry,
//! its style from the quick style by the node's style label with the colours definition's
//! colours put in, and its text from the points it presents, set as the `tx` algorithm sets
//! it.
//!
//! Measured from PowerPoint 16.106's saves (the corpus' cached drawings, the T6d decks and
//! probe P1, decision `smartart-drawing-2026-12-08`):
//! - a shape's `dsp:style` is its label's quick style; its fill, line and effect take the
//!   theme style the reference names, `phClr` being the label's fill, line and effect colour
//!   (the text colours, `txFillClrLst`, are not used: the font reference keeps its own);
//! - a colour list's `meth` `repeat` gives the n-th node the n-th colour, going round
//!   (diagnosing-problems' colorful list: five colours over eight nodes; `cycle` is taken
//!   alike, unmeasured), and `span` (where `meth` is unstated) moves from the first
//!   colour to the next by `hueOff`, `satOff`, `lumOff` and `alphaOff` in HSL, the node's
//!   index over its count less one (pptarena-085's vList5: accent3 to accent4, hue +187.5°
//!   at the fifth node; the hue by its plain difference, [`offsets`]);
//! - a fill, line or effect set by hand is drawn over the style: the data point's own `spPr`
//!   on the node that presents that point first (list1's `childText` takes its first
//!   child's line), the presentation point's over it (pptarena-009's Office 2007 fills); the layout's adjustments are written as the
//!   preset's guides (`dgm:adj` 0.1: `adj` `val 10000`);
//! - a node whose shape hides its geometry (`hideGeom`) is not drawn; its text is drawn in
//!   the drawn shape of the same point that has no text of its own (lProcess2's `textNode`
//!   on `aNode`);
//! - shapes are drawn depth first, each moved by its shape's `zOrderOff` among all the
//!   presentation nodes (list1's `childText`, -2; hierarchy6's background, -999, behind all);
//! - text: the body's margins from the layout, anchored `ctr` (`txAnchorVert`) or, for text
//!   that is all bulleted, `t` (`txAnchorVertCh`); every paragraph at 90 % line spacing; a
//!   node's own level aligned by `parTxLTRAlign` (`ctr` where unstated) with 35 % after, a
//!   bulleted level by `chTxLTRAlign` (`l`) with `lnSpAfChP` (15 %) after and a `•` hanging by
//!   its indent, 0.75 of its size plus 1.5 pt rounded down to sixteenths of an inch (16 and
//!   17 pt: 13.5 pt; 25 and 27 pt: 18 pt; 28 pt: 22.5 pt), at most 22.5 pt (51 pt); right-to-left paragraphs by the `RTL` parameters (`r`); tab stops every 3.5
//!   times the size; runs as the data point states them, at the fitted size (a `custT` point
//!   keeps its own, and its indent and tab stops follow it: decision
//!   `custT-sized-fields-2026-12-08`) with `kern` 1200.
//!
//! Must not: lay out ([`super::geometry`]), resolve a theme, or paint.

use super::geometry::{Geometry, Placed};
use super::points::DataModel;
use super::presentation::Presentation;
use super::text::{TextStyle, UNFITTED_SIZE};
use ooxml_schema::a::NS_A;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::{Element, Tree};
use std::collections::HashMap;
use std::sync::Arc;

/// The namespace of a cached drawing.
pub const NS_DSP: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
/// EMU per point.
const EMU_PER_PT: f64 = 12_700.0;
/// A paragraph's default tab stops, of its size.
const TAB_STOPS: f64 = 3.5;
/// A bulleted paragraph's indent, of its size, plus [`BULLET_INDENT_PT`] (`text.rs`).
const BULLET_INDENT: f64 = 0.75;
/// See [`BULLET_INDENT`].
const BULLET_INDENT_PT: f64 = 1.5;
/// A drawn bullet's indent is a whole number of these, points (1/16 inch), rounded down.
const BULLET_STEP_PT: f64 = 4.5;
/// The most steps a drawn bullet's indent takes (28 pt and 51 pt text: 22.5 pt).
const BULLET_STEPS: f64 = 5.0;
/// The space after a bulleted paragraph where `lnSpAfChP` is unstated, percent.
const SPACE_AFTER_CHILD: f64 = 15.0;
/// The space after a paragraph of the node's own level, percent.
const SPACE_AFTER_OWN: f64 = 35.0;

/// The quick style (`dgm:styleDef`) and the colours definition (`dgm:colorsDef`) a diagram
/// names.
#[derive(Debug, Clone, Copy, Default)]
pub struct Looks<'e> {
    /// The quick style's root.
    pub quick_style: Option<&'e Element>,
    /// The colours definition's root.
    pub colours: Option<&'e Element>,
    /// The theme's line styles (`a:lnStyleLst`).
    pub line_styles: Option<&'e Element>,
}

/// What a colour element resolves to, red, green, blue and alpha 0–1 (the theme's, under the
/// slide's colour map); `None` where it does not resolve.
pub type ColourOf<'c> = &'c dyn Fn(&Element) -> Option<[f64; 4]>;

/// The drawing of the diagram whose data model is `model` (read as `data`), presented as `p`
/// and laid out as `g`, styled by `looks`: a `dsp:drawing` tree.
#[must_use]
pub fn drawing(
    model: &Element,
    data: &DataModel<'_>,
    p: &Presentation<'_, '_>,
    g: &Geometry,
    looks: Looks<'_>,
    colour_of: ColourOf<'_>,
) -> Tree {
    let made = Made {
        p,
        data,
        g,
        looks,
        colour_of,
        points: saved_points(model),
    };
    let dsp = |name: &str| Owned::named(Some("dsp"), name, Some(NS_DSP));
    let mut tree = dsp("spTree").with(
        dsp("nvGrpSpPr")
            .with(dsp("cNvPr").with_attr("id", "0").with_attr("name", ""))
            .with(dsp("cNvGrpSpPr")),
    );
    tree.push(dsp("grpSpPr"));
    let order = made.order();
    let texts = made.text_owners(&order);
    for &n in &order {
        let text = texts.get(&n).copied().or_else(|| made.is_text(n).then_some(n));
        if let Some(sp) = made.shape(n, text) {
            tree.push(sp);
        }
    }
    let root = dsp("drawing").declaring("dsp", NS_DSP).declaring("a", NS_A).with(tree);
    Tree::from_root(Arc::new(root.close()))
}

/// The presentation points of a data model, by their `prSet`.
fn saved_points(model: &Element) -> HashMap<*const Element, &Element> {
    child(model, "ptLst")
        .into_iter()
        .flat_map(elements)
        .filter(|pt| attr(pt, "type") == Some("pres"))
        .filter_map(|pt| Some((std::ptr::from_ref(child(pt, "prSet")?), pt)))
        .collect()
}

struct Made<'a, 'd, 'e> {
    p: &'a Presentation<'d, 'e>,
    data: &'a DataModel<'e>,
    g: &'a Geometry,
    looks: Looks<'a>,
    colour_of: ColourOf<'a>,
    points: HashMap<*const Element, &'a Element>,
}

fn a(name: &str) -> Owned {
    Owned::named(Some("a"), name, Some(NS_A))
}

/// A connector's line as PowerPoint writes it: a custom geometry of one open path, its text
/// rectangle empty.
fn custom_geometry(path: &[(f64, f64)]) -> Owned {
    let mut line = a("path");
    for (k, &(x, y)) in path.iter().enumerate() {
        let point = a("pt").with_attr("x", &emu(x)).with_attr("y", &emu(y));
        line.push(a(if k == 0 { "moveTo" } else { "lnTo" }).with(point));
    }
    let rect = ["l", "t", "r", "b"]
        .iter()
        .fold(a("rect"), |r, side| r.with_attr(side, "0"));
    a("custGeom")
        .with(a("avLst"))
        .with(a("gdLst"))
        .with(a("ahLst"))
        .with(a("cxnLst"))
        .with(rect)
        .with(a("pathLst").with(line))
}

fn emu(v: f64) -> String {
    format!("{}", v.round() as i64)
}

impl Made<'_, '_, '_> {
    fn placed(&self, n: usize) -> Option<&Placed> {
        self.g.nodes.get(n)?.as_ref()
    }

    fn is_text(&self, n: usize) -> bool {
        self.p
            .resolved
            .get(n)
            .and_then(|r| r.algorithm)
            .is_some_and(|a| a.kind == "tx")
    }

    /// Whether `n` is drawn: it has a box and a shape that shows its geometry (a connector:
    /// its line).
    fn drawn(&self, n: usize) -> bool {
        let shape = self.p.resolved.get(n).and_then(|r| r.shape);
        self.placed(n).is_some_and(|p| {
            shape.is_some_and(|s| {
                !s.hide_geometry
                    && s.kind
                        .as_deref()
                        .is_some_and(|k| k != "none" && (k != "conn" || p.path.is_some()))
            })
        })
    }

    /// The nodes in drawing order: the presentation nodes depth first, each in turn moved by
    /// its shape's `zOrderOff` among them all, drawn or not (list1's `childText`, -2, before
    /// its `parentLin`; hierarchy6's background rectangles, -999, behind everything one after
    /// another, the last hindmost), then those drawn.
    fn order(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![0];
        while let Some(n) = stack.pop() {
            out.push(n);
            if let Some(node) = self.p.tree.nodes.get(n) {
                stack.extend(node.children.iter().rev());
            }
        }
        for n in out.clone() {
            let offset = self
                .p
                .resolved
                .get(n)
                .and_then(|r| r.shape)
                .map_or(0, |s| s.z_order_offset);
            let Some(at) = out.iter().position(|&m| m == n).filter(|_| offset != 0) else {
                continue;
            };
            out.remove(at);
            let to = (at as i64 + offset).clamp(0, out.len() as i64);
            out.insert(usize::try_from(to).unwrap_or(0), n);
        }
        out.retain(|&n| self.drawn(n));
        out
    }

    /// The text nodes not drawn themselves, by the drawn shape that shows their text: the
    /// first drawn node of the same point without text of its own.
    fn text_owners(&self, order: &[usize]) -> HashMap<usize, usize> {
        let mut owners = HashMap::new();
        for n in (0..self.p.tree.nodes.len()).filter(|&n| self.is_text(n) && !self.drawn(n)) {
            let Some(assoc) = self.p.tree.nodes.get(n).map(|x| &x.assoc) else {
                continue;
            };
            let host = order.iter().copied().find(|&m| {
                !self.is_text(m)
                    && !owners.contains_key(&m)
                    && self.p.tree.nodes.get(m).is_some_and(|x| &x.assoc == assoc)
            });
            if let Some(m) = host {
                owners.insert(m, n);
            }
        }
        owners
    }

    fn shape(&self, n: usize, text: Option<usize>) -> Option<Owned> {
        let placed = self.placed(n)?;
        let resolved = self.p.resolved.get(n)?;
        let kind = resolved.shape.and_then(|s| s.kind.as_deref())?;
        let saved = resolved
            .saved
            .and_then(|s| self.points.get(&std::ptr::from_ref(s)))
            .copied();
        let dsp = |name: &str| Owned::named(Some("dsp"), name, Some(NS_DSP));
        let mut sp = dsp("sp").with_attr(
            "modelId",
            saved
                .and_then(|pt| attr(pt, "modelId"))
                .unwrap_or(&self.p.tree.nodes.get(n)?.assoc),
        );
        sp.push(
            dsp("nvSpPr")
                .with(dsp("cNvPr").with_attr("id", "0").with_attr("name", ""))
                .with(dsp("cNvSpPr")),
        );
        let mut properties = dsp("spPr").with(xfrm(a("xfrm"), &placed.frame, placed.rotation));
        let mut adjusted = a("avLst");
        let names = crate::presets::preset(kind).map_or(&[][..], |p| &p.adjustments[..]);
        for (idx, value) in resolved.shape.map_or(&[][..], |s| &s.adjustments[..]) {
            let name = usize::try_from(*idx - 1).ok().and_then(|i| names.get(i));
            if let Some((name, _)) = name {
                let formula = format!("val {}", (value * 100_000.0).round() as i64);
                adjusted.push(a("gd").with_attr("name", name).with_attr("fmla", &formula));
            }
        }
        properties.push(match &placed.path {
            Some(path) if kind == "conn" => custom_geometry(path),
            _ => a("prstGeom").with_attr("prst", kind).with(adjusted),
        });
        // a fill, line or effect set by hand: on the first data point the node presents, over
        // it on the presentation point
        let node = self.p.tree.nodes.get(n)?;
        let own = node
            .presents
            .first()
            .and_then(|(id, _)| self.data.points.iter().find(|pt| pt.id == id.as_str()))
            .map(|pt| pt.element);
        let presented = set_by_hand(saved);
        let mut by_hand: Vec<&Element> = set_by_hand(own)
            .into_iter()
            .filter(|e| !presented.iter().any(|p| kind_of(p) == kind_of(e)))
            .collect();
        by_hand.extend(presented);
        let style = self.style(n);
        // a style naming no fill (or line) is written as none, as PowerPoint writes it
        let quick = self.quick_style(n);
        let unstyled = |name: &str| {
            quick
                .and_then(|q| child(q, name))
                .is_some_and(|r| attr(r, "idx") == Some("0"))
        };
        if unstyled("fillRef") && !by_hand.iter().any(|e| local(e).ends_with("Fill")) {
            properties.push(a("noFill"));
        }
        for e in &by_hand {
            properties.push(Owned::open(e));
        }
        if !by_hand.iter().any(|e| local(e) == "ln") {
            if unstyled("lnRef") {
                properties.push(a("ln").with(a("noFill")));
            } else if let Some(line) = self.theme_line(n) {
                properties.push(line);
            }
        }
        if let Some(shape) = self.shape_3d(n).filter(|_| !by_hand.iter().any(|e| local(e) == "sp3d")) {
            properties.push(shape);
        }
        sp.push(properties);
        if let Some(style) = style {
            sp.push(style);
        }
        let text = text.and_then(|t| Some((t, self.placed(t)?)));
        if let Some((t, at)) = text {
            sp.push(self.body(t, at));
            if let Some(rect) = &at.text {
                sp.push(xfrm(dsp("txXfrm"), rect, -placed.rotation));
            }
        }
        Some(sp)
    }

    /// The quick style (`dgm:style`) of the node's label.
    fn quick_style(&self, n: usize) -> Option<&Element> {
        let label = self.p.tree.nodes.get(n)?.style.as_ref()?;
        child(labelled(self.looks.quick_style, &label.label)?, "style")
    }

    /// The colour the colours definition's list `list` gives node `n` by its label.
    fn label_colour(&self, n: usize, list: &str) -> Option<Owned> {
        let label = self.p.tree.nodes.get(n)?.style.as_ref()?;
        let colours = labelled(self.looks.colours, &label.label)?;
        self.pick(child(colours, list)?, label.index, label.count)
    }

    /// The theme line style the node's `lnRef` names, written out as PowerPoint writes it:
    /// a solid `phClr` line takes the label's line colour without the style's modifiers
    /// (pptarena-019's pyramid2 and hierarchy6 under an Office 2007 theme, its line style 1
    /// `phClr` shaded 95 % and saturated 105 %: saved as the plain colour).
    fn theme_line(&self, n: usize) -> Option<Owned> {
        let reference = child(self.quick_style(n)?, "lnRef")?;
        let idx: usize = attr(reference, "idx")?.parse().ok()?;
        let stated = elements(self.looks.line_styles?).nth(idx.checked_sub(1)?)?;
        let fill = child(stated, "solidFill")?;
        let placeholder = elements(fill).next().is_some_and(|c| attr(c, "val") == Some("phClr"));
        if !placeholder {
            return None;
        }
        let colour = self.label_colour(n, "linClrLst")?;
        let mut line = Owned::open(stated);
        let place = line.place("solidFill")?;
        line.remove(place);
        line.insert(place, a("solidFill").with(colour));
        Some(line)
    }

    /// The node's label's 3-D (`dgm:sp3d`) as PowerPoint writes it into the drawing: an
    /// `a:sp3d` last in the shape's properties, where the label states any (pptarena-023's
    /// cached drawing of the quick style 3d6: its labels' bevels and material, and no scene; a
    /// flat style's empty `dgm:sp3d` is not written).
    fn shape_3d(&self, n: usize) -> Option<Owned> {
        let label = self.p.tree.nodes.get(n)?.style.as_ref()?;
        let stated = child(labelled(self.looks.quick_style, &label.label)?, "sp3d")?;
        if stated.attributes().is_empty() && elements(stated).next().is_none() {
            return None;
        }
        let mut shape = a("sp3d");
        for attribute in stated.attributes() {
            shape = shape.with_attr(attribute.name.local(), &attribute.value);
        }
        for part in elements(stated) {
            shape.push(Owned::open(part));
        }
        Some(shape)
    }

    /// The node's `dsp:style`: its label's quick style, its colours put in.
    fn style(&self, n: usize) -> Option<Owned> {
        let label = self.p.tree.nodes.get(n)?.style.as_ref()?;
        let quick = self.quick_style(n)?;
        let colours = labelled(self.looks.colours, &label.label);
        let mut style = Owned::named(Some("dsp"), "style", Some(NS_DSP));
        for reference in elements(quick) {
            let list = match local(reference) {
                "lnRef" => "linClrLst",
                "fillRef" => "fillClrLst",
                "effectRef" => "effectClrLst",
                _ => "",
            };
            let colour = colours
                .and_then(|c| child(c, list))
                .and_then(|l| self.pick(l, label.index, label.count));
            style.push(match colour {
                Some(colour) => Owned::like(reference.name(), local(reference))
                    .with_attr("idx", attr(reference, "idx").unwrap_or("0"))
                    .with(colour),
                None => Owned::open(reference),
            });
        }
        Some(style)
    }

    /// The colour of a list for the `index`-th of `count` nodes (see the module).
    fn pick(&self, list: &Element, index: usize, count: usize) -> Option<Owned> {
        let colours: Vec<&Element> = elements(list).collect();
        let last = colours.len().checked_sub(1)?;
        match attr(list, "meth").unwrap_or("span") {
            "repeat" | "cycle" => colours.get(index % colours.len()).map(|c| Owned::open(c)),
            _ => {
                let t = if count > 1 {
                    index as f64 / (count - 1) as f64
                } else {
                    0.0
                } * last as f64;
                let from = (t.floor() as usize).min(last);
                let (first, next) = (colours.get(from)?, colours.get((from + 1).min(last))?);
                let mut out = Owned::open(first);
                let offsets = (from < last)
                    .then(|| Some(((self.colour_of)(first)?, (self.colour_of)(next)?)))
                    .flatten()
                    .map_or([0.0; 4], |(x, y)| offsets(x, y, t - from as f64));
                for (name, value) in ["hueOff", "satOff", "lumOff", "alphaOff"].iter().zip(offsets) {
                    out.push(a(name).with_attr("val", &format!("{}", value.round() as i64)));
                }
                Some(out)
            }
        }
    }

    /// The paragraphs node `t` shows, set as the `tx` algorithm sets them, whether those with
    /// text are all bulleted, and whether any has text: each presented point's paragraphs with
    /// text, a point without text keeping its place with its first paragraph, empty (probe
    /// `bullet-empty`, decision `custT-sized-fields-2026-12-08`); a node without text shows
    /// its first point's.
    fn paragraphs<'p>(
        &self,
        t: usize,
        style: &TextStyle,
        param: &dyn Fn(&str) -> Option<&'p str>,
    ) -> (Vec<Owned>, bool, bool) {
        let node = self.p.tree.nodes.get(t);
        let own = node
            .and_then(|x| self.data.points.iter().position(|pt| pt.id == x.assoc))
            .map_or(0, |at| self.data.depth(at));
        let mut paragraphs = Vec::new();
        let (mut all_bulleted, mut has_text) = (true, false);
        let points: Vec<(usize, bool)> = node
            .into_iter()
            .flat_map(|x| &x.presents)
            .filter_map(|(id, _)| self.data.points.iter().position(|pt| pt.id == id.as_str()))
            .filter_map(|at| {
                let by_hand = child(self.data.point(at)?.element, "prSet")
                    .and_then(|s| attr(s, "custT"))
                    .is_some_and(|v| v == "1" || v == "true");
                Some((at, by_hand))
            })
            .collect();
        let mixed = points.iter().any(|&(_, by_hand)| by_hand);
        for (at, by_hand) in points {
            let Some(point) = self.data.point(at) else { continue };
            // a `custT` point whose runs state no size is written at the unfitted size
            // (decision `custT-unsized-run-2026-12-08`)
            let by_hand = by_hand && child(point.element, "t").is_some_and(super::text::states_size);
            let level = self.data.depth(at).saturating_sub(own);
            let bulleted = style.bullet_level.is_some_and(|b| level >= b);
            let all: Vec<&Element> = child(point.element, "t")
                .into_iter()
                .flat_map(elements)
                .filter(|e| local(e) == "p")
                .collect();
            let text: Vec<&Element> = all
                .iter()
                .copied()
                .filter(|p| !crate::read::text::paragraph_text(p).trim().is_empty())
                .collect();
            all_bulleted &= text.is_empty() || bulleted;
            has_text |= !text.is_empty();
            let shown = if text.is_empty() {
                all.into_iter().take(1).collect()
            } else {
                text
            };
            paragraphs.extend(
                shown
                    .into_iter()
                    .map(|p| paragraph(p, level, (bulleted, by_hand, mixed), style, param)),
            );
        }
        if !has_text {
            paragraphs.truncate(1);
        }
        (paragraphs, all_bulleted, has_text)
    }

    /// The `dsp:txBody` of text node `t`.
    fn body(&self, t: usize, at: &Placed) -> Owned {
        let style = at.style.unwrap_or(TextStyle {
            primary: 65.0,
            secondary: None,
            bullet_level: None,
            space_after_child: None,
        });
        let param = |name: &str| {
            self.p
                .resolved
                .get(t)
                .and_then(|r| r.algorithm)
                .and_then(|a| a.params.iter().find(|(n, _)| n == name))
                .map(|(_, v)| v.as_str())
        };
        let (paragraphs, all_bulleted, has_text) = self.paragraphs(t, &style, &param);
        let anchor = if all_bulleted && has_text {
            param("txAnchorVertCh").unwrap_or("t")
        } else {
            param("txAnchorVert").unwrap_or("mid")
        };
        let [l, top, r, bottom] = at.margins.unwrap_or_default();
        let mut body = a("bodyPr");
        for (name, value) in [
            ("spcFirstLastPara", "0"),
            ("vert", "horz"),
            ("wrap", "square"),
            ("lIns", &emu(l)),
            ("tIns", &emu(top)),
            ("rIns", &emu(r)),
            ("bIns", &emu(bottom)),
            ("numCol", "1"),
            ("spcCol", "1270"),
            ("anchor", if anchor == "mid" { "ctr" } else { anchor }),
            ("anchorCtr", "0"),
        ] {
            body.set_attr(name, value);
        }
        let mut out = Owned::named(Some("dsp"), "txBody", Some(NS_DSP))
            .with(body.with(a("noAutofit")))
            .with(a("lstStyle"));
        if paragraphs.is_empty() {
            out.push(a("p"));
        }
        for p in paragraphs {
            out.push(p);
        }
        out
    }
}

/// The fill, line and effects a point's `spPr` sets (its frame and geometry left out).
fn set_by_hand(point: Option<&Element>) -> Vec<&Element> {
    point
        .and_then(|pt| child(pt, "spPr"))
        .into_iter()
        .flat_map(elements)
        .filter(|e| local(e) != "xfrm" && !local(e).ends_with("Geom"))
        .collect()
}

/// What a `spPr` child sets: `Fill` for any fill, else its name.
fn kind_of(e: &Element) -> &str {
    if local(e).ends_with("Fill") {
        "Fill"
    } else {
        local(e)
    }
}

/// The `dgm:styleLbl` named `label` in a quick style or colours definition.
fn labelled<'e>(root: Option<&'e Element>, label: &str) -> Option<&'e Element> {
    root.into_iter()
        .flat_map(elements)
        .find(|e| local(e) == "styleLbl" && attr(e, "name") == Some(label))
}

/// What a point's paragraph properties set by hand stand over the made ones: its alignment,
/// indents and spacing (pptarena-019's hierarchy6, `algn` `l` and `spcAft` 0 pt).
fn keep_stated(properties: &mut Owned, stated: &Element) {
    for (name, value) in ["algn", "marL", "indent", "defTabSz"]
        .iter()
        .filter_map(|n| Some((*n, attr(stated, n)?)))
    {
        properties.set_attr(name, value);
    }
    for e in elements(stated) {
        match properties.place(local(e)) {
            Some(place) => {
                properties.remove(place);
                properties.insert(place, Owned::open(e));
            }
            None => properties.push(Owned::open(e)),
        }
    }
}

/// A paragraph of a data point set by the `tx` algorithm. Its indent and tab stops follow
/// its size: a `custT` point's first run's `sz`, else the fitted size (decision
/// `custT-sized-fields-2026-12-08`); a `custT` point's runs keep their `sz` as written, none
/// where they state none.
fn paragraph<'p>(
    p: &Element,
    level: usize,
    (bulleted, by_hand, mixed): (bool, bool, bool),
    style: &TextStyle,
    param: &dyn Fn(&str) -> Option<&'p str>,
) -> Owned {
    // beside text sized by hand, text that is not is set at a fixed size
    let fitted = if mixed { UNFITTED_SIZE } else { style.size(level) };
    let size = elements(p)
        .find(|e| local(e) == "r")
        .and_then(|r| child(r, "rPr"))
        .and_then(|r| attr(r, "sz"))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|_| by_hand)
        .map_or(fitted, |v| v / 100.0);
    let stated = elements(p).find(|e| local(e) == "pPr");
    let rtl = stated
        .and_then(|s| attr(s, "rtl"))
        .is_some_and(|v| v == "1" || v == "true");
    let align = match (level > 0 || bulleted, rtl) {
        (false, false) => param("parTxLTRAlign").unwrap_or("ctr"),
        (false, true) => param("parTxRTLAlign").unwrap_or("ctr"),
        (true, false) => param("chTxLTRAlign").unwrap_or("l"),
        (true, true) => param("chTxRTLAlign").unwrap_or("r"),
    };
    let indent = if bulleted {
        let steps = ((size * BULLET_INDENT + BULLET_INDENT_PT) / BULLET_STEP_PT + 1e-9)
            .floor()
            .min(BULLET_STEPS);
        steps * BULLET_STEP_PT * EMU_PER_PT
    } else {
        0.0
    };
    let mut properties = a("pPr")
        .with_attr("marL", &emu(indent))
        .with_attr("lvl", &level.to_string())
        .with_attr("indent", &emu(-indent))
        .with_attr("algn", align)
        .with_attr("defTabSz", &emu(size * TAB_STOPS * EMU_PER_PT));
    if rtl {
        properties.set_attr("rtl", "1");
    }

    let after = if bulleted {
        style.space_after_child.unwrap_or(SPACE_AFTER_CHILD)
    } else {
        SPACE_AFTER_OWN
    };
    let percent = |name: &str, v: f64| a(name).with(a("spcPct").with_attr("val", &emu(v * 1000.0)));
    properties.push(percent("lnSpc", 90.0));
    properties.push(percent("spcBef", 0.0));
    properties.push(percent("spcAft", after));
    properties.push(if bulleted {
        a("buChar").with_attr("char", "\u{2022}")
    } else {
        a("buNone")
    });
    if let Some(stated) = stated {
        keep_stated(&mut properties, stated);
    }
    let mut out = a("p").with(properties);
    for e in elements(p).filter(|e| local(e) != "pPr") {
        let mut e = Owned::open(e);
        let sized = |r: &mut Owned| {
            if !by_hand {
                r.set_attr("sz", &emu(fitted * 100.0));
            }
            r.set_attr("kern", "1200");
        };
        match e.local() {
            "r" | "fld" | "br" => {
                let r = e.child_or_insert("rPr", None, || a("rPr"));
                sized(r);
            }
            "endParaRPr" => sized(&mut e),
            _ => {}
        }
        out.push(e);
    }
    out
}

/// `name` holding `a:off` and `a:ext` for `rect`, turned `rotation` degrees.
fn xfrm(mut name: Owned, rect: &super::geometry::Rect, rotation: f64) -> Owned {
    if rotation.abs() > 1e-9 {
        name.set_attr("rot", &emu(rotation * 60_000.0));
    }
    name.with(a("off").with_attr("x", &emu(rect.x)).with_attr("y", &emu(rect.y)))
        .with(
            a("ext")
                .with_attr("cx", &emu(rect.width))
                .with_attr("cy", &emu(rect.height)),
        )
}

/// Hue, saturation and lightness (0–1) of red, green and blue (0–1).
fn hsl([r, g, b, _]: [f64; 4]) -> [f64; 3] {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d <= 0.0 {
        return [0.0, 0.0, l];
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < f64::EPSILON {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < f64::EPSILON {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, s, l]
}

/// The `hueOff`, `satOff`, `lumOff` and `alphaOff` from colour `x` to `y` at `t` (0–1): the
/// hue moves by the plain difference, never round the circle (pptarena-085: +187.5° from
/// 79.6° to 267.1°; pptarena-023: -74.4° from 267.1° to 192.7°; `hueDir` makes no difference
/// in either, both `cw`).
fn offsets(x: [f64; 4], y: [f64; 4], t: f64) -> [f64; 4] {
    let ([hx, sx, lx], [hy, sy, ly]) = (hsl(x), hsl(y));
    [
        (hy - hx) * 360.0 * 60_000.0 * t,
        (sy - sx) * 100_000.0 * t,
        (ly - lx) * 100_000.0 * t,
        (y[3] - x[3]) * 100_000.0 * t,
    ]
}

#[cfg(test)]
mod tests {
    use super::offsets;

    /// pptarena-085's vList5: accent3 (9BBB59) to accent4 (8064A2) over five nodes, the
    /// fifth's offsets as PowerPoint saves them; and pptarena-023's, the hue going down.
    #[test]
    fn span_offsets_follow_powerpoint() {
        let rgb = |h: u32| {
            let c = |s: u32| f64::from((h >> s) & 0xFF) / 255.0;
            [c(16), c(8), c(0), 1.0]
        };
        let o = offsets(rgb(0x9B_BB59), rgb(0x80_64A2), 1.0);
        assert!((o[0] - 11_250_264.0).abs() < 100.0, "{o:?}");
        assert!((o[1] + 16_880.0).abs() < 2.0, "{o:?}");
        assert!((o[2] + 2_745.0).abs() < 2.0, "{o:?}");
        assert_eq!(o[3], 0.0);
        // pptarena-023's target1: accent4 to accent5 (4BACC6), the hue going down
        let o = offsets(rgb(0x80_64A2), rgb(0x4B_ACC6), 1.0);
        assert!((o[0] + 4_464_770.0).abs() < 1_000.0, "{o:?}");
    }
}
