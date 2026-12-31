//! Owns: the slide tools pptx-agent 0.1 offers for decks (phase 4, T5; its `tools/slides.py`):
//! `ppt_add_slide` ([`add_slide`]: a slide from a layout named as describe names it, at a
//! position, with its title, its body's lines by level and its notes written, and the footers
//! Header & Footer gives a new slide), and `ppt_manage_slides`' `duplicate`, `move`, `delete`,
//! `delete_empty_placeholders` (`empty_placeholders`), `set_layout` (`set_layout`), `import` (`import`) and `find_by_title` ([`manage_slides`]), and `ppt_edit_master`'s prompts, footers and layout placeholders ([`edit_master`]), and `ppt_follow_sample`'s sample, copies and reply ([`follow_sample`]), each with 0.1's reply (the slide, its position,
//! its placeholders and content area; the slide order) and its refusals (a position out of
//! range that is a slide's id says which slide that is). The slide list itself changes
//! through `ooxml_slides::slide_list`, and new slide ids come from the deck's ledger.
//!
//! Must not: write slide XML (`ooxml_slides::new_parts::slide`) or the list's
//! (`ooxml_slides::slide_list`), or change the deck but through the call's editor.

use crate::args::{AddSlide, ManageSlides, ManageSlidesAction};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::place::layout_again;
use crate::read::describe::slide_content_area;
use crate::read::sheet::box_pt;
use crate::shapes::frames::slide_bounds;
use crate::shapes::moving::placement;
use crate::text::facts::{body_text, by_field, Spot};
use crate::text::{write_notes, write_text, Found};
use ooxml_base::pyfmt::repr_str;
use ooxml_fonts::OfficeTables;
use ooxml_slides::new_parts::{default_language, slide as new_slide};
use ooxml_slides::sample_colours::Sample;
use ooxml_slides::table_style_import::Restyled;
use ooxml_slides::{comments, reshape, slide_list, Deck, LedgerKey, ShapeIndex, Sheet, SlideEntry};
use ooxml_tools::news::News;
use ooxml_tools::written::Written;
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::Tree;
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-slides:slides";
/// A slide's content type.
const CT_SLIDE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";
/// A slide's relationship to its layout.
const REL_LAYOUT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout";
/// A placeholder index above this one was added to the layout: the reply says which.
const LAYOUT_ADDED_IDX: i64 = 12;

/// `ppt_add_slide`: a new slide from a layout.
#[must_use]
pub fn add_slide(args: &AddSlide, call: &DeckCall<'_>) -> ToolResult {
    match added(args, call) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

fn added(args: &AddSlide, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let deck = call.deck;
    let layout = layout_named(deck, &args.layout)?;
    let index = position(call, args.at, "at")?;
    let language = default_language(deck.package(), deck.presentation(), Some(call.language));
    let edit = AddSlideEdit {
        args,
        layout: &layout,
        index,
        language: &language,
        written: call.written,
    };
    let edited = call.editor()?.run(&edit)?;
    let id = edited.out.get("slide").and_then(Value::as_u64).unwrap_or_default();
    let address = format!("s:{id}");
    let mut done = Done::new(format!("Added slide {address} ({})", args.layout));
    if let Some(name) = args.ref_.clone().filter(|r| !r.is_empty()) {
        done.refs.push((name, address.clone()));
    }
    done.created.push(address.clone());
    let mut data = edited.out;
    if let Some(data) = data.as_object_mut() {
        data.insert("slide".into(), Value::from(address));
    }
    done.news = Some(news::added(args, &data, &done.created).into());
    done.data = Some(data.into());
    Ok(done)
}

/// The layout `name` names, as 0.1's `deck.layout` finds one: by its name, its part or its
/// key (`L2`), the first in describe's order; its part and name.
///
/// # Errors
/// `not_found` listing the layouts' names.
fn layout_named(deck: &Deck, name: &str) -> Result<(String, String), ToolError> {
    let layouts = deck.layouts().map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    if let Some(found) = layouts
        .iter()
        .find(|t| name == t.name || name == t.part || name == t.key.to_string())
    {
        return Ok((found.part.clone(), found.name.clone()));
    }
    let names = layouts.iter().take(50).map(|t| t.name.clone());
    let way_out = WayOut::names(names).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    Err(ToolError::refusal(Refusal::NotFound, format!("no layout {}", repr_str(name)), way_out).at("layout"))
}

/// The 0-based position `at` (from 1, up to one past the last) names; `None` for last (0.1's
/// `_position`).
///
/// # Errors
/// `invalid_arguments` at `field` for one out of range, saying which slide it is where it is
/// a slide's id.
fn position(call: &DeckCall<'_>, at: Option<i64>, field: &str) -> Result<Option<usize>, ToolError> {
    let Some(at) = at else { return Ok(None) };
    let count = call.deck.slides().len();
    match usize::try_from(at) {
        Ok(n) if (1..=count + 1).contains(&n) => Ok(Some(n - 1)),
        _ => Err(out_of_range(call, at, count + 1, field)),
    }
}

/// The 0-based place `index` a call read ([`position`]; `None`: last), checked again on the
/// version a prepare runs on, before any id is drawn: another writer may have taken slides
/// out since the call read the list.
///
/// # Errors
/// `invalid_arguments` at `field` for a place past the end of the list as it is now.
fn place_again(working: &Working, index: Option<usize>, field: &str) -> Result<Option<usize>, ToolError> {
    let last = working.deck().slides().len() + 1;
    match index {
        Some(index) if index >= last => Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "position {}; from 1 to {last} now: another writer took slides out since the call read the deck",
                index + 1
            ),
            WayOut::one(Value::from(last)),
        )
        .at(field)),
        other => Ok(other),
    }
}

