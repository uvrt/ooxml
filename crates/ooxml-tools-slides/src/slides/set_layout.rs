//! Owns: `ppt_manage_slides set_layout` (0.1's `_set_layout`): the slide put on another layout
//! as PowerPoint's Layout menu puts it (`ooxml_slides::layout_change`, measured in 0.1's round
//! 7), in one step, and its reply -- each placeholder kept and where it went, those added and
//! removed, the orphans and why, the boxes dropped -- with the way to undo what was not meant.
//!
//! Must not: write the slide's XML (`ooxml_slides::layout_change`), or resolve where a shape is
//! drawn but as the deck's layout engine does (`SheetContext`).

use crate::call::DeckCall;
use crate::checks::template_key_of;
use crate::edit::{DeckEdit, Working};
use crate::place::{layout_again, slide_again};
use crate::read::sheet::box_pt;
use crate::shapes::frames::slide_bounds;
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::picture_header::pixels_and_density;
use ooxml_slides::layout_change::{apply, with_layout, Drawn, Emu, Given, Image, Plan, DEFAULT_DPI};
use ooxml_slides::new_parts::default_language;
use ooxml_slides::{Deck, LedgerKey, ShapeIndex, SlideEntry};
use ooxml_slides_layout::SheetContext;
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};
use std::sync::Arc;

const WHERE: &str = "tools-slides:set_layout";

/// `set_layout` of the slide `target` onto the layout `layout` names.
///
/// # Errors
/// `invalid_arguments` without a layout, `not_found` for one the deck lacks, each with the
/// layouts to choose from; the store's refusal of the step.
pub(super) fn set_layout(
    call: &DeckCall<'_>,
    target: &SlideEntry,
    layout: Option<&str>,
) -> Result<Done<Value>, ToolError> {
    let deck = call.deck;
    let (key, name, part) = chosen(deck, layout, "layout")?;
    let edit = Relayout {
        slide: target.id,
        layout: &part,
        language: &default_language(deck.package(), deck.presentation(), Some(call.language)),
    };
    let edited = call.editor()?.run(&edit)?;
    let out = &edited.out;
    let address = format!("s:{}", target.id);
    let on = |id: &Value| format!("{}.{}", target.id, id.as_str().unwrap_or_default());
    let list = |name: &str| out.get(name).and_then(Value::as_array).cloned().unwrap_or_default();
    let ids = |name: &str| list(name).iter().map(on).collect::<Vec<_>>();
    let (added, removed) = (ids("added"), ids("removed"));
    let orphans: Vec<(String, String)> = list("orphans")
        .iter()
        .map(|o| {
            let what = o.get(1).and_then(Value::as_str).unwrap_or_default();
            (
                on(&o[0]),
                format!("no {what} placeholder left on {key} {}", repr_str(&name)),
            )
        })
        .collect();
    let matched = list("matched");
    let dropped = list("boxes_dropped");
    let mut data = Map::new();
    data.insert("slide".into(), Value::from(address.clone()));
    data.insert("layout".into(), Value::from(format!("{key} ({name})")));
    let placeholders = matched
        .iter()
        .map(|m| json!({"shape": on(&m[0]), "to": format!("{key}.{}", m[1].as_str().unwrap_or_default())}));
    data.insert("placeholders".into(), Value::Array(placeholders.collect()));
    if !added.is_empty() {
        data.insert("added".into(), Value::from(added.clone()));
    }
    if !removed.is_empty() {
        data.insert("removed_empty".into(), Value::from(removed.clone()));
    }
    if !orphans.is_empty() {
        let shown = orphans.iter().map(|(shape, why)| json!({"shape": shape, "why": why}));
        data.insert("orphans".into(), Value::Array(shown.collect()));
    }
    if !dropped.is_empty() {
        let shown = dropped.iter().map(|d| {
            let emu = |k: usize| d.get(k).and_then(Value::as_i64).unwrap_or_default();
            json!({"shape": on(&d[0]), "box": box_pt(Some((emu(1), emu(2), emu(3), emu(4))))})
        });
        data.insert("boxes_dropped".into(), Value::Array(shown.collect()));
    }
    if let Some(note) = note(!dropped.is_empty(), !orphans.is_empty()) {
        data.insert("note".into(), Value::from(note));
    }
    let mut summary = format!(
        "Put {address} on {key} ({name}): {} placeholder(s) kept, {} added",
        matched.len(),
        added.len()
    );
    if !orphans.is_empty() {
        let each: Vec<String> = orphans.iter().map(|(shape, why)| format!("{shape} ({why})")).collect();
        summary.push_str(&format!("; {} orphan(s): {}", orphans.len(), each.join(", ")));
    }
    let mut done = Done::new(summary);
    done.changed.push(address);
    done.created = added;
    done.removed = removed;
    done.data = Some(Value::Object(data));
    Ok(done)
}

/// What the reply says to do about boxes dropped and orphans left, where there are any.
fn note(dropped: bool, orphans: bool) -> Option<String> {
    let mut notes = Vec::new();
    if dropped {
        notes.push(
            "placeholders with a box of their own now take the layout's, as in PowerPoint (their text and \
             formatting stay): set a box again with ppt_set_shape if it was meant",
        );
    }
    if orphans {
        notes.push(
            "orphans keep their content where it was drawn, snapped to the nearer side, as PowerPoint keeps \
             them; move it into a placeholder (ppt_set_text) and delete the orphan, or keep it",
        );
    }
    (!notes.is_empty()).then(|| notes.join("; "))
}

