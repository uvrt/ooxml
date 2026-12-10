//! Owns: a slide's number written by reference (pptx-agent 0.1's `edit/slidenumbers.py` and
//! `tools/textfacts.slide_number`), the one home of these rules for every deck tool, `check`
//! and `save_document`.
//!
//! - `{{slide:s:262}}` (`{{slide:$intro}}`, the host resolving the ref) writes the number the
//!   slide's own slide-number field shows ([`slide_number`]): its place in the slide list plus
//!   `p:presentation@firstSlideNum` less one ([`numbers`]; hidden slides count). A bare
//!   number, a shape or a slide that is not there is refused, listing the slides. The text
//!   keeps a fact of it, as a value by reference is kept (`source` `slide:s:262`, `slide`).
//! - Kept current ([`keep_current`]): an edit that changes the slide order or the first
//!   number rewrites every fact whose number is no longer its slide's -- the characters
//!   around it keep their formatting, the shape's other facts move with the text -- in the
//!   same step; a fact whose slide is gone keeps its last number and is marked `gone`.
//!   [`Working::finish`] runs it after every edit (0.1: at the end of every outermost batch;
//!   ruled 2026-12-05: per op, the list reported merged to its net).
//! - What a call renumbered, as its checks list it (`slide_numbers`): its edits' lists, as
//!   their net ([`merged`]).
//! - The facts whose slide is gone ([`missing_slides`]), which `check` and `save_document`
//!   list (`missing_slides`).
//!
//! Must not: write a shape's text but as the text tools write it (`crate::text`), or keep a
//! fact but through `ooxml_slides::provenance`.

use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::text::facts::{text_in, Spot};
use crate::text::{write_cell_text, write_text, Found};

use ooxml_opc::name::rels_for;
use ooxml_provenance::facts::{facts_found, offset, place};
use ooxml_slides::provenance::tags::{stored, tags_part, value, FACTS_TAG};
use ooxml_slides::provenance::{facts_record, facts_written, listed, Cell};
use ooxml_slides::reshape::shape_at;
use ooxml_slides::{Deck, SeenIds, ShapeId, ShapeIndex, Sheet};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::view::{attr, child};
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

/// The prefix of a slide-number reference, and of its fact's `source`.
pub const PREFIX: &str = "slide:";
/// What `check` says of the facts whose slide is gone (0.1's `MISSING_SLIDES_NOTE`).
pub const MISSING_SLIDES_NOTE: &str = "missing_slides: a slide number written by reference ({{slide:s:<id>}}) whose \
     slide was deleted keeps its last number; write the text anew or delete it";
/// At most this many renumbered references in one reply (0.1's `LISTED_NUMBERS`).
pub const LISTED_NUMBERS: usize = 20;
/// At most this many slides a refusal lists.
const OPTIONS: usize = 50;
/// Where an internal error says it came from.
const WHERE: &str = "tools-slides:slide_refs";

/// What the numbers follow: the first number and the slide ids in order (0.1's `order`).
#[must_use]
pub fn order(deck: &Deck) -> (i64, Vec<u32>) {
    (first_number(deck), deck.slides().iter().map(|s| s.id).collect())
}

/// `p:presentation@firstSlideNum`: the first slide's number, 1 where it is absent or not a
/// whole number (0.1's `first_number`).
fn first_number(deck: &Deck) -> i64 {
    let tree = deck.package().tree(deck.presentation()).ok().flatten();
    tree.as_ref()
        .and_then(|t| attr(t.root(), "firstSlideNum"))
        .filter(|v| {
            let digits = v.trim_start_matches('-');
            !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
        })
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
}

/// `{sldId: the number its slide-number field shows}` (0.1's `numbers`).
#[must_use]
pub fn numbers(deck: &Deck) -> BTreeMap<u32, i64> {
    let (first, ids) = order(deck);
    ids.into_iter().zip(first..).collect()
}

