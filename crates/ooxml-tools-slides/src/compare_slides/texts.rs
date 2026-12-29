//! Owns: `ppt_compare_slides` with `texts` ([`compare_texts`]; decision
//! `old-texts-of-copies-2026-12-29`): which texts the slides of a run still have from the slide they
//! were copied from, and nothing of their formats. That slide is the `reference` the call gives, else
//! the one the slides' records name ([`origin`]), else the first listed, said in a warning; copies of
//! more than one first slide are refused, with the call for the first of the runs. What is told is
//! [`old`]'s, paged as the comparison is ([`super::page`]).
//!
//! Must not: compare a format ([`super`] does), or change the deck.

mod old;
mod origin;
mod read;

use super::{is_first_page, page, reference_of, too_few};
use crate::args::CompareSlides;
use crate::call::DeckCall;
use crate::read::read_slides::slide_numbers;
use old::{Run, Told, LEFT, LISTS, MAYBE, ON_ALL};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_tools::{Done, Refusal, ToolError, TryCall, WayOut};
use origin::Origins;
use read::{slide_texts, Slide};
use serde_json::{json, Map, Value};

/// `ppt_compare_slides`' answer to `texts: true`.
///
/// # Errors
/// As [`super::compare_slides`]; `invalid_arguments` where no reference is given and the slides are
/// copies of more than one.
pub(super) fn compare_texts(args: &CompareSlides, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let deck = call.deck;
    let mut chosen = slide_numbers(deck, &args.slides)?;
    let mut warnings = Vec::new();
    let mut origins = Origins::new(deck, call.office);
    let given = match &args.reference {
        Some(reference) => reference_of(reference, call, &mut chosen, &mut warnings)?.0,
        None => None,
    };
    let (its_deck, first, prefix) = match given {
        Some(given) => given,
        None => {
            let first = first_slide(call, &mut origins, &mut chosen, &mut warnings)?;
            (deck, first, String::new())
        }
    };
    let copies: Vec<&SlideEntry> = chosen.iter().filter_map(|n| deck.slides().get(n - 1)).collect();
    if copies.is_empty() {
        let message = "texts compares copies with the slide they were made from: list the copies, \
                       e.g. [\"s:257\", \"s:258\"]";
        return Err(too_few(deck, message.to_owned()));
    }
    // the first slide, its copies, and the slides between them
    let mut slides = vec![Slide {
        deck: its_deck,
        entry: first,
        prefix: &prefix,
    }];
    let here = |entry| Slide {
        deck,
        entry,
        prefix: "",
    };
    slides.extend(copies.iter().map(|entry| here(*entry)));
    let mut from: Vec<Vec<usize>> = vec![Vec::new()];
    for copy in &copies {
        let mut line = Vec::new();
        for entry in origins.line(copy) {
            if prefix.is_empty() && entry.id == first.id {
                break;
            }
            let met = slides.iter().skip(1).position(|s| s.entry.id == entry.id);
            line.push(met.map_or(slides.len(), |n| n + 1));
            if met.is_none() {
                slides.push(here(entry));
            }
        }
        line.push(0);
        line.reverse();
        from.push(line);
    }
    from.resize(slides.len(), Vec::new());
    let run = Run {
        slides: slide_texts(&slides, call.office)?,
        from,
    };
    let told = run.told();
    let reference = format!("{prefix}s:{}", first.id);
    let (shown, total, next) = page(&told.entries, args, call, |(_, entry)| entry.clone())?;
    let mut done = Done::new(summary(&told, copies.len(), &reference));
    done.data = Some(data(&reference, &told, &shown, is_first_page(args)).into());
    done.total = u64::try_from(total).ok();
    done.next_cursor = next;
    done.warnings = warnings;
    Ok(done)
}