/// The layout `address` names (0.1's `_template_layout`): by its key (`L2`, `L2.3` naming its
/// shape), its name or its part; its key, name and part.
///
/// # Errors
/// `invalid_arguments` at `field` where none is given, listing the masters and layouts;
/// `not_found` for one the deck lacks, listing the layouts.
pub(crate) fn chosen(deck: &Deck, address: Option<&str>, field: &str) -> Result<(String, String, String), ToolError> {
    let internal = |e: ooxml_slides::SlidesError| ToolError::internal(e.to_string(), WHERE);
    let layouts = deck.layouts().map_err(internal)?;
    let Some(address) = address.filter(|a| !a.is_empty()) else {
        let masters = deck.masters().map_err(internal)?;
        let options = masters
            .iter()
            .chain(&layouts)
            .take(50)
            .map(|t| Value::from(format!("{} ({})", t.key, t.name)));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("give {field}: a layout, L2 or its name"),
            WayOut::options(options.collect()).unwrap_or_else(|| WayOut::one(Value::from("describe"))),
        )
        .at(field));
    };
    let wanted = match template_key_of(address) {
        Some(_) => address.split('.').next().unwrap_or(address),
        None => address,
    };
    if let Some(found) = layouts
        .iter()
        .find(|t| wanted == t.name || wanted == t.part || wanted == t.key.to_string())
    {
        return Ok((found.key.to_string(), found.name.clone(), found.part.clone()));
    }
    let options = layouts
        .iter()
        .take(50)
        .map(|t| Value::from(format!("{} ({})", t.key, t.name)));
    Err(ToolError::refusal(
        Refusal::NotFound,
        format!("no layout {}", repr_str(address)),
        WayOut::options(options.collect()).unwrap_or_else(|| WayOut::one(Value::from("describe"))),
    )
    .at(field))
}

/// The edit: the slide on the layout; what moved where, by shape id.
struct Relayout<'a> {
    /// The slide's id: its part found again by each prepare, on the version it runs on.
    slide: u32,
    /// The layout's part, found again by each prepare.
    layout: &'a str,
    language: &'a str,
}

impl DeckEdit for Relayout<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
        // the slide and the layout found again on the version this prepare runs on, before
        // any id is drawn: one another writer took out is refused with nothing drawn
        let part = &slide_again(working.deck(), self.slide, "slide")?.part.clone();
        layout_again(working.deck(), self.layout, "layout")?;
        let deck = working.deck_now()?;
        let slide = working.tree(part)?;
        let layout = working.tree(self.layout)?;
        let plan = Plan::new(slide.root(), layout.root())
            .ok_or_else(|| internal(&format!("{part} or {} has no shape tree", self.layout)))?;
        let new_ids = working.new_shape_ids(&LedgerKey::Slide(self.slide), part, plan.new_ids())?;
        let here = SheetContext::new(&deck, working.office(), part).map_err(|e| internal(&e))?;
        let there = SheetContext::new(&deck, working.office(), self.layout).map_err(|e| internal(&e))?;
        let (slide_index, layout_index) = (ShapeIndex::of_part(slide.root()), ShapeIndex::of_part(layout.root()));
        let drawn = |id: &str| {
            let placement = here.as_ref()?.placement(&slide_index.find(id)?.path)?;
            let frame = placement.frame.as_ref()?;
            #[allow(clippy::cast_possible_truncation)]
            let turn = (frame.rotation.round() as i64, frame.flip_h, frame.flip_v);
            Some(Drawn {
                bounds: slide_bounds(&placement)?,
                turn,
            })
        };
        let layout_box = |id: &str| -> Option<Emu> {
            let placement = there.as_ref()?.placement(&layout_index.find(id)?.path)?;
            slide_bounds(&placement)
        };
        let relationships = deck.package().relationships(part).map_err(|e| internal(&e))?;
        let image = |rid: &str| {
            let target = relationships.get(rid)?.target_part.clone()?;
            let data = deck.package().read(&target).ok()??;
            Some(image_of(&data))
        };
        let given = Given {
            slide_width: deck.size().0,
            language: self.language,
            new_ids: &new_ids,
            drawn: &drawn,
            layout_box: &layout_box,
            image: &image,
        };
        let (root, change) = apply(&plan, slide.root(), layout.root(), &given)
            .ok_or_else(|| internal(&format!("{part} could not take {}", self.layout)))?;
        working.put(part, slide.with_root(Arc::new(root)));
        let package = working.package_now()?;
        let package = with_layout(&package, part, self.layout).map_err(|e| internal(&e))?;
        working.adopt(&package)?;
        Ok(json!({
            "matched": change.matched,
            "added": change.added,
            "removed": change.removed,
            "orphans": change.orphans,
            "boxes_dropped": change.boxes_dropped.iter().map(|(id, (x, y, w, h))| json!([id, x, y, w, h])).collect::<Vec<_>>(),
        }))
    }
}

/// What an image's header says of its size, as 0.1 reads it (`native_size`): its pixels, and
/// the density a PNG's `pHYs` or a JPEG's JFIF header states in whole dots per inch (0.1 reads
/// a BMP's or a GIF's as none), [`DEFAULT_DPI`] where it states none.
fn image_of(data: &[u8]) -> Image {
    let Some((w, h, dx, dy)) = pixels_and_density(data) else {
        return Image {
            pixels: None,
            dpi: (DEFAULT_DPI, DEFAULT_DPI),
        };
    };
    let stated = data.starts_with(b"\x89PNG") || data.starts_with(b"\xff\xd8");
    // two decimals first, then whole dots, as 0.1 rounds them
    let whole = |d: f64| {
        let d = ((d * 100.0).round_ties_even() / 100.0).round_ties_even();
        if stated && d != 0.0 {
            d
        } else {
            DEFAULT_DPI
        }
    };
    Image {
        pixels: Some((w, h)),
        dpi: (whole(dx), whole(dy)),
    }
}