/// What `{{slide:<name>}}` writes: the number of the slide `name` (`s:262`, or the address a
/// `$ref` named) as its slide-number field shows it, and the fields its fact keeps (`slide`,
/// the id) -- 0.1's `slide_number`.
///
/// # Errors
/// `invalid_arguments` for a name that is no slide's (a number, a shape), `not_found` for a
/// slide the deck does not have, each listing the slides.
pub fn slide_number(deck: &Deck, name: &str) -> Result<(String, Map<String, Value>), ToolError> {
    let text = name.trim(); // (stripped as Python strips it by the host: `own_name`)
    let now = numbers(deck);
    let (first, ids) = order(deck);
    let options: Vec<String> = ids.iter().take(OPTIONS).map(|id| format!("s:{id}")).collect();
    let way_out = || WayOut::names(options.clone()).unwrap_or_else(|| WayOut::one(Value::from("ppt_add_slide")));
    let head = text
        .strip_prefix("s:")
        .filter(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_digit()));
    let Some(head) = head else {
        let mut said = format!("{{{{slide:{text}}}}} names no slide: write {{{{slide:s:<id>}}}} or a $ref to a slide");
        let number = (!text.is_empty() && text.chars().all(|c| c.is_ascii_digit()))
            .then(|| text.parse::<i64>().ok())
            .flatten();
        let named = number
            .and_then(|n| usize::try_from(n - first).ok())
            .and_then(|k| ids.get(k));
        if let Some(id) = named {
            said = format!(
                "{{{{slide:{text}}}}}: a slide reference names the slide, not its number (that is what it \
                 writes); slide {text} is s:{id}: write {{{{slide:s:{id}}}}}"
            );
        } else if let Some((sheet, _)) = text.split_once('.') {
            said = format!(
                "{{{{slide:{text}}}}}: {text} is a shape; a slide reference names a slide: {{{{slide:s:{sheet}}}}}"
            );
        }
        return Err(ToolError::refusal(Refusal::InvalidArguments, said, way_out()));
    };
    let digits = match head.trim_start_matches('0') {
        "" => "0",
        rest => rest,
    };
    let found = digits.parse::<u32>().ok().and_then(|id| now.get(&id).map(|n| (id, *n)));
    let Some((id, number)) = found else {
        return Err(ToolError::refusal(
            Refusal::NotFound,
            format!("{{{{slide:s:{digits}}}}}: the deck has no slide s:{digits}"),
            way_out(),
        ));
    };
    let mut fields = Map::new();
    fields.insert("slide".into(), Value::from(id));
    Ok((number.to_string(), fields))
}

/// The slide numbers by reference taken off the shapes of the slide `part` (and their
/// members): copied from another deck, the slides they name are that deck's (0.1's
/// `slidenumbers.drop`). The text stays as written; the shapes' other facts and labels stay.
///
/// # Errors
/// Where a part is not XML.
pub(crate) fn drop_slide_facts(working: &mut Working, part: &str) -> Result<(), ToolError> {
    let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
    let package = working.package_now()?;
    let Some(tree) = package.tree(part).map_err(|e| internal(&e))? else {
        return Ok(());
    };
    for indexed in ShapeIndex::of_part(tree.root()).shapes() {
        if !shape_at(tree.root(), &indexed.path).is_some_and(has_tags) {
            continue;
        }
        let record = value(&package, part, &indexed.local, FACTS_TAG)
            .map_err(|e| internal(&e))?
            .and_then(|text| ooxml_provenance::record(&text));
        let facts = listed(record.as_ref(), "facts");
        if !facts.iter().any(is_slide_fact) {
            continue;
        }
        let kept: Vec<Value> = facts.into_iter().filter(|f| !is_slide_fact(f)).collect();
        let record = facts_record(kept, listed(record.as_ref(), "labels"));
        let text = record.map(|r| ooxml_provenance::dumps(&Value::Object(r)));
        // as any write of a shape's facts: the tags part it stops using is released at the end
        working.mutating(part, &indexed.local)?;
        let package = working.package_now()?;
        let stored = stored(&package, part, &indexed.local, FACTS_TAG, text.as_deref()).map_err(|e| internal(&e))?;
        working.adopt_stored(&stored)?;
    }
    Ok(())
}

/// Whether `fact` is a slide number by reference (0.1's `is_slide_fact`).
fn is_slide_fact(fact: &Value) -> bool {
    fact.get("source")
        .and_then(Value::as_str)
        .is_some_and(|s| s.starts_with(PREFIX))
        && fact.get("slide").is_some_and(|s| s.is_i64() || s.is_u64())
}

/// A fact's slide id, where it names one.
fn slide_of(fact: &Value) -> Option<u32> {
    fact.get("slide")
        .and_then(Value::as_u64)
        .and_then(|id| u32::try_from(id).ok())
}

/// Whether `fact` is marked as naming a slide that is gone.
fn is_gone(fact: &Value) -> bool {
    fact.get("gone").and_then(Value::as_bool).unwrap_or(false)
}

