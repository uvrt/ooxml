//! Owns: `check` on a deck (pptx-agent 0.1's `shared_tools.check` and `measure`, with
//! ooxml-edit's refusals of a document's arguments): the slides asked for (all by default),
//! measured for what `include` asks -- fit and collisions ([`crate::checks::facts`], `boxes`
//! adding text boxes whose boxes overlap), the icons that stand wrong in its tables ([`cell_icons`],
//! with fit), each slide's problem and design facts (`facts`,
//! `design`: [`slide_facts`], its text in faces typed off the theme among them), its empty paragraphs between text (`layout`:
//! [`empty_paragraphs`]) and the validation delta with the problems now (`validate`), and on
//! request what departs from its template (`template`: [`template`]), its tightest spacings (`spacing`: [`spacing`]) and its text in low contrast
//! (`contrast`: [`contrast`]; without it, below the application's minimum where it has one) -- the facts kept per version by what was asked
//! ([`crate::CheckMemo`]) and the reply's summary counted as 0.1 counts it.
//!
//! The host does `include: ["numbers"]`, `scale` and the whole-deck `validation`.
//!
//! Must not: change the deck.

pub(crate) mod behind_picture;
mod cell_icons;
pub(crate) mod contrast;
mod empty_paragraphs;
mod misaligned;
pub(crate) mod number_texts;
mod slide_facts;
pub(crate) mod spacing;
mod template;

use crate::call::DeckCall;
use crate::checks::{facts, lacked, Wanted, TEMPLATE_SMALL_TEXT};
use crate::minimum::MinContrast;
use crate::read::read_slides::slide_numbers;
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_base::Cancel;
use ooxml_slides_layout::resolve_slide;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, TryCall, WayOut};
use ooxml_tools_shared::{Check, CheckInclude};
use serde_json::{Map, Value};
use std::sync::Arc;

pub use empty_paragraphs::empty_paragraphs;
pub use number_texts::{number_texts, DeckNumberText};
pub use slide_facts::slide_facts;

/// What a deck's check reports when `include` is left out (0.1's `DECK_FACTS`).
const DECK_FACTS: [CheckInclude; 3] = [CheckInclude::Fit, CheckInclude::Collisions, CheckInclude::Validate];

/// The facts the summary counts (0.1's count).
const COUNTED: [&str; 10] = [
    "overflows",
    "collisions",
    "off_slide",
    "small_text",
    "chart_title_font",
    "chart_labels",
    "hidden_lines",
    "missing_glyphs",
    "missing_slides",
    crate::codes::NAME,
];

/// `check` on a deck.
///
/// # Errors
/// 0.1's refusals of a document's arguments (`invalid_arguments` at the field), of a slide
/// the deck does not have (`not_found`); `timeout` when `cancel` asks to stop.
pub fn check(args: &Check, call: &DeckCall<'_>, cancel: &dyn Cancel) -> Result<Done, ToolError> {
    refuse_document_arguments(args, call)?;
    let wanted: Vec<CheckInclude> = args.include.clone().unwrap_or_else(|| DECK_FACTS.to_vec());
    let mut notes = Vec::new();
    for part in &wanted {
        match part {
            CheckInclude::Reflow | CheckInclude::Fields => notes.push(format!("{}: documents only", part.as_str())),
            CheckInclude::App => notes.push("app: no critique pass is registered for decks".to_owned()),
            _ => {}
        }
    }
    let deck = call.deck;
    let numbers = match &args.slides {
        Some(items) => slide_numbers(deck, items)?,
        None => (1..=deck.slides().len()).collect(),
    };
    let ids: Vec<u32> = numbers
        .iter()
        .filter_map(|n| deck.slides().get(n - 1).map(|s| s.id))
        .collect();
    let boxes = args.boxes.unwrap_or(false);
    let asked = Asked {
        wanted: &wanted,
        boxes,
        below: args.spacing,
        // the check's own, else the application's among the fit facts, as its minimum text size
        minimum: args
            .contrast
            .map(MinContrast::of)
            .or(call.checking.contrast.filter(|_| wanted.contains(&CheckInclude::Fit))),
    };
    let found = remembered(call, &ids, &asked, cancel)?;
    let mut data = Map::clone(&found);
    if !notes.is_empty() {
        data.insert("notes".into(), Value::from(notes));
    }
    let mut done = Done::new(summary(&data, &asked));
    if wanted.contains(&CheckInclude::Fit) {
        let slides = ids.iter().filter_map(|id| deck.slide(*id));
        let resolved = slides.filter_map(|entry| resolve_slide(deck, call.office, entry).ok().flatten());
        done.warnings.extend(crate::render::said_of(call, resolved));
    }
    done.data = Some(Value::Object(data).into());
    Ok(done)
}