/// 0.1's refusal of a position out of `1..=last`, with its `id_hint`; the way out is the
/// call made again at the position the number is a slide's id of, else at `last` (rule 2).
fn out_of_range(call: &DeckCall<'_>, at: i64, last: usize, field: &str) -> ToolError {
    let named = call.deck.slides().iter().position(|s| i64::from(s.id) == at);
    let hint = named
        .map(|k| format!("; slide id {at} is slide {}: write 's:{at}' or {}", k + 1, k + 1))
        .unwrap_or_default();
    let mut arguments = call.arguments.clone();
    arguments.insert(field.to_owned(), Value::from(named.map_or(last, |k| k + 1)));
    let retry = TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    };
    ToolError::refusal(
        Refusal::InvalidArguments,
        format!("position {at}; from 1 to {last}{hint}"),
        WayOut::call(retry),
    )
    .at(field)
}

/// The slide order, as replies give it.
fn order(deck: &Deck) -> Value {
    Value::from(deck.slides().iter().map(|s| format!("s:{}", s.id)).collect::<Vec<_>>())
}

/// One `ppt_add_slide` call's edit.
struct AddSlideEdit<'a> {
    args: &'a AddSlide,
    /// The layout's part and name.
    layout: &'a (String, String),
    index: Option<usize>,
    language: &'a str,
    /// The values written in its texts for references.
    written: &'a [Written],
}

