//! Owns: `ppt_edit_master add_placeholder` (0.1's `_add_placeholder`, `Layout.add_placeholder`
//! and `Slide.add_layout_placeholder`, measured there in PowerPoint 16, round 7): a layout's new
//! placeholder -- its idx the largest on the layout plus one, at least 13 -- and, on the slides
//! given, its empty copy in the layout's order (PowerPoint gives one only to slides made
//! afterwards); with a layout placeholder as the target, only the copies.
//!
//! Must not: write a placeholder's XML (`ooxml_slides::new_shapes::placeholder`,
//! `ooxml_slides::new_parts::slide::applied`).

use super::{internal, placeholder_of, refused};
use crate::args::EditMaster;
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::place::{layout_again, slide_again};
use crate::read::read_slides::slide_numbers;
use crate::read::sheet::box_pt;
use crate::shapes::emu;
use crate::shapes::fit::resolved_frame;
use crate::slides::set_layout::chosen;
use crate::text::{resolve_at, Found, HEADER_FOOTER};
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::shape_props::Transform;
use ooxml_slides::new_parts::{default_language, slide::applied};
use ooxml_slides::new_shapes::{placeholder, with_shape_added, NewPlaceholder, PlaceholderText};
use ooxml_slides::{Deck, LedgerKey, SlideEntry};
use ooxml_tools::{ArgEnum, Done, IntOrStr, Refusal, ToolError, WayOut};
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::{Children, Element, Node};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// The kinds a layout placeholder is added as (0.1's `_ADDABLE`).
const ADDABLE: [&str; 4] = ["body", "content", "pic", "title"];
/// The highest idx Office's bundled layouts reserve: date 10, footer 11, slide number 12.
const RESERVED_IDX: i64 = 12;

/// `add_placeholder`.
pub(super) fn add_placeholder(args: &EditMaster, call: &DeckCall<'_>) -> Result<Done<Value>, ToolError> {
    let deck = call.deck;
    let (key, _, layout_part) = chosen(deck, args.target.as_deref(), "target")?;
    let target = args.target.as_deref().unwrap_or_default();
    let existing = if target.contains('.') {
        Some(resolve_at(deck, target, "target")?)
    } else {
        None
    };
    let on_it: Vec<&SlideEntry> = deck
        .slides()
        .iter()
        .filter(|s| s.layout.as_deref() == Some(layout_part.as_str()))
        .collect();
    let given = args.slides.as_deref().unwrap_or_default();
    let (kind, existing) = match &existing {
        Some(found) => of_existing(call, found, &key, &on_it, given)?,
        None => match args.type_ {
            Some(kind) => (kind.as_str().to_owned(), None),
            None => return Err(of_type("add_placeholder needs type".to_owned(), &ADDABLE)),
        },
    };
    if !ADDABLE.contains(&kind.as_str()) {
        let message = format!("a layout placeholder of type {} is not added here", repr_str(&kind));
        return Err(of_type(message, &ADDABLE));
    }
    let frame = match (&args.box_, &existing) {
        (_, Some(_)) => None,
        (Some(b), None) => Some((emu(b.x), emu(b.y), emu(b.w), emu(b.h))),
        (None, None) => return Err(of_box(call, "add_placeholder needs box, in points")),
    };
    let chosen_slides: Vec<&SlideEntry> = if given.is_empty() {
        Vec::new()
    } else {
        slide_numbers(deck, given)?
            .into_iter()
            .filter_map(|n| deck.slides().get(n - 1))
            .collect()
    };
    strays(&chosen_slides, &on_it, &key)?;
    if existing.is_none() && kind == "title" && has_title(deck, &layout_part) {
        let message = format!("{key} has a title placeholder already; add body or content");
        return Err(of_type(message, &ADDABLE[..3]));
    }
    if frame.is_some_and(|(_, _, w, h)| w <= 0 || h <= 0) {
        return Err(of_box(call, "box needs w and h over 0"));
    }
    let language = default_language(deck.package(), deck.presentation(), Some(call.language));
    let edit = PlaceholderEdit {
        layout: &layout_part,
        kind: &kind,
        frame,
        name: args.text.as_deref().filter(|n| !n.is_empty()),
        existing: existing.as_ref(),
        slides: &chosen_slides,
        language: &language,
    };
    let edited = call.editor()?.run(&edit)?;
    Ok(reply(&key, &kind, existing.is_some(), edited.out))
}