/// The facts of slides `ids` that `asked` asks for: those the check memo keeps for this
/// version, else measured and kept.
fn remembered(
    call: &DeckCall<'_>,
    ids: &[u32],
    asked: &Asked<'_>,
    cancel: &dyn Cancel,
) -> Result<Arc<Map<String, Value>>, ToolError> {
    let mut key = memo_key(ids, asked, call.date);
    if asked.wanted.contains(&CheckInclude::Template) {
        // (the values its scales are read by)
        key.push_str(&format!("|{:?}", call.sources.locale));
    }
    let memo = call.checking.memo.filter(|_| !call.batch);
    if let Some(found) = memo.and_then(|m| m.get(&key)) {
        return Ok(found);
    }
    let found = Arc::new(measure(call, ids, asked, cancel)?);
    if let Some(memo) = memo {
        memo.put(key, Arc::clone(&found));
    }
    Ok(found)
}

/// The contrast a render's facts weigh text against (main's ruling on decision
/// render-with-check-facts-2026-12-06: WCAG's 4.5:1).
const IMAGE_CONTRAST: f64 = 4.5;

/// What `render` says of the slides `ids` it drew (decision render-with-check-facts-2026-12-06):
/// the check's default facts -- fit (with misaligned), collisions, the validation's new
/// problems -- and text below the application's minimum contrast (else [`IMAGE_CONTRAST`]), kept in the check memo as that check's; each
/// fact found (none: `None`), and the summary's clause, `check: overflows 1, contrast 2`, or
/// `check: no issues` only where the check ran and found none. Text whose contrast could not be
/// measured is no issue: it is counted after them (`check: no issues found; 1 text(s) over a
/// picture not measured for contrast`).
pub(crate) fn image_facts(
    call: &DeckCall<'_>,
    ids: &[u32],
    cancel: &dyn Cancel,
) -> (Option<Map<String, Value>>, String) {
    let asked = Asked {
        wanted: &DECK_FACTS,
        boxes: false,
        below: None,
        minimum: call.checking.contrast.or(Some(MinContrast::of(IMAGE_CONTRAST))),
    };
    let found = match remembered(call, ids, &asked, cancel) {
        Ok(found) => found,
        Err(error) => return (None, format!("check: not run ({})", error.message())),
    };
    let mut facts = Map::new();
    for (name, value) in found.iter() {
        let (name, value) = match name.as_str() {
            // (what the fonts lack is no fault: a check tells it)
            "slides" | lacked::NAME | lacked::NOTE_NAME | lacked::LEFT_OUT => continue,
            // (nor is what the template gives every slide)
            name if name.starts_with(TEMPLATE_SMALL_TEXT) => continue,
            // the problems this session's edits brought, not the deck's own
            "validate" => match value.get("new") {
                Some(new) => ("new_problems", new),
                None => continue,
            },
            name => (name, value),
        };
        if !(value.as_array().is_some_and(Vec::is_empty) || value.is_null()) {
            facts.insert(name.to_owned(), value.clone());
        }
    }
    if facts.is_empty() {
        return (None, "check: no issues".to_owned());
    }
    let unmeasured = listed(&found, "contrast_unknown");
    let counted: Vec<String> = facts
        .iter()
        .filter(|(name, _)| *name != "contrast_unknown")
        .filter_map(|(name, value)| Some(format!("{name} {}", value.as_array()?.len())))
        .collect();
    let mut said = if !counted.is_empty() {
        format!("check: {}", counted.join(", "))
    } else if unmeasured > 0 {
        "check: no issues found".to_owned()
    } else {
        "check: notes in data.check".to_owned()
    };
    if unmeasured > 0 {
        // (a chart or a diagram none of whose text is measured is one of them)
        let graphics = |found: &Value| {
            let whole = |e: &Value| matches!(e.get("over").and_then(Value::as_str), Some("chart" | "diagram"));
            found.as_array().is_some_and(|all| all.iter().any(whole))
        };
        let what = if found.get("contrast_unknown").is_some_and(graphics) {
            "text(s), charts or diagrams"
        } else {
            "text(s) over a picture"
        };
        said.push_str(&format!("; {unmeasured} {what} not measured for contrast"));
    }
    (Some(facts), said)
}

/// What a check asks: the parts `include` names, whether text boxes whose boxes overlap are
/// collisions, the spacing threshold (pt) and the contrast text is held to.
struct Asked<'a> {
    wanted: &'a [CheckInclude],
    boxes: bool,
    below: Option<f64>,
    minimum: Option<MinContrast>,
}

