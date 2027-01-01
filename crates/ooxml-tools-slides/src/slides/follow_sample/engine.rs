//! Owns: following itself, copy by copy, as pptx-agent 0.1.27 follows a sample (`_follow_one`,
//! `follow_sample`): the sample matched with each copy (`ooxml_slides::matching`, the sample
//! keyed 0), each pair made to follow ([`super::pair`]), the sample's shapes taken off a copy
//! and the copy's own shapes reported, the sample's shapes no copy has added, the shapes most
//! copies have and the sample lacks removed (or every one, `remove: "all"`), the matched
//! shapes restacked in the sample's order ([`super::apply`]); the problems following made
//! checked on each copy before and after ([`super::fit_report`]); what each copy did as 0.1's
//! `CopyFollow` and the whole as its `Following`, full or brief; the colours each copy kept
//! unlike the sample's said in one entry per reason, the numbers once per shape of the sample
//! ([`super::kept`]), and what the sample's are now recorded on
//! the copy ([`super::memory`]). One edit: a write commits it
//! as one step, a preview runs it and keeps only the ids it drew.
//!
//! Departure from 0.1 (main's ruling `follow-restack-reported-2026-12-09`): a restack is
//! reported, each shape it moves ([`super::restack`]) with `order` last in its `what`.
//!
//! Must not: settle the sample or the copies (`super`), or word the reply (`super::reply`).

use super::super::restyled::{tell_looks, tell_styles};
use super::apply::{apply, Add, Plan};
use super::bring::{Sides, Unbrought};
use super::fit_report::{new_problems, slide_problems};
use super::formats::said;
use super::kept::{counted, kept_boxes, KeptBox};
use super::memory::{Hints, Memory};
use super::own_numbers::Own;
use super::pair::{cnv_pr, follow_pair, Colouring, Known, Pair, CHANGED_BY_COPY, COLOURS, MEMBERS, OWN};
use super::restack::moved;
use super::whose::Why;
use super::{near_all, SameLayout};
use crate::args::FollowSampleRemove;
use crate::checks::Measuring;
use crate::edit::{DeckEdit, Working};
use crate::like_shapes::top_elements;
use crate::looks::arrive::{has_looks, taken, Arrival};
use crate::place::slide_again;
use ooxml_slides::copies_of::{identities, telling, Found, Telling};
use ooxml_slides::matching::{match_shapes, SlideShape};
use ooxml_slides::reshape::shape_at;
use ooxml_slides::table::{style_id, table_of};
use ooxml_slides::table_style_import::{holds_table, Look, Restyled, StyleImport};
use ooxml_slides::{Deck, SeenIds, ShapeIndex, SlideEntry};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_tools_pictures::PictureInputs;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, local};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

const WHERE: &str = "tools-slides:follow_sample";
/// A `not_followed` kind: formats of the copy's text kept, unlike the sample's.
const TEXT: &str = "text";
/// How many shapes and cells an entry of kept colours lists.
const COLOURS_LISTED: usize = 5;

/// What following did, or would do, to one copy (0.1's `CopyFollow`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CopyFollow {
    /// The copy, `s:257`.
    pub slide: String,
    /// Its shapes that changed: `{shape, name, what, note?}`.
    pub changed: Vec<Value>,
    /// The sample's shapes it was given: `{shape, name, from}`.
    pub added: Vec<Value>,
    /// Its shapes taken off: `{shape, name}`.
    pub removed: Vec<Value>,
    /// What could not follow: `{shape, name, kind, why}`.
    pub not_followed: Vec<Value>,
    /// The problems following made.
    pub overflows: Vec<Value>,
    /// Whose colours it ended with (said in `not_followed` and the reply's warnings).
    pub colours: Colouring,
    /// Whether it took colours the sample changed with no other copy's to compare.
    pub alone: bool,
    /// Its tables put in another style by a sample of another deck.
    pub restyled: Vec<Restyled>,
    /// The looks its shapes took from a sample of another deck, one for each shape.
    pub dressed: Vec<String>,
}

