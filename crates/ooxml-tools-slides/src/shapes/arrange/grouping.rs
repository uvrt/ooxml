//! Owns: `ppt_arrange`'s group and ungroup (0.1's `Slide.group`, `Shape.ungroup`).
//!
//! - group: shapes that share a container put in a new group in the place of the frontmost,
//!   its child space its frame (the members' bounds), so that nothing moves; a placeholder
//!   that inherits its frame given it first; each member stamped, so that it keeps its id.
//! - ungroup: a group's members put in its place, each one's frame carried through the
//!   group's child space, flips and rotation about its centre (0.1's
//!   `_compose_into_parent`), so that nothing moves; a member filled like its group given the
//!   group's fill (`_inherit_group_fill`); the group around it fitted again.
//!
//! Must not: route connectors (nothing moves on the slide).

use super::order::rearranged;
use super::{address, ledger};
use crate::edit::Working;
use crate::shapes::change_shape;
use crate::shapes::fit::inherited_frame;
use crate::shapes::frames::{transform_of, whole};
use crate::shapes::glued::{drawingml_like, refit_groups};
use crate::text::Found;
use ooxml_drawingml::shape_props::{fill_of, put_fill};
use ooxml_drawingml::transform::ensure_frame;
use ooxml_fonts::OfficeTables;
use ooxml_slides::reshape::{node_path, shape_at};
use ooxml_slides::ShapeIndex;
use ooxml_slides_layout::SheetContext;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::owned::{Order, Owned};
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Element, Name};
use serde_json::Value;
use std::sync::Arc;

/// The shape kinds a group holds as members.
const MEMBERS: [&str; 5] = ["sp", "pic", "cxnSp", "grpSp", "graphicFrame"];
/// A transform's children, in order.
const TRANSFORM: Order = &[&["off"], &["ext"], &["chOff"], &["chExt"]];
/// 60,000ths of a degree in a degree.
const DEGREE: f64 = 60_000.0;
/// A whole turn, in 60,000ths of a degree.
const TURN: i64 = 21_600_000;

/// `shapes` put in a new group: its address.
///
/// # Errors
/// Fewer than two shapes, shapes in different containers, one listed twice, or one with no
/// frame (`invalid_arguments`); as [`Working::tree`].
pub(super) fn group(working: &mut Working, shapes: &[Found]) -> Result<String, ToolError> {
    let first = checked(working, shapes)?;
    let part = first.part.clone();
    let mut boxes = Vec::new();
    for shape in shapes {
        working.mutating(&part, &shape.local)?;
        let deck = working.deck_now()?;
        let frame = frame_of(&deck, working.office(), &part, &shape.local)
            .ok_or_else(|| refused(format!("{}: cannot group a shape with no position", address(shape))))?;
        if !states_transform(working, &part, &shape.local)? {
            let inherited = inherited_frame(&deck, working.office(), &part, &shape.local);
            change_shape(working, &part, &shape.local, |element, a| {
                ensure_frame(transform_of(element, a)?, a, &inherited);
                Some(())
            })?;
        }
        boxes.push(frame);
    }
    let left = boxes.iter().map(|b| b.0).min().unwrap_or(0);
    let top = boxes.iter().map(|b| b.1).min().unwrap_or(0);
    let width = boxes.iter().map(|b| b.0 + b.2).max().unwrap_or(0) - left;
    let height = boxes.iter().map(|b| b.1 + b.3).max().unwrap_or(0) - top;
    let id = working
        .new_shape_ids(&ledger(first), &part, 1)?
        .first()
        .copied()
        .ok_or_else(|| ToolError::internal("no id drawn for the group", "ppt_arrange"))?;
    let tree = working.tree(&part)?;
    let index = ShapeIndex::of_part(tree.root());
    // each member by its place in the element holding the first (never by node identity:
    // the parser shares equal small subtrees, so two shapes of the same XML may be one node)
    let paths: Vec<Vec<usize>> = shapes
        .iter()
        .filter_map(|s| node_path(tree.root(), &index.find(&s.local)?.path))
        .collect();
    let holder = paths
        .first()
        .and_then(|p| p.split_last())
        .map(|(_, above)| above.to_vec());
    let places: Vec<usize> = paths
        .iter()
        .filter_map(|p| p.split_last().filter(|(_, above)| Some(*above) == holder.as_deref()))
        .map(|(place, _)| *place)
        .collect();
    rearranged(working, first, |parent, _| {
        grouped(parent, &places, id, (left, top, width, height))
    })?;
    let tree = working.tree(&part)?;
    let index = ShapeIndex::of_part(tree.root());
    let id = id.to_string();
    let local = index
        .shapes()
        .iter()
        .find(|e| e.cnv_id.as_deref() == Some(id.as_str()))
        .map_or(id.clone(), |e| e.local.clone());
    Ok(format!("{}.{local}", first.sheet))
}

