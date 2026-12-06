//! A deck's SmartArt geometry laid out by `ooxml-drawingml`'s layout interpreter
//! (`diagram::layout::geometry`) from the data model, the layout definition and the frame,
//! against the cached drawing PowerPoint saved (R3c-4b's case C2): each drawn shape matched to
//! its presentation node by the saved presentation point, its box (`a:xfrm`), text box
//! (`dsp:txXfrm`) and font size compared at the design's tolerances. Used by the repository's
//! decks' test and by `diagram-geometry` over any folder of decks.

use crate::slides_diagrams::{diagrams, DiagramParts};
use crate::slides_text::MEASURE;
use ooxml_drawingml::diagram::drawing::drawing_part;
use ooxml_drawingml::diagram::layout::{geometry, presentation, DataModel, LayoutDef, Measuring, Placed, Rect};
use ooxml_opc::Package;
use ooxml_text::Faces;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::Element;
use std::collections::HashMap;

/// T1: geometry not driven by text, EMU (rounding only).
pub const T1: f64 = 2.0;
/// T2: an edge driven by text, at least this, EMU (1 pt).
pub const T2_FLOOR: f64 = 12_700.0;
/// T2: an edge driven by text, at least this of the diagram's extent on that axis.
pub const T2_SHARE: f64 = 0.005;

/// One drawn shape compared.
#[derive(Debug, Clone)]
pub struct ShapeCompared {
    /// Its presentation node's name.
    pub name: String,
    /// PowerPoint's box, rotation, text box and largest font size.
    pub saved: (Rect, f64, Option<Rect>, Option<f64>),
    /// Ours (`None`: no node matched or the node has no box).
    pub ours: Option<Placed>,
}

/// How far a box is from another, EMU per edge: `[left, top, right, bottom]`.
fn edges(a: Rect, b: Rect) -> [f64; 4] {
    [
        (a.x - b.x).abs(),
        (a.y - b.y).abs(),
        (a.x + a.width - b.x - b.width).abs(),
        (a.y + a.height - b.y - b.height).abs(),
    ]
}

impl ShapeCompared {
    /// The largest edge difference of the box and the text box, EMU, by axis `(x, y)`
    /// (infinite where nothing matched).
    #[must_use]
    pub fn worst(&self) -> (f64, f64) {
        let Some(ours) = &self.ours else {
            return (f64::INFINITY, f64::INFINITY);
        };
        let mut x: f64 = 0.0;
        let mut y: f64 = 0.0;
        let mut take = |e: [f64; 4]| {
            x = x.max(e[0]).max(e[2]);
            y = y.max(e[1]).max(e[3]);
        };
        take(edges(self.saved.0, ours.frame));
        match (self.saved.2, ours.text) {
            (Some(a), Some(b)) => take(edges(a, b)),
            (None, None) => {}
            _ => return (f64::INFINITY, f64::INFINITY),
        }
        (x, y)
    }

    /// The font size difference, points (0 where neither has text).
    #[must_use]
    pub fn font_step(&self) -> f64 {
        match (self.saved.3, self.ours.as_ref().and_then(|o| o.font_size)) {
            (Some(a), Some(b)) => (a - b).abs(),
            _ => 0.0,
        }
    }
}

/// One diagram's geometry compared.
#[derive(Debug, Clone)]
pub struct GeometryCompared {
    /// The diagram.
    pub parts: DiagramParts,
    /// Its drawn shapes, in the drawing's order.
    pub shapes: Vec<ShapeCompared>,
    /// Why nothing was compared.
    pub missing: Option<String>,
}

/// How a diagram's geometry stands against the tolerances.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Every edge within ±2 EMU, every font size equal.
    T1,
    /// Every edge within max(1 pt, 0.5 % of the extent), every font size within a step.
    T2,
    /// Outside both.
    Off,
}

impl GeometryCompared {
    /// The verdict.
    #[must_use]
    pub fn verdict(&self) -> Verdict {
        if self.missing.is_some() || self.shapes.is_empty() {
            return Verdict::Off;
        }
        let (w, h) = self.parts.size;
        let (tx, ty) = (T2_FLOOR.max(T2_SHARE * w), T2_FLOOR.max(T2_SHARE * h));
        let mut verdict = Verdict::T1;
        for s in &self.shapes {
            let (x, y) = s.worst();
            let step = s.font_step();
            if x <= T1 && y <= T1 && step == 0.0 {
                continue;
            }
            if x <= tx && y <= ty && step <= 1.0 {
                verdict = Verdict::T2;
            } else {
                return Verdict::Off;
            }
        }
        verdict
    }
}

