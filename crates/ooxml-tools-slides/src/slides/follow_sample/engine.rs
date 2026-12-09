//! Owns: following itself, copy by copy, as pptx-agent 0.1.27 follows a sample (`_follow_one`,
//! `follow_sample`): the sample matched with each copy (`ooxml_slides::matching`, the sample
//! keyed 0), each pair made to follow ([`super::pair`]), the sample's shapes taken off a copy
//! and the copy's own shapes reported, the problems following made checked on each copy
//! before and after ([`super::fit_report`]); what each copy did as 0.1's `CopyFollow` and
//! the whole as its `Following`, full or brief. One edit: a write commits it as one step, a
//! preview runs it on a draft and throws the draft away.
//!
//! Shapes to add, to remove or to restack wait for T5e-3b ([`Unserved`]): the edit is
//! refused whole, nothing written.
//!
//! Must not: settle the sample or the copies (`super`), or word the reply (`super::reply`).

use super::canon::Targets;
use super::fit_report::{new_problems, slide_problems};
use super::pair::{follow_pair, Pair, Sides, Unserved, CHANGED_BY_COPY, OWN};
use crate::args::FollowSampleRemove;
use crate::checks::Measuring;
use crate::edit::{DeckEdit, Working};
use crate::like_shapes::top_elements;
use ooxml_slides::copies_of::{identities, telling, Telling};
use ooxml_slides::matching::{match_shapes, SlideShape};
use ooxml_slides::reshape::with_shape;
use ooxml_slides::Deck;
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use ooxml_xml::Element;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

const WHERE: &str = "tools-slides:follow_sample";

/// What following did, or would do, to one copy (0.1's `CopyFollow`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CopyFollow {
    /// The copy, `s:257`.
    pub slide: String,
    /// Its shapes that changed: `{shape, name, what, note?}`.
    pub changed: Vec<Value>,
    /// The sample's shapes it was given: `{shape, name, from}` (T5e-3b).
    pub added: Vec<Value>,
    /// Its shapes taken off: `{shape, name}` (T5e-3b).
    pub removed: Vec<Value>,
    /// What could not follow: `{shape, name, kind, why}`.
    pub not_followed: Vec<Value>,
    /// The problems following made.
    pub overflows: Vec<Value>,
}

impl CopyFollow {
    /// Whether following changed it.
    #[must_use]
    pub fn is_changed(&self) -> bool {
        !(self.changed.is_empty() && self.added.is_empty() && self.removed.is_empty())
    }

    /// As 0.1 lists it; `brief`: the changed, added and removed shapes counted.
    #[must_use]
    pub fn to_json(&self, brief: bool) -> Value {
        let mut data = Map::new();
        data.insert("slide".into(), Value::from(self.slide.clone()));
        data.insert("changed".into(), Value::from(self.is_changed()));
        for (key, items) in [
            ("shapes", &self.changed),
            ("added", &self.added),
            ("removed", &self.removed),
        ] {
            if !items.is_empty() {
                let shown = if brief {
                    Value::from(items.len())
                } else {
                    Value::from(items.clone())
                };
                data.insert(key.into(), shown);
            }
        }
        for (key, items) in [("not_followed", &self.not_followed), ("overflows", &self.overflows)] {
            if !items.is_empty() {
                data.insert(key.into(), Value::from(items.clone()));
            }
        }
        Value::Object(data)
    }
}

/// What following did, or would do (0.1's `Following`): the sample's address, the copies'
/// reports, and -- where the copies were found -- the slides near.
#[must_use]
pub fn following_json(sample: &str, copies: &[CopyFollow], preview: bool, near: Option<&Value>, brief: bool) -> Value {
    let followed = copies.iter().filter(|c| c.is_changed()).count();
    let mut data = Map::new();
    data.insert("sample".into(), Value::from(sample));
    data.insert("preview".into(), Value::from(preview));
    data.insert("followed".into(), Value::from(followed));
    data.insert("unchanged".into(), Value::from(copies.len() - followed));
    data.insert(
        "copies".into(),
        Value::from(copies.iter().map(|c| c.to_json(brief)).collect::<Vec<_>>()),
    );
    if let Some(near) = near {
        data.insert(
            "found_by".into(),
            Value::from("same layout, at least half of the sample's shapes by id and name"),
        );
        if near.as_array().is_some_and(|n| !n.is_empty()) {
            data.insert("near".into(), near.clone());
        }
    }
    Value::Object(data)
}

