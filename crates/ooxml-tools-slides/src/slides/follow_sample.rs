//! Owns: `ppt_follow_sample` at the tool boundary, as pptx-agent 0.1.27's: the sample slide
//! in every form the other slide tools take (`s:300`, `300`, a position `#3` or `3`, a
//! shape's address `300.4`: its slide, with a warning), in this deck or `sample_doc`'s; the
//! copies named (positions, ids, refs; the sample skipped with a warning, `[]` read as every
//! copy) or found ([`find`]: `ooxml_slides::copies_of`); each refusal with the slides the
//! caller may mean ([`candidates`]); the reply's budget ([`reply`]) and its fit report
//! ([`fit_report`]).
//!
//! Following itself is [`engine`]'s: a preview runs it on the deck and keeps only the ids it
//! drew (`DeckEditor::preview`), a write commits it as one step.
//!
//! Must not: match shapes (`ooxml_slides::matching`) or change the deck but through the edit.

mod apply;
mod boxes;
mod bring;
mod canon;
mod colours;
mod drawn;
pub mod engine;
pub mod fit_report;
mod formats;
mod kept;
mod memory;
mod own_numbers;
mod pair;
mod put_in;
pub mod reply;
mod restack;
mod revision;
mod table;
mod text;
mod whose;

use crate::args::{FollowSample, FollowSampleRemove, FollowSampleReport};
use crate::call::DeckCall;
use crate::like_shapes::top_shapes;
use crate::place::slide_at;
use crate::read::read_slides::number;
use crate::text::{resolve_at, shape_options};
use apply::shape_ids;
use engine::{following_json, CopyFollow, Follow};
use memory::Hints;
use ooxml_fonts::OfficeTables;
use ooxml_slides::copies_of::{find_copies, still_there, Candidate, Found, Left, NearWhy, NothingTells};
use ooxml_slides::sample_colours::{records, Record, Sample as Named};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_tools::Done;
use ooxml_tools::{IntOrStr, Refusal, ToolError, ToolResult, WayOut};
use revision::Revision;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use whose::Why;

/// `ppt_follow_sample`.
#[must_use]
pub fn follow_sample(args: &FollowSample, call: &DeckCall<'_>) -> ToolResult {
    match settled(args, call).and_then(|settled| followed(args, call, settled)) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

/// What the call settled on: the sample, the copies by id, those found (where none were
/// named), the warnings so far.
struct Settled<'d> {
    sample: Sample<'d>,
    copies: Vec<u32>,
    found: Option<Found>,
    warnings: Vec<String>,
    /// The ids of the sample's shapes whose look every copy takes.
    take: BTreeSet<String>,
    /// The slide of the sample's deck the copies were made from, by id, where named.
    was: Option<u32>,
}

/// The copies made to follow the sample (or, previewing, a draft of the deck), and the reply.
fn followed(args: &FollowSample, call: &DeckCall<'_>, settled: Settled<'_>) -> Result<Done, ToolError> {
    let preview = args.preview.unwrap_or(false);
    let edit = Follow {
        pictures: call.pictures,
        sample: settled.sample.entry.id,
        other: (!settled.sample.here).then_some(settled.sample.deck),
        copies: settled.copies,
        remove: args.remove.unwrap_or(FollowSampleRemove::Auto),
        measuring: call.measuring(),
        reports: Mutex::new(Vec::new()),
        take: settled.take,
        kept: Mutex::new(Vec::new()),
        was: settled.was,
        hints: Mutex::default(),
    };
    if preview {
        call.editor()?.preview(&edit)?;
    } else {
        call.editor()?.run(&edit)?;
    }
    let copies = edit.reports();
    let mut sample = settled.sample.address();
    if !settled.sample.here {
        sample.push_str(" of the sample deck");
    }
    let found = settled.found.as_ref();
    let kept = edit.kept();
    let full = following_json(&sample, &copies, &kept, preview, found, false);
    let brief = following_json(&sample, &copies, &kept, preview, found, true);
    let actionable = args.report == Some(FollowSampleReport::Actionable);
    let made = reply::reply(
        full,
        brief,
        reply::budget(call.limits.result_chars),
        actionable,
        preview,
    );
    let unrecorded = copies.iter().filter(|c| c.is_unrecorded()).count();
    let mut summary = made.summary;
    let hints = edit.hints();
    if unrecorded > 0 {
        summary.push_str(&format!(
            "; {unrecorded} with no record of the sample's sizes and places: their own kept, so a shape the \
             sample moved is not followed there without take (kept_boxes)"
        ));
        if settled.was.is_none() {
            summary.push_str(&was_hint(&hints));
        }
    }
    let mut done = Done::new(summary);
    if !preview {
        done.changed = copies
            .iter()
            .filter(|c| c.is_changed())
            .map(|c| c.slide.clone())
            .collect();
    }
    done.data = Some(made.data.into());
    done.warnings = settled.warnings;
    done.warnings.extend(made.notes);
    done.warnings.extend(colour_notes(&copies));
    done.warnings.extend(text_note(&copies));
    done.warnings.extend(version_notes(&hints));
    done.warnings.extend(lost_note(&copies));
    Ok(done)
}

