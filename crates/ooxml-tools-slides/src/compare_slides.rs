//! Owns: `ppt_compare_slides` on a deck (pptx-agent 0.1.27's `tools/facts.py`): the slides
//! and the reference it is given (a slide of this deck or of another open one: the
//! reference listed among the slides too is skipped with a warning, the reference alone
//! refused), each slide's top-level shapes measured ([`measure`]) and matched
//! (`ooxml_slides::matching`), compared with a 2 pt tolerance (`ooxml_slides::compare`),
//! and the comparison paged by shape: [`COMPARE_PAGE`] a page, a quarter of that where a
//! page would pass the reply's budget; `only` comes with the first page. Differences that are
//! equal on several shapes are one entry, before the others (`ooxml_slides::compare::alike`). A table is
//! compared inside, its rows as PowerPoint draws them (`crate::checks::slide_table_text_heights`).
//! With `texts` it tells which texts copies still have instead ([`texts`]).
//!
//! Must not: change the deck.

mod measure;
mod texts;

use crate::args::{CompareSlides, CompareSlidesReference};
use crate::call::DeckCall;
use crate::check::without;
use crate::checks::{slide_table_text_heights, Measuring};
use crate::like_shapes::each_top_shape;
use crate::place::slide_at;
use crate::read::read_slides::slide_numbers;
use ooxml_base::Cancel;
use ooxml_slides::compare::{compare, Comparison, Group, Reference, Shape, REFERENCE, WITHIN};
use ooxml_slides::matching::{match_shapes, SlideShape};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_tools::paging::page_list;
use ooxml_tools::{python_chars, Done, Refusal, ToolError, WayOut};
use serde_json::{json, Value};

/// Shapes (groups of corresponding shapes that differ), or old texts, in one page of a comparison.
pub(crate) const COMPARE_PAGE: usize = 40;
/// What a page leaves of the reply's budget for the rest of the reply.
const MARGIN: usize = 2000;

/// `ppt_compare_slides` on a deck.
///
/// # Errors
/// `not_found` for a slide the deck does not have; `invalid_arguments` for fewer than two
/// slides (one with a reference), the reference alone, or a reference deck not open.
pub(crate) fn compare_slides(args: &CompareSlides, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    if args.texts == Some(true) {
        return texts::compare_texts(args, call);
    }
    let deck = call.deck;
    let mut chosen = slide_numbers(deck, &args.slides)?;
    let mut warnings = Vec::new();
    let (expected, skipped) = match &args.reference {
        Some(reference) => reference_of(reference, call, &mut chosen, &mut warnings)?,
        None => (None, None),
    };
    if chosen.len() < if expected.is_some() { 1 } else { 2 } {
        let message =
            "compare at least two slides: list the run of like slides, e.g. [\"s:257\", \"s:258\", \"s:259\"]";
        return Err(too_few(deck, message.to_owned()));
    }
    let targets: Vec<&SlideEntry> = chosen.iter().filter_map(|n| deck.slides().get(n - 1)).collect();
    let reference = expected
        .as_ref()
        .map(|(other, entry, prefix)| (*other, *entry, prefix.as_str()));
    let found = comparison(deck, &targets, reference, WITHIN, call.measuring())?.grouped();
    let (differing, alike) = (found.differing, found.alike_count());
    let mut data = found.to_json();
    let Value::Object(map) = &mut data else {
        return Err(ToolError::internal(
            "a comparison that is no object",
            "ppt_compare_slides",
        ));
    };
    if let Some(skipped) = skipped {
        map.insert("skipped".into(), json!([skipped]));
    }
    let all = match map.remove("shapes") {
        Some(Value::Array(all)) => all,
        _ => Vec::new(),
    };
    let (shapes, total, next) = page(&all, args, call, Value::clone)?;
    let few = map.get("only").and_then(Value::as_array).map_or(0, Vec::len);
    if !is_first_page(args) {
        map.remove("only");
    }
    let near = near_misses(&shapes);
    let matched = map.get("matched").and_then(Value::as_u64).unwrap_or_default();
    let against = map
        .get("reference")
        .and_then(Value::as_str)
        .map_or_else(String::new, |r| format!(" against {r}"));
    let count = format!("{} slide{}", targets.len(), if targets.len() == 1 { "" } else { "s" });
    let tail = if expected.is_some() {
        format!("{few} not on the reference")
    } else {
        format!("{few} on few slides")
    };
    let told = match alike {
        0 => String::new(),
        1 => "; the first entry is equal differences of several shapes".to_owned(),
        n => format!("; the first {n} entries are equal differences of several shapes"),
    };
    let summary = format!(
        "Compared {count}{against}: {matched} shape(s) matched, {differing} differ or are missing somewhere ({near} \
         near-miss propert{} on this page), {tail}{told}",
        if near == 1 { "y" } else { "ies" }
    );
    map.insert("shapes".into(), Value::from(shapes));
    let mut done = Done::new(summary);
    done.data = Some(data.into());
    done.total = u64::try_from(total).ok();
    done.next_cursor = next;
    done.warnings = warnings;
    Ok(done)
}

