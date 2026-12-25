//! Owns: what follows a shape whose geometry an edit changed, as pptx-agent 0.1 follows it
//! (`_after_geometry_change`): each enclosing group fitted around its members again, from
//! the innermost out ([`refit_groups`], 0.1's `_refit`), and every connector glued to the
//! shape, or to anything in it, routed again from the sites its ends are glued to
//! ([`reroute`], 0.1's `_reroute_for` and `route_connector`) -- an end that is free, or whose
//! shape or site is gone, staying where it is drawn.
//!
//! Must not: refuse the change it follows (a connector it cannot route keeps its frame), or
//! route a connector itself (`ooxml_drawingml::connectors`).

use super::add_connector::Sited;
use super::frames::{to_container, to_slide, transform_of};
use crate::edit::Working;
use crate::text::Found;
use ooxml_drawingml::connectors::{bent_frame, endpoints, route, straight_frame, End, Frame, Kind};
use ooxml_drawingml::read::tree::Compatibility;
use ooxml_drawingml::transform::{refit_group, set_connector_frame};
use ooxml_fonts::OfficeTables;
use ooxml_slides::ids::tree_members;
use ooxml_slides::reshape::{shape_at, with_shape};
use ooxml_slides::{Deck, ShapeIndex, Sheet};
use ooxml_slides_layout::SheetContext;
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Element, Name, QName};
use std::collections::BTreeSet;
use std::sync::Arc;

/// DrawingML's namespace.
const DRAWINGML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
/// The shape elements a group holds.
const MEMBERS: [&str; 5] = ["sp", "pic", "cxnSp", "grpSp", "graphicFrame"];

/// A name in DrawingML's namespace as `element` spells it (`a:`), else `a`.
pub(crate) fn drawingml_like(element: &Element) -> Name {
    fn find(element: &Element) -> Option<Name> {
        if element.name().namespace() == Some(DRAWINGML) {
            return Some(element.name().clone());
        }
        element.child_elements().find_map(|c| find(c))
    }
    find(element).unwrap_or_else(|| Arc::new(QName::new(Some("a"), "xfrm", Some(DRAWINGML))))
}

/// The groups around the shape at `path` of `part` fitted around their members again, the
/// innermost first, until one already fits or cannot be (turned, flipped, or holding a member
/// with no frame of its own).
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn refit_groups(working: &mut Working, part: &str, path: &[usize]) -> Result<(), ToolError> {
    let mut path = path.to_vec();
    while path.len() > 1 {
        path.pop();
        let tree = working.tree(part)?;
        let index = ShapeIndex::of_part(tree.root());
        let (Some(group_local), Some(group)) = (index.local_at(&path), shape_at(tree.root(), &path)) else {
            return Ok(());
        };
        let Some(boxes) = group
            .child_elements()
            .filter(|c| MEMBERS.contains(&local(c)))
            .map(|c| own_box(c))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(());
        };
        let a = drawingml_like(group);
        let root = with_shape(tree.root(), group_local, |group| {
            let mut owned = Owned::open(group);
            let changed = refit_group(transform_of(&mut owned, &a)?, &a, &boxes);
            changed.then(|| owned.close())
        });
        let Some(root) = root else {
            return Ok(());
        };
        working.put(part, tree.with_root(Arc::new(root)));
    }
    Ok(())
}