/// The way out of copies nothing is recorded for: the slide their records name, if any.
fn was_hint(hints: &Hints) -> String {
    let named: Vec<String> = hints.recorded.iter().take(3).map(|id| format!("s:{id}")).collect();
    let records = if named.is_empty() {
        String::new()
    } else {
        format!(" (their records name {})", named.join(", "))
    };
    format!("; if the sample is a revision of the slide they were made from, name that as was{records}")
}

/// The copies that still look as another version of the sample did, and the way out.
fn version_notes(hints: &Hints) -> Vec<String> {
    let note = |(version, copies): (&u32, &Vec<u32>)| {
        let mut named: Vec<String> = copies.iter().take(3).map(|id| format!("s:{id}")).collect();
        if copies.len() > named.len() {
            named.push(format!("{} more", copies.len() - named.len()));
        }
        format!(
            "{} still look{} as s:{version} did where the sample does not, kept as their own: if that is another \
             version of the sample, was: \"s:{version}\" makes them follow there",
            named.join(", "),
            if copies.len() == 1 { "s" } else { "" }
        )
    };
    hints.left.iter().map(note).collect()
}

/// The copies that lost a look of their own to `take`.
fn lost_note(copies: &[CopyFollow]) -> Option<String> {
    let lost = copies.iter().filter(|c| c.colours.lost);
    let lost: Vec<&str> = lost.map(|c| c.slide.as_str()).collect();
    (!lost.is_empty()).then(|| {
        format!(
            "take: {} cop{} lost a size, place, colour or text format of their own there: {}",
            lost.len(),
            if lost.len() == 1 { "y" } else { "ies" },
            lost.join(", ")
        )
    })
}

/// The formats of texts kept unlike the sample's, and the way out: said once for the call.
fn text_note(copies: &[CopyFollow]) -> Option<String> {
    let kept: BTreeSet<&str> = copies
        .iter()
        .flat_map(|c| &c.colours.texts)
        .map(|k| k.sample.as_str())
        .collect();
    let mut named: Vec<String> = kept.iter().take(3).map(|a| format!("\"{a}\"")).collect();
    if kept.len() > named.len() {
        named.push(format!("and {} more", kept.len() - named.len()));
    }
    (!kept.is_empty()).then(|| {
        format!(
            "text formats unlike the sample's were kept (not_followed, kind text), and count as the copy's own from \
             now on: take: [{}] gives every copy the sample's there, ppt_format_text sets one",
            named.join(", ")
        )
    })
}

/// What the colours kept, or taken by the only copy, ask of the agent: each said once for the
/// call, whatever the number of copies.
fn colour_notes(copies: &[CopyFollow]) -> Vec<String> {
    let mut notes = Vec::new();
    let fix = "style_by_value sets the colours of values (with the new scale, where that changed), ppt_set_shape, \
               ppt_format_text and ppt_edit_table others";
    if copies.iter().any(|c| c.kept(Why::Own)) {
        notes.push(format!(
            "colours the sample changed were kept where copies have their own (not_followed, kind colours): {fix}"
        ));
    }
    if copies.iter().any(|c| c.kept(Why::Unknown)) {
        notes.push(format!(
            "colours unlike the sample's were kept where nothing records what the sample had when the copy was made \
             (not_followed, kind colours); the next follow compares with the sample as it is now: {fix}"
        ));
    }
    let alone: Vec<&str> = copies.iter().filter(|c| c.alone).map(|c| c.slide.as_str()).collect();
    if !alone.is_empty() {
        notes.push(format!(
            "{} took colours the sample changed, with no other copy to tell a value's colour from the design's: \
             check values on a scale",
            alone.join(", ")
        ));
    }
    notes
}

