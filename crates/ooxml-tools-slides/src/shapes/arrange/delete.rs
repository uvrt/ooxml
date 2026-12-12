//! Owns: `ppt_arrange`'s delete (0.1's `Shape.delete`): a shape taken off its sheet, the text
//! around it left where it was; refused for a layout's or master's placeholder something
//! inherits from (0.1's `inherited_by`); every connector glued to a shape gone with it let go
//! at that end (`_detach`), and the group around it fitted again; the slide's animations and
//! media nodes that target it go, as PowerPoint drops them (`ooxml_slides::timing`). Its id stays seen in the
//! sheet's ledger, never drawn again. What only it used -- a
//! picture's image, a link -- goes as the edit settles (`Working::finish`, 0.1's `_settle`).
//!
//! Must not: route a connector it lets go (its frame stays as drawn).

use super::address;
use super::order::rearranged;
use crate::edit::Working;
use crate::shapes::glued::{ends, raw_ids_within, refit_groups};
use crate::text::Found;
use ooxml_drawingml::tree::Placeholder;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::{Deck, ShapeIndex, Sheet};
use ooxml_slides_layout::placeholder::{chain, kind, master_type_matches};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::owned::{Order, Owned};
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Children, Element, Node};
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

/// A connector's non-visual properties' children, in order (`p:cNvCxnSpPr`).
const CONNECTOR_PROPERTIES: Order = &[&["cxnSpLocks"], &["stCxn"], &["endCxn"], &["extLst"]];
/// How many of what inherits from a placeholder the refusal names.
const NAMED: usize = 20;

/// The shape `shape` (the `i`th target) deleted.
///
/// # Errors
/// A placeholder something inherits from (`invalid_arguments`, naming what does); as
/// [`Working::tree`].
pub(crate) fn delete(working: &mut Working, shape: &Found, i: usize) -> Result<(), ToolError> {
    let deck = working.deck_now()?;
    let dependants = inherited_by(&deck, shape);
    if !dependants.is_empty() {
        let named: Vec<&str> = dependants.iter().take(NAMED).map(String::as_str).collect();
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "{}: {} inherit position and format from this placeholder and would lose them; delete those \
                 first (or leave this one: an empty layout placeholder draws nothing on a slide)",
                address(shape),
                named.join(", ")
            ),
            WayOut::names(named.iter().copied()).unwrap_or_else(|| WayOut::one(Value::from("targets"))),
        )
        .at(format!("targets[{i}]")));
    }
    // the sheet's ids as they are, the one going among them, seen: never drawn again (a
    // shape of a slide this session made is in no opened part)
    working.new_shape_ids(&super::ledger(shape), &shape.part, 0)?;
    working.mutating(&shape.part, &shape.local)?;
    let tree = working.tree(&shape.part)?;
    let Some(path) = ShapeIndex::of_part(tree.root())
        .find(&shape.local)
        .map(|e| e.path.clone())
    else {
        return Ok(());
    };
    let gone = shape_at(tree.root(), &path).map(raw_ids_within).unwrap_or_default();
    rearranged(working, shape, |parent, place| {
        let mut owned = Owned::open(parent);
        owned.remove(place)?;
        Some(owned.close())
    })?;
    let tree = working.tree(&shape.part)?;
    let present = ids_in(tree.root());
    let gone: BTreeSet<String> = gone.difference(&present).cloned().collect();
    if let Some(root) = let_go(tree.root(), &gone) {
        working.put(&shape.part, tree.with_root(Arc::new(root)));
    }
    let tree = working.tree(&shape.part)?;
    if let Some(root) = ooxml_slides::timing::without_targets(tree.root(), &gone) {
        working.put(&shape.part, tree.with_root(Arc::new(root)));
    }
    refit_groups(working, &shape.part, &path)
}

/// Every `p:cNvPr@id` in the part's shape tree.
fn ids_in(root: &Element) -> BTreeSet<String> {
    child(root, "cSld")
        .and_then(|c| child(c, "spTree"))
        .map(raw_ids_within)
        .unwrap_or_default()
}

/// `element` with every connector glued to a shape whose `cNvPr@id` is in `gone` let go at
/// that end (0.1's `_write_connections`: the ends written again, the one kept with its site
/// as a whole number); `None` where none is.
pub(crate) fn let_go(element: &Element, gone: &BTreeSet<String>) -> Option<Element> {
    if gone.is_empty() {
        return None;
    }
    if local(element) == "cxnSp" {
        return let_go_ends(element, gone);
    }
    let mut changed = false;
    let nodes: Vec<Node> = element
        .children()
        .iter()
        .map(|node| match node.as_element().and_then(|e| let_go(e, gone)) {
            Some(new) => {
                changed = true;
                Node::Element(Arc::new(new))
            }
            None => node.clone(),
        })
        .collect();
    changed.then(|| element.with_children(Children::from_vec(nodes)))
}