/// The facts of slides `ids` that `asked` asks for (0.1's `measure`).
fn measure(
    call: &DeckCall<'_>,
    ids: &[u32],
    asked: &Asked<'_>,
    cancel: &dyn Cancel,
) -> Result<Map<String, Value>, ToolError> {
    let (wanted, boxes) = (asked.wanted, asked.boxes);
    let has = |part: CheckInclude| wanted.contains(&part);
    let deck = call.deck;
    let mut data = Map::new();
    data.insert(
        "slides".into(),
        Value::from(ids.iter().map(|id| format!("s:{id}")).collect::<Vec<_>>()),
    );
    let fits = Wanted {
        fit: has(CheckInclude::Fit),
        collisions: has(CheckInclude::Collisions),
        boxes,
        labels: has(CheckInclude::Fit) && asked.minimum.is_none(),
    };
    if fits.fit || fits.collisions {
        data.extend(facts(deck, ids, call.measuring(), call.checking.minimums, fits));
    }
    if fits.fit {
        data.extend(misaligned::misaligned_json(deck, ids, call.measuring()));
        data.extend(cell_icons::icons_json(deck, ids, call.measuring()));
        cell_icons::tell_once(deck, ids, &mut data);
    }
    stopped(cancel, "check")?;
    if has(CheckInclude::Facts) || has(CheckInclude::Design) {
        let found = slide_facts(deck, ids, call.measuring(), has(CheckInclude::Facts))
            .map_err(|e| ToolError::internal(e.to_string(), "check"))?;
        if fonts_found(&found) > 0 {
            let entries = found
                .iter()
                .filter_map(|f| f.get("non_theme_fonts")?.as_array())
                .flatten();
            data.insert(
                "non_theme_fonts_note".into(),
                Value::from(crate::checks::typefaces::note(entries)),
            );
        }
        data.insert("facts".into(), Value::from(found));
    }
    if let Some(below) = asked.below {
        stopped(cancel, "check")?;
        data.extend(spacing::spacing_json(deck, ids, call.measuring(), below));
    }
    if let Some(minimum) = asked.minimum {
        stopped(cancel, "check")?;
        data.extend(contrast::contrast_json(call, ids, minimum, fits.fit, cancel)?);
    }
    if has(CheckInclude::Layout) {
        let mut found = Vec::new();
        for entry in ids.iter().filter_map(|id| deck.slide(*id)) {
            found.extend(empty_paragraphs(deck, entry).map_err(|e| ToolError::internal(e.to_string(), "check"))?);
        }
        let mut layout = Map::new();
        layout.insert("empty_paragraphs".into(), Value::from(found));
        data.insert("layout".into(), Value::Object(layout));
    }
    if has(CheckInclude::Template) {
        stopped(cancel, "check")?;
        let found = template::template_json(deck, ids, template::Scales::of(call))
            .map_err(|e| ToolError::internal(e.to_string(), "check"))?;
        data.insert(template::NAME.into(), found);
    }
    if has(CheckInclude::Validate) {
        let (now, delta) = call.baseline.validation(deck);
        let Value::Object(mut validate) = delta.to_json() else {
            unreachable!("a validation is an object")
        };
        validate.insert(
            "problems".into(),
            Value::from(
                now.iter()
                    .map(ooxml_tools::problems::Problem::to_json)
                    .collect::<Vec<_>>(),
            ),
        );
        data.insert("validate".into(), Value::Object(validate));
    }
    Ok(data)
}

/// What a check's facts are kept by: the slides, what it asked (once each, in order), the
/// boxes, the spacing and contrast thresholds and the call's date (date fields are laid out
/// at it).
fn memo_key(ids: &[u32], asked: &Asked<'_>, date: &str) -> String {
    let mut parts: Vec<&str> = asked.wanted.iter().map(|p| p.as_str()).collect();
    parts.sort_unstable();
    parts.dedup();
    format!(
        "{ids:?}|{}|{}|{:?}|{:?}|{date}",
        parts.join(","),
        asked.boxes,
        asked.below,
        asked.minimum
    )
}

/// How many facts `data` lists under `name`, and leaves out.
pub(crate) fn listed(data: &Map<String, Value>, name: &str) -> usize {
    data.get(name).and_then(Value::as_array).map_or(0, Vec::len)
        + data
            .get(&format!("{name}_left_out"))
            .and_then(Value::as_u64)
            .map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX))
}