fn number(e: &Element, name: &str) -> f64 {
    attr(e, name).and_then(|v| v.parse().ok()).unwrap_or(0.0)
}

fn xfrm(e: Option<&Element>) -> Option<(Rect, f64)> {
    let e = e?;
    let off = child(e, "off")?;
    let ext = child(e, "ext")?;
    let rect = Rect {
        x: number(off, "x"),
        y: number(off, "y"),
        width: number(ext, "cx"),
        height: number(ext, "cy"),
    };
    Some((rect, number(e, "rot") / 60_000.0))
}

fn largest_size(e: &Element) -> Option<f64> {
    let mut best: Option<f64> = None;
    let mut stack = vec![e];
    while let Some(n) = stack.pop() {
        if let Some(sz) = attr(n, "sz").and_then(|v| v.parse::<f64>().ok()) {
            if matches!(local(n), "rPr" | "endParaRPr") {
                best = Some(best.map_or(sz / 100.0, |b: f64| b.max(sz / 100.0)));
            }
        }
        stack.extend(elements(n));
    }
    best
}

/// The theme font script a language's text takes its East Asian or complex-script face from.
fn script_of(lang: &str) -> Option<&'static str> {
    let prefix = lang.split('-').next().unwrap_or_default();
    Some(match (prefix, lang) {
        ("ko", _) => "Hang",
        ("ja", _) => "Jpan",
        ("zh", "zh-TW" | "zh-HK" | "zh-MO") => "Hant",
        ("zh", _) => "Hans",
        ("ar" | "fa" | "ur", _) => "Arab",
        ("he" | "yi", _) => "Hebr",
        ("th", _) => "Thai",
        _ => return None,
    })
}

/// The first language of the data model's text that takes a script face of its own.
fn text_script(root: &Element) -> Option<&'static str> {
    let mut stack: Vec<&Element> = vec![root];
    while let Some(n) = stack.pop() {
        if local(n) == "rPr" {
            if let Some(script) = attr(n, "lang").and_then(script_of) {
                return Some(script);
            }
        }
        stack.extend(elements(n));
    }
    None
}

/// The theme's minor font faces for `owner` (slide, its layout, its master, the theme): the
/// East Asian and complex-script ones from the font for `script` where the slot is empty.
fn minor_faces(
    package: &Package,
    owner: &str,
    script: Option<&str>,
) -> (Option<String>, Option<String>, Option<String>) {
    let follow = |from: &str, kind: &str| {
        package
            .relationships(from)
            .ok()?
            .iter()
            .find(|r| r.rel_type.ends_with(kind))
            .and_then(|r| r.target_part.clone())
    };
    let theme = follow(owner, "/slideLayout")
        .and_then(|l| follow(&l, "/slideMaster"))
        .and_then(|m| follow(&m, "/theme"));
    let Some(tree) = theme.and_then(|t| package.tree(&t).ok().flatten()) else {
        return (None, None, None);
    };
    let mut stack: Vec<&Element> = vec![tree.root()];
    while let Some(n) = stack.pop() {
        if local(n) == "minorFont" {
            let face = |name| {
                child(n, name)
                    .and_then(|e| attr(e, "typeface"))
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned)
            };
            let scripted = script.and_then(|script| {
                elements(n)
                    .find(|e| local(e) == "font" && attr(e, "script") == Some(script))
                    .and_then(|e| attr(e, "typeface"))
                    .map(str::to_owned)
            });
            let east_asian = matches!(script, Some("Hang" | "Jpan" | "Hans" | "Hant"));
            let (ea, cs) = if east_asian { (scripted, None) } else { (None, scripted) };
            return (face("latin"), face("ea").or(ea), face("cs").or(cs));
        }
        stack.extend(elements(n));
    }
    (None, None, None)
}

/// Every diagram of `package` with a cached drawing, its geometry compared.
#[must_use]
pub fn compare_geometry(package: &Package) -> Vec<GeometryCompared> {
    diagrams(package).into_iter().map(|d| compare(package, d)).collect()
}