/// The kind of the layout placeholder `found` the target names, and what its copies are made
/// of; refused where it is no placeholder a slide fills, or no slides are `given`.
fn of_existing(
    call: &DeckCall<'_>,
    found: &Found,
    key: &str,
    on_it: &[&SlideEntry],
    given: &[IntOrStr<1>],
) -> Result<(String, Option<Existing>), ToolError> {
    let deck = call.deck;
    let label = format!("{}.{}", found.sheet, found.local);
    let element = found
        .element(deck)
        .ok_or_else(|| internal(&"the shape found is gone"))?;
    let ph = placeholder_of(&element);
    let raw = ph.and_then(|p| attr(p, "type"));
    if ph.is_none() || raw.is_some_and(|t| HEADER_FOOTER.contains(&t)) {
        let message = format!("{label} is not a layout placeholder a slide fills");
        return Err(refused(
            call,
            message,
            Some("target"),
            "target",
            Value::from(format!("{key}.3")),
        ));
    }
    if given.is_empty() {
        let options = on_it.iter().take(50).map(|s| Value::from(format!("s:{}", s.id)));
        let way_out = WayOut::options(options.collect()).unwrap_or_else(|| WayOut::one(Value::from("describe")));
        let message = format!("{label} is on {key} already; give slides to add it to");
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("slides"));
    }
    let kind = match raw {
        None | Some("obj") => "content",
        Some("ctrTitle") => "title",
        Some(other) => other,
    };
    let existing = Existing {
        local: found.local.clone(),
        name: name_of(&element).to_owned(),
        idx: ph.and_then(|p| attr(p, "idx")).and_then(|i| i.parse::<i64>().ok()),
        frame: resolved_frame(deck, call.office, &found.part, &found.local),
    };
    Ok((kind.to_owned(), Some(existing)))
}

/// 0.1's refusal of the box, at `box`.
fn of_box(call: &DeckCall<'_>, message: &str) -> ToolError {
    let example = json!({"x": 72, "y": 126, "w": 240, "h": 72});
    refused(call, message.to_owned(), Some("box"), "box", example)
}

/// The layout placeholder a copy is made of, where the target names one.
struct Existing {
    local: String,
    name: String,
    idx: Option<i64>,
    frame: Option<Transform>,
}

/// 0.1's refusal of a type, at `type`, listing `options`.
fn of_type(message: String, options: &[&str]) -> ToolError {
    let way_out = WayOut::options(options.iter().map(|o| Value::from(*o)).collect())
        .unwrap_or_else(|| WayOut::one(Value::from("body")));
    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("type")
}

/// 0.1's refusal of slides given that are not on the layout.
fn strays(chosen: &[&SlideEntry], on_it: &[&SlideEntry], key: &str) -> Result<(), ToolError> {
    let strays: Vec<String> = chosen
        .iter()
        .filter(|s| !on_it.iter().any(|o| o.id == s.id))
        .map(|s| format!("s:{}", s.id))
        .collect();
    if strays.is_empty() {
        return Ok(());
    }
    let mut ids: Vec<u32> = on_it.iter().map(|s| s.id).collect();
    ids.sort_unstable();
    let options = ids.iter().take(50).map(|id| Value::from(format!("s:{id}")));
    let way_out = WayOut::options(options.collect()).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    let message = format!(
        "{} not on {key}; a slide takes only its own layout's placeholders",
        strays.join(", ")
    );
    Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("slides"))
}

/// Whether the layout `part` has a title placeholder.
fn has_title(deck: &Deck, part: &str) -> bool {
    let Ok(Some(tree)) = deck.package().tree(part) else {
        return false;
    };
    placeholders_in(tree.root()).iter().any(|(_, ph)| is_title(ph))
}

