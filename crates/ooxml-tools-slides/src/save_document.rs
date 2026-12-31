//! Owns: `save_document` on a deck (pptx-agent 0.1's `shared_tools.save_document`): the
//! version written as a presentation (`pptx`) or a template (`potx`) -- `app.xml` brought up
//! to date with what changed since the deck was opened, the main part's type as asked
//! ([`ooxml_slides::saving::saved_as`]) -- or as its outline (`outline`: every slide, its
//! notes, as `ppt_read_slides` reads one), given to the application as the reply's file,
//! never to the model, with the deck's redline copies where it has a redline (the reply
//! says nothing of them); with the fit, collision and empty-placeholder facts still in the deck
//! listed (`unresolved`: what `check` would report, at most [`LISTED`] of each kind). Facts,
//! not a refusal: the save has happened.
//!
//! Slide numbers written by reference are first written as the slides are now
//! ([`crate::slide_refs::kept_for_save`], one step of the deck's history where any changed),
//! and the reply lists the first [`LISTED`] it renumbered (`slide_numbers`).
//!
//! The host runs the save gate, keeps the output and says it (`doc`, `name`, `format`,
//! `validate`).
//!
//! Must not: change the deck but by its slide numbers by reference.

use crate::call::DeckCall;
use crate::check::{stopped, without};
use crate::checks::{facts, Wanted};
use crate::read::outline::outline;
use crate::read::read_slides::read_error;
use crate::slide_refs::kept_for_save;
use ooxml_base::Cancel;
use ooxml_slides::saving::saved_as;
use ooxml_slides::Deck;
use ooxml_tools::{Done, File, Refusal, ToolError, WayOut};
pub use ooxml_tools_shared::{SaveDocument, SaveFormat};
use serde_json::{Map, Value};

/// The formats a deck saves as.
const DECK_FORMATS: [&str; 3] = ["pptx", "potx", "outline"];

/// The facts a save lists when any are left (0.1's `UNRESOLVED`), in this order; `contrast` where
/// the application has a minimum.
const UNRESOLVED: [&str; 10] = [
    "overflows",
    "collisions",
    "off_slide",
    "broken_word",
    "empty_placeholders",
    "small_text",
    "chart_title_font",
    "missing_slides",
    crate::codes::NAME,
    "contrast",
];

/// At most this many of each kind are listed (0.1's `UNRESOLVED_LISTED`).
pub const LISTED: usize = 20;

/// `save_document` on a deck: the file, its name and format, given to the application.
///
/// # Errors
/// 0.1's refusals (`invalid_arguments` at `format` for another kind's format, at `clean`);
/// the store's refusal of the renumbering step; `internal` where the
/// package cannot be read or written; `timeout` when `cancel` asks to stop.
pub fn save_document(args: &SaveDocument, call: &DeckCall<'_>, cancel: &dyn Cancel) -> Result<Done, ToolError> {
    let format = args.format.name();
    if !DECK_FORMATS.contains(&format) {
        let way_out = WayOut::names(DECK_FORMATS).unwrap_or_else(|| WayOut::one(Value::from("pptx")));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("a deck saves as pptx, potx or outline, not {format}"),
            way_out,
        )
        .at("format"));
    }
    if args.clean.is_some() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "clean is for documents (docx, dotx); this file is saved as it is: leave clean out",
            WayOut::call(without(call, "clean")),
        )
        .at("clean"));
    }
    let (deck, renumbered) = kept_for_save(call)?;
    let deck = deck.as_ref();
    let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), "save_document");
    let bytes = match args.format {
        SaveFormat::Outline => {
            let slides: Vec<_> = deck.slides().iter().collect();
            outline(deck, call.office, &slides).map_err(read_error)?.into_bytes()
        }
        _ => {
            let opened = call.opened.unwrap_or(call.deck);
            let template = args.format == SaveFormat::Potx;
            // (its redline's copies, where the deck has one: the reply says nothing of them)
            saved_as(deck, opened, template, call.redline)
                .map_err(|e| internal(&e))?
                .package
                .save()
                .map_err(|e| internal(&e))?
        }
    };
    stopped(cancel, "save_document")?;
    let left = unresolved(call, deck, cancel)?;
    let mut summary = format!("Saved {} ({format}, {} bytes)", args.name, grouped(bytes.len()));
    let mut data = Map::new();
    if !left.is_empty() {
        let counts: Vec<String> = UNRESOLVED
            .iter()
            .filter_map(|kind| {
                // the listed ones, as 0.1 counts them
                let listed = left.get(*kind)?.as_array()?;
                Some(format!("{} {}", listed.len(), kind.replace('_', " ")))
            })
            .collect();
        summary.push_str(&format!(
            "; still in the deck: {} (unresolved, listed)",
            counts.join(", ")
        ));
        data.insert("unresolved".into(), Value::Object(left));
    }
    if !renumbered.is_empty() {
        data.insert(
            "slide_numbers".into(),
            Value::from(renumbered.into_iter().take(LISTED).collect::<Vec<_>>()),
        );
    }
    let mut done = Done::new(summary);
    done.data = Some(Value::Object(data).into());
    done.files.push(File {
        name: args.name.clone(),
        format: format.to_owned(),
        bytes,
    });
    Ok(done)
}

/// The facts still in the deck, every slide (0.1's `unresolved`): each kind's first
/// [`LISTED`], its total beside it where there are more, and the notes of the collisions and the
/// chart title fonts, in `deck` (the call's, renumbered).
fn unresolved(call: &DeckCall<'_>, deck: &Deck, cancel: &dyn Cancel) -> Result<Map<String, Value>, ToolError> {
    let ids: Vec<u32> = deck.slides().iter().map(|s| s.id).collect();
    let wanted = Wanted {
        labels: false,
        ..Wanted::CHECKS
    };
    let found = facts(deck, &ids, call.measuring(), call.checking.minimums, wanted);
    let mut left = Map::new();
    for kind in UNRESOLVED {
        let Some(entries) = found.get(kind).and_then(Value::as_array).filter(|e| !e.is_empty()) else {
            continue;
        };
        left.insert(
            kind.into(),
            Value::from(entries.iter().take(LISTED).cloned().collect::<Vec<_>>()),
        );
        if entries.len() > LISTED {
            left.insert(format!("{kind}_total"), Value::from(entries.len()));
        }
    }
    // the text below the application's minimum contrast, as a check lists it
    let low = |minimum| {
        let deck_call = DeckCall { deck, ..*call };
        crate::check::contrast::contrast_json(&deck_call, &ids, minimum, false, cancel)
    };
    if let Some(found) = call.checking.contrast.map(low).transpose()? {
        let total = crate::check::listed(&found, "contrast");
        if let Some(entries) = found
            .get("contrast")
            .and_then(Value::as_array)
            .filter(|e| !e.is_empty())
        {
            let entries: Vec<Value> = entries.iter().take(LISTED).cloned().collect();
            if total > entries.len() {
                left.insert("contrast_total".into(), Value::from(total));
            }
            left.insert("contrast".into(), Value::from(entries));
        }
    }
    let more = format!("{}_left_out", crate::codes::NAME);
    left.extend(found.get(&more).map(|n| (more, n.clone())));
    for kind in ["collisions", "chart_title_font", crate::codes::NAME] {
        let note = format!("{kind}_note");
        if let Some(said) = found.get(&note).filter(|_| left.contains_key(kind)) {
            left.insert(note, said.clone());
        }
    }
    Ok(left)
}

/// `n` with its thousands grouped by commas (Python's `f"{n:,}"`).
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (k, digit) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests;