impl CopyFollow {
    /// The colours it kept unlike the sample's, an entry per reason.
    fn say_colours(&mut self, names: &HashMap<String, Option<String>>) {
        for (why, said) in [
            (Why::Own, "the sample changed them and copies have their own"),
            (Why::Unknown, "nothing records what the sample had"),
        ] {
            let kept: Vec<&str> = self
                .colours
                .kept
                .iter()
                .filter(|(_, w)| *w == why)
                .map(|(at, _)| at.as_str())
                .collect();
            let Some(first) = kept.first() else { continue };
            let mut listed = kept.iter().take(COLOURS_LISTED).copied().collect::<Vec<_>>().join(", ");
            if kept.len() > COLOURS_LISTED {
                listed.push_str(&format!(" and {} more", kept.len() - COLOURS_LISTED));
            }
            let shape = first.split('/').next().unwrap_or(first);
            let name = names.get(shape).cloned().flatten();
            self.not_followed
                .push(json!({"shape": shape, "name": name, "kind": COLOURS,
                "why": format!("{said}: colours kept on {} ({listed})", kept.len())}));
        }
        if let Some((count, why)) = said(&self.colours.texts) {
            let first = self.colours.texts.first().map_or("", |k| k.at.as_str());
            let shape = first.split('/').next().unwrap_or(first);
            let name = names.get(shape).cloned().flatten();
            self.not_followed
                .push(json!({"shape": shape, "name": name, "kind": TEXT, "count": count, "why": why}));
        }
        let boxes = &self.colours.boxes;
        let name = boxes.first().and_then(|k| names.get(&k.at).cloned().flatten());
        self.not_followed.extend(counted(boxes, name));
    }

    /// Whether it kept colours unlike the sample's for `why`.
    pub(super) fn kept(&self, why: Why) -> bool {
        self.colours.kept.iter().any(|(_, w)| *w == why)
    }

    /// Whether following left it as it was, with formats of its text unlike the sample's.
    pub(super) fn is_text_kept(&self) -> bool {
        !self.is_changed() && !self.colours.texts.is_empty()
    }

    /// Whether it kept numbers nothing records the sample's of.
    pub(super) fn is_unrecorded(&self) -> bool {
        self.colours.boxes.iter().any(|k| k.said.why == Why::Unknown)
    }

    /// Whether following changed it.
    #[must_use]
    pub fn is_changed(&self) -> bool {
        !(self.changed.is_empty() && self.added.is_empty() && self.removed.is_empty())
    }

    /// Whether it keeps colours, numbers or text formats of its own.
    fn is_keeping(&self) -> bool {
        let own = &self.colours;
        !(own.kept.is_empty() && own.boxes.is_empty() && own.texts.is_empty())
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
        tell_styles(&mut data, &self.restyled);
        tell_looks(&mut data, &self.dressed);
        Value::Object(data)
    }
}

/// What following did, or would do (0.1's `Following`): the sample's address, the copies'
/// reports, and -- where the copies were found -- the slides near.
#[must_use]
pub fn following_json(
    sample: &str,
    copies: &[CopyFollow],
    kept: &[Value],
    preview: bool,
    found: Option<&Found>,
    brief: bool,
) -> Value {
    let followed = copies.iter().filter(|c| c.is_changed()).count();
    let mut data = Map::new();
    data.insert("sample".into(), Value::from(sample));
    data.insert("preview".into(), Value::from(preview));
    data.insert("followed".into(), Value::from(followed));
    let kept_text = copies.iter().filter(|c| c.is_text_kept()).count();
    data.insert("unchanged".into(), Value::from(copies.len() - followed - kept_text));
    if kept_text > 0 {
        data.insert("text_kept".into(), Value::from(kept_text));
    }
    data.insert(
        "copies".into(),
        Value::from(copies.iter().map(|c| c.to_json(brief)).collect::<Vec<_>>()),
    );
    if !kept.is_empty() {
        data.insert("kept_boxes".into(), Value::from(kept));
    }
    if let Some(found) = found {
        let by_record = if found.by_record {
            ", or the record a copy keeps of its sample"
        } else {
            ""
        };
        data.insert(
            "found_by".into(),
            Value::from(format!(
                "same layout, at least half of the sample's shapes by id and name{by_record}"
            )),
        );
        if !found.near.is_empty() {
            data.insert("near".into(), near_all(found));
        }
    }
    Value::Object(data)
}