/// The sample and the copies the call means, refused as 0.1 refuses them.
fn settled<'d>(args: &FollowSample, call: &DeckCall<'d>) -> Result<Settled<'d>, ToolError> {
    let mut warnings = Vec::new();
    let named = args.sample_doc.as_deref().filter(|d| !d.is_empty() && *d != call.doc);
    let sample_deck = match named {
        None => call.deck,
        Some(other) => call.others.get(other).ok_or_else(|| {
            let way_out = WayOut::names([call.doc]).unwrap_or_else(|| WayOut::one(Value::from(call.doc)));
            ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{other} is not an open deck"),
                way_out,
            )
            .at("sample_doc")
        })?,
    };
    let sample = Sample {
        deck: sample_deck,
        entry: slide_of(sample_deck, &args.sample, "sample", &mut warnings)?,
        here: named.is_none(),
        office: call.office,
    };
    let was = match &args.was {
        None => None,
        Some(IntOrStr::Str(text)) if text.trim().is_empty() => None,
        Some(address) => Some(slide_of(sample_deck, address, "was", &mut warnings)?),
    };
    let take = taken(&sample, args.take.as_deref().unwrap_or_default())?;
    let named = copies(call.deck, args.copies.as_deref(), &sample, &mut warnings)?;
    let (copies, found) = match named {
        Some(named) => (named.iter().map(|entry| entry.id).collect(), None),
        None => {
            let mut found = find_of(&sample, was, call.deck)
                .map_err(|_| refused(Refusal::NotFound, nothing_tells(&sample), call.deck, &sample))?;
            if found.copies.is_empty() {
                return Err(refused(Refusal::NotFound, no_copy(&sample, &found), call.deck, &sample));
            }
            leave_versions(&mut found, call.deck, (&sample, was), &mut warnings)?;
            (found.copies.iter().map(|c| c.slide).collect(), Some(found))
        }
    };
    Ok(Settled {
        sample,
        copies,
        found,
        warnings,
        take,
        was: was.map(|entry| entry.id),
    })
}