/// Following as one edit: the sample (slide `sample` of the deck run on, or of `other`), the
/// copies by id, the removal rule; the copies' reports kept for the reply.
pub(super) struct Follow<'a> {
    pub sample: u32,
    pub other: Option<&'a Deck>,
    pub copies: Vec<u32>,
    pub remove: FollowSampleRemove,
    pub measuring: Measuring<'a>,
    /// The refusal of a follow T5e-3b serves.
    pub waits: ToolError,
    pub reports: Mutex<Vec<CopyFollow>>,
}

impl Follow<'_> {
    /// The copies' reports, as the last run left them.
    pub(super) fn reports(&self) -> Vec<CopyFollow> {
        self.reports.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// A slide's top shapes, each with its element.
type Shapes = Vec<(SlideShape, Element)>;

impl DeckEdit for Follow<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
        let deck = working.deck().clone();
        let sample_deck = self.other.unwrap_or(&deck);
        let sample = sample_deck
            .slide(self.sample)
            .ok_or_else(|| internal(&format!("no sample s:{}", self.sample)))?;
        let sample_shapes = top_elements(sample_deck, &sample.part)?;
        let sample_targets = Targets::of(
            &sample_deck
                .package()
                .relationships(&sample.part)
                .map_err(|e| internal(&e))?,
        );
        let mut copies = Vec::new();
        for id in &self.copies {
            let entry = deck
                .slide(*id)
                .ok_or_else(|| internal(&format!("no copy s:{id}")))?
                .clone();
            let shapes = top_elements(&deck, &entry.part)?;
            let loose = identities(&shapes.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>(), true);
            copies.push((entry, shapes, loose));
        }
        let before: Vec<_> = copies
            .iter()
            .map(|(entry, _, _)| slide_problems(&deck, entry, self.measuring))
            .collect();
        let mut reports = Vec::new();
        for (index, (entry, shapes, _)) in copies.iter().enumerate() {
            let others: Vec<&HashSet<Telling>> = copies
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != index)
                .map(|(_, (_, _, loose))| loose)
                .collect();
            let sides = Sides {
                sample: sample_targets.clone(),
                copy: Targets::of(&deck.package().relationships(&entry.part).map_err(|e| internal(&e))?),
            };
            let copy = Copy {
                id: entry.id,
                sample: self.sample,
                sample_shapes: &sample_shapes,
                shapes,
                others: &others,
                followed: copies.len(),
                remove: self.remove,
            };
            let (report, edits) = copy.follow(&sides).map_err(|_| self.waits.clone())?;
            if !edits.is_empty() {
                let tree = working.tree(&entry.part)?;
                let mut root = Arc::clone(tree.root());
                for (local, element) in edits {
                    if let Some(new) = with_shape(&root, &local, |_| Some(element)) {
                        root = Arc::new(new);
                    }
                }
                working.watch(&entry.part, &tree);
                working.put(&entry.part, tree.with_root(root));
            }
            reports.push(report);
        }
        let now = working.deck_now()?;
        for (report, ((entry, _, _), old)) in reports.iter_mut().zip(copies.iter().zip(&before)) {
            let entry = now.slide(entry.id).unwrap_or(entry);
            report.overflows = new_problems(old, &slide_problems(&now, entry, self.measuring));
        }
        *self.reports.lock().unwrap_or_else(PoisonError::into_inner) = reports;
        Ok(Value::Null)
    }
}

/// One copy being followed.
struct Copy<'a> {
    id: u32,
    sample: u32,
    sample_shapes: &'a Shapes,
    shapes: &'a Shapes,
    /// The other copies' shapes' identities, loosely.
    others: &'a [&'a HashSet<Telling>],
    /// How many copies follow.
    followed: usize,
    remove: FollowSampleRemove,
}