/// Following as one edit: the sample (slide `sample` of the deck run on, or of `other`), the
/// copies by id, the removal rule; the copies' reports kept for the reply.
pub(super) struct Follow<'a> {
    /// What an icon that takes a look here is drawn with.
    pub pictures: PictureInputs<'a>,
    pub sample: u32,
    pub other: Option<&'a Deck>,
    /// The slide of the sample's deck the copies were made from, where the call names it.
    pub was: Option<u32>,
    pub copies: Vec<u32>,
    pub remove: FollowSampleRemove,
    pub measuring: Measuring<'a>,
    pub reports: Mutex<Vec<CopyFollow>>,
    /// The sample's shapes whose look every copy takes, by `cNvPr@id`.
    pub take: BTreeSet<String>,
    /// The numbers kept, as the reply lists them.
    pub kept: Mutex<Vec<Value>>,
    /// What is said of the slide the copies were made from.
    pub hints: Mutex<Hints>,
}

impl Follow<'_> {
    /// The copies' reports, as the last run left them.
    pub(super) fn reports(&self) -> Vec<CopyFollow> {
        self.reports.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The numbers the copies kept, as the last run left them ([`super::kept`]).
    pub(super) fn kept(&self) -> Vec<Value> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// What the last run found of the slide the copies were made from.
    pub(super) fn hints(&self) -> Hints {
        self.hints.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The sample's shapes of the text formats `reports` kept by their addresses in `root`.
    fn address_texts(&self, reports: &mut [CopyFollow], root: &Element) {
        let locals = unique_locals(root);
        for kept in reports.iter_mut().flat_map(|r| &mut r.colours.texts) {
            let local = locals.get(&kept.sample).unwrap_or(&kept.sample);
            kept.sample = format!("{}.{local}", self.sample);
        }
    }

    /// The numbers `reports` kept, the sample `root`'s shapes named; the texts they kept
    /// addressed there.
    fn listed(&self, reports: &mut [CopyFollow], own: &Own, root: &Element) -> Vec<Value> {
        self.address_texts(reports, root);
        let locals = unique_locals(root);
        let index = ShapeIndex::of_part(root);
        let shape = |id: &str| {
            let local = locals.get(id).map_or(id, String::as_str);
            let held = index.find(local).and_then(|s| shape_at(root, &s.path)).and_then(cnv_pr);
            let name = held.and_then(|p| attr(p, "name")).map(str::to_owned);
            (format!("{}.{local}", self.sample), name)
        };
        let copies = reports
            .iter()
            .map(|r| -> (&str, &[KeptBox]) { (&r.slide, &r.colours.boxes) });
        kept_boxes(copies, own, &shape)
    }
}

/// A slide's top shapes, each with its element.
type Shapes = Vec<(SlideShape, Element)>;
/// A copy: its slide, its shapes and their identities.
type Followed = (SlideEntry, Shapes, HashSet<Telling>);

/// What a sample of another deck is in the looks of the copies' deck.
#[derive(Default)]
struct Brought {
    /// The sample's deck with its shapes in them; `None` where that changes none.
    here: Option<Deck>,
    /// The looks that changed one.
    dressed: Vec<String>,
    /// Both decks' looks, for the icons the copies get.
    arrival: Option<Arrival>,
}

impl DeckEdit for Follow<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
        let deck = working.deck().clone();
        let Brought { here, dressed, arrival } = self.dressed(working)?;
        let sample_deck = here.as_ref().or(self.other).unwrap_or(&deck);
        // the sample and the copies found again by id on the version this prepare runs on,
        // before any id is drawn: one another writer took out is refused with nothing drawn
        let sample = slide_again(sample_deck, self.sample, "sample")?;
        let sample_shapes = top_elements(sample_deck, working.office(), &sample.part)?;
        let layouts = SameLayout::new(sample_deck, sample, self.other.is_none(), &deck);
        let copies = self.copies_in(working, &deck)?;
        let before: Vec<_> = copies
            .iter()
            .map(|(entry, _, _)| slide_problems(&deck, entry, self.measuring))
            .collect();
        let memory = Memory::read(
            working,
            (sample_deck, sample, self.other.is_some()),
            self.was,
            &self.copies,
            self.take.clone(),
        )?;
        let styles = self.styles(working, &sample_shapes)?;
        let mut reports = Vec::new();
        for (index, (entry, shapes, _)) in copies.iter().enumerate() {
            let others: Vec<&HashSet<Telling>> = copies
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != index)
                .map(|(_, (_, _, loose))| loose)
                .collect();
            let package = working.package_now()?;
            let sides = Sides::new(
                (sample_deck.package(), &sample.part, self.other.is_none()),
                package,
                &entry.part,
                styles.as_ref(),
            )
            .map_err(|e| internal(&e))?;
            let locals = unique_locals(&working.tree(&entry.part)?.root().clone());
            let copy = Copy {
                id: entry.id,
                sample: self.sample,
                sample_shapes: &sample_shapes,
                shapes,
                others: &others,
                followed: copies.len(),
                remove: self.remove,
                same_layout: layouts.of(entry),
                known: memory.known(entry.id),
                dressed: &dressed,
            };
            let address = |e: &Element| copy.member_address(&locals, e);
            let (mut report, plan) = copy.follow(&sides, &address).map_err(|e| self.refused(&e))?;
            let (package, read) = sides.into_package();
            for read in &read {
                working.depends_on(read);
            }
            working.adopt(&package)?;
            let added = apply(working, entry, plan)?;
            report.added = added.said;
            report.colours.pairs.extend(added.pairs);
            if let Some(arrival) = &arrival {
                arrival.icons(working, &entry.part, (self.pictures, true), &mut report.dressed)?;
            }
            report.alone = report.colours.taken > 0 && memory.is_alone(entry.id);
            if report.is_changed() || report.is_keeping() {
                memory.write(working, entry, &report.colours.pairs)?;
            }
            reports.push(report);
        }
        let now = working.deck_now()?;
        for (report, ((entry, _, _), old)) in reports.iter_mut().zip(copies.iter().zip(&before)) {
            let entry = now.slide(entry.id).unwrap_or(entry);
            report.overflows = new_problems(old, &slide_problems(&now, entry, self.measuring));
        }
        let tree = sample_deck.package().tree(&sample.part).map_err(|e| internal(&e))?;
        let listed = tree.map(|t| self.listed(&mut reports, memory.own(), t.root()));
        *self.kept.lock().unwrap_or_else(PoisonError::into_inner) = listed.unwrap_or_default();
        *self.hints.lock().unwrap_or_else(PoisonError::into_inner) = memory.hints;
        *self.reports.lock().unwrap_or_else(PoisonError::into_inner) = reports;
        Ok(Value::Null)
    }
}