/// A refusal of the targets as a group's.
fn refused(message: String) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from("targets"))).at("targets")
}

/// The first of `shapes`, once they are checked as 0.1 checks a group's members: two or more,
/// in one container, none listed twice.
fn checked<'s>(working: &mut Working, shapes: &'s [Found]) -> Result<&'s Found, ToolError> {
    let ([first, ..], true) = (shapes, shapes.len() >= 2) else {
        return Err(refused("a group needs at least two shapes".into()));
    };
    let deck = working.deck_now()?;
    let index = deck
        .shape_index(&first.part)
        .map_err(|e| ToolError::internal(e.to_string(), "ppt_arrange"))?;
    let container = |found: &Found| -> Option<Vec<usize>> {
        let path = &index.find(&found.local)?.path;
        Some(path.get(..path.len().saturating_sub(1))?.to_vec())
    };
    let shared = container(first);
    if shared.is_none() || shapes.iter().any(|s| s.part != first.part || container(s) != shared) {
        return Err(refused(
            "grouped shapes must share a container (the slide or one group)".into(),
        ));
    }
    for (i, shape) in shapes.iter().enumerate() {
        if shapes.iter().take(i).any(|s| s.local == shape.local) {
            return Err(refused("a shape was listed twice".into()));
        }
    }
    Ok(first)
}

/// `parent` with its children at `places` in a new group in the place of the frontmost, the
/// text around each left where it was.
fn grouped(parent: &Element, places: &[usize], id: u64, frame: (i64, i64, i64, i64)) -> Option<Element> {
    let first = parent.children().get(*places.first()?)?.as_element()?;
    let a = drawingml_like(first);
    let mut places = places.to_vec();
    places.sort_unstable();
    places.dedup();
    let last = *places.last()?;
    let p = parent.children().get(last)?.as_element()?.name().clone();
    let mut group = new_group(&p, &a, id, frame);
    for at in &places {
        group.push(Owned::open(parent.children().get(*at)?.as_element()?));
    }
    let mut owned = Owned::open(parent);
    let after = owned.after(last);
    owned.insert(after, group);
    for at in places.iter().rev() {
        owned.remove(*at)?;
    }
    Some(owned.close())
}

/// A new group (0.1's): `p:grpSp` named `Group <id - 1>`, its frame and child space `frame`.
fn new_group(p: &Name, a: &Name, id: u64, (x, y, cx, cy): (i64, i64, i64, i64)) -> Owned {
    let point = |tag: &str, (n1, v1): (&str, i64), (n2, v2): (&str, i64)| {
        Owned::like(a, tag)
            .with_attr(n1, &v1.to_string())
            .with_attr(n2, &v2.to_string())
    };
    let properties = Owned::like(p, "cNvPr")
        .with_attr("id", &id.to_string())
        .with_attr("name", &format!("Group {}", id.saturating_sub(1)));
    let transform = Owned::like(a, "xfrm")
        .with(point("off", ("x", x), ("y", y)))
        .with(point("ext", ("cx", cx), ("cy", cy)))
        .with(point("chOff", ("x", x), ("y", y)))
        .with(point("chExt", ("cx", cx), ("cy", cy)));
    Owned::like(p, "grpSp")
        .with(
            Owned::like(p, "nvGrpSpPr")
                .with(properties)
                .with(Owned::like(p, "cNvGrpSpPr"))
                .with(Owned::like(p, "nvPr")),
        )
        .with(Owned::like(p, "grpSpPr").with(transform))
}

/// The frame the shape `local` of `part` is drawn with in its container, whole EMU (`x, y,
/// width, height`; 0.1's `left`, `top`, `width`, `height`): its own, or a placeholder's along
/// its chain; `None` where it has none.
fn frame_of(
    deck: &ooxml_slides::Deck,
    office: &Arc<OfficeTables>,
    part: &str,
    local: &str,
) -> Option<(i64, i64, i64, i64)> {
    let path = deck.shape_index(part).ok()?.find(local)?.path.clone();
    let frame = SheetContext::new(deck, office, part).ok()??.placement(&path)?.frame?;
    Some((whole(frame.x), whole(frame.y), whole(frame.width), whole(frame.height)))
}

/// Whether the shape `local` of `part` has a transform of its own (0.1's
/// `has_explicit_transform`).
fn states_transform(working: &mut Working, part: &str, local: &str) -> Result<bool, ToolError> {
    let tree = working.tree(part)?;
    let index = ShapeIndex::of_part(tree.root());
    Ok(index
        .find(local)
        .and_then(|e| shape_at(tree.root(), &e.path))
        .and_then(own_transform)
        .is_some())
}