/// The reply (0.1's `_add_placeholder`).
fn reply(key: &str, kind: &str, existing: bool, out: Value) -> Done<Value> {
    let idx = out.get("idx").and_then(Value::as_i64);
    let id = out
        .get("placeholder")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let added: Vec<String> = strings(&out, "added_to");
    let without: Vec<String> = strings(&out, "slides_without");
    let mut data = Map::new();
    data.insert("placeholder".into(), Value::from(id.clone()));
    data.insert("idx".into(), idx.map_or(Value::Null, Value::from));
    data.insert("type".into(), Value::from(kind));
    data.insert("name".into(), out.get("name").cloned().unwrap_or(Value::Null));
    data.insert("box".into(), out.get("box").cloned().unwrap_or(Value::Null));
    if !added.is_empty() {
        data.insert("added_to".into(), json!(added));
    }
    if !without.is_empty() {
        data.insert("slides_without".into(), json!(without));
    }
    let which = idx.map_or_else(|| "the title".to_owned(), |i| format!("idx {i}"));
    let mut note =
        format!("a slide made on {key} gets it empty ({which}): ppt_add_slide lists its id; fill it with ppt_set_text");
    if kind == "pic" {
        note.push_str(" or ppt_add_picture target");
    }
    if !without.is_empty() {
        note.push_str(&format!(
            ". Slides already on it lack it, as in PowerPoint: add_placeholder with target {id} and slides adds it to them"
        ));
    }
    data.insert("note".into(), Value::from(note));
    let mut done = if existing {
        let mut done = Done::new(format!("Added {id} ({which}) to {} slide(s)", added.len()));
        done.created = added;
        done
    } else {
        let mut done = Done::new(format!("Added {kind} placeholder {id} ({which}) to {key}"));
        done.created = std::iter::once(id).chain(added).collect();
        done
    };
    done.data = Some(Value::Object(data));
    // 0.1's `call.touch` of the layout: the checks cover every slide on it
    done.checked.push(key.to_owned());
    done
}

fn strings(out: &Value, key: &str) -> Vec<String> {
    out.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The edit; it returns the placeholder's address, idx, name and box, its copies' addresses
/// and the layout's slides without it.
struct PlaceholderEdit<'a> {
    layout: &'a str,
    kind: &'a str,
    frame: Option<(i64, i64, i64, i64)>,
    name: Option<&'a str>,
    existing: Option<&'a Existing>,
    /// The slides given: each found again by each prepare, on the version it runs on, with
    /// the layout and the slides on it.
    slides: &'a [&'a SlideEntry],
    language: &'a str,
}

impl DeckEdit for PlaceholderEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        // the layout, its slides and the slides given found again on the version this prepare
        // runs on, before any id is drawn: one another writer deleted, or moved to another
        // layout, is refused with nothing drawn
        let deck = working.deck();
        let key = layout_again(deck, self.layout, "target")?.key.to_string();
        let on_it: Vec<SlideEntry> = deck
            .slides()
            .iter()
            .filter(|s| s.layout.as_deref() == Some(self.layout))
            .cloned()
            .collect();
        let slides = self
            .slides
            .iter()
            .map(|s| slide_again(deck, s.id, "slides").cloned())
            .collect::<Result<Vec<_>, _>>()?;
        strays(
            &slides.iter().collect::<Vec<_>>(),
            &on_it.iter().collect::<Vec<_>>(),
            &key,
        )?;
        let (local, name, idx, frame) = match self.existing {
            Some(found) => (found.local.clone(), found.name.clone(), found.idx, found.frame),
            None => self.added(working)?,
        };
        let which = match idx {
            Some(i) => Which::Idx(i),
            None => Which::Title,
        };
        let mut added = Vec::new();
        for slide in &slides {
            added.push(Value::from(self.copied(working, slide, &which)?));
        }
        let mut without = Vec::new();
        for slide in &on_it {
            let tree = working.tree(&slide.part)?;
            let has = top_shapes(tree.root())
                .filter_map(placeholder_of)
                .any(|ph| which.is(ph));
            if !has {
                without.push(Value::from(format!("s:{}", slide.id)));
            }
        }
        let frame = frame.map(|t| (t.x, t.y, t.cx, t.cy));
        Ok(
            json!({"placeholder": format!("{key}.{local}"), "idx": idx, "name": name, "box": box_pt(frame),
                  "added_to": added, "slides_without": without}),
        )
    }
}