impl Follow<'_> {
    /// The copies in `deck`, each with its shapes and their identities, loosely.
    fn copies_in(&self, working: &Working, deck: &Deck) -> Result<Vec<Followed>, ToolError> {
        let mut copies = Vec::new();
        for id in &self.copies {
            let entry = slide_again(deck, *id, "copies")?.clone();
            let shapes = top_elements(deck, working.office(), &entry.part)?;
            let loose = identities(&shapes.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>(), true);
            copies.push((entry, shapes, loose));
        }
        Ok(copies)
    }

    /// The sample's deck with the sample's shapes in the looks they have in the copies' deck, and those
    /// looks; nothing where the sample is in that deck, or has none.
    fn dressed(&self, working: &mut Working) -> Result<Brought, ToolError> {
        let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
        let Some(other) = self.other else {
            return Ok(Brought::default());
        };
        let sample = slide_again(other, self.sample, "sample")?;
        let tree = other.package().tree(&sample.part).map_err(|e| internal(&e))?;
        let Some(tree) = tree.filter(|tree| has_looks(tree.root())) else {
            return Ok(Brought::default());
        };
        let deck = working.deck().clone();
        // (one dressed sample for all: where the copies have different masters, a piece that goes back to
        // the template's default has that of the first copy's theme)
        let copy = self.copies.first().and_then(|id| deck.slide(*id));
        let here = copy.and_then(|copy| deck.theme_of(copy.master.as_deref()?));
        let from = sample.master.as_deref().and_then(|master| other.theme_of(master));
        let arrival = Arrival::new(working, here, (other, from), Look::Target)?;
        let mut dressed = Vec::new();
        let seen = SeenIds::opened(other.package().clone());
        let mut there = Working::new(other.clone(), seen, Arc::clone(working.office()));
        if let Some(root) = arrival.dressed(tree.root(), &mut dressed) {
            there.put(&sample.part, tree.with_root(Arc::new(root)));
        }
        // (its icons as large as they are here: what of them a copy has is the same)
        arrival.icons(&mut there, &sample.part, (self.pictures, false), &mut dressed)?;
        Ok(Brought {
            here: Some(there.deck_now()?),
            dressed,
            arrival: Some(arrival),
        })
    }

    /// Which style a table of the sample's has in the copies' deck; `None` where the sample is in
    /// that deck, or has no table.
    fn styles(&self, working: &mut Working, sample: &Shapes) -> Result<Option<RefCell<StyleImport<'_>>>, ToolError> {
        let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
        let Some(other) = self.other.filter(|_| sample.iter().any(|(_, e)| holds_table(e))) else {
            return Ok(None);
        };
        let deck = working.deck().clone();
        if let Some(part) = deck.table_styles_part().map_err(|e| internal(&e))? {
            working.depends_on(&part);
        }
        let styles = StyleImport::new(&deck, other, Look::Target).map_err(|e| internal(&e))?;
        Ok(Some(RefCell::new(styles)))
    }

    /// A follow refused where a piece of the sample cannot be brought to a copy (0.1's
    /// `ArgumentError`), the copies listed.
    fn refused(&self, why: &Unbrought) -> ToolError {
        let copies = self.copies.iter().map(|id| format!("s:{id}"));
        let way_out = WayOut::names(copies).unwrap_or_else(|| WayOut::one(Value::from(format!("s:{}", self.sample))));
        ToolError::refusal(Refusal::InvalidArguments, why.0.clone(), way_out).at("copies")
    }
}

