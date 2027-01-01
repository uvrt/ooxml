//! Owns: `ppt_manage_slides delete_empty_placeholders` (0.1's
//! `Slide.delete_empty_placeholders`): a slide's empty placeholders
//! ([`ooxml_slides_layout::checks::empty_placeholders`], measured in PowerPoint 16) deleted in
//! one step, but for an empty title (a title names the slide in the outline, in navigation and
//! to a screen reader: the fix is to fill it) and a placeholder that draws a fill or an
//! outline, its own or its layout placeholder's (PowerPoint draws that box in a show and an
//! export too); what was kept said, with the way to fix it.
//!
//! Must not: delete a shape but as `ppt_arrange` deletes one (`shapes::arrange::delete`).

use crate::edit::{DeckEdit, Working};
use crate::read::sheet::{Frame, Sheet as Shapes};
use crate::shapes::arrange::delete::delete;
use crate::shapes::frames::slide_bounds;
use crate::text::Found;
use ooxml_slides::{Sheet, SlideEntry};
use ooxml_slides_layout::checks::empty_placeholders;
use ooxml_slides_layout::SheetContext;
use ooxml_tools::news::News;
use ooxml_tools::{Done, ToolError};
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};

const WHERE: &str = "tools-slides:empty_placeholders";

/// Placeholder types a title is (0.1's `_TITLE_TYPES`).
const TITLES: [&str; 2] = ["title", "ctrTitle"];

/// The fills a `p:spPr` or an `a:ln` states (0.1's `FILL_TAGS`).
const FILLS: [&str; 6] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];

/// `delete_empty_placeholders` on the slide `target` (its address `s:<id>`).
///
/// # Errors
/// As [`Working`]'s; the store's refusal of the step.
pub(super) fn delete_empty_placeholders(
    call: &crate::call::DeckCall<'_>,
    target: &SlideEntry,
) -> Result<Done, ToolError> {
    let address = format!("s:{}", target.id);
    let edit = Emptied { slide: target };
    let edited = call.editor()?.run(&edit)?;
    let ids = |key: &str| -> Vec<String> {
        edited
            .out
            .get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default()
    };
    let (deleted, titles, boxes) = (ids("deleted"), ids("titles"), ids("boxes"));
    let mut summary = format!("Deleted {} empty placeholder(s) on {address}", deleted.len());
    if !titles.is_empty() {
        summary.push_str(&format!("; kept the empty title {}: fill it", titles.join(", ")));
    }
    if !boxes.is_empty() {
        summary.push_str(&format!(
            "; kept {}: its fill or outline is drawn; delete it with ppt_arrange if the box should go",
            boxes.join(", ")
        ));
    }
    let mut data = Map::new();
    data.insert("slide".into(), Value::from(address));
    data.insert("deleted".into(), Value::from(deleted.clone()));
    if !titles.is_empty() {
        data.insert("empty_title".into(), Value::from(titles));
    }
    if !boxes.is_empty() {
        data.insert("kept_drawn".into(), Value::from(boxes));
    }
    let mut done = Done::new(summary);
    let data = Value::Object(data);
    let news = News {
        removed: deleted.clone(),
        ..News::default()
    };
    done.news = Some(news.of(&data, &["empty_title", "kept_drawn"]).into());
    done.removed = deleted;
    // the slide is checked whatever was deleted (0.1's `call.touch`)
    done.checked.push(format!("s:{}", target.id));
    done.data = Some(data.into());
    Ok(done)
}

/// The edit: the doomed placeholders deleted; the ids deleted and kept.
struct Emptied<'a> {
    slide: &'a SlideEntry,
}

impl DeckEdit for Emptied<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let kept = emptied(working, self.slide.id)?;
        Ok(json!({"deleted": kept.deleted, "titles": kept.titles, "boxes": kept.boxes}))
    }
}

/// What [`emptied`] did: the ids deleted, and the empty titles and drawn boxes it kept.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    pub deleted: Vec<String>,
    pub titles: Vec<String>,
    pub boxes: Vec<String>,
}

/// The slide `id`'s empty placeholders deleted in `working` as it is now (0.1's
/// `delete_empty_placeholders`), but an empty title and one that draws a box.
///
/// # Errors
/// As [`Working::deck_now`] and `ppt_arrange`'s delete.
pub(crate) fn emptied(working: &mut Working, id: u32) -> Result<Kept, ToolError> {
    emptied_in(working, id, None)
}