/// The summary: the fit and collision facts counted, the new validation problems, the
/// spacings and the texts in low contrast found where asked for (listed and left out; the texts
/// whose contrast cannot be measured counted apart), and
/// how many texts hold empty paragraphs where `layout` was asked for (0.1's).
fn summary(data: &Map<String, Value>, asked: &Asked<'_>) -> String {
    let count: usize = COUNTED
        .iter()
        .filter_map(|k| data.get(*k).and_then(Value::as_array))
        .map(Vec::len)
        .sum();
    let new = data
        .get("validate")
        .and_then(|v| v.get("new"))
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let mut said = format!("{count} fit/collision fact(s), {new} new validation problem(s)");
    if data.contains_key("misaligned") {
        let entries = data.get("misaligned").and_then(Value::as_array);
        let more = entries.map_or(0, |e| e.iter().map(misaligned::shapes_told).sum::<usize>() - e.len());
        let n = listed(data, "misaligned") + more;
        said.push_str(&format!(", {n} shape(s) nearly aligned"));
    }
    if data.contains_key("icons") {
        let n = listed(data, "icons");
        said.push_str(&format!(", {n} icon(s) wrong in a table"));
    }
    if let Some(below) = asked.below {
        let n = listed(data, "spacing") + spacing::repeats_more(data);
        said.push_str(&format!(", {n} spacing(s) below {} pt", fixed6_trimmed(below)));
    }
    if let Some(minimum) = asked.minimum {
        let n = listed(data, "contrast");
        let symbol = |entries: &Vec<Value>| entries.iter().any(|e| e.get("symbol").is_some());
        let (what, held) = if data.get("contrast").and_then(Value::as_array).is_some_and(symbol) {
            let held = format!(" (symbols {}:1)", fixed6_trimmed(minimum.graphic()));
            ("text(s) or symbol(s)", held)
        } else {
            ("text(s)", String::new())
        };
        said.push_str(&format!(
            ", {n} {what} below {}:1 contrast{held}",
            fixed6_trimmed(minimum.text)
        ));
        let unmeasured = listed(data, "contrast_unknown");
        if unmeasured > 0 {
            said.push_str(&format!(", {unmeasured} over a picture, table or chart (not measured)"));
        }
    }
    if data.contains_key("non_theme_fonts_note") {
        if let Some(Value::Array(slides)) = data.get("facts") {
            let n = fonts_found(slides);
            said.push_str(&format!(", {n} text(s) in faces off the theme"));
        }
    }
    if let Some(empty) = data
        .get("layout")
        .and_then(|l| l.get("empty_paragraphs"))
        .and_then(Value::as_array)
    {
        said.push_str(&format!(", {} text(s) with empty paragraphs", empty.len()));
    }
    if let Some(found) = data.get(template::NAME) {
        said.push_str(&template::said(found));
    }
    said
}

/// How many texts in faces off the theme the slides' facts list or leave out.
fn fonts_found(slides: &[Value]) -> usize {
    slides
        .iter()
        .map(|f| {
            f.get("non_theme_fonts").and_then(Value::as_array).map_or(0, Vec::len)
                + f.get("non_theme_fonts_left_out")
                    .and_then(Value::as_u64)
                    .map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX))
        })
        .sum()
}

/// ooxml-edit's refusals of a document's arguments on a deck, in its wrappers' order:
/// `min_size` and `styles` (a document's layout facts' measures), `range` and `copies` (a
/// document's blocks), then the handler's own `pages`.
fn refuse_document_arguments(args: &Check, call: &DeckCall<'_>) -> Result<(), ToolError> {
    let given = |name: &str| call.arguments.get(name).is_some_and(|v| !v.is_null());
    for name in ["min_size", "styles"] {
        if given(name) {
            return Err(refused(
                format!("{name} measures a document's layout (docx, include layout); leave it out here"),
                WayOut::call(without(call, name)),
                name,
            ));
        }
    }
    for name in ["range", "copies"] {
        if given(name) {
            return Err(refused(
                format!("check {name} names a document's blocks (docx); leave it out here"),
                WayOut::call(without(call, name)),
                name,
            ));
        }
    }
    if args.pages.is_some() {
        return Err(refused(
            "pages is for documents; a deck takes slides".to_owned(),
            WayOut::names(["slides"]).unwrap_or_else(|| WayOut::call(without(call, "pages"))),
            "pages",
        ));
    }
    Ok(())
}

fn refused(message: String, way_out: WayOut, field: &str) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(field)
}

/// The call again without the argument `name`.
pub(crate) fn without(call: &DeckCall<'_>, name: &str) -> TryCall {
    let mut arguments = call.arguments.clone();
    arguments.remove(name);
    TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    }
}

/// `tool`'s refusal to go on where `cancel` asks it to stop.
pub(crate) fn stopped(cancel: &dyn Cancel, tool: &str) -> Result<(), ToolError> {
    cancel.check().map_err(|error| match error {
        ooxml_base::BaseError::Cancelled => ToolError::failure(
            ooxml_tools::Failure::Timeout,
            format!(
                "{tool} stopped before it finished (the call was cancelled or ran past its deadline); nothing changed"
            ),
        ),
        other => ToolError::internal(other.to_string(), &format!("{tool}:cancel")),
    })
}

#[cfg(test)]
mod tests;
