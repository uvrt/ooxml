//! Owns: a deck's slide size (`p:sldSz`) and its design laid out for a new one, as PowerPoint's
//! "Ensure Fit" lays it out (pptx-agent 0.1's `deck.resize` and `scale_design`, measured
//! there): the sizes PowerPoint names ([`SIZES`], [`size_type`]); every master and layout's
//! top-level frames stretched axis by axis (table grids too) and every explicit text metric --
//! font sizes, `marL`, `marR`, `indent`, `defTabSz`, `spcPts` -- scaled by the smaller ratio
//! ([`scale_design`]); the presentation's default text style left as it is.
//!
//! Must not: scale a slide's content (a deck with slides is resized by a later lane's
//! `set_size`, which scales slides uniformly and centres them); write app.xml.

use crate::new_parts::{A, P, REL};
use crate::SlidesError;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child};
use ooxml_xml::Element;
use std::sync::Arc;

/// The sizes a new deck names, EMU (0.1's `blank.SLIDE_SIZES`).
pub const SIZES: [(&str, (i64, i64)); 2] = [("16:9", (12_192_000, 6_858_000)), ("4:3", (9_144_000, 6_858_000))];

/// The run properties whose `sz` is a text metric.
const RUN_TAGS: [&str; 3] = ["rPr", "defRPr", "endParaRPr"];
/// The paragraph attributes that are text metrics.
const PARAGRAPH_METRICS: [&str; 4] = ["marL", "marR", "indent", "defTabSz"];

/// `p:sldSz@type` for a size PowerPoint names; the 16:9 widescreen size has none.
#[must_use]
pub fn size_type(size: (i64, i64)) -> Option<&'static str> {
    match size {
        (9_144_000, 6_858_000) => Some("screen4x3"),
        (9_144_000, 5_143_500) => Some("screen16x9"),
        (9_144_000, 5_715_000) => Some("screen16x10"),
        (7_315_200, 914_400) => Some("banner"),
        _ => None,
    }
}

/// `package` with the slides of `presentation` `size` (EMU) and every master and layout laid
/// out for it (0.1's `resize`; the deck's slides as they are).
///
/// # Errors
/// The package's, where a part is not XML; a presentation without a tree.
pub fn with_design_resized(package: &Package, presentation: &str, size: (i64, i64)) -> Result<Package, SlidesError> {
    let tree = package
        .tree(presentation)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{presentation} is not XML")))?;
    let mut root = Owned::open(tree.root());
    let old = child(tree.root(), "sldSz");
    let side = |name: &str, given: i64| {
        old.and_then(|s| attr(s, name))
            .and_then(|v| v.parse().ok())
            .unwrap_or(given)
    };
    let (old_width, old_height) = (side("cx", 9_144_000), side("cy", 6_858_000));
    let node = root.child_or_insert("sldSz", None, || Owned::named(Some("p"), "sldSz", Some(P)));
    node.set_attr("cx", &size.0.to_string());
    node.set_attr("cy", &size.1.to_string());
    match size_type(size) {
        Some(kind) => node.set_attr("type", kind),
        None => node.remove_attr("type"),
    }
    let mut package = package.with_tree(presentation, tree.with_root(Arc::new(root.close())))?;
    #[allow(clippy::cast_precision_loss)] // slide sides are far below 2^52 EMU
    let (sx, sy) = (size.0 as f64 / old_width as f64, size.1 as f64 / old_height as f64);
    let mut designs: Vec<String> = Vec::new();
    for master in related(&package, presentation, "slideMaster")? {
        let layouts = related(&package, &master, "slideLayout")?;
        for part in std::iter::once(master).chain(layouts) {
            if !designs.contains(&part) {
                designs.push(part);
            }
        }
    }
    for part in designs {
        let Some(tree) = package.tree(&part)? else {
            continue;
        };
        if let Some(scaled) = scale_design(tree.root(), sx, sy) {
            package = package.with_tree(&part, tree.with_root(Arc::new(scaled)))?;
        }
    }
    Ok(package)
}

/// The parts `source` relates to by `kind` relationships, in their order.
fn related(package: &Package, source: &str, kind: &str) -> Result<Vec<String>, SlidesError> {
    let wanted = format!("{REL}{kind}");
    Ok(package
        .relationships(source)?
        .iter()
        .filter(|r| r.rel_type == wanted && !r.external)
        .filter_map(|r| r.target_part.clone())
        .filter(|p| package.has_part(p))
        .collect())
}