/// [`emptied`], of the placeholders that lie in `area` alone (EMU), where one is given.
///
/// # Errors
/// As [`emptied`].
pub(crate) fn emptied_in(working: &mut Working, id: u32, area: Option<Frame>) -> Result<Kept, ToolError> {
    let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
    let deck = working.deck_now()?;
    // (another writer may have taken the slide out since the call read the deck)
    let slide = crate::place::slide_again(&deck, id, "slide")?.clone();
    let part = &slide.part;
    let mut kept = Kept::default();
    let Some(context) = SheetContext::new(&deck, working.office(), part).map_err(|e| internal(&e))? else {
        return Ok(kept);
    };
    let shapes = Shapes::of(&deck, part).map_err(|e| internal(&e))?;
    let all = shapes.shapes();
    let layout = layout_tree(&deck, &slide);
    let mut doomed = Vec::new();
    let lies_in = |path: &[usize]| {
        let Some((x, y, w, h)) = area else { return true };
        let bounds = context.placement(path).as_ref().and_then(slide_bounds);
        bounds.is_some_and(|(left, top, wide, tall)| left < x + w && x < left + wide && top < y + h && y < top + tall)
    };
    for empty in empty_placeholders(&context) {
        if !lies_in(&empty.path) {
            continue;
        }
        let Some(shape) = all.iter().find(|s| s.path == empty.path) else {
            continue;
        };
        let Some(local_id) = shape.local.clone() else {
            continue;
        };
        let address = format!("{id}.{local_id}");
        let kind = empty.kind.as_deref();
        if kind.is_some_and(|k| TITLES.contains(&k)) {
            kept.titles.push(address);
            continue;
        }
        let from_layout = layout
            .as_ref()
            .and_then(|tree| layout_placeholder(tree.root(), kind, empty.idx));
        if draws_box(shape.element, from_layout) {
            kept.boxes.push(address);
            continue;
        }
        doomed.push((address, local_id));
    }
    for (i, (address, local_id)) in doomed.into_iter().enumerate() {
        let found = Found {
            part: part.clone(),
            sheet: Sheet::Slide(id),
            local: local_id,
        };
        delete(working, &found, i)?;
        kept.deleted.push(address);
    }
    Ok(kept)
}

/// The slide's layout part's tree.
fn layout_tree(deck: &ooxml_slides::Deck, slide: &SlideEntry) -> Option<ooxml_xml::Tree> {
    let layout = slide.layout.as_deref()?;
    deck.package().tree(layout).ok().flatten()
}

/// The layout shape a placeholder (`kind`, `idx`) inherits from (0.1's
/// `_find_layout_placeholder`): the one of its idx, else the one of its type; none where
/// either is ambiguous ("an ambiguous idx match is worse than none").
pub(crate) fn layout_placeholder<'t>(root: &'t Element, kind: Option<&str>, idx: Option<i64>) -> Option<&'t Element> {
    let tree = child(root, "cSld").and_then(|c| child(c, "spTree"))?;
    let mut by_idx = Vec::new();
    let mut by_type = Vec::new();
    for shape in tree.child_elements() {
        let Some(container) = non_visual(local(shape)) else {
            continue;
        };
        let Some(ph) = child(shape, container)
            .and_then(|nv| child(nv, "nvPr"))
            .and_then(|nv| child(nv, "ph"))
        else {
            continue;
        };
        let its_idx = attr(ph, "idx").and_then(|i| i.trim().parse::<i64>().ok()).unwrap_or(0);
        if its_idx == idx.unwrap_or(0) {
            by_idx.push(shape);
        }
        if kind.is_some() && attr(ph, "type") == kind {
            by_type.push(shape);
        }
    }
    match (by_idx.as_slice(), by_type.as_slice()) {
        ([one], _) | (_, [one]) => Some(one),
        _ => None,
    }
}

/// The non-visual container of a shape that has a frame (0.1's `_XFRM_PARENT` and
/// `_nv_container`).
fn non_visual(kind: &str) -> Option<&'static str> {
    match kind {
        "sp" => Some("nvSpPr"),
        "pic" => Some("nvPicPr"),
        "cxnSp" => Some("nvCxnSpPr"),
        "grpSp" => Some("nvGrpSpPr"),
        "graphicFrame" => Some("nvGraphicFramePr"),
        _ => None,
    }
}

/// Whether a placeholder draws a fill or an outline (0.1's `_draws_box`): what its own
/// `p:spPr` says, else what its layout placeholder's says, a fill and an outline each on its
/// own; `a:noFill` draws nothing.
fn draws_box(shape: &Element, layout: Option<&Element>) -> bool {
    let fill_of = |parent: &Element| {
        parent
            .child_elements()
            .find(|c| FILLS.contains(&local(c)))
            .map(|c| local(c).to_owned())
    };
    let mut fill: Option<String> = None;
    let mut line: Option<String> = None;
    for element in [Some(shape), layout].into_iter().flatten() {
        let Some(properties) = child(element, "spPr") else {
            continue;
        };
        if fill.is_none() {
            fill = fill_of(properties);
        }
        if line.is_none() {
            line = child(properties, "ln").and_then(fill_of);
        }
    }
    [fill, line].iter().flatten().any(|tag| tag != "noFill")
}