impl DeckEdit for AddSlideEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
        let (layout_part, layout_name) = self.layout;
        // the layout and the place found again on the version this prepare runs on, before
        // the slide's id is drawn (a title or body the layout has no placeholder for is
        // refused after it, as in 0.1)
        layout_again(working.deck(), layout_part, "layout")?;
        let index = place_again(working, self.index, "at")?;
        let (id, part) = new_slide_in(working, layout_part, index, self.language)?;
        let shapes = top_placeholders(&working.tree(&part)?);
        let found = |local: &str| Found {
            part: part.clone(),
            sheet: Sheet::Slide(id),
            local: local.to_owned(),
        };
        if let Some(title) = &self.args.title {
            let Some((local, _)) = shapes
                .iter()
                .find(|(_, kind)| matches!(kind.as_deref(), Some("title" | "ctrTitle")))
            else {
                return Err(no_placeholder(layout_name, "title"));
            };
            write_text(working, &found(local), title)?;
            let placed = by_field(self.written).remove("title").unwrap_or_default();
            Spot::of(&found(local), None).written(working, Some(""), &placed)?;
        }
        if let Some(body) = &self.args.body {
            let Some((local, _)) = shapes
                .iter()
                .find(|(_, kind)| matches!(kind.as_deref(), None | Some("body" | "obj")))
            else {
                return Err(no_placeholder(layout_name, "body"));
            };
            let lines = body_lines(body);
            let text: Vec<&str> = lines.iter().map(|(t, _)| t.as_str()).collect();
            write_text(working, &found(local), &text.join("\n"))?;
            leveled(working, &found(local), &lines)?;
            let placed = in_lines(body, &lines, self.written);
            Spot::of(&found(local), None).written(working, Some(""), &placed)?;
        }
        // 0.1 writes notes given text: none for an empty one
        if let Some(notes) = self.args.notes.as_deref().filter(|n| !n.is_empty()) {
            write_notes(working, id, notes, self.language)?;
        }
        let deck = working.deck_now()?;
        let entry = deck
            .slide(id)
            .ok_or_else(|| internal(&format!("slide {id} went missing")))?;
        let n = deck.slides().iter().position(|s| s.id == id).unwrap_or_default() + 1;
        Ok(json!({
            "content_area": box_pt(slide_content_area(&deck, entry).ok()),
            "n": n,
            "placeholders": placeholders_json(&deck, working.office(), entry)?,
            "slide": id,
        }))
    }
}

/// A new slide on the layout `layout_part`, listed at the 0-based `index` (last: `None`), as
/// 0.1's `deck.add_slide` makes one: the layout's placeholders empty, and the footers Header &
/// Footer gives a new slide. Its id and part.
///
/// # Errors
/// As [`Working::tree`]; a layout with no shape tree, or no slide id left, as internal errors.
pub(crate) fn new_slide_in(
    working: &mut Working,
    layout_part: &str,
    index: Option<usize>,
    language: &str,
) -> Result<(u32, String), ToolError> {
    let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
    let layout = working.tree(layout_part)?;
    let slide = new_slide::from_layout(layout.root(), language)
        .ok_or_else(|| internal(&format!("{layout_part} has no shape tree")))?;
    let package = working.package_now()?;
    let part = ooxml_opc::write::unused_name(&package, "ppt/slides/slide{n}.xml");
    let package = package.with_new_tree(&part, Tree::from_root(Arc::new(slide)));
    let package = ooxml_opc::write::with_override(&package, &part, CT_SLIDE).map_err(|e| internal(&e))?;
    let (package, _) =
        ooxml_opc::write::with_relationship(&package, &part, REL_LAYOUT, layout_part).map_err(|e| internal(&e))?;
    working.adopt(&package)?;
    let id = working
        .new_slide_id()?
        .ok_or_else(|| internal(&"every slide id from 256 to 2147483647 is taken"))?;
    let presentation = working.deck().presentation().to_owned();
    let package = working.package_now()?;
    let package = slide_list::with_listed(&package, &presentation, &part, id, index).map_err(|e| internal(&e))?;
    working.adopt(&package)?;
    add_footers(working, &part, id, layout_part)?;
    Ok((id, part))
}

/// 0.1's refusal of a title or body for a layout without that placeholder.
fn no_placeholder(layout: &str, kind: &str) -> ToolError {
    ToolError::refusal(
        Refusal::InvalidArguments,
        format!("layout {} has no {kind} placeholder", repr_str(layout)),
        WayOut::one(Value::from("describe")),
    )
    .at(kind)
}

/// The slide's top-level placeholders, in order: each shape's local id and its type (`None`
/// where it states none).
pub(crate) fn top_placeholders(tree: &Tree) -> Vec<(String, Option<String>)> {
    let Some(shapes) = child(tree.root(), "cSld").and_then(|c| child(c, "spTree")) else {
        return Vec::new();
    };
    elements(shapes)
        .filter_map(|shape| {
            let nv = elements(shape).find(|e| local(e).starts_with("nv"))?;
            let id = child(nv, "cNvPr").and_then(|c| attr(c, "id"))?;
            let ph = child(nv, "nvPr").and_then(|n| child(n, "ph"))?;
            Some((id.to_owned(), attr(ph, "type").map(str::to_owned)))
        })
        .collect()
}