/// A fact's cell, where it names one.
pub(crate) fn cell_of(fact: &Value) -> Option<Cell> {
    match fact.get("cell")?.as_array()?.as_slice() {
        [row, column] => Some((
            usize::try_from(row.as_u64()?).ok()?,
            usize::try_from(column.as_u64()?).ok()?,
        )),
        _ => None,
    }
}

/// The address of a shape (or its table's `cell`) as a change names it.
fn address(shape: &ShapeId, cell: Option<Cell>) -> String {
    match cell {
        Some((row, column)) => format!("{shape}/cell{row},{column}"),
        None => shape.to_string(),
    }
}

/// One text a shape keeps facts of: the shape (or its table's cell), the text as it is and
/// the facts still true in it, in the order kept.
struct Kept {
    part: String,
    shape: ShapeId,
    cell: Option<Cell>,
    text: String,
    facts: Vec<Value>,
}

/// Every slide, master and layout, where a shape with text facts may be (0.1's `_hosts`).
fn hosts(deck: &Deck) -> Vec<(Sheet, String)> {
    let slides = deck.slides().iter().map(|s| (Sheet::Slide(s.id), s.part.clone()));
    let templates = deck
        .masters()
        .unwrap_or_default()
        .into_iter()
        .chain(deck.layouts().unwrap_or_default())
        .map(|t| (t.key, t.part));
    slides.chain(templates).collect()
}

/// Whether `shape` relates to a tags part (`p:nvPr/p:custDataLst/p:tags`).
fn has_tags(shape: &Element) -> bool {
    shape
        .child_elements()
        .filter_map(|nv| child(nv, "nvPr"))
        .filter_map(|nv| child(nv, "custDataLst"))
        .any(|custom| child(custom, "tags").is_some())
}

/// The texts of `hosts` that keep facts, shape by shape in document order, each shape's
/// texts in the order its facts first name them (0.1's `tagged` and `facts_found`); and the
/// parts read to find them: each host's relationships (which shapes have a tags part) and
/// each tags part found.
fn kept(deck: &Deck, hosts: &[(Sheet, String)]) -> (Vec<Kept>, BTreeSet<String>) {
    let package = deck.package();
    let mut out = Vec::new();
    let mut read = BTreeSet::new();
    for (sheet, part) in hosts {
        let Ok(Some(tree)) = package.tree(part) else {
            continue;
        };
        read.insert(rels_for(part));
        let root = tree.root();
        for indexed in ShapeIndex::of_part(root).shapes() {
            let Some(shape) = shape_at(root, &indexed.path).filter(|s| has_tags(s)) else {
                continue;
            };
            if let Ok(Some(tags)) = tags_part(package, part, &indexed.local) {
                read.insert(tags);
            }
            let record = value(package, part, &indexed.local, FACTS_TAG)
                .ok()
                .flatten()
                .and_then(|text| ooxml_provenance::record(&text));
            let facts = listed(record.as_ref(), "facts");
            let mut cells: Vec<Option<Cell>> = Vec::new();
            for fact in &facts {
                if !cells.contains(&cell_of(fact)) {
                    cells.push(cell_of(fact));
                }
            }
            for cell in cells {
                let Some(text) = text_in(shape, cell) else { continue };
                let mine: Vec<Value> = facts.iter().filter(|f| cell_of(f) == cell).cloned().collect();
                out.push(Kept {
                    part: part.clone(),
                    shape: ShapeId {
                        sheet: sheet.clone(),
                        local: indexed.local.clone(),
                    },
                    cell,
                    facts: facts_found(&mine, &text),
                    text,
                });
            }
        }
    }
    (out, read)
}

/// One text renumbered: its new text, its facts at their new places, and the changes.
struct Renumbered {
    text: String,
    facts: Vec<Value>,
    changes: Vec<Value>,
}

