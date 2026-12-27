//! Owns: where a connector can be glued to a shape (pptx-agent 0.1's `shape_sites`): each
//! connection site of its geometry -- a preset's, its adjustments as written; a custom
//! geometry's own; a picture without either a rectangle's -- for its size, through its flips
//! and rotation and its groups' child spaces, onto the slide, each with the way a connector
//! leaves it and the shape's box ([`Sited::ends`]); the site furthest towards a side
//! ([`Sited::site_towards`]); the `cNvPr@id` a connector names it by, refused where not
//! unique ([`Sited::raw_id`]); and the box a shape draws ([`Sited::drawn`]), which decides
//! the sides two shapes face each other with.
//!
//! Must not: route a connector (`ooxml_drawingml::connectors`) or change the deck.

use crate::shapes::frames::to_slide;
use crate::text::Found;
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::connectors::{axis, Bounds, End, Point};
use ooxml_drawingml::presets::{connection_sites, custom_sites};
use ooxml_fonts::OfficeTables;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::Deck;
use ooxml_slides_layout::resolve::geometry::Placement;
use ooxml_slides_layout::SheetContext;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::Element;
use serde_json::Value;
use std::sync::Arc;

/// A side of a shape a connector's end is put on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

/// A shape a connector's end is on, read from the deck.
pub(crate) struct Sited {
    /// Its address, as a refusal names it.
    pub address: String,
    /// Its kind as 0.1 names it (`shape`, `picture`, `connector`, `group`, `graphic_frame`).
    kind: &'static str,
    /// Its `cNvPr@id`, if it has one.
    raw: Option<String>,
    /// How many `p:cNvPr` of its part's shape tree have that id.
    raw_count: usize,
    /// Its sites on the slide.
    pub ends: Vec<End>,
    /// What it draws: left, top, width, height, EMU (0.1's `drawn_bounds`).
    pub drawn: Option<(i64, i64, i64, i64)>,
}

impl Sited {
    /// The shape `found` of `deck`; `None` where the deck has it not.
    pub(crate) fn of(deck: &Deck, office: &Arc<OfficeTables>, found: &Found) -> Option<Sited> {
        let path = deck.shape_index(&found.part).ok()?.find(&found.local)?.path.clone();
        Sited::at(deck, office, found, &path)
    }

    /// The shape at index `path` of `found`'s part (whose address `found` gives); `None` where
    /// the deck has it not.
    pub(crate) fn at(deck: &Deck, office: &Arc<OfficeTables>, found: &Found, path: &[usize]) -> Option<Sited> {
        let tree = deck.package().tree(&found.part).ok()??;
        let element = shape_at(tree.root(), path)?;
        let context = SheetContext::new(deck, office, &found.part).ok()??;
        let placement = context.placement(path)?;
        let raw = child(element, nv_tag(element))
            .and_then(|nv| child(nv, "cNvPr"))
            .and_then(|c| attr(c, "id"))
            .map(str::to_owned);
        let raw_count = raw.as_deref().map_or(0, |raw| raw_ids(tree.root(), raw));
        Some(Sited {
            address: format!("{}.{}", found.sheet, found.local),
            kind: kind_of(element),
            raw,
            raw_count,
            ends: ends(element, &placement),
            drawn: placement
                .drawn_bounds(None)
                .map(|(x, y, w, h)| (whole(x), whole(y), whole(w), whole(h))),
        })
    }

    /// A shape with no sites and the `cNvPr@id` `raw`, `raw_count` times in its part.
    #[cfg(test)]
    pub(crate) fn bare(address: &str, raw: Option<&str>, raw_count: usize) -> Sited {
        Sited {
            address: address.to_owned(),
            kind: "shape",
            raw: raw.map(str::to_owned),
            raw_count,
            ends: Vec::new(),
            drawn: None,
        }
    }