/// A master or layout laid out for a size `sx` times as wide and `sy` times as high: its
/// top-level frames (and table grids) axis by axis, every explicit text metric by the smaller
/// ratio; `None` where nothing changed (0.1's `scale_design`).
#[must_use]
pub fn scale_design(root: &Element, sx: f64, sy: f64) -> Option<Element> {
    let mut owned = Owned::open(root);
    let mut changed = false;
    if let Some(sp_tree) = owned.child("cSld").and_then(|c| c.child("spTree")) {
        for (place, _) in sp_tree.elements() {
            if let Some(shape) = sp_tree.at(place) {
                changed |= scale_frame(shape, sx, sy);
            }
        }
    }
    changed |= scale_text(&mut owned, sx.min(sy));
    changed.then(|| owned.close())
}

/// Python's `round` of a float to an integer: halves to even.
#[allow(clippy::cast_possible_truncation)] // EMU and font sizes fit an i64
fn rounded(value: f64) -> i64 {
    value.round_ties_even() as i64
}

/// An integer attribute of `node` scaled by `factor` (at least `floor`), where it has one.
#[allow(clippy::cast_precision_loss)] // EMU and font sizes are far below 2^52
fn scale_attr(node: &mut Owned, name: &str, factor: f64, floor: i64) -> bool {
    let Some(value) = node.attr(name).map(|v| v.parse::<i64>().unwrap_or_default()) else {
        return false;
    };
    node.set_attr(name, &rounded(value as f64 * factor).max(floor).to_string());
    true
}

/// A top-level shape's frame scaled; whether it has one (0.1's `_scale_frames`).
fn scale_frame(shape: &mut Owned, sx: f64, sy: f64) -> bool {
    let holder = match shape.local() {
        "graphicFrame" => None,
        "grpSp" => Some("grpSpPr"),
        _ => Some("spPr"),
    };
    let xfrm = match holder {
        None => shape.child("xfrm"),
        Some(h) => shape.child(h).and_then(|p| p.child("xfrm")),
    };
    let Some(xfrm) = xfrm else {
        return false;
    };
    let mut framed = false;
    for (part, names) in [("off", [("x", sx), ("y", sy)]), ("ext", [("cx", sx), ("cy", sy)])] {
        if let Some(node) = xfrm.child(part) {
            for (name, factor) in names {
                scale_or_zero(node, name, factor);
            }
            framed = true;
        }
    }
    each_element(shape, &mut |node| {
        if node.name().namespace() == Some(A) {
            match node.local() {
                "gridCol" => scale_or_zero(node, "w", sx),
                "tr" => scale_or_zero(node, "h", sy),
                _ => {}
            }
        }
    });
    framed
}

/// `name` of `node` scaled, written `0` where it was missing (0.1's `int(get(name, "0"))`).
fn scale_or_zero(node: &mut Owned, name: &str, factor: f64) {
    if node.attr(name).is_none() {
        node.set_attr(name, "0");
    }
    scale_attr(node, name, factor, i64::MIN);
}

/// Every explicit text metric under `root` scaled by `factor` (0.1's `_scale_text`).
fn scale_text(root: &mut Owned, factor: f64) -> bool {
    let mut changed = false;
    each_element(root, &mut |node| {
        if node.name().namespace() != Some(A) {
            return;
        }
        let local = node.local().to_owned();
        if RUN_TAGS.contains(&local.as_str()) {
            changed |= scale_attr(node, "sz", factor, 100);
        }
        let paragraph = local == "pPr"
            || local == "defPPr"
            || local
                .strip_prefix("lvl")
                .and_then(|l| l.strip_suffix("pPr"))
                .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"));
        if paragraph {
            for name in PARAGRAPH_METRICS {
                changed |= scale_attr(node, name, factor, i64::MIN);
            }
        }
        if local == "spcPts" {
            scale_or_zero(node, "val", factor);
            changed = true;
        }
    });
    changed
}

/// `visit` on every element below `node` (not `node` itself), in document order.
fn each_element(node: &mut Owned, visit: &mut dyn FnMut(&mut Owned)) {
    for (place, _) in node.elements() {
        if let Some(element) = node.at(place) {
            visit(element);
            each_element(element, visit);
        }
    }
}