fn compare(package: &Package, parts: DiagramParts) -> GeometryCompared {
    let mut out = GeometryCompared {
        parts,
        shapes: Vec::new(),
        missing: None,
    };
    let parts = &out.parts;
    let drawing = drawing_part(package, &parts.owner, &parts.data);
    let trees = (
        package.tree(&parts.data).ok().flatten(),
        package.tree(&parts.layout).ok().flatten(),
        drawing.and_then(|d| package.tree(&d).ok().flatten()),
    );
    let (Some(model), Some(def), Some(drawing)) = trees else {
        out.missing = Some("a part does not read, or there is no cached drawing".to_owned());
        return out;
    };
    let (Ok(def), Ok(data)) = (LayoutDef::read(def.root()), DataModel::read(model.root())) else {
        out.missing = Some("the layout or the data model does not read".to_owned());
        return out;
    };
    let Ok(made) = presentation(&def, &data) else {
        out.missing = Some("the presentation tree does not build".to_owned());
        return out;
    };
    let (latin, east_asian, complex) = minor_faces(package, &parts.owner, text_script(model.root()));
    let measuring = Measuring {
        measure: &MEASURE,
        faces: Faces {
            latin: latin.as_deref(),
            east_asian: east_asian.as_deref(),
            complex: complex.as_deref(),
        },
    };
    let laid = geometry(&made, &data, parts.size, measuring);
    let (ours, name_of) = saved_points(model.root(), &data, &made);
    let tree = child(drawing.root(), "spTree").unwrap_or(drawing.root());
    let drawn: Vec<&Element> = elements(tree).filter(|e| local(e) == "sp").collect();
    // A shape drawn without text of its own shows the text of a text node that presents the
    // same point and is not drawn itself (lProcess2's `aNode` and `textNode`).
    let matched: std::collections::HashSet<usize> = drawn
        .iter()
        .filter_map(|sp| ours.get(attr(sp, "modelId").unwrap_or_default()).copied())
        .collect();
    let text_of = |n: usize| -> Option<(Rect, Option<f64>)> {
        let assoc = made.tree.nodes.get(n)?.assoc.as_str();
        made.tree.nodes.iter().enumerate().find_map(|(m, node)| {
            let placed = laid.nodes.get(m)?.as_ref()?;
            (m != n && !matched.contains(&m) && node.assoc == assoc)
                .then_some(())
                .and(placed.text.map(|t| (t, placed.font_size)))
        })
    };
    for sp in drawn {
        let id = attr(sp, "modelId").unwrap_or_default();
        let Some((frame, rotation)) = xfrm(child(sp, "spPr").and_then(|p| child(p, "xfrm"))) else {
            continue;
        };
        let text = xfrm(child(sp, "txXfrm")).map(|(r, _)| r);
        let size = child(sp, "txBody").and_then(largest_size);
        out.shapes.push(ShapeCompared {
            name: name_of.get(id).copied().unwrap_or_default().to_owned(),
            saved: (frame, rotation, text, size),
            ours: ours.get(id).and_then(|&n| {
                let mut placed = laid.nodes.get(n).cloned().flatten()?;
                if placed.text.is_none() && text.is_some() {
                    if let Some((t, size)) = text_of(n) {
                        placed.text = Some(t);
                        placed.font_size = size;
                    }
                }
                Some(placed)
            }),
        });
    }
    out
}

/// Each saved presentation point's node of ours (matched through its `prSet`) and its
/// `presName`, by `modelId`.
fn saved_points<'e>(
    root: &'e Element,
    data: &DataModel<'e>,
    made: &ooxml_drawingml::diagram::layout::Presentation<'_, 'e>,
) -> (HashMap<&'e str, usize>, HashMap<&'e str, &'e str>) {
    let mut point_of: HashMap<*const Element, &str> = HashMap::new();
    let mut name_of: HashMap<&str, &str> = HashMap::new();
    for pt in data.points.iter().map(|p| p.element).chain(pres_points(root)) {
        if let (Some(id), Some(set)) = (attr(pt, "modelId"), child(pt, "prSet")) {
            point_of.insert(std::ptr::from_ref(set), id);
            name_of.insert(id, attr(set, "presName").unwrap_or_default());
        }
    }
    let mut ours: HashMap<&str, usize> = HashMap::new();
    for (n, r) in made.resolved.iter().enumerate() {
        if let Some(id) = r.saved.and_then(|s| point_of.get(&std::ptr::from_ref(s))) {
            ours.insert(id, n);
        }
    }
    (ours, name_of)
}

fn pres_points(root: &Element) -> impl Iterator<Item = &Element> {
    elements(root)
        .filter(|e| local(e) == "ptLst")
        .flat_map(elements)
        .filter(|p| attr(p, "type") == Some("pres"))
}