    /// The index of the site furthest towards `side` as drawn, the one nearest the middle of
    /// that side when several tie, the first of equals (0.1's `connection_site`).
    ///
    /// # Errors
    /// A shape without sites (`invalid_arguments`, at `field`), its way out `others`: the
    /// shapes there that have some.
    pub(crate) fn site_towards(
        &self,
        side: Side,
        field: &str,
        others: impl FnOnce() -> Vec<String>,
    ) -> Result<usize, ToolError> {
        if self.ends.is_empty() {
            let way_out = WayOut::names(others()).unwrap_or_else(|| WayOut::one(Value::from("x, y")));
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{}: a {} has no connection sites", self.address, self.kind),
                way_out,
            )
            .at(field));
        }
        let sites: Vec<(i64, i64)> = self.ends.iter().map(|e| (whole(e.point.0), whole(e.point.1))).collect();
        let (vertical, sign) = match side {
            Side::Top => (true, -1),
            Side::Bottom => (true, 1),
            Side::Left => (false, -1),
            Side::Right => (false, 1),
        };
        let along = |p: (i64, i64)| if vertical { p.1 } else { p.0 };
        let across = |p: (i64, i64)| if vertical { p.0 } else { p.1 };
        let total: i64 = sites.iter().map(|p| across(*p)).sum();
        #[allow(clippy::cast_precision_loss, reason = "EMU and a site count are far below 2^52")]
        let middle = total as f64 / sites.len() as f64;
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        let key = |p: (i64, i64)| (-sign * along(p), (across(p) as f64 - middle).abs());
        let mut best = 0;
        for (k, p) in sites.iter().enumerate().skip(1) {
            let (a, b) = (key(*p), sites.get(best).map(|q| key(*q)));
            if let Some(b) = b {
                if a.0 < b.0 || (a.0 == b.0 && a.1 < b.1) {
                    best = k;
                }
            }
        }
        Ok(best)
    }

    /// Whether it is a group.
    pub(super) fn is_group(&self) -> bool {
        self.kind == "group"
    }

    /// Where a connector glued to its site towards `side` ends, EMU; `None` for a shape with
    /// no sites, one a connector could not name, or a connector itself.
    pub(super) fn gluable(&self, side: Side) -> Option<(i64, i64)> {
        if self.kind == "connector" || self.raw_id("").is_err() {
            return None;
        }
        let point = self.ends.get(self.site_towards(side, "", Vec::new).ok()?)?.point;
        Some((whole(point.0), whole(point.1)))
    }

    /// Its `cNvPr@id`, which a connector names it by (0.1's `_unique_raw_id`).
    ///
    /// # Errors
    /// An id the part's shape tree does not have exactly once (`invalid_arguments`, at
    /// `field`).
    pub(crate) fn raw_id(&self, field: &str) -> Result<&str, ToolError> {
        match self.raw.as_deref() {
            Some(raw) if !raw.is_empty() && self.raw_count == 1 => Ok(raw),
            raw => {
                let named = raw.map_or_else(|| "None".to_owned(), repr_str);
                Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    format!(
                        "{}: its cNvPr id {named} is not unique on the slide, so a connector could not name it",
                        self.address
                    ),
                    WayOut::one(Value::from("x, y")),
                )
                .at(field))
            }
        }
    }
}

/// Python's `round` of a float to an integer: half to even.
#[allow(clippy::cast_possible_truncation)]
fn whole(value: f64) -> i64 {
    value.round_ties_even() as i64
}

/// The kind 0.1 names a shape element.
fn kind_of(element: &Element) -> &'static str {
    match local(element) {
        "sp" => "shape",
        "pic" => "picture",
        "cxnSp" => "connector",
        "grpSp" => "group",
        _ => "graphic_frame",
    }
}

/// The non-visual properties' tag of a shape element.
fn nv_tag(element: &Element) -> &'static str {
    match local(element) {
        "sp" => "nvSpPr",
        "pic" => "nvPicPr",
        "cxnSp" => "nvCxnSpPr",
        "grpSp" => "nvGrpSpPr",
        _ => "nvGraphicFramePr",
    }
}

/// How many `p:cNvPr` under the part's shape tree have the id `raw`.
fn raw_ids(root: &Element, raw: &str) -> usize {
    fn count(element: &Element, raw: &str) -> usize {
        let own = usize::from(local(element) == "cNvPr" && attr(element, "id") == Some(raw));
        own + element.child_elements().map(|c| count(c, raw)).sum::<usize>()
    }
    child(root, "cSld")
        .and_then(|c| child(c, "spTree"))
        .map_or(0, |tree| count(tree, raw))
}

/// A literal adjustment's value (0.1's `_literal`: `val` and a whole number).
fn literal(formula: &str) -> Option<f64> {
    let rest = formula.trim().strip_prefix("val")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let number = rest.trim();
    let digits = number.strip_prefix('-').unwrap_or(number);
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| number.parse::<f64>().ok())?
}