/// The footers a slide made with New Slide gets once Header & Footer was applied to all,
/// added to the slide `id`'s part (0.1's `footers_for_new_slide`).
fn add_footers(working: &mut Working, part: &str, id: u32, layout_part: &str) -> Result<(), ToolError> {
    let deck = working.deck_now()?;
    let Some(master_part) = deck.master_of(layout_part).map(str::to_owned) else {
        return Ok(());
    };
    let master = working.tree(&master_part)?;
    let layout = working.tree(layout_part)?;
    let presentation = working.tree(deck.presentation())?;
    let slide = working.tree(part)?;
    let Some(slide_tree) = child(slide.root(), "cSld").and_then(|c| child(c, "spTree")) else {
        return Ok(());
    };
    let number = deck.slides().iter().position(|s| s.id == id).unwrap_or_default() + 1;
    let wanted = new_slide::footers(
        master.root(),
        layout.root(),
        presentation.root(),
        slide_tree,
        number,
        &mut (0..),
    )
    .len();
    if wanted == 0 {
        return Ok(());
    }
    let ids = working.new_shape_ids(&LedgerKey::Slide(id), part, wanted)?;
    let made = new_slide::footers(
        master.root(),
        layout.root(),
        presentation.root(),
        slide_tree,
        number,
        &mut ids.into_iter(),
    );
    let mut root = Owned::open(slide.root());
    if let Some(tree) = root.child("cSld").and_then(|c| c.child("spTree")) {
        for shape in made {
            let at = tree.place("extLst").unwrap_or(usize::MAX);
            tree.insert(at, Owned::open(&shape));
        }
    }
    working.put(part, slide.with_root(Arc::new(root.close())));
    Ok(())
}

/// `body`'s lines as (text, level): a leading `- ` or `* ` dropped, two spaces of indent
/// before it one level, at most 8 (0.1's `_body_lines`).
fn body_lines(body: &str) -> Vec<(String, usize)> {
    body.split('\n')
        .map(|raw| {
            let stripped = raw.trim_start_matches(' ');
            let level = (raw.len() - stripped.len()) / 2;
            let text = stripped
                .strip_prefix("- ")
                .or_else(|| stripped.strip_prefix("* "))
                .unwrap_or(stripped);
            (text.to_owned(), level.min(8))
        })
        .collect()
}

/// The values of `written` in `body`, each with where it begins in the text of its `lines`
/// ([`body_lines`], each without what was before its text); one that began before a line's text, as
/// a value that is a list's own dash does, is left out.
fn in_lines<'w>(body: &str, lines: &[(String, usize)], written: &'w [Written]) -> Vec<(usize, &'w Written)> {
    let (mut from, mut to) = (0, 0);
    let mut out = Vec::new();
    for (raw, (text, _)) in body.split('\n').zip(lines) {
        let (whole, left) = (raw.chars().count(), text.chars().count());
        let begins = from + whole - left;
        let here = written
            .iter()
            .filter(|w| w.field == "body" && w.start >= begins && w.start < from + whole);
        out.extend(here.map(|w| (to + w.start - begins, w)));
        from += whole + 1;
        to += left + 1;
    }
    out
}

/// The shape `found`'s paragraphs given the levels of `lines` (0.1's `paragraph.level`: a
/// level above 0 written as `a:pPr@lvl`).
fn leveled(working: &mut Working, found: &Found, lines: &[(String, usize)]) -> Result<(), ToolError> {
    if lines.iter().all(|(_, level)| *level == 0) {
        return Ok(());
    }
    working.change_shape(&found.part, &found.local, |shape| {
        let mut owned = Owned::open(shape);
        let body = owned.child("txBody")?;
        for ((_, level), at) in lines.iter().zip(body.places("p")) {
            if *level == 0 {
                continue;
            }
            let paragraph = body.at(at)?;
            let properties = paragraph.child_or_insert("pPr", Some(ooxml_schema::orders::local::PARAGRAPH), || {
                Owned::named(Some("a"), "pPr", Some(DRAWINGML))
            });
            properties.set_attr("lvl", &level.to_string());
        }
        Some((owned.close(), ()))
    })?;
    Ok(())
}