/// The slides of `deck` `found` that are other versions of the sample -- those it, `was` or
/// the last sample of a copy came from -- left as they are, and said: an old version is kept
/// beside the new one, never overwritten unasked.
///
/// # Errors
/// `not_found` at `copies` where nothing else was found.
fn leave_versions(
    found: &mut Found,
    deck: &Deck,
    (sample, was): (&Sample<'_>, Option<&SlideEntry>),
    warnings: &mut Vec<String>,
) -> Result<(), ToolError> {
    let Some(revision) = Revision::read(sample.deck, sample.entry, was, !sample.here) else {
        return Ok(());
    };
    let entries: Vec<&SlideEntry> = found.copies.iter().filter_map(|c| deck.slide(c.slide)).collect();
    let bases: Vec<Record> = entries
        .iter()
        .filter_map(|e| revision.base(&records(deck, e).0))
        .collect();
    let versions = revision.versions(&bases);
    let is_version = |entry: &&&SlideEntry| {
        let tree = deck.package().tree(&entry.part).ok().flatten();
        tree.is_some_and(|t| Named::of(entry.id, t.root(), false).is_among(&versions))
    };
    let left: Vec<u32> = entries.iter().filter(is_version).map(|e| e.id).collect();
    if left.is_empty() {
        return Ok(());
    }
    found.copies.retain(|c| !left.contains(&c.slide));
    let named: Vec<String> = left.iter().map(|id| format!("s:{id}")).collect();
    let said = format!(
        "{} left as {}: another version of the sample, not a copy; named in copies it follows",
        named.join(", "),
        if left.len() == 1 { "it is" } else { "they are" }
    );
    if found.copies.is_empty() {
        let way_out = WayOut::names(named).unwrap_or_else(|| WayOut::one(Value::from("ppt_read_slides")));
        return Err(ToolError::refusal(Refusal::NotFound, format!("no copy found: {said}"), way_out).at("copies"));
    }
    warnings.push(said);
    Ok(())
}

/// The `cNvPr@id`s of the sample's shapes `take` names, a group's members with it.
///
/// # Errors
/// At `take[i]`, an address that names no shape (`not_found`), or one of another slide
/// (`invalid_arguments`, the sample's shapes listed).
fn taken(sample: &Sample<'_>, take: &[String]) -> Result<BTreeSet<String>, ToolError> {
    let mut out = BTreeSet::new();
    for (index, address) in take.iter().enumerate().filter(|(_, a)| !a.is_empty()) {
        let at = format!("take[{index}]");
        let found = resolve_at(sample.deck, address, &at)?;
        if found.part != sample.entry.part {
            let options = shape_options(sample.deck, &sample.entry.part, &sample.entry.id.to_string());
            let way_out = WayOut::names(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
            let message = format!(
                "{address} is not on the sample {}: take names its shapes",
                sample.address()
            );
            return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(at));
        }
        if let Some(shape) = found.element(sample.deck) {
            let mut ids = Vec::new();
            shape_ids(&shape, &mut ids);
            out.extend(ids);
        }
    }
    Ok(out)
}

/// The sample slide, its deck, and whether that is the copies' deck.
pub struct Sample<'d> {
    /// The sample's deck.
    pub deck: &'d Deck,
    /// The sample.
    pub entry: &'d SlideEntry,
    /// Whether the sample is in the copies' deck.
    pub here: bool,
    /// The Office tables the decks' shapes are resolved with (the font bundle's).
    pub office: &'d Arc<OfficeTables>,
}

impl Sample<'_> {
    /// Its address: `s:300`.
    #[must_use]
    pub fn address(&self) -> String {
        format!("s:{}", self.entry.id)
    }

    /// Whether `entry` of the copies' deck is the sample.
    fn is(&self, entry: &SlideEntry) -> bool {
        self.here && entry.id == self.entry.id
    }
}

/// The slide `address` names as another slide tool takes it (0.1's `_slide_of`): a
/// position (an integer, or `#3`), a shape's address on it (`300.4`, with a warning), else
/// `s:300` or `300`.
///
/// # Errors
/// `not_found` with the slides, at `field`.
fn slide_of<'d>(
    deck: &'d Deck,
    address: &IntOrStr<1>,
    field: &str,
    warnings: &mut Vec<String>,
) -> Result<&'d SlideEntry, ToolError> {
    let at = |n: i64| -> Result<&'d SlideEntry, ToolError> {
        let position = number(deck, n, field)?;
        deck.slides()
            .get(position - 1)
            .ok_or_else(|| ToolError::internal("a checked position past the slides", "tools-slides:follow_sample"))
    };
    let text = match address {
        IntOrStr::Int(n) => return at(*n),
        IntOrStr::Str(text) => text.trim(),
    };
    if let Some(digits) = text
        .strip_prefix('#')
        .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
    {
        return at(digits.parse().unwrap_or(i64::MAX));
    }
    let head = text.split('/').next().unwrap_or_default();
    if head.contains('.') {
        let found = slide_at(deck, head.split('.').next().unwrap_or_default(), field)?;
        warnings.push(format!("{field}: {text} is a shape; its slide s:{} is meant", found.id));
        return Ok(found);
    }
    slide_at(deck, text, field)
}