/// `kept`'s text with every slide fact whose number is not its slide's (`now`) rewritten,
/// and a fact whose slide is gone marked (0.1's `_renumber`); `None` where nothing changes,
/// or two facts overlap (the text says which).
fn renumber(kept: &Kept, now: &BTreeMap<u32, i64>) -> Option<Renumbered> {
    let chars: Vec<char> = kept.text.chars().collect();
    let mut placed: Vec<(usize, Value)> = kept
        .facts
        .iter()
        .filter_map(|fact| {
            let p = usize::try_from(fact.get("p")?.as_u64()?).ok()?;
            let at = usize::try_from(fact.get("at")?.as_u64()?).ok()?;
            Some((offset(&kept.text, p, at)?, fact.clone()))
        })
        .collect();
    placed.sort_by_key(|(start, _)| *start);
    let shape = address(&kept.shape, kept.cell);
    let mut changes = Vec::new();
    let mut pieces = String::new();
    let mut new = Vec::new();
    let (mut at, mut shift) = (0usize, 0i64);
    for (start, mut fact) in placed {
        if let Some(object) = fact.as_object_mut() {
            object.remove("cell");
        }
        let old = fact.get("text").and_then(Value::as_str).unwrap_or("").to_owned();
        let mut text = old.clone();
        if is_slide_fact(&fact) && !is_gone(&fact) {
            let id = slide_of(&fact);
            match id.and_then(|id| now.get(&id)) {
                None => {
                    if let Some(object) = fact.as_object_mut() {
                        object.insert("gone".into(), Value::Bool(true));
                    }
                    changes.push(change(&shape, &fact, &text, None));
                }
                Some(number) if number.to_string() != text => {
                    text = number.to_string();
                    changes.push(change(&shape, &fact, &text, Some(&old)));
                }
                Some(_) => {}
            }
        }
        if start < at {
            return None; // overlapping facts: the text says which
        }
        pieces.extend(chars.get(at..start).unwrap_or_default());
        pieces.push_str(&text);
        at = start + old.chars().count();
        let shifted = usize::try_from(i64::try_from(start).unwrap_or(0) + shift).unwrap_or(0);
        let (p, place_at) = place(&pieces, shifted);
        if let Some(object) = fact.as_object_mut() {
            object.insert("text".into(), Value::from(text.clone()));
            object.insert("p".into(), Value::from(p));
            object.insert("at".into(), Value::from(place_at));
        }
        new.push(fact);
        shift += i64::try_from(text.chars().count()).unwrap_or(0) - i64::try_from(old.chars().count()).unwrap_or(0);
    }
    if changes.is_empty() {
        return None;
    }
    pieces.extend(chars.get(at..).unwrap_or_default());
    Some(Renumbered {
        text: pieces,
        facts: new,
        changes,
    })
}

/// A change as a reply lists it: `{"shape", "slide", "text", "was"}`, or with `"gone": true`.
fn change(shape: &str, fact: &Value, text: &str, was: Option<&str>) -> Value {
    let mut out = Map::new();
    out.insert("shape".into(), Value::from(shape));
    let slide = fact.get("slide").cloned().unwrap_or(Value::Null);
    out.insert("slide".into(), Value::from(format!("s:{slide}")));
    out.insert("text".into(), Value::from(text));
    match was {
        Some(was) => out.insert("was".into(), Value::from(was)),
        None => out.insert("gone".into(), Value::Bool(true)),
    };
    Value::Object(out)
}

/// Every slide fact in the deck as `working` has left it, kept current where the edit
/// changed the slide order or the first number since `working`'s version (`always`:
/// whether it did or not, as a save renumbers), in the edit (0.1's `keep_current`); what
/// changed, as a reply lists it.
///
/// # Errors
/// As [`Working::tree`]; a tags part that cannot be written, as an internal error.
pub fn keep_current(working: &mut Working, always: bool) -> Result<Vec<Value>, ToolError> {
    let now = working.deck_now()?;
    if !always && order(working.deck()) == order(&now) {
        return Ok(Vec::new());
    }
    let numbers = numbers(&now);
    let mut changes = Vec::new();
    let (texts, read) = kept(&now, &hosts(&now));
    // every fact in the deck was weighed: a fact another writer adds or moves beside the
    // edit is one it would have renumbered
    for part in &read {
        working.depends_on(part);
    }
    for kept in texts {
        let Some(renumbered) = renumber(&kept, &numbers) else {
            continue;
        };
        let found = Found {
            part: kept.part.clone(),
            sheet: kept.shape.sheet.clone(),
            local: kept.shape.local.clone(),
        };
        let spot = Spot::at(&kept.part, &kept.shape.local, kept.cell);
        if renumbered.text != kept.text {
            match kept.cell {
                Some(cell) => write_cell_text(working, &found, cell, &renumbered.text)?,
                None => write_text(working, &found, &renumbered.text)?,
            }
        }
        let after = spot
            .text(working)?
            .ok_or_else(|| ToolError::internal("a renumbered text is gone", WHERE))?;
        let record = spot.record(working, FACTS_TAG)?;
        if let Some(record) = facts_written(record.as_ref(), kept.cell, &kept.text, &after, &renumbered.facts) {
            spot.store(working, FACTS_TAG, record.as_ref())?;
        }
        changes.extend(renumbered.changes);
    }
    Ok(changes)
}