/// DrawingML's namespace.
const DRAWINGML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// The new slide's placeholders as 0.1's reply lists them: id, type (`content` where it
/// states none), box; and index and name for one the layout added (index above 12), and for
/// each of a type that repeats, which its type alone does not name (decision
/// slide-placeholder-refs-2026-12-24).
fn placeholders_json(deck: &Deck, office: &Arc<OfficeTables>, entry: &SlideEntry) -> Result<Value, ToolError> {
    let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
    let tree = deck
        .package()
        .tree(&entry.part)
        .map_err(|e| internal(&e))?
        .ok_or_else(|| internal(&format!("{} is not XML", entry.part)))?;
    let index = ShapeIndex::of_part(tree.root());
    let types: Vec<Option<String>> = top_placeholders(&tree).into_iter().map(|(_, kind)| kind).collect();
    let mut out = Vec::new();
    for indexed in index.shapes().iter().filter(|s| s.path.len() == 1) {
        let Some(shape) = reshape::shape_at(tree.root(), &indexed.path) else {
            continue;
        };
        let Some(nv) = elements(shape).find(|e| local(e).starts_with("nv")) else {
            continue;
        };
        let Some(ph) = child(nv, "nvPr").and_then(|n| child(n, "ph")) else {
            continue;
        };
        let found = Found {
            part: entry.part.clone(),
            sheet: Sheet::Slide(entry.id),
            local: indexed.local.clone(),
        };
        let frame = placement(deck, office, &found).as_ref().and_then(slide_bounds);
        let mut item = Map::new();
        item.insert("id".into(), Value::from(format!("{}.{}", entry.id, indexed.local)));
        item.insert("type".into(), Value::from(attr(ph, "type").unwrap_or("content")));
        item.insert("box".into(), box_pt(frame));
        let idx = attr(ph, "idx").and_then(|i| i.parse::<i64>().ok()).unwrap_or(0);
        let kind = attr(ph, "type");
        if idx > LAYOUT_ADDED_IDX || types.iter().filter(|t| t.as_deref() == kind).count() > 1 {
            item.insert("idx".into(), Value::from(idx));
            let name = child(nv, "cNvPr").and_then(|c| attr(c, "name")).unwrap_or_default();
            item.insert("name".into(), Value::from(name));
        }
        out.push(Value::Object(item));
    }
    Ok(Value::Array(out))
}

/// `ppt_manage_slides`: `duplicate`, `move`, `delete`, `delete_empty_placeholders`,
/// `set_layout`, `import` and `find_by_title`; the other actions
/// refused as not supported yet.
#[must_use]
pub fn manage_slides(args: &ManageSlides, call: &DeckCall<'_>) -> ToolResult {
    match managed(args, call) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

fn managed(args: &ManageSlides, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let deck = call.deck;
    let action = args.action;
    if action == ManageSlidesAction::FindByTitle {
        return find_by_title(args, deck);
    }
    let Some(slide) = args.slide.as_deref() else {
        let name = ooxml_tools::ArgEnum::as_str(action);
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{name} needs slide"),
            WayOut::names(deck.slides().iter().map(|s| format!("s:{}", s.id)))
                .unwrap_or_else(|| WayOut::one(Value::from("describe"))),
        )
        .at("slide"));
    };
    if action == ManageSlidesAction::Import {
        return import::import(
            call,
            slide,
            args.to,
            args.source_doc.as_deref(),
            args.layout.as_deref(),
            args.notes.as_deref(),
            args.ref_.as_deref(),
        );
    }
    let target = crate::place::slide_at(deck, slide, "slide")?.clone();
    let address = format!("s:{}", target.id);
    match action {
        ManageSlidesAction::Duplicate => duplicated(args, call, &target, &address),
        ManageSlidesAction::DeleteEmptyPlaceholders => empty_placeholders::delete_empty_placeholders(call, &target),
        ManageSlidesAction::SetLayout => set_layout::set_layout(call, &target, args.layout.as_deref()),
        ManageSlidesAction::Move => {
            let Some(to) = args.to else {
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    "move needs to",
                    WayOut::one(Value::from(1)),
                )
                .at("to"));
            };
            let count = deck.slides().len();
            let index = match usize::try_from(to) {
                Ok(n) if (1..=count).contains(&n) => n - 1,
                _ => return Err(out_of_range(call, to, count, "to")),
            };
            let edit = SlideListEdit {
                change: Change::Move { id: target.id, index },
            };
            let edited = call.editor()?.run(&edit)?;
            let mut done = Done::new(format!("Moved {address} to {to}"));
            done.changed.push(address);
            done.news = Some(News::default().into());
            done.data = Some(json!({"order": edited.out.get("order").cloned()}).into());
            Ok(done)
        }
        _ => {
            let edit = SlideListEdit {
                change: Change::Delete { id: target.id },
            };
            let edited = call.editor()?.run(&edit)?;
            let mut done = Done::new(format!("Deleted {address}"));
            done.removed.push(address);
            done.news = Some(News::default().into());
            done.data = Some(json!({"order": edited.out.get("order").cloned()}).into());
            Ok(done)
        }
    }
}