/// Each `cNvPr@id` of a part's shapes that only one shape has, with that shape's local id.
fn unique_locals(root: &Element) -> HashMap<String, String> {
    let index = ShapeIndex::of_part(root);
    let mut count: HashMap<&str, usize> = HashMap::new();
    for shape in index.shapes() {
        if let Some(id) = shape.cnv_id.as_deref() {
            *count.entry(id).or_default() += 1;
        }
    }
    index
        .shapes()
        .iter()
        .filter_map(|s| {
            let id = s.cnv_id.as_deref()?;
            (count.get(id) == Some(&1)).then(|| (id.to_owned(), s.local.clone()))
        })
        .collect()
}

/// The names of the members of the group `element`, and of theirs, by `address`.
fn member_names(element: &Element, address: &dyn Fn(&Element) -> String, names: &mut HashMap<String, Option<String>>) {
    for member in element.child_elements().filter(|c| MEMBERS.contains(&local(c))) {
        let name = cnv_pr(member).and_then(|p| attr(p, "name")).map(str::to_owned);
        names.insert(address(member), name);
        member_names(member, address, names);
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
    /// Whether it is on the sample's layout.
    same_layout: bool,
    /// What its record says of the sample's colours.
    known: Known<'a>,
    /// The looks the sample's shapes took here.
    dressed: &'a [String],
}

/// What a group of the matching holds: the sample's shape and the copy's (their places).
type Matched = (Option<usize>, Option<usize>);

impl Copy<'_> {
    /// What following does to the copy: its report, and its slide part's plan.
    fn follow(&self, sides: &Sides<'_>, address: &dyn Fn(&Element) -> String) -> Result<(CopyFollow, Plan), Unbrought> {
        let theirs: Vec<SlideShape> = self.sample_shapes.iter().map(|(s, _)| s.clone()).collect();
        let mine: Vec<SlideShape> = self.shapes.iter().map(|(s, _)| s.clone()).collect();
        let groups: Vec<Matched> = match_shapes(&[(0, theirs.as_slice()), (self.id, mine.as_slice())])
            .iter()
            .map(|g| (g.on(&0), g.on(&self.id)))
            .collect();
        let mut report = CopyFollow {
            slide: format!("s:{}", self.id),
            ..CopyFollow::default()
        };
        // the matched pairs, in the matching's order: (sample place, copy place)
        let matched: Vec<(usize, usize)> = groups.iter().filter_map(|(t, m)| Some(((*t)?, (*m)?))).collect();
        let moving: BTreeSet<usize> = moved(&matched)
            .into_iter()
            .filter_map(|i| matched.get(i).map(|(_, m)| *m))
            .collect();
        let mut plan = Plan::default();
        let mut adds = Vec::new();
        for group in &groups {
            let sample = group.0.and_then(|t| Some((t, self.sample_shapes.get(t)?)));
            let copy = group.1.and_then(|m| Some((m, self.shapes.get(m)?)));
            match (sample, copy) {
                (Some((_, sample)), Some((m, copy))) => {
                    let moves = moving.contains(&m);
                    if let Some(edit) = self.pair(sides, address, (sample, copy, moves), &mut report)? {
                        plan.edits.push(edit);
                    }
                }
                (Some((t, (shape, _))), None) => {
                    if self.taken_off(shape, &mut report) {
                        adds.push(t);
                    }
                }
                (None, Some((_, (shape, _)))) => {
                    if self.own(shape, &mut report) {
                        report
                            .removed
                            .push(json!({"shape": self.address(self.id, shape), "name": shape.name}));
                        plan.removes.extend(shape.local.clone());
                    }
                }
                (None, None) => {}
            }
        }
        if !moving.is_empty() {
            let mut wanted = matched.clone();
            wanted.sort_by_key(|(t, _)| *t);
            plan.restack = Some(
                wanted
                    .iter()
                    .filter_map(|(_, m)| self.shapes.get(*m)?.0.local.clone())
                    .collect(),
            );
        }
        for t in adds {
            let add = self.add(sides, t, &mut report.restyled)?;
            report.dressed.extend(taken(None, &add.element, self.dressed));
            plan.adds.push(add);
        }
        let mut names = HashMap::new();
        for (shape, element) in self.shapes {
            names.insert(self.address(self.id, shape), shape.name.clone());
            member_names(element, address, &mut names);
        }
        report.say_colours(&names);
        Ok((report, plan))
    }

    /// The copy's shape made to follow the sample's (`moves`: a restack moves it): reported,
    /// and the shape as it leaves it where that differs.
    fn pair(
        &self,
        sides: &Sides<'_>,
        address: &dyn Fn(&Element) -> String,
        ((sample_shape, sample), (shape, element), moves): (&(SlideShape, Element), &(SlideShape, Element), bool),
        report: &mut CopyFollow,
    ) -> Result<Option<(String, Element)>, Unbrought> {
        let (here, name) = (self.address(self.id, shape), shape.name.clone());
        let mut pair = Pair::new(sides, address, self.known, here.clone());
        let mut owned = Owned::open(element);
        follow_pair(&mut pair, sample, sample_shape, &mut owned, shape)?;
        if moves {
            pair.changed("order");
        }
        report.colours.add(std::mem::take(&mut pair.colours));
        for (whom, kind, why) in &pair.not_followed {
            let (at, called) = whom.clone().unwrap_or_else(|| (here.clone(), name.clone()));
            report
                .not_followed
                .push(json!({"shape": at, "name": called, "kind": kind, "why": why}));
        }
        if pair.what.is_empty() {
            for (kind, note) in &pair.notes {
                if let Some(kind) = kind {
                    report
                        .not_followed
                        .push(json!({"shape": here, "name": name, "kind": kind, "why": note}));
                }
            }
        } else {
            let mut changed = Map::new();
            changed.insert("shape".into(), Value::from(here.clone()));
            changed.insert("name".into(), Value::from(name.clone()));
            changed.insert("what".into(), Value::from(pair.what.clone()));
            if !pair.notes.is_empty() {
                let notes: Vec<&str> = pair.notes.iter().map(|(_, n)| n.as_str()).collect();
                changed.insert("note".into(), Value::from(notes.join("; ")));
            }
            report.changed.push(Value::Object(changed));
        }
        let new = owned.close();
        if !self.dressed.is_empty() {
            report.dressed.extend(taken(Some(element), &new, self.dressed));
        }
        if let (Some(styles), Some(before), Some(after)) = (sides.styles, table_of(element), table_of(&new)) {
            let id = style_id(after);
            if let Some(id) = id.filter(|id| style_id(before).as_ref() != Some(id)) {
                report.restyled.push(styles.borrow().told(after, &id));
            }
        }
        Ok(shape
            .local
            .clone()
            .filter(|_| new != *element)
            .map(|local| (local, new)))
    }

    /// A sample's shape the copy lacks: taken off this copy where other copies have it
    /// (reported), else one to add (`true`).
    fn taken_off(&self, shape: &SlideShape, report: &mut CopyFollow) -> bool {
        let keys = telling(shape, true);
        if keys.is_empty() || !self.others.iter().any(|ids| keys.iter().any(|k| ids.contains(k))) {
            return true;
        }
        report.not_followed.push(json!({
            "shape": self.address(self.sample, shape), "name": shape.name, "kind": CHANGED_BY_COPY,
            "why": "the sample's shape is on other copies but not this one: taken off here, so not put back"}));
        false
    }

    /// A copy's shape the sample lacks: its own, kept (reported), unless `remove` takes it
    /// off (`true`).
    fn own(&self, shape: &SlideShape, report: &mut CopyFollow) -> bool {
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
            return true;
        }
        let why = if auto {
            "the sample has none: the copy's own, kept (remove: \"all\" deletes it)"
        } else {
            "the sample has none: the copy's own, kept"
        };
        report.not_followed.push(json!({
            "shape": self.address(self.id, shape), "name": shape.name, "kind": OWN, "why": why}));
        false
    }

    /// The sample's shape at `t` to add: brought, with the names of the shapes below it, a
    /// placeholder made a plain shape where the copy is on another layout; a table of another deck's
    /// in its style here, added to `restyled`.
    fn add(&self, sides: &Sides<'_>, t: usize, restyled: &mut Vec<Restyled>) -> Result<Add, Unbrought> {
        let (shape, element) = self
            .sample_shapes
            .get(t)
            .ok_or_else(|| Unbrought(format!("no sample shape {t}")))?;
        let element = sides.bring(element)?;
        let styled = sides.styles.and_then(|s| s.borrow_mut().restyled(&element, restyled));
        Ok(Add {
            element: styled.unwrap_or(element),
            from: self.address(self.sample, shape),
            below: self.sample_shapes.iter().take(t).map(|(s, _)| s.name.clone()).collect(),
            loose: (shape.placeholder.is_some() && !self.same_layout).then_some(shape.bounds),
        })
    }

    /// A shape's address on the slide `slide`: `257.4`.
    fn address(&self, slide: u32, shape: &SlideShape) -> String {
        format!("{slide}.{}", shape.local.as_deref().unwrap_or_default())
    }

    /// A group member's address on the copy: its local id where its `cNvPr@id` is the only
    /// one (`locals`), else that id.
    fn member_address(&self, locals: &HashMap<String, String>, member: &Element) -> String {
        let id = cnv_pr(member).and_then(|p| attr(p, "id")).unwrap_or_default();
        format!("{}.{}", self.id, locals.get(id).map_or(id, String::as_str))
    }
}