/// Which layout placeholder a slide's copy is of: its idx, or the title.
enum Which {
    Idx(i64),
    Title,
}

impl Which {
    fn is(&self, ph: &Element) -> bool {
        match self {
            Which::Idx(i) => attr(ph, "idx") == Some(i.to_string().as_str()),
            Which::Title => is_title(ph),
        }
    }

    /// As 0.1's message prints it.
    fn repr(&self) -> String {
        match self {
            Which::Idx(i) => i.to_string(),
            Which::Title => repr_str("title"),
        }
    }
}

impl PlaceholderEdit<'_> {
    /// The layout's new placeholder (0.1's `templates.add_placeholder`): its local id, name, idx
    /// and frame.
    fn added(&self, working: &mut Working) -> Result<(String, String, Option<i64>, Option<Transform>), ToolError> {
        let tree = working.tree(self.layout)?;
        let id = working
            .new_shape_ids(&LedgerKey::Part(self.layout.to_owned()), self.layout, 1)?
            .first()
            .copied()
            .ok_or_else(|| internal(&"the ledger drew no id"))?;
        let (ph_type, label) = match self.kind {
            "body" => (Some("body"), "Text Placeholder"),
            "pic" => (Some("pic"), "Picture Placeholder"),
            "title" => (Some("title"), "Title"),
            _ => (None, "Content Placeholder"),
        };
        let idx = (ph_type != Some("title")).then(|| next_idx(tree.root()));
        let name = self
            .name
            .map_or_else(|| format!("{label} {}", id.saturating_sub(1)), str::to_owned);
        let (x, y, cx, cy) = self.frame.unwrap_or_default();
        let frame = Transform {
            x,
            y,
            cx,
            cy,
            ..Transform::default()
        };
        let shape = placeholder(&NewPlaceholder {
            id,
            name: &name,
            kind: ph_type,
            idx,
            frame: Some(frame),
            text: PlaceholderText::Name(self.language),
        });
        let root = with_shape_added(tree.root(), shape).ok_or_else(|| internal(&"the layout has no shape tree"))?;
        working.put(self.layout, tree.with_root(Arc::new(root)));
        Ok((id.to_string(), name, idx, Some(frame)))
    }

    /// The slide's empty copy of the layout placeholder `which` (0.1's
    /// `templates.add_layout_placeholder`), among its placeholders in the layout's order; its
    /// address.
    fn copied(&self, working: &mut Working, slide: &SlideEntry, which: &Which) -> Result<String, ToolError> {
        let layout = working.tree(self.layout)?;
        let offered: Vec<(&Element, &Element)> = placeholders_in(layout.root());
        let (source, source_ph) = offered
            .iter()
            .find(|(_, ph)| which.is(ph))
            .copied()
            .ok_or_else(|| internal(&"the layout lacks the placeholder"))?;
        let tree = working.tree(&slide.part)?;
        if placeholders_in(tree.root()).iter().any(|(_, ph)| match which {
            Which::Title => is_title(ph),
            Which::Idx(_) => attr(ph, "idx") == attr(source_ph, "idx"),
        }) {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("s:{} already has the placeholder {}", slide.id, which.repr()),
                WayOut::one(Value::from("describe")),
            ));
        }
        let id = working
            .new_shape_ids(&LedgerKey::Slide(slide.id), &slide.part, 1)?
            .first()
            .copied()
            .ok_or_else(|| internal(&"the ledger drew no id"))?;
        let shape = applied(source, id, self.language);
        let order: Vec<String> = offered.iter().map(|(_, ph)| order_key(ph)).collect();
        let rank = |ph: &Element| order.iter().position(|k| *k == order_key(ph));
        let mine = rank(source_ph).unwrap_or_default();
        let root = with_copy(tree.root(), shape, |ph| rank(ph).map(|r| r < mine))
            .ok_or_else(|| internal(&"the slide has no shape tree"))?;
        working.put(&slide.part, tree.with_root(Arc::new(root)));
        Ok(format!("{}.{id}", slide.id))
    }
}