/// `ppt_manage_slides duplicate`: a copy of `target` right after it, or at `to`, with its notes replaced where `notes` is given.
fn duplicated(args: &ManageSlides, call: &DeckCall<'_>, target: &SlideEntry, address: &str) -> Result<Done, ToolError> {
    let deck = call.deck;
    // (no place given: right after the slide, wherever each prepare finds it)
    let index = position(call, args.to, "to")?;
    let edit = SlideListEdit {
        change: Change::Duplicate {
            id: target.id,
            index,
            notes: args.notes.as_deref(),
            language: &default_language(deck.package(), deck.presentation(), Some(call.language)),
        },
    };
    let edited = call.editor()?.run(&edit)?;
    let copy = format!(
        "s:{}",
        edited.out.get("slide").and_then(Value::as_u64).unwrap_or_default()
    );
    let mut done = Done::new(format!("Duplicated {address} as {copy}"));
    if let Some(name) = args.ref_.clone().filter(|r| !r.is_empty()) {
        done.refs.push((name, copy.clone()));
    }
    done.created.push(copy.clone());
    done.news = Some(News::made(&done.created).into());
    done.data = Some(json!({"slide": copy, "order": edited.out.get("order").cloned()}).into());
    Ok(done)
}

/// `find_by_title`: the one slide whose title is `title` (0.1's `slide_titled`).
fn find_by_title(args: &ManageSlides, deck: &Deck) -> Result<Done, ToolError> {
    let Some(title) = args.title.as_deref() else {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "find_by_title needs title",
            WayOut::one(Value::from("describe")),
        )
        .at("title"));
    };
    let titles: Vec<String> = deck.slides().iter().map(|s| slide_title(deck, s)).collect();
    let shown = |k: usize| {
        deck.slides()
            .get(k)
            .map(|s| format!("<Slide {} {}>", s.id, s.part))
            .unwrap_or_default()
    };
    let k = crate::labels::find_label(title, &titles, "title", "slide titles", &shown, "ppt_manage_slides")?;
    let entry = deck
        .slides()
        .get(k)
        .ok_or_else(|| ToolError::internal("a title found no slide", WHERE))?;
    let mut done = Done::new(format!("{} is s:{}", repr_str(title), entry.id));
    done.data = Some(json!({"slide": format!("s:{}", entry.id), "n": k + 1, "order": order(deck)}).into());
    Ok(done)
}

/// A slide's title (0.1's `Slide.title`): its first title placeholder's text as written;
/// empty where it has none.
pub(crate) fn slide_title(deck: &Deck, entry: &SlideEntry) -> String {
    title_of(deck, entry).unwrap_or_default()
}