/// The data of the page `shown`. `left` is on the first page also where nothing is left.
fn data(reference: &str, told: &Told, shown: &[(&'static str, Value)], is_first: bool) -> Value {
    let mut out = Map::new();
    out.insert("reference".into(), Value::from(reference));
    for (list, _) in LISTS {
        let entries = || shown.iter().filter(|(of, _)| *of == list).map(|(_, entry)| entry);
        if entries().next().is_none() && !(is_first && list == LEFT) {
            continue;
        }
        let value = if list == ON_ALL {
            let pair = |entry: &Value| Some((entry.get(0)?.as_str()?.to_owned(), entry.get(1)?.clone()));
            Value::Object(entries().filter_map(pair).collect())
        } else {
            entries().cloned().collect()
        };
        out.insert(list.into(), value);
        if list == MAYBE && told.maybe_more > 0 {
            out.insert("maybe_more".into(), Value::from(told.maybe_more));
        }
    }
    Value::Object(out)
}

fn summary(told: &Told, copies: usize, reference: &str) -> String {
    let counted = LISTS.iter().filter_map(|(list, said)| {
        let more = if *list == MAYBE { told.maybe_more } else { 0 };
        let n = told.entries.iter().filter(|(of, _)| of == list).count() + more;
        (n > 0).then(|| format!("{n} {said}"))
    });
    let counted = counted.collect::<Vec<_>>().join("; ");
    let said = if counted.is_empty() {
        "none of its texts left"
    } else {
        counted.as_str()
    };
    format!("Compared the texts of {copies} slide(s) with {reference}: {said}")
}

/// The slide the slides `chosen` are copies of, by their records, else the first of them; it is taken
/// out of `chosen`.
///
/// # Errors
/// `invalid_arguments` at `slides` where they are copies of more than one.
fn first_slide<'d>(
    call: &DeckCall<'d>,
    origins: &mut Origins<'d>,
    chosen: &mut Vec<usize>,
    warnings: &mut Vec<String>,
) -> Result<&'d SlideEntry, ToolError> {
    let deck: &'d Deck = call.deck;
    let listed: Vec<&'d SlideEntry> = chosen.iter().filter_map(|n| deck.slides().get(n - 1)).collect();
    let mut runs: Vec<(&'d SlideEntry, Vec<String>)> = Vec::new();
    for entry in &listed {
        let Some(first) = origins.line(entry).last().copied() else {
            continue;
        };
        let address = format!("s:{}", entry.id);
        match runs.iter_mut().find(|(of, _)| of.id == first.id) {
            Some((_, copies)) => copies.push(address),
            None => runs.push((first, vec![address])),
        }
    }
    let first = match (runs.as_slice(), listed.as_slice()) {
        ([(first, _)], _) => *first,
        ([], [first, _, ..]) => {
            warnings.push(format!(
                "nothing says which slide these are copies of: compared with the first listed, s:{}; reference names \
                 another",
                first.id
            ));
            *first
        }
        ([], _) => {
            let message = "one slide, and nothing says which it is a copy of: name that one as reference";
            return Err(too_few(deck, message.to_owned()));
        }
        (runs, _) => return Err(more_than_one_run(call, runs)),
    };
    chosen.retain(|n| deck.slides().get(n - 1).is_some_and(|s| s.id != first.id));
    Ok(first)
}

/// The refusal of slides that are copies of several first slides, `runs` each with its copies: the way
/// out compares the first run.
fn more_than_one_run(call: &DeckCall<'_>, runs: &[(&SlideEntry, Vec<String>)]) -> ToolError {
    let each = runs
        .iter()
        .map(|(first, copies)| format!("{} of s:{}", copies.join(", "), first.id));
    let message = format!(
        "these are copies of {} slides: {}; compare the texts of one run at a time, with its reference",
        runs.len(),
        each.collect::<Vec<_>>().join("; ")
    );
    let mut arguments = call.arguments.clone();
    arguments.remove("cursor");
    if let Some((first, copies)) = runs.first() {
        arguments.insert("slides".into(), json!(copies));
        arguments.insert("reference".into(), json!({"slide": format!("s:{}", first.id)}));
    }
    let way_out = WayOut::call(TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    });
    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("slides")
}

#[cfg(test)]
mod tests;