/// `root` (a slide's) with `shape` among its shape tree's placeholders as a re-apply orders
/// them (0.1's A7): after the last one `before` says comes before it, else before the first
/// placeholder, else before the first shape.
fn with_copy(root: &Element, shape: Element, before: impl Fn(&Element) -> Option<bool>) -> Option<Element> {
    let common = child(root, "cSld")?;
    let tree = child(common, "spTree")?;
    let mut nodes = tree.children().to_vec();
    let element_at = |i: usize, nodes: &[Node]| nodes.get(i).and_then(Node::as_element).map(Arc::clone);
    let present: Vec<(usize, Arc<Element>)> = (0..nodes.len())
        .filter_map(|i| {
            element_at(i, &nodes)
                .filter(|e| placeholder_of(e).is_some())
                .map(|e| (i, e))
        })
        .collect();
    let earlier = present
        .iter()
        .filter(|(_, e)| placeholder_of(e).and_then(&before) == Some(true))
        .map(|(i, _)| *i)
        .last();
    let first_shape = (0..nodes.len())
        .find(|&i| element_at(i, &nodes).is_some_and(|e| !matches!(local(&e), "nvGrpSpPr" | "grpSpPr" | "extLst")));
    let at = match (earlier, present.first(), first_shape) {
        (Some(i), _, _) => i + 1,
        (None, Some((i, _)), _) => *i,
        (None, None, Some(i)) => i,
        _ => (0..nodes.len())
            .find(|&i| element_at(i, &nodes).is_some_and(|e| local(&e) == "extLst"))
            .unwrap_or(nodes.len()),
    };
    nodes.insert(at, Node::Element(Arc::new(shape)));
    let tree_now = tree.with_children(Children::from_vec(nodes));
    let common_now = replace_child(common, tree, tree_now);
    Some(replace_child(root, common, common_now))
}

/// `parent` with its child `old` (by identity) replaced by `new`.
fn replace_child(parent: &Element, old: &Element, new: Element) -> Element {
    let nodes: Vec<Node> = parent
        .children()
        .iter()
        .map(|n| match n.as_element() {
            Some(e) if std::ptr::eq(&**e, old) => Node::Element(Arc::new(new.clone())),
            _ => n.clone(),
        })
        .collect();
    parent.with_children(Children::from_vec(nodes))
}

/// The idx a placeholder added to the layout `root` gets (0.1's `next_placeholder_idx`): one
/// more than the largest there, at least 13 (inferred from Office's bundled layouts).
fn next_idx(root: &Element) -> i64 {
    placeholders_in(root)
        .iter()
        .filter_map(|(_, ph)| attr(ph, "idx").filter(|i| i.chars().all(|c| c.is_ascii_digit()) && !i.is_empty()))
        .filter_map(|i| i.parse::<i64>().ok())
        .chain([RESERVED_IDX])
        .max()
        .unwrap_or(RESERVED_IDX)
        + 1
}

/// A placeholder's place in its layout's order: `title`, else its idx.
fn order_key(ph: &Element) -> String {
    if is_title(ph) {
        "title".to_owned()
    } else {
        attr(ph, "idx").unwrap_or_default().to_owned()
    }
}

fn is_title(ph: &Element) -> bool {
    matches!(attr(ph, "type"), Some("title" | "ctrTitle"))
}

/// The top-level shapes of a part (its root) with their `p:ph` (0.1's `_placeholders_in`).
fn placeholders_in(root: &Element) -> Vec<(&Element, &Element)> {
    top_shapes(root)
        .filter_map(|s| placeholder_of(s).map(|ph| (s, ph)))
        .collect()
}

fn top_shapes(root: &Element) -> impl Iterator<Item = &Element> {
    child(root, "cSld")
        .and_then(|c| child(c, "spTree"))
        .into_iter()
        .flat_map(elements)
}

/// A shape's name.
fn name_of(shape: &Element) -> &str {
    elements(shape)
        .find(|e| local(e).starts_with("nv"))
        .and_then(|nv| child(nv, "cNvPr"))
        .and_then(|c| attr(c, "name"))
        .unwrap_or_default()
}