/// The copies named (0.1's `_copies`), the sample and repeats left out; `None` for every
/// slide made from the sample (no copies named, or `[]`).
///
/// # Errors
/// A slide refused as [`slide_of`] refuses it; `invalid_arguments` when only the sample is
/// named.
fn copies<'d>(
    deck: &'d Deck,
    copies: Option<&[IntOrStr<1>]>,
    sample: &Sample<'_>,
    warnings: &mut Vec<String>,
) -> Result<Option<Vec<&'d SlideEntry>>, ToolError> {
    let Some(copies) = copies else { return Ok(None) };
    if copies.is_empty() {
        warnings.push("copies: [] read as every slide made from the sample".to_owned());
        return Ok(None);
    }
    let mut chosen: Vec<&SlideEntry> = Vec::new();
    for (index, item) in copies.iter().enumerate() {
        if matches!(item, IntOrStr::Str(text) if text.is_empty()) {
            continue;
        }
        let field = format!("copies[{index}]");
        let slide = slide_of(deck, item, &field, warnings)?;
        if sample.is(slide) {
            warnings.push(format!("{field}: {} is the sample; skipped", sample.address()));
        } else if chosen.iter().all(|other| other.id != slide.id) {
            chosen.push(slide);
        }
    }
    if chosen.is_empty() {
        let message = format!(
            "no copy named but the sample {}: list its copies, e.g. [\"s:301\", \"s:302\"], or leave copies \
             out to follow every slide made from it",
            sample.address()
        );
        return Err(refused(Refusal::InvalidArguments, message, deck, sample));
    }
    Ok(Some(chosen))
}

/// The slides of `deck` made from the sample (`ooxml_slides::copies_of`): those whose record
/// names it, else those on its layout with its shapes (the same layout, or one of the same name
/// when the sample is in another deck).
///
/// # Errors
/// [`NothingTells`] for a sample of placeholders only; a slide that cannot be read is
/// passed over.
pub fn find(sample: &Sample<'_>, deck: &Deck) -> Result<Found, NothingTells> {
    find_of(sample, None, deck)
}

/// [`find`], by the records of the slides the sample is a version of too: those it came from,
/// and `was`, the one the call names.
fn find_of(sample: &Sample<'_>, was: Option<&SlideEntry>, deck: &Deck) -> Result<Found, NothingTells> {
    let shapes = top_shapes(sample.deck, sample.office, &sample.entry.part).unwrap_or_default();
    let layouts = SameLayout::new(sample.deck, sample.entry, sample.here, deck);
    let revision = Revision::read(sample.deck, sample.entry, was, !sample.here);
    let left = |entry: &SlideEntry, copy: &[_]| -> Option<Left> {
        // (a slide in another deck is known by its creation id: slide 256 is in every deck)
        let record = revision.as_ref()?.base(&records(deck, entry).0)?;
        if !sample.here && record.sample.creation.is_none() {
            return None;
        }
        let pairs = record.shapes().map(|(theirs, mine, _)| (theirs, mine));
        Some(still_there(pairs, &shapes, copy))
    };
    let slides: Vec<(u32, bool, Vec<_>, Option<Left>)> = deck
        .slides()
        .iter()
        .filter(|entry| !sample.is(entry))
        .map(|entry| {
            let copy = top_shapes(deck, sample.office, &entry.part).unwrap_or_default();
            let recorded = left(entry, &copy);
            (entry.id, layouts.of(entry), copy, recorded)
        })
        .collect();
    find_copies(
        &shapes,
        slides.iter().map(|(slide, same_layout, shapes, recorded)| Candidate {
            slide: *slide,
            same_layout: *same_layout,
            shapes,
            recorded: *recorded,
        }),
    )
}

/// Whether a slide of a deck is on the sample's layout (0.1's `_same_layout`): the same one,
/// or one of the same name when the sample is in another deck.
pub(super) struct SameLayout {
    sample: Option<String>,
    here: bool,
    names: HashMap<String, String>,
    deck_names: HashMap<String, String>,
}

impl SameLayout {
    /// For the sample `entry` of `sample_deck` (`here`: the copies' deck) and slides of `deck`.
    pub(super) fn new(sample_deck: &Deck, entry: &SlideEntry, here: bool, deck: &Deck) -> SameLayout {
        SameLayout {
            sample: entry.layout.clone(),
            here,
            names: if here {
                HashMap::new()
            } else {
                layout_names(sample_deck)
            },
            deck_names: if here { HashMap::new() } else { layout_names(deck) },
        }
    }

    /// Whether `entry` is on the sample's layout.
    pub(super) fn of(&self, entry: &SlideEntry) -> bool {
        match (self.sample.as_deref(), entry.layout.as_deref()) {
            (Some(a), Some(b)) if self.here => a == b,
            (Some(a), Some(b)) => self.names.get(a) == self.deck_names.get(b),
            (a, b) => a.is_none() && b.is_none(),
        }
    }
}