/// A slide's title (0.1's `Slide.title`): its first title placeholder's text as written;
/// `None` where it has none.
pub(crate) fn title_of(deck: &Deck, entry: &SlideEntry) -> Option<String> {
    let tree = deck.package().tree(&entry.part).ok().flatten()?;
    let shapes = child(tree.root(), "cSld").and_then(|c| child(c, "spTree"))?;
    let title = elements(shapes)
        .find(|shape| {
            elements(shape)
                .find(|e| local(e).starts_with("nv"))
                .and_then(|nv| child(nv, "nvPr"))
                .and_then(|n| child(n, "ph"))
                .is_some_and(|ph| matches!(attr(ph, "type"), Some("title" | "ctrTitle")))
        })
        .map(|shape| body_text(child(shape, "txBody")));
    title
}

/// The slide `id` a call named is not in the version its prepare runs on (another writer
/// took it out after the call read it): `not_found`, as where the call read it so.
fn gone(working: &Working, id: u32) -> ToolError {
    crate::text::missing_slide(working.deck(), &id.to_string(), &format!("s:{id}"), "slide")
}

/// The reply's member for the styles tables from another deck took, each with how many.
const TABLE_STYLES: &str = "table_styles";
/// The reply's member for how many cells of those tables keep a fill or a line of their own.
const OWN_FORMAT_CELLS: &str = "own_format_cells";

/// What `restyled` comes to, in the reply `data`: nothing where no table took another style.
fn tell_styles(data: &mut Map<String, Value>, restyled: &[Restyled]) {
    if restyled.is_empty() {
        return;
    }
    let mut styles: Vec<(&str, usize)> = Vec::new();
    for table in restyled {
        match styles.iter_mut().find(|(style, _)| *style == table.style) {
            Some((_, count)) => *count += 1,
            None => styles.push((&table.style, 1)),
        }
    }
    let styles: Map<String, Value> = styles
        .into_iter()
        .map(|(s, n)| (s.to_owned(), Value::from(n)))
        .collect();
    data.insert(TABLE_STYLES.into(), Value::Object(styles));
    let own: usize = restyled.iter().map(|table| table.own_format_cells).sum();
    if own > 0 {
        data.insert(OWN_FORMAT_CELLS.into(), Value::from(own));
    }
}

/// The slide part `copy`, just made from a sample, keeping the sample's colours and the numbers
/// it is drawn by (`ooxml_slides::sample_colours`), by which `ppt_follow_sample` tells them from
/// its own.
/// The slide `from` of its deck is the sample; `id` is the copy's.
pub(super) fn keep_sample(
    working: &mut Working,
    (id, copy): (u32, &str),
    from: (&Deck, &SlideEntry),
    elsewhere: bool,
) -> Result<(), ToolError> {
    let original = from.0.package().tree(&from.1.part);
    let Some(original) = original.map_err(|e| ToolError::internal(e.to_string(), WHERE))? else {
        return Ok(());
    };
    let sample = Sample::of(from.1.id, original.root(), elsewhere);
    let known = (
        ooxml_slides::sample_colours::records(from.0, from.1).0,
        ooxml_slides::sample_origins::origins(from.0, from.1),
    );
    let tree = working.tree(copy)?;
    working.watch(copy, &tree);
    let stored = ooxml_slides::sample_colours::copied(&working.package_now()?, (id, copy), sample, known);
    match stored.map_err(|e| ToolError::internal(e.to_string(), WHERE))? {
        Some(stored) => working.adopt_stored(&stored),
        None => Ok(()),
    }
}

/// A change of the slide list.
enum Change<'a> {
    Duplicate {
        id: u32,
        /// Its place in the list; `None`: right after the slide.
        index: Option<usize>,
        notes: Option<&'a str>,
        language: &'a str,
    },
    Move {
        id: u32,
        index: usize,
    },
    Delete {
        id: u32,
    },
}

/// Whether slide `id` of `deck` has comments, modern or legacy.
fn has_comments(deck: &Deck, id: u32) -> Result<bool, ooxml_slides::SlidesError> {
    let Some(slide) = deck.slides().iter().find(|s| s.id == id) else {
        return Ok(false);
    };
    let package = deck.package();
    Ok(comments::comments_part(package, &slide.part)?.is_some()
        || comments::legacy_part(package, &slide.part)?.is_some())
}