/// A shape's own transform element.
fn own_transform(shape: &Element) -> Option<&Element> {
    match local(shape) {
        "graphicFrame" => child(shape, "xfrm"),
        "grpSp" => child(shape, "grpSpPr").and_then(|p| child(p, "xfrm")),
        _ => child(shape, "spPr").and_then(|p| child(p, "xfrm")),
    }
}

/// The group `shape` dissolved: the addresses of its members, which keep
/// their ids.
///
/// # Errors
/// A shape that is not a group (`invalid_arguments`); as [`Working::tree`].
pub(super) fn ungroup(working: &mut Working, shape: &Found) -> Result<Vec<String>, ToolError> {
    let tree = working.tree(&shape.part)?;
    let index = ShapeIndex::of_part(tree.root());
    let path = index
        .find(&shape.local)
        .map(|e| e.path.clone())
        .ok_or_else(|| ToolError::internal(format!("{} is gone", address(shape)), "ppt_arrange"))?;
    if shape_at(tree.root(), &path).map(local) != Some("grpSp") {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{} is not a group", address(shape)),
            WayOut::one(Value::from("ppt_arrange delete")),
        )
        .at("targets"));
    }
    let members: Vec<String> = index
        .shapes()
        .iter()
        .filter(|e| e.path.len() == path.len() + 1 && e.path.starts_with(&path))
        .map(|e| e.local.clone())
        .collect();
    working.mutating(&shape.part, &shape.local)?;
    for member in &members {
        working.mutating(&shape.part, member)?;
    }
    let nested = path.len() > 1;
    rearranged(working, shape, |parent, place| {
        let mut owned = Owned::open(parent);
        let mut group = owned.remove(place)?;
        let dissolved = Dissolved::of(&group);
        let a = drawingml_like(parent);
        let at: Vec<usize> = group
            .elements()
            .into_iter()
            .filter(|(_, name)| MEMBERS.contains(&name.as_str()))
            .map(|(at, _)| at)
            .collect();
        for member in &at {
            let member = group.at(*member)?;
            dissolved.compose(member, &a);
            dissolved.lend_fill(member, nested);
        }
        // each put in before the group's place, the last first: they keep their order
        for member in at.iter().rev() {
            let taken = group.remove(*member)?;
            owned.insert(place, taken);
        }
        Some(owned.close())
    })?;
    if nested {
        refit_groups(working, &shape.part, &path)?;
    }
    Ok(members.iter().map(|m| format!("{}.{m}", shape.sheet)).collect())
}

/// What a group's members are carried through as it is dissolved.
struct Dissolved {
    /// Its transform's offset and extent, and its child space's (absent: its own).
    space: Option<[f64; 8]>,
    /// Its rotation, degrees.
    rotation: f64,
    flip_h: bool,
    flip_v: bool,
    /// Its centre.
    centre: (f64, f64),
    /// Its fill, as it states it.
    fill: Option<Arc<Element>>,
}

impl Dissolved {
    /// The group's transform and fill.
    fn of(group: &Owned) -> Dissolved {
        let properties = group.read_child("grpSpPr");
        let transform = properties.as_deref().and_then(|p| child(p, "xfrm")).cloned();
        let number = |holder: Option<&Element>, name: &str| -> Option<f64> {
            #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
            let value = attr(holder?, name)
                .and_then(|v| v.trim().parse::<i64>().ok())
                .map(|v| v as f64);
            value
        };
        let part = |name: &str| transform.as_ref().and_then(|t| child(t, name));
        let flag = |name: &str| {
            transform
                .as_ref()
                .is_some_and(|t| matches!(attr(t, name), Some("1" | "true")))
        };
        let (off, ext) = (part("off"), part("ext"));
        let (ox, oy) = (number(off, "x").unwrap_or(0.0), number(off, "y").unwrap_or(0.0));
        let (ex, ey) = (number(ext, "cx").unwrap_or(0.0), number(ext, "cy").unwrap_or(0.0));
        let space = (off.is_some() && ext.is_some()).then(|| {
            let (ch_off, ch_ext) = (part("chOff"), part("chExt"));
            [
                ox,
                oy,
                ex,
                ey,
                ch_off.map_or(ox, |c| number(Some(c), "x").unwrap_or(ox)),
                ch_off.map_or(oy, |c| number(Some(c), "y").unwrap_or(oy)),
                ch_ext.map_or(ex, |c| number(Some(c), "cx").unwrap_or(ex)),
                ch_ext.map_or(ey, |c| number(Some(c), "cy").unwrap_or(ey)),
            ]
        });
        let rot = transform
            .as_ref()
            .and_then(|t| attr(t, "rot"))
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(0);
        #[allow(clippy::cast_precision_loss, reason = "a rotation is far below 2^52")]
        let rotation = rot as f64 / DEGREE;
        Dissolved {
            space,
            rotation,
            flip_h: flag("flipH"),
            flip_v: flag("flipV"),
            centre: (ox + ex / 2.0, oy + ey / 2.0),
            fill: properties.as_deref().and_then(fill_of).cloned(),
        }
    }