/// The page of `all` the call asks for, its length and the next page's cursor: [`COMPARE_PAGE`] of
/// them, a quarter of that where they, each written as `entry` gives it, would pass the reply's budget.
///
/// # Errors
/// As [`page_list`].
fn page<T: Clone>(
    all: &[T],
    args: &CompareSlides,
    call: &DeckCall<'_>,
    entry: impl Fn(&T) -> Value,
) -> Result<(Vec<T>, usize, Option<String>), ToolError> {
    let first = without(call, "cursor");
    let cursor = args.cursor.as_deref().filter(|c| !c.is_empty());
    let paged = page_list(all, cursor, COMPARE_PAGE, first.clone())?;
    if python_chars(&paged.0.iter().map(entry).collect()) > call.limits.result_chars.saturating_sub(MARGIN) {
        return page_list(all, cursor, COMPARE_PAGE / 4, first);
    }
    Ok(paged)
}

/// Whether the call asks for the first page.
fn is_first_page(args: &CompareSlides) -> bool {
    args.cursor.as_deref().is_none_or(str::is_empty)
}

/// How many properties of the shapes listed are near-misses: an entry of equal differences
/// counts each of its shapes, those in `more` too.
fn near_misses(shapes: &[Value]) -> usize {
    let of = |entry: &Value| {
        let differ = entry.get("differ").and_then(Value::as_array);
        let near = differ.into_iter().flatten().filter(|d| d.get("near").is_some()).count();
        let listed = entry.get("shapes").and_then(Value::as_array).map_or(1, Vec::len);
        let more = entry.get("more").and_then(Value::as_u64).unwrap_or_default();
        near * (listed + usize::try_from(more).unwrap_or_default())
    };
    shapes.iter().map(of).sum()
}

/// The slide a reference names (its deck, the slide, the prefix of its addresses); the
/// reference skipped in `chosen` where listed there too, with a warning.
///
/// # Errors
/// `invalid_arguments` for a deck not open or the reference alone; `not_found` for a slide
/// its deck does not have.
fn reference_of<'d>(
    reference: &CompareSlidesReference,
    call: &DeckCall<'d>,
    chosen: &mut Vec<usize>,
    warnings: &mut Vec<String>,
) -> Result<(Option<Expected<'d>>, Option<String>), ToolError> {
    let deck = call.deck;
    let at = reference.doc.as_deref().filter(|d| !d.is_empty()).unwrap_or(call.doc);
    let here = at == call.doc;
    let found = if here { Some(deck) } else { call.others.get(at) };
    let Some(other) = found else {
        let way_out = WayOut::names([call.doc]).unwrap_or_else(|| WayOut::one(Value::from(call.doc)));
        return Err(
            ToolError::refusal(Refusal::InvalidArguments, format!("{at} is not an open deck"), way_out)
                .at("reference.doc"),
        );
    };
    let entry = slide_at(other, &reference.slide, "reference.slide")?;
    let mut skipped = None;
    if here {
        let kept: Vec<usize> = chosen
            .iter()
            .copied()
            .filter(|n| deck.slides().get(n - 1).is_some_and(|s| s.id != entry.id))
            .collect();
        if kept.len() < chosen.len() {
            let address = format!("s:{}", entry.id);
            if kept.is_empty() {
                let message = format!(
                    "{address} is the reference and the only slide listed: list the slides to compare with it, \
                     e.g. [\"s:257\", \"s:258\"], or leave reference out to compare a run by its majority"
                );
                return Err(too_few(deck, message));
            }
            warnings.push(format!(
                "{address} is the reference: skipped in slides, the others compared with it"
            ));
            skipped = Some(address);
            *chosen = kept;
        }
    }
    let prefix = if here { String::new() } else { format!("{at}/") };
    Ok((Some((other, entry, prefix)), skipped))
}