/// One `ppt_manage_slides` call's edit of the slide list; its reply's slide and order.
struct SlideListEdit<'a> {
    change: Change<'a>,
}

impl DeckEdit for SlideListEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
        let presentation = working.deck().presentation().to_owned();
        let mut made = None;
        match &self.change {
            Change::Duplicate {
                id: source,
                index,
                notes,
                language,
            } => {
                // the slide and its place found again on the version this prepare runs on (a
                // prepare again may find it gone, or the list shorter) before the id is drawn:
                // a target gone is refused with nothing drawn (an id drawn stays drawn though
                // the call is refused)
                let slides = working.deck().slides();
                let Some(at) = slides.iter().position(|s| s.id == *source) else {
                    return Err(gone(working, *source));
                };
                let part = slides.get(at).map(|s| s.part.clone()).unwrap_or_default();
                let from = working.deck().clone();
                let index = place_again(working, *index, "to")?.unwrap_or(at + 1);
                let package = working.package_now()?;
                let id = working
                    .new_slide_id()?
                    .ok_or_else(|| internal(&"every slide id from 256 to 2147483647 is taken"))?;
                let copied = slide_list::with_copied(&package, &presentation, &part, id, Some(index))
                    .map_err(|e| internal(&e))?;
                // the copy is made of the slide and what it copies with it (its relationships,
                // notes page, charts and their workbooks, ...) as they are
                for read in &copied.read {
                    working.depends_on(read);
                }
                let (package, copy) = (copied.package, copied.part);
                // empty notes empty the copy's notes page; they make none where it has none (0.1)
                let has_notes = ooxml_slides::new_parts::notes::notes_part(&package, &copy).is_some();
                working.adopt(&package)?;
                if let Some(entry) = from.slide(*source) {
                    keep_sample(working, (id, &copy), (&from, entry), false)?;
                }
                if let Some(notes) = notes.filter(|n| !n.is_empty() || has_notes) {
                    write_notes(working, id, notes, language)?;
                }
                made = Some(id);
            }
            Change::Move { id, index } => {
                // (found on the version this prepare runs on, as a duplicate's slide is)
                let Some(at) = working.deck().slides().iter().position(|s| s.id == *id) else {
                    return Err(gone(working, *id));
                };
                let at = Some(at);
                if at != Some(*index) {
                    let package = working.package_now()?;
                    // (a place past the end of the list as this prepare finds it is the call's)
                    let package = slide_list::with_moved(&package, &presentation, *id, *index).map_err(|e| {
                        ToolError::refusal(
                            Refusal::InvalidArguments,
                            e.to_string(),
                            WayOut::one(Value::from("describe")),
                        )
                        .at("to")
                    })?;
                    working.adopt(&package)?;
                }
            }
            Change::Delete { id } => {
                let commented = has_comments(&working.deck_now()?, *id).map_err(|e| internal(&e))?;
                let package = working.package_now()?;
                let removed = slide_list::with_removed(&package, &presentation, *id).map_err(|e| {
                    ToolError::refusal(
                        Refusal::InvalidArguments,
                        e.to_string(),
                        WayOut::one(Value::from("describe")),
                    )
                })?;
                // what only the slide used goes: decided from every relationship to each
                working.depends_on_references(&removed.read, &removed.unreferenced);
                working.depends_on_names(&removed.extensions);
                working.adopt(&removed.package)?;
                if commented {
                    // the authors only its comments named go with them (round 61)
                    let deck = working.deck_now()?;
                    let tidied = comments::without_unused_authors(deck.package(), &presentation, deck.slides())
                        .map_err(|e| internal(&e))?;
                    working.adopt_released(&tidied)?;
                }
            }
        }
        let deck = working.deck_now()?;
        Ok(json!({"slide": made, "order": order(&deck)}))
    }
}

mod draft;
pub use draft::draft_slides;
mod edit_master;
pub use edit_master::edit_master;
pub(crate) mod empty_placeholders;
pub mod follow_sample;
mod import;
mod news;
mod set_layout;
mod set_theme;
pub use set_theme::set_theme;
mod table_style;

#[cfg(test)]
pub(crate) mod tests;