/// Each connector of the sheet `root` with its index path, in document order.
fn connectors(root: &Element) -> Vec<(Vec<usize>, Element)> {
    fn within(container: &Element, reading: &Compatibility, above: &[usize], out: &mut Vec<(Vec<usize>, Element)>) {
        for member in tree_members(container, reading) {
            let path = || [above, &[member.index]].concat();
            match local(member.element) {
                "cxnSp" => out.push((path(), member.element.clone())),
                "grpSp" => within(member.element, &member.reading, &path(), out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    let common = child(root, "cSld");
    if let Some(tree) = common.and_then(|c| child(c, "spTree")) {
        let reading = Compatibility::powerpoint().along([Some(root), common].into_iter().flatten());
        within(tree, &reading, &[], &mut out);
    }
    out
}

/// Every connector of `part` glued to the shape at `path`, or to anything in it, routed again
/// on the deck as the edit has left it; the groups a rerouted connector is in fitted again.
///
/// # Errors
/// As [`Working::tree`] and [`Working::deck_now`].
pub(crate) fn reroute(working: &mut Working, part: &str, sheet: &Sheet, path: &[usize]) -> Result<(), ToolError> {
    let tree = working.tree(part)?;
    let Some(shape) = shape_at(tree.root(), path) else {
        return Ok(());
    };
    let raw_ids = raw_ids_within(shape);
    let index = working.index(&tree);
    let mut connectors = connectors(tree.root());
    connectors.retain(|(at, _)| at != path && index.local_at(at).is_some());
    // which are glued to it: read from each connector, and from the members (a new one)
    working.reads_members(part);
    for local in connectors.iter().filter_map(|(at, _)| index.local_at(at)) {
        working.reads_shape(part, local);
    }
    let glued: Vec<Vec<usize>> = connectors
        .iter()
        .filter(|(_, c)| ends(c).iter().flatten().any(|(raw, _)| raw_ids.contains(raw)))
        .map(|(at, _)| at.clone())
        .collect();
    if glued.is_empty() {
        return Ok(());
    }
    // a route reads the shapes its other end is glued to, found by an id no other shape of
    // the part may share: the part read whole
    working.depends_on(part);
    let deck = working.deck_now()?;
    for connector in glued {
        let found = Found {
            part: part.to_owned(),
            sheet: sheet.clone(),
            local: String::new(),
        };
        let tree = working.tree(part)?;
        let Some(element) = shape_at(tree.root(), &connector) else {
            continue;
        };
        let Some(frame) = routed(&deck, working.office(), &found, element, &connector) else {
            continue;
        };
        let index = ShapeIndex::of_part(tree.root());
        let Some(local) = index.local_at(&connector) else {
            continue;
        };
        let a = drawingml_like(element);
        let root = with_shape(tree.root(), local, |c| {
            let mut owned = Owned::open(c);
            set_connector_frame(owned.child("spPr")?, &a, &frame);
            Some(owned.close())
        });
        if let Some(root) = root.filter(|r| r != &**tree.root()) {
            working.put(part, tree.with_root(Arc::new(root)));
            refit_groups(working, part, &connector)?;
        }
    }
    Ok(())
}

/// The frame a connector is routed to (0.1's `route_connector`): from its glued ends' sites,
/// a free end where its frame draws it; `None` for a connector not routed (another preset, no
/// frame of its own).
fn routed(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    found: &Found,
    connector: &Element,
    path: &[usize],
) -> Option<Frame> {
    let properties = child(connector, "spPr")?;
    let kind = Kind::of_preset(attr(child(properties, "prstGeom")?, "prst")?)?;
    let transform = child(properties, "xfrm")?;
    let number = |holder: &str, name: &str| -> Option<f64> {
        let value: i64 = attr(child(transform, holder)?, name).map_or(Some(0), |v| v.trim().parse().ok())?;
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        Some(value as f64)
    };
    child(transform, "off")?;
    child(transform, "ext")?;
    let frame = (
        number("off", "x")?,
        number("off", "y")?,
        number("ext", "cx")?,
        number("ext", "cy")?,
    );
    let rot = number_attr(transform, "rot");
    let flip = |name: &str| matches!(attr(transform, name), Some("1" | "true"));
    let current = endpoints(frame, rot, flip("flipH"), flip("flipV"));
    let context = SheetContext::new(deck, office, &found.part).ok()??;
    let placement = context.placement(path)?;
    let tree = deck.package().tree(&found.part).ok()??;
    let index = ShapeIndex::of_part(tree.root());
    let [start, end] = ends(connector);
    let resolve = |reference: Option<(String, usize)>, at: (f64, f64)| -> End {
        let site = reference.and_then(|(raw, site)| {
            let target = unique_with_id(tree.root(), &index, &raw)?;
            let sited = Sited::at(deck, office, found, &target)?;
            sited.ends.get(site).copied()
        });
        site.unwrap_or_else(|| End::free(to_slide(&placement, at)))
    };
    let (start, end) = (resolve(start, current.0), resolve(end, current.1));
    match kind {
        Kind::Straight => Some(straight_frame(
            to_container(&placement, start.point),
            to_container(&placement, end.point),
        )),
        _ => {
            let points: Vec<_> = route(&start, &end)
                .into_iter()
                .map(|p| to_container(&placement, p))
                .collect();
            bent_frame(&points, kind.family())
        }
    }
}

/// The path of the one shape of the part whose `cNvPr@id` is `raw` (0.1's
/// `_element_by_raw_id`); `None` where there is none, or more than one.
pub(crate) fn unique_with_id(root: &Element, index: &ShapeIndex, raw: &str) -> Option<Vec<usize>> {
    let mut found = index.shapes().iter().filter(|e| e.cnv_id.as_deref() == Some(raw));
    let first = found.next()?;
    if found.next().is_some() || count_ids(root, raw) != 1 {
        return None;
    }
    Some(first.path.clone())
}

/// How many `p:cNvPr` under the part's shape tree have the id `raw`.
fn count_ids(root: &Element, raw: &str) -> usize {
    fn count(element: &Element, raw: &str) -> usize {
        let own = usize::from(local(element) == "cNvPr" && attr(element, "id") == Some(raw));
        own + element.child_elements().map(|c| count(c, raw)).sum::<usize>()
    }
    child(root, "cSld")
        .and_then(|c| child(c, "spTree"))
        .map_or(0, |tree| count(tree, raw))
}

/// A connector's glued ends (`a:stCxn`, `a:endCxn`): the `cNvPr@id` and site each names.
pub(crate) fn ends(connector: &Element) -> [Option<(String, usize)>; 2] {
    let properties = child(connector, "nvCxnSpPr").and_then(|nv| child(nv, "cNvCxnSpPr"));
    let end = |tag: &str| {
        let node = properties.and_then(|p| child(p, tag))?;
        let raw = attr(node, "id")?.to_owned();
        let site = attr(node, "idx").and_then(|i| i.trim().parse().ok()).unwrap_or(0);
        Some((raw, site))
    };
    [end("stCxn"), end("endCxn")]
}

/// Every `cNvPr@id` within `shape`, itself and, for a group, its members (0.1's
/// `raw_ids_within`).
pub(crate) fn raw_ids_within(shape: &Element) -> BTreeSet<String> {
    fn walk(element: &Element, out: &mut BTreeSet<String>) {
        if local(element) == "cNvPr" {
            if let Some(id) = attr(element, "id").filter(|i| !i.is_empty()) {
                out.insert(id.to_owned());
            }
        }
        for c in element.child_elements() {
            walk(c, out);
        }
    }
    let mut out = BTreeSet::new();
    walk(shape, &mut out);
    out
}

/// A member's box in its group's child space, `left, top, right, bottom`, from its own
/// transform; `None` where it states no offset or extent.
pub(crate) fn own_box(member: &Element) -> Option<(i64, i64, i64, i64)> {
    let transform = match local(member) {
        "graphicFrame" => child(member, "xfrm"),
        "grpSp" => child(member, "grpSpPr").and_then(|p| child(p, "xfrm")),
        _ => child(member, "spPr").and_then(|p| child(p, "xfrm")),
    }?;
    let (offset, extent) = (child(transform, "off")?, child(transform, "ext")?);
    let number = |e: &Element, name: &str| -> Option<i64> { attr(e, name).map_or(Some(0), |v| v.trim().parse().ok()) };
    let (x, y) = (number(offset, "x")?, number(offset, "y")?);
    Some((x, y, x + number(extent, "cx")?, y + number(extent, "cy")?))
}

/// A transform's whole-number attribute, 0 where it states none.
fn number_attr(transform: &Element, name: &str) -> f64 {
    #[allow(clippy::cast_precision_loss, reason = "a rotation is far below 2^52")]
    attr(transform, name)
        .and_then(|v| v.trim().parse::<i64>().ok())
        .map_or(0.0, |v| v as f64)
}