impl Copy<'_> {
    /// What following does to the copy, and its shapes as following leaves them (by local
    /// id, those that changed).
    fn follow(&self, sides: &Sides) -> Result<(CopyFollow, Vec<(String, Element)>), Unserved> {
        let theirs: Vec<SlideShape> = self.sample_shapes.iter().map(|(s, _)| s.clone()).collect();
        let mine: Vec<SlideShape> = self.shapes.iter().map(|(s, _)| s.clone()).collect();
        let groups = match_shapes(&[(0, theirs.as_slice()), (self.id, mine.as_slice())]);
        let mut report = CopyFollow {
            slide: format!("s:{}", self.id),
            ..CopyFollow::default()
        };
        let mut edits = Vec::new();
        let mut order: Vec<(usize, usize)> = Vec::new();
        for group in &groups {
            let sample = group.on(&0).and_then(|t| Some((t, self.sample_shapes.get(t)?)));
            let copy = group.on(&self.id).and_then(|m| Some((m, self.shapes.get(m)?)));
            match (sample, copy) {
                (Some((t, sample)), Some((m, copy))) => {
                    if let Some(edit) = self.pair(sides, sample, copy, &mut report)? {
                        edits.push(edit);
                    }
                    order.push((t, m));
                }
                (Some((_, (shape, _))), None) => self.taken_off(shape, &mut report)?,
                (None, Some((_, (shape, _)))) => self.own(shape, &mut report)?,
                (None, None) => {}
            }
        }
        // the matched shapes in the sample's stacking order already
        order.sort_by_key(|(_, m)| *m);
        if order.iter().zip(order.iter().skip(1)).any(|(a, b)| a.0 > b.0) {
            return Err(Unserved::Restack);
        }
        Ok((report, edits))
    }

    /// The copy's shape made to follow the sample's: reported, and the shape as it leaves it
    /// where that differs.
    fn pair(
        &self,
        sides: &Sides,
        (sample_shape, sample): &(SlideShape, Element),
        (shape, element): &(SlideShape, Element),
        report: &mut CopyFollow,
    ) -> Result<Option<(String, Element)>, Unserved> {
        let (address, name) = (self.address(self.id, shape), shape.name.clone());
        let mut pair = Pair::new(sides);
        let mut owned = Owned::open(element);
        follow_pair(&mut pair, sample, sample_shape, &mut owned, shape)?;
        let entry = |kind: &str, why: &str| json!({"shape": address, "name": name, "kind": kind, "why": why});
        for (kind, why) in &pair.not_followed {
            report.not_followed.push(entry(kind, why));
        }
        if pair.what.is_empty() {
            for (kind, note) in &pair.notes {
                if let Some(kind) = kind {
                    report.not_followed.push(entry(kind, note));
                }
            }
        } else {
            let mut changed = Map::new();
            changed.insert("shape".into(), Value::from(address.clone()));
            changed.insert("name".into(), Value::from(name.clone()));
            changed.insert("what".into(), Value::from(pair.what.clone()));
            if !pair.notes.is_empty() {
                let notes: Vec<&str> = pair.notes.iter().map(|(_, n)| n.as_str()).collect();
                changed.insert("note".into(), Value::from(notes.join("; ")));
            }
            report.changed.push(Value::Object(changed));
        }
        let new = owned.close();
        Ok(shape
            .local
            .clone()
            .filter(|_| new != *element)
            .map(|local| (local, new)))
    }

    /// A sample's shape the copy lacks: taken off this copy where other copies have it,
    /// else one to add (T5e-3b).
    fn taken_off(&self, shape: &SlideShape, report: &mut CopyFollow) -> Result<(), Unserved> {
        let keys = telling(shape, true);
        if keys.is_empty() || !self.others.iter().any(|ids| keys.iter().any(|k| ids.contains(k))) {
            return Err(Unserved::Adds);
        }
        report.not_followed.push(json!({
            "shape": self.address(self.sample, shape), "name": shape.name, "kind": CHANGED_BY_COPY,
            "why": "the sample's shape is on other copies but not this one: taken off here, so not put back"}));
        Ok(())
    }

    /// A copy's shape the sample lacks: its own, kept, unless `remove` takes it off (T5e-3b).
    fn own(&self, shape: &SlideShape, report: &mut CopyFollow) -> Result<(), Unserved> {
        let keys = telling(shape, true);
        let holders = 1 + self
            .others
            .iter()
            .filter(|ids| keys.iter().any(|k| ids.contains(k)))
            .count();
        let auto = self.remove == FollowSampleRemove::Auto;
        if self.remove == FollowSampleRemove::All
            || (auto && !keys.is_empty() && holders >= 2 && 2 * holders > self.followed)
        {
            return Err(Unserved::Removes);
        }
        let why = if auto {
            "the sample has none: the copy's own, kept (remove: \"all\" deletes it)"
        } else {
            "the sample has none: the copy's own, kept"
        };
        report.not_followed.push(json!({
            "shape": self.address(self.id, shape), "name": shape.name, "kind": OWN, "why": why}));
        Ok(())
    }

    /// A shape's address on the slide `slide`: `257.4`.
    fn address(&self, slide: u32, shape: &SlideShape) -> String {
        format!("{slide}.{}", shape.local.as_deref().unwrap_or_default())
    }
}