/// The deck a save writes and what it renumbered (0.1's `save_document`:
/// `deck.update_slide_numbers()`): every slide number by reference written as its slide's
/// number now, whatever moved it since, committed as one edit through the call's editor (no
/// step where nothing changes) and the head as it left it; outside a session, renumbered in
/// memory.
///
/// # Errors
/// As [`keep_current`]; the store's refusal of the edit.
pub fn kept_for_save<'d>(call: &DeckCall<'d>) -> Result<(Cow<'d, Deck>, Vec<Value>), ToolError> {
    let Some(editor) = call.editor else {
        let mut working = Working::new(call.deck.clone(), SeenIds::opened(call.deck.package().clone()));
        let renumbered = keep_current(&mut working, true)?;
        if renumbered.is_empty() {
            return Ok((Cow::Borrowed(call.deck), renumbered));
        }
        return Ok((Cow::Owned(working.deck_now()?), renumbered));
    };
    let edit = Renumber::default();
    let edited = editor.run(&edit)?;
    let deck = edit.saved.into_inner().unwrap_or_else(PoisonError::into_inner);
    let renumbered = edited.out.as_array().cloned().unwrap_or_default();
    Ok((deck.map_or(Cow::Borrowed(call.deck), Cow::Owned), renumbered))
}

/// A save's renumbering as an edit: what it renumbered, and the deck as it left it.
#[derive(Default)]
struct Renumber {
    saved: Mutex<Option<Deck>>,
}

impl DeckEdit for Renumber {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let renumbered = keep_current(working, true)?;
        // (nothing written: no step, and the save writes the deck it was handed)
        let deck = if renumbered.is_empty() {
            None
        } else {
            Some(working.deck_now()?)
        };
        *self.saved.lock().unwrap_or_else(PoisonError::into_inner) = deck;
        Ok(Value::from(renumbered))
    }
}

/// What a call's edits renumbered, `earlier` then `later` (each [`keep_current`]'s list),
/// as its checks list it: the net -- one entry per shape and slide, from the text it had
/// before the first to the text after the last, left out where they are the same; a slide
/// found gone keeps its entry (ruled 2026-12-05: kept current per op, listed as the net).
#[must_use]
pub fn merged(earlier: Vec<Value>, later: Vec<Value>) -> Vec<Value> {
    let key = |c: &Value| (c.get("shape").cloned(), c.get("slide").cloned());
    let mut out = earlier;
    for change in later {
        let Some(at) = out.iter().position(|c| key(c) == key(&change)) else {
            out.push(change);
            continue;
        };
        let was = out.get(at).and_then(|c| c.get("was")).cloned();
        let mut net = change;
        if let (Some(was), Some(object)) = (was, net.as_object_mut()) {
            if object.contains_key("was") {
                object.insert("was".into(), was);
            }
        }
        let same = net.get("was").is_some() && net.get("was") == net.get("text");
        if same {
            out.remove(at);
        } else if let Some(slot) = out.get_mut(at) {
            *slot = net;
        }
    }
    out
}

/// The slide facts on the slides `ids` whose slide is not in the deck (0.1's `missing`):
/// `{"shape", "slide", "text", "message"}`, slide by slide in the deck's order.
#[must_use]
pub fn missing_slides(deck: &Deck, ids: &[u32]) -> Vec<Value> {
    let now = numbers(deck);
    let hosts: Vec<(Sheet, String)> = deck
        .slides()
        .iter()
        .filter(|s| ids.contains(&s.id))
        .map(|s| (Sheet::Slide(s.id), s.part.clone()))
        .collect();
    let mut out = Vec::new();
    for kept in kept(deck, &hosts).0 {
        for fact in kept.facts.iter().filter(|f| is_slide_fact(f)) {
            let gone = is_gone(fact) || slide_of(fact).is_none_or(|id| !now.contains_key(&id));
            if !gone {
                continue;
            }
            let slide = fact.get("slide").cloned().unwrap_or(Value::Null);
            let text = fact.get("text").and_then(Value::as_str).unwrap_or("");
            let mut entry = Map::new();
            entry.insert("shape".into(), Value::from(address(&kept.shape, kept.cell)));
            entry.insert("slide".into(), Value::from(format!("s:{slide}")));
            entry.insert("text".into(), Value::from(text));
            entry.insert(
                "message".into(),
                Value::from(format!(
                    "slide s:{slide} no longer exists: the text keeps its last number, {text}"
                )),
            );
            out.push(Value::Object(entry));
        }
    }
    out
}

#[cfg(test)]
mod tests;