/// Each layout's name by its part.
fn layout_names(deck: &Deck) -> HashMap<String, String> {
    deck.layouts()
        .unwrap_or_default()
        .into_iter()
        .map(|layout| (layout.part, layout.name))
        .collect()
}

/// What [`find`] found, as 0.1 lists it: `{sample, copies, near}`, each slide's answering
/// shapes `2 of 3`.
#[must_use]
pub fn found_json(sample: &Sample<'_>, found: &Found) -> Value {
    let copies: Vec<Value> = found
        .copies
        .iter()
        .map(|c| json!({"slide": format!("s:{}", c.slide), "shapes": format!("{} of {}", c.answered, c.of)}))
        .collect();
    let mut data = json!({"sample": sample.address(), "copies": copies});
    if !found.near.is_empty() {
        if let Some(object) = data.as_object_mut() {
            object.insert("near".into(), near_all(found));
        }
    }
    data
}

/// The slides near, each with why it is no copy.
fn near_all(found: &Found) -> Value {
    found.near.iter().map(near_json).collect()
}

fn near_json(near: &ooxml_slides::copies_of::Near) -> Value {
    let why = match near.why {
        NearWhy::OtherLayout => "on another layout".to_owned(),
        NearWhy::FewerThanHalf => "fewer than half of the sample's shapes".to_owned(),
        NearWhy::DefaultNames(count) => {
            format!("{count} shape(s) with the sample's default names and ids, none in its places or sizes")
        }
        NearWhy::LittleLeft => "made from the sample, but fewer than half of the shapes it had are left".to_owned(),
    };
    json!({"slide": format!("s:{}", near.slide.slide), "shapes": format!("{} of {}", near.slide.answered, near.slide.of), "why": why})
}

/// 0.1's words for a sample without a telling shape.
fn nothing_tells(sample: &Sample<'_>) -> String {
    format!(
        "{} holds only placeholders, which every slide of its layout has too: nothing tells its copies from the \
         others; name the copies",
        sample.address()
    )
}

/// 0.1's words when no slide is a copy, with the slides near.
fn no_copy(sample: &Sample<'_>, found: &Found) -> String {
    let near: Vec<String> = found
        .near
        .iter()
        .take(20)
        .map(|n| {
            let entry = near_json(n);
            let text = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
            format!("{} ({}, {})", text("slide"), text("shapes"), text("why"))
        })
        .collect();
    let tail = if near.is_empty() {
        "; name the copies".to_owned()
    } else {
        format!("; near: {} -- name them as copies", near.join(", "))
    };
    format!(
        "no slide is a copy of {}: none is on its layout with at least half of its shapes by id and name{tail}",
        sample.address()
    )
}

/// A refusal at `copies` (or `sample`, for `invalid_arguments` of the sample) offering the
/// slides the caller may mean.
fn refused(code: Refusal, message: String, deck: &Deck, sample: &Sample<'_>) -> ToolError {
    let options: Vec<Value> = candidates(deck, sample).into_iter().map(Value::from).collect();
    let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from("ppt_read_slides")));
    ToolError::refusal(code, message, way_out).at("copies")
}

/// The slides a caller may mean as copies (0.1's `_candidates`): the copies found, those
/// near, then the other slides on a layout of the sample's layout's name; at most 50.
#[must_use]
pub fn candidates(deck: &Deck, sample: &Sample<'_>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(found) = find(sample, deck) {
        out.extend(found.copies.iter().map(|c| format!("s:{}", c.slide)));
        out.extend(found.near.iter().map(|n| format!("s:{}", n.slide.slide)));
    }
    let wanted = sample
        .entry
        .layout
        .as_deref()
        .and_then(|part| layout_names(sample.deck).get(part).cloned());
    let names = layout_names(deck);
    for entry in deck.slides() {
        let address = format!("s:{}", entry.id);
        let name = entry.layout.as_deref().and_then(|part| names.get(part));
        if wanted.is_some() && name == wanted.as_ref() && !out.contains(&address) && !sample.is(entry) {
            out.push(address);
        }
    }
    out.truncate(50);
    out
}

#[cfg(test)]
mod tests;