/// Each guide of `holder` (`a:avLst`, `a:gdLst`): its name and formula.
fn guides_of(holder: Option<&Element>) -> Vec<(String, String)> {
    holder
        .map(|h| {
            children(h, "gd")
                .filter_map(|g| {
                    Some((
                        attr(g, "name")?.to_owned(),
                        attr(g, "fmla").unwrap_or_default().to_owned(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `(angle, x, y)` of each site of a shape element in its own `width` x `height` box (0.1's
/// `local_sites`).
fn local_sites(element: &Element, width: f64, height: f64) -> Vec<(f64, f64, f64)> {
    let name = local(element);
    if !matches!(name, "sp" | "pic" | "cxnSp") {
        return Vec::new();
    }
    let properties = child(element, "spPr");
    if let Some(preset) = properties.and_then(|p| child(p, "prstGeom")) {
        // the last of a name counts, as in 0.1's dict
        let given: Vec<(String, f64)> = guides_of(child(preset, "avLst"))
            .into_iter()
            .rev()
            .filter_map(|(name, formula)| Some((name, literal(&formula)?)))
            .collect();
        return connection_sites(attr(preset, "prst").unwrap_or_default(), width, height, &given);
    }
    if let Some(custom) = properties.and_then(|p| child(p, "custGeom")) {
        let mut guides = guides_of(child(custom, "avLst"));
        guides.extend(guides_of(child(custom, "gdLst")));
        let sites: Vec<[String; 3]> = child(custom, "cxnLst")
            .map(|list| {
                children(list, "cxn")
                    .filter_map(|cxn| {
                        let position = child(cxn, "pos")?;
                        let token = |e: &Element, n: &str| attr(e, n).unwrap_or("0").to_owned();
                        Some([token(cxn, "ang"), token(position, "x"), token(position, "y")])
                    })
                    .collect()
            })
            .unwrap_or_default();
        return custom_sites(&guides, &sites, width, height);
    }
    if name == "pic" {
        // a picture without geometry is a rectangle
        return connection_sites("rect", width, height, &[]);
    }
    Vec::new()
}

/// Every site of the shape on the slide (0.1's `shape_sites`).
fn ends(element: &Element, placement: &Placement) -> Vec<End> {
    let Some(frame) = placement.frame.as_ref() else {
        return Vec::new();
    };
    let (left, top, width, height) = (frame.x, frame.y, frame.width, frame.height);
    let sites = local_sites(element, width, height);
    if sites.is_empty() {
        return Vec::new();
    }
    let own = placement.own.as_ref();
    let rotation = own.map_or(0.0, |x| x.rotation) / 60_000.0;
    let (flip_h, flip_v) = own.map_or((false, false), |x| (x.flip_h, x.flip_v));
    let (centre_x, centre_y) = (left + width / 2.0, top + height / 2.0);
    let angle = rotation.to_radians();
    let (cos, sin) = (angle.cos(), angle.sin());
    let place = |x: f64, y: f64| {
        let (dx, dy) = (x - centre_x, y - centre_y);
        to_slide(
            placement,
            (centre_x + dx * cos - dy * sin, centre_y + dx * sin + dy * cos),
        )
    };
    let corners = [
        place(left, top),
        place(left + width, top),
        place(left, top + height),
        place(left + width, top + height),
    ];
    let fold =
        |pick: fn(&Point) -> f64, keep: fn(f64, f64) -> f64| corners.iter().map(pick).reduce(keep).unwrap_or_default();
    // Python's min/max keep the first of equals
    let low = |a: f64, b: f64| if b < a { b } else { a };
    let high = |a: f64, b: f64| if b > a { b } else { a };
    let bounds: Bounds = (
        fold(|p| p.0, low),
        fold(|p| p.1, low),
        fold(|p| p.0, high),
        fold(|p| p.1, high),
    );
    sites
        .into_iter()
        .map(|(mut site_angle, mut x, mut y)| {
            if flip_h {
                (x, site_angle) = (width - x, 10_800_000.0 - site_angle);
            }
            if flip_v {
                (y, site_angle) = (height - y, -site_angle);
            }
            End {
                point: place(left + x, top + y),
                direction: Some(axis(site_angle + rotation * 60_000.0)),
                bounds: Some(bounds),
            }
        })
        .collect()
}