/// A reference: its deck, its slide, the prefix of its addresses.
type Expected<'d> = (&'d Deck, &'d SlideEntry, String);

/// The comparison of `targets` of `deck`, against `reference` (its deck, its slide and the
/// prefix of its addresses) where given, near-misses `within` points, the text measured
/// with `measuring`.
///
/// # Errors
/// An internal error for a slide the deck cannot read.
pub(crate) fn comparison(
    deck: &Deck,
    targets: &[&SlideEntry],
    reference: Option<(&Deck, &SlideEntry, &str)>,
    within: f64,
    measuring: Measuring<'_>,
) -> Result<Comparison, ToolError> {
    let mut slides: Vec<(u32, Vec<(SlideShape, Shape)>)> = Vec::new();
    if let Some((other, entry, _)) = reference {
        slides.push((REFERENCE, measured(other, entry, measuring)?));
    }
    for entry in targets {
        slides.push((entry.id, measured(deck, entry, measuring)?));
    }
    let reads: Vec<(u32, Vec<SlideShape>)> = slides
        .iter()
        .map(|(key, shapes)| (*key, shapes.iter().map(|(read, _)| read.clone()).collect()))
        .collect();
    let given: Vec<(u32, &[SlideShape])> = reads.iter().map(|(key, shapes)| (*key, shapes.as_slice())).collect();
    let groups: Vec<Group<'_>> = match_shapes(&given)
        .into_iter()
        .map(|group| Group {
            by: group.by,
            shapes: group
                .shapes
                .iter()
                .filter_map(|(key, index)| {
                    let (_, shapes) = slides.iter().find(|(k, _)| k == key)?;
                    Some((*key, &shapes.get(*index)?.1))
                })
                .collect(),
        })
        .collect();
    let ids: Vec<u32> = targets.iter().map(|e| e.id).collect();
    let reference = reference.map(|(_, entry, prefix)| Reference {
        slide: entry.id,
        prefix,
    });
    Ok(compare(&groups, &ids, within, reference))
}

/// The top-level shapes of `entry`, each as matching reads it and measured: the slide's
/// tables laid out once, where it has one.
fn measured(deck: &Deck, entry: &SlideEntry, measuring: Measuring<'_>) -> Result<Vec<(SlideShape, Shape)>, ToolError> {
    let heights = std::cell::OnceCell::new();
    let text_heights = || {
        heights
            .get_or_init(|| slide_table_text_heights(deck, entry, measuring))
            .clone()
    };
    each_top_shape(deck, measuring.office, &entry.part, |shape, read, context| {
        let values = measure::measure(entry.id, shape, &read, context, &text_heights);
        (read, values)
    })
}

/// `message` refused at `slides`, the deck's slides as the way out.
fn too_few(deck: &Deck, message: String) -> ToolError {
    let options: Vec<Value> = deck
        .slides()
        .iter()
        .take(50)
        .map(|s| Value::from(format!("s:{}", s.id)))
        .collect();
    let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("slides")
}

#[cfg(test)]
mod tests;
