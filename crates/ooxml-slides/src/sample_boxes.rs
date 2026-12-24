//! Owns: the numbers a shape is drawn by, as a record of its sample keeps them ([`Placed`],
//! beside [`crate::sample_colours`]'s colours): its box, turn and flips, its preset with its
//! adjustments (a freeform as a digest, whole), its outline's width and ends, a picture's crop,
//! a table's column widths and row heights.
//!
//! **Names**: `x` `y` `w` `h` (EMU), `rot`, `fh` `fv` (`1`), `g` (the preset, or `~` and a
//! digest), `a:<adjustment>` (its formula, unless its default), `lw` `lh` `lt` (the line's width,
//! head and tail), `crop`, `c<n>` and `r<n>` (EMU, from 0). What a shape does not state it has no name for. A
//! group's `x` and `y` say how its members' space lies on its own (`offset:scale`, the scale in
//! millionths), not its box: that is fitted around its members, so a member resized would read
//! as a group moved.
//!
//! Numbers and names of presets only, all in the file already; never text.
//!
//! Must not: decide what follows (the tool does).

use crate::sample_colours::{digest, table_in};
use crate::touched::canonical;
use ooxml_drawingml::presets::preset as preset_of;
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::Element;
use std::collections::BTreeMap;

/// What a shape states of the numbers it is drawn by (the module's names).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Placed(BTreeMap<String, String>);

/// The element holding a shape's transform, outline and geometry.
fn properties(shape: &Element) -> Option<&Element> {
    child(shape, "spPr").or_else(|| child(shape, "grpSpPr"))
}

/// The transform of `shape` (a graphic frame's own).
#[must_use]
pub fn transform(shape: &Element) -> Option<&Element> {
    child(shape, "xfrm").or_else(|| child(properties(shape)?, "xfrm"))
}

/// The attribute `name` of `holder`'s child `tag`, a whole number.
fn number(holder: &Element, tag: &str, name: &str) -> Option<i64> {
    attr(child(holder, tag)?, name)?.trim().parse().ok()
}

/// A group's offset and scale on an axis (`x`, `cx` or `y`, `cy`): where its members' 0 lies on
/// its own space, and millionths of its own size per member's.
fn space(transform: &Element, at: &str, size: &str) -> Option<String> {
    let (offset, extent) = (number(transform, "off", at)?, number(transform, "ext", size)?);
    let inner = number(transform, "chOff", at).unwrap_or(offset);
    let (extent, own) = match number(transform, "chExt", size).unwrap_or(extent) {
        own if own > 0 => (extent, own),
        _ => (1, 1),
    };
    let scaled = |v: i64| (i128::from(v) * i128::from(extent) * 2 + i128::from(own)).div_euclid(2 * i128::from(own));
    Some(format!("{}:{}", i128::from(offset) - scaled(inner), scaled(1_000_000)))
}

impl Placed {
    /// What `shape` states.
    #[must_use]
    pub fn of(shape: &Element) -> Placed {
        let mut out = Placed::default();
        let mut put = |name: String, value: Option<String>| {
            // (a value the record's signs would break is taken whole)
            let clean = |v: String| match v.contains([';', '=']) {
                true => format!("~{}", digest(v.as_bytes())),
                false => v,
            };
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                out.0.insert(name.replace([';', '='], "_"), clean(value));
            }
        };
        if let Some(t) = transform(shape) {
            if local(shape) == "grpSp" {
                put("x".into(), space(t, "x", "cx"));
                put("y".into(), space(t, "y", "cy"));
            } else {
                for (name, tag, a) in [
                    ("x", "off", "x"),
                    ("y", "off", "y"),
                    ("w", "ext", "cx"),
                    ("h", "ext", "cy"),
                ] {
                    put(name.into(), number(t, tag, a).map(|n| n.to_string()));
                }
            }
            put("rot".into(), attr(t, "rot").filter(|r| *r != "0").map(str::to_owned));
            for (name, a) in [("fh", "flipH"), ("fv", "flipV")] {
                let on = matches!(attr(t, a), Some("1" | "true"));
                put(name.into(), on.then(|| "1".to_owned()));
            }
        }
        if let Some(properties) = properties(shape) {
            if let Some(preset) = child(properties, "prstGeom") {
                let name = attr(preset, "prst").unwrap_or_default();
                put("g".into(), Some(name.to_owned()));
                // (an adjustment at its preset's default is one not stated)
                let usual = preset_of(name).map_or(&[][..], |p| &p.adjustments);
                let usual = |n: &str, f: &str| usual.iter().any(|(u, v)| u == n && f == format!("val {v}"));
                for guide in child(preset, "avLst").into_iter().flat_map(|l| children(l, "gd")) {
                    if let Some(name) = attr(guide, "name") {
                        let formula = attr(guide, "fmla").filter(|f| !usual(name, f));
                        put(format!("a:{name}"), formula.map(str::to_owned));
                    }
                }
            } else if let Some(path) = child(properties, "custGeom") {
                let whole = digest(canonical(path).as_bytes());
                put("g".into(), Some(format!("~{whole}")));
            }
            if let Some(line) = child(properties, "ln") {
                put("lw".into(), attr(line, "w").map(str::to_owned));
                for (name, tag) in [("lh", "headEnd"), ("lt", "tailEnd")] {
                    let end = child(line, tag).map(|e| {
                        let part = |a| attr(e, a).unwrap_or_default();
                        [part("type"), part("w"), part("len")].join(" ").trim_end().to_owned()
                    });
                    put(name.into(), end);
                }
            }
        }
        if let Some(crop) = child(shape, "blipFill").and_then(|b| child(b, "srcRect")) {
            let sides = ["l", "t", "r", "b"].map(|a| attr(crop, a).unwrap_or("0"));
            let any = sides.iter().any(|s| *s != "0");
            put("crop".into(), any.then(|| sides.join(" ")));
        }
        if let Some(table) = table_in(shape) {
            let grid = child(table, "tblGrid").into_iter();
            for (n, column) in grid.flat_map(|g| children(g, "gridCol")).enumerate() {
                put(format!("c{n}"), attr(column, "w").map(str::to_owned));
            }
            for (n, row) in children(table, "tr").enumerate() {
                put(format!("r{n}"), attr(row, "h").map(str::to_owned));
            }
        }
        out
    }

    /// What it states as `name`, empty where nothing.
    #[must_use]
    pub fn get(&self, name: &str) -> &str {
        self.0.get(name).map_or("", String::as_str)
    }

    /// The names it states a value of.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    /// Whether it states nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// As kept: `name=value;name=value`.
    pub(crate) fn kept(&self) -> String {
        let each: Vec<String> = self.0.iter().map(|(n, v)| format!("{n}={v}")).collect();
        each.join(";")
    }

    /// What `text` keeps.
    pub(crate) fn parse(text: &str) -> Option<Placed> {
        let pairs = text.split(';').filter(|p| !p.is_empty());
        let pairs = pairs.map(|p| p.split_once('=').map(|(n, v)| (n.to_owned(), v.to_owned())));
        pairs.collect::<Option<_>>().map(Placed)
    }
}