    /// `member`'s transform carried out of the group (0.1's `_compose_into_parent`): nothing
    /// where it has no frame of its own or the group none.
    fn compose(&self, member: &mut Owned, a: &Name) {
        let Some([ox, oy, ex, ey, cox, coy, cex, cey]) = self.space else {
            return;
        };
        let Some(own) = member_frame(member) else {
            return;
        };
        let (left, top, width, height, own_rot) = own;
        let sx = if cex == 0.0 { 1.0 } else { ex / cex };
        let sy = if cey == 0.0 { 1.0 } else { ey / cey };
        let (x, y, w, h) = (ox + (left - cox) * sx, oy + (top - coy) * sy, width * sx, height * sy);
        let (mut cx, mut cy) = (x + w / 2.0, y + h / 2.0);
        let (centre_x, centre_y) = self.centre;
        if self.flip_h {
            cx = 2.0 * centre_x - cx;
        }
        if self.flip_v {
            cy = 2.0 * centre_y - cy;
        }
        if self.rotation != 0.0 {
            let angle = self.rotation.to_radians();
            let (dx, dy) = (cx - centre_x, cy - centre_y);
            cx = centre_x + dx * angle.cos() - dy * angle.sin();
            cy = centre_y + dx * angle.sin() + dy * angle.cos();
        }
        let Some(transform) = transform_of(member, a) else {
            return;
        };
        let offset = transform.sub(a, "off", Some(TRANSFORM));
        offset.set_attr("x", &whole(cx - w / 2.0).to_string());
        offset.set_attr("y", &whole(cy - h / 2.0).to_string());
        let extent = transform.sub(a, "ext", Some(TRANSFORM));
        extent.set_attr("cx", &whole(w).to_string());
        extent.set_attr("cy", &whole(h).to_string());
        // a reflection reverses the sense of a rotation inside it; two cancel out
        let sign = if self.flip_h == self.flip_v { 1.0 } else { -1.0 };
        let combined = whole((self.rotation + sign * own_rot) * DEGREE).rem_euclid(TURN);
        if combined != 0 {
            transform.set_attr("rot", &combined.to_string());
        } else if transform.attr("rot").is_some() {
            transform.remove_attr("rot");
        }
        for (name, flipped) in [("flipH", self.flip_h), ("flipV", self.flip_v)] {
            if flipped {
                if matches!(transform.attr(name), Some("1" | "true")) {
                    transform.remove_attr(name);
                } else {
                    transform.set_attr(name, "1");
                }
            }
        }
    }

    /// `member` filled like its group (`a:grpFill`) given the group's fill, or none where
    /// the group states none (0.1's `_inherit_group_fill`); a member of a nested group whose
    /// own fill is like its group's keeps that (its group is now the member's).
    fn lend_fill(&self, member: &mut Owned, nested: bool) {
        let holder = match member.local() {
            "graphicFrame" => return,
            "grpSp" => "grpSpPr",
            _ => "spPr",
        };
        let Some(properties) = member.child(holder) else {
            return;
        };
        let like_group = self.fill.as_deref().is_some_and(|f| local(f) == "grpFill");
        if nested && like_group {
            return;
        }
        let Some(a) = properties.read_child("grpFill").map(|f| f.name().clone()) else {
            return;
        };
        let fill = match self.fill.as_deref() {
            Some(fill) if !like_group => Owned::open(fill),
            _ => Owned::like(&a, "noFill"),
        };
        put_fill(properties, fill);
    }
}

/// A member's frame in its group's child space and its rotation in degrees, from its own
/// transform; `None` where it states no offset or extent.
fn member_frame(member: &Owned) -> Option<(f64, f64, f64, f64, f64)> {
    let element = member.clone().close();
    let transform = own_transform(&element)?;
    let (offset, extent) = (child(transform, "off")?, child(transform, "ext")?);
    let number = |e: &Element, name: &str| -> Option<f64> {
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        let value = attr(e, name)
            .map_or(Some(0), |v| v.trim().parse::<i64>().ok())
            .map(|v| v as f64);
        value
    };
    let rot = number(transform, "rot").unwrap_or(0.0) / DEGREE;
    Some((
        number(offset, "x")?,
        number(offset, "y")?,
        number(extent, "cx")?,
        number(extent, "cy")?,
        rot,
    ))
}