/// A connector let go at each end glued to a shape in `gone`; `None` where neither is.
fn let_go_ends(connector: &Element, gone: &BTreeSet<String>) -> Option<Element> {
    let [start, end] = ends(connector);
    let kept = |end: Option<(String, usize)>| end.filter(|(raw, _)| !gone.contains(raw));
    if start.as_ref().is_none_or(|(raw, _)| !gone.contains(raw))
        && end.as_ref().is_none_or(|(raw, _)| !gone.contains(raw))
    {
        return None;
    }
    let (start, end) = (kept(start), kept(end));
    let mut owned = Owned::open(connector);
    let properties = owned.child("nvCxnSpPr")?.child("cNvCxnSpPr")?;
    let a = ["stCxn", "endCxn"]
        .iter()
        .find_map(|tag| properties.read_child(tag).map(|e| e.name().clone()))?;
    for tag in ["stCxn", "endCxn"] {
        if let Some(at) = properties.place(tag) {
            properties.remove(at);
        }
    }
    if start.is_some() || end.is_some() {
        properties.sub(&a, "cxnSpLocks", Some(CONNECTOR_PROPERTIES));
        for (tag, reference) in [("stCxn", start), ("endCxn", end)] {
            if let Some((raw, site)) = reference {
                let node = Owned::like(&a, tag)
                    .with_attr("id", &raw)
                    .with_attr("idx", &site.to_string());
                properties.insert_ordered(Some(CONNECTOR_PROPERTIES), node);
            }
        }
    }
    Some(owned.close())
}

/// What inherits position and format from the shape (0.1's `inherited_by`): for a layout's
/// placeholder, the placeholders on its slides whose chain leads to it; for a master's, the
/// placeholders of its layouts of its kind; nothing for anything else.
fn inherited_by(deck: &Deck, shape: &Found) -> Vec<String> {
    let Ok(index) = deck.shape_index(&shape.part) else {
        return Vec::new();
    };
    let Some(path) = index.find(&shape.local).map(|e| e.path.clone()) else {
        return Vec::new();
    };
    let Some(element) = deck
        .package()
        .tree(&shape.part)
        .ok()
        .flatten()
        .and_then(|t| shape_at(t.root(), &path).map(|e| Arc::new(e.clone())))
    else {
        return Vec::new();
    };
    let Some(own) = placeholder_of(&element) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    match shape.sheet {
        Sheet::Slide(_) => {}
        Sheet::Layout(_) => {
            let ([at], Ok(Some(layout))) = (path.as_slice(), deck.layout(&shape.part)) else {
                return Vec::new();
            };
            for slide in deck
                .slides()
                .iter()
                .filter(|s| s.layout.as_deref() == Some(shape.part.as_str()))
            {
                let master = slide.master.as_deref().and_then(|m| deck.master(m).ok().flatten());
                let master = master.as_ref().map_or(&[][..], |m| &m.sheet.shapes[..]);
                for (local, placeholder) in placeholders(deck, &slide.part) {
                    if chain(&placeholder, &layout.sheet.shapes, master).layout == Some(*at) {
                        found.push(format!("{}.{local}", slide.id));
                    }
                }
            }
        }
        Sheet::Master(_) => {
            for layout in deck.layouts().unwrap_or_default() {
                if layout.master.as_deref() != Some(shape.part.as_str()) {
                    continue;
                }
                for (local, placeholder) in placeholders(deck, &layout.part) {
                    if master_type_matches(kind(&own), kind(&placeholder)) {
                        found.push(format!("{}.{local}", layout.key));
                    }
                }
            }
        }
    }
    found
}

/// The placeholders of `part`, each by its local id, in the order of its shape tree.
fn placeholders(deck: &Deck, part: &str) -> Vec<(String, Placeholder)> {
    let (Ok(index), Ok(Some(tree))) = (deck.shape_index(part), deck.package().tree(part)) else {
        return Vec::new();
    };
    index
        .shapes()
        .iter()
        .filter_map(|entry| {
            let placeholder = placeholder_of(shape_at(tree.root(), &entry.path)?)?;
            Some((entry.local.clone(), placeholder))
        })
        .collect()
}

/// A shape's `p:ph`.
fn placeholder_of(shape: &Element) -> Option<Placeholder> {
    let holder = shape
        .child_elements()
        .find(|c| local(c).starts_with("nv") && local(c).ends_with("Pr"))?;
    let ph = child(child(holder, "nvPr")?, "ph")?;
    Some(Placeholder {
        kind: attr(ph, "type").map(str::to_owned),
        idx: attr(ph, "idx").and_then(|i| i.trim().parse().ok()),
    })
}
