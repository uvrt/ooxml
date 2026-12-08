//! Owns: `render` of a deck's slides (pptx-agent 0.1's `shared_tools.render`): the slides
//! asked (numbers, ids, refs), each its own image, drawn as wide as its smallest text needs
//! (`ooxml_render::width`, decision render-width-smallest-text-2026-12-06: an explicit width
//! wins, held to the ceiling), labelled `slide 3 (s:258)`; the reply's `cached` (the slides
//! the session's store held); refusals with their way out. The images travel as the call's
//! files; the host turns each into an image of the reply with its token descriptor.
//! What draws them is the session's ([`DeckDrawing`], the port `DeckCall::drawing`). With
//! `sheet`, the slides are tiled into one labelled image ([`sheet`]).
//!
//! Each reply carries the check's facts of the slides drawn (decision
//! render-with-check-facts-2026-12-06, [`crate::check::image_facts`]): `data.check` and the
//! summary's clause, `check: no issues` only where the check ran clean.
//!
//! A layout's or master's view waits for the render lane's template views.
//!
//! Must not: draw or keep images (the port does), or change the deck.

mod sheet;

use crate::call::{DeckCall, SERVED};
use crate::checks::smallest_drawn;
use crate::read::read_slides::{targets, Target};
use ooxml_base::Cancel;
use ooxml_slides::{Deck, SlideEntry, EMU_PER_POINT};
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_layout::resolve_slide;
use ooxml_tools::tiles::{Tile, Tiling};
use ooxml_tools::{Done, Failure, File, ImageBudget, Refusal, ToolError, WayOut};
use ooxml_tools_shared::images::{ImageKey, PictureNotes};
use ooxml_tools_shared::Render;
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// The slides one render draws at most (0.1's `MAX_RENDER`); a sheet tiles more.
pub const MAX_RENDER: usize = 4;
use ooxml_tools::tiles::MAX_TILES;

/// What draws a deck's slides for `render`: the session's raster and its store of the deck's
/// images, and the host's budgets of images.
pub trait DeckDrawing: Sync {
    /// The host's budgets of images, as they stand when the call starts (empty: none).
    fn budgets(&self) -> &[ImageBudget];

    /// Slide `entry` of `deck` drawn as `ask` says: from the store where it holds the same
    /// drawing, else drawn and kept.
    ///
    /// # Errors
    /// Why the slide could not be drawn.
    fn slide(&self, deck: &Deck, entry: &SlideEntry, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String>;

    /// The sheet kept under `key`, else `tiles` tiled as `tiling` says, drawn and kept; and
    /// whether it was kept.
    ///
    /// # Errors
    /// Why the sheet could not be drawn.
    fn sheet(&self, key: ImageKey, tiles: &[Tile<'_>], tiling: &Tiling) -> Result<(Arc<[u8]>, bool), String>;
}

/// How a slide is drawn.
#[derive(Debug, Clone, Copy)]
pub struct SlideAsk<'a> {
    /// The image's width, in pixels.
    pub width: u32,
    /// The moment a date field shows.
    pub clock: Clock,
    /// The call's language: a date field without a measured one is drawn in it.
    pub language: &'a str,
}

/// One slide drawn.
#[derive(Debug, Clone)]
pub struct DrawnSlide {
    /// Its PNG.
    pub png: Arc<[u8]>,
    /// Whether the store held it.
    pub cached: bool,
    /// What its drawing noted of its pictures (each its code and what it says).
    pub notes: PictureNotes,
    /// What the store keeps it by.
    pub key: ImageKey,
}

/// `render` of a deck.
///
/// # Errors
/// 0.1's refusals (`invalid_arguments` for pages or no slides, `limit` past
/// [`MAX_RENDER`], a sheet's bounds or the image budgets, `not_found` for a slide the deck
/// does not have), each with its way out; `not_supported` for a layout's or master's view, or
/// a call the host handed nothing to draw with; `timeout` when `cancel` asks to stop.
pub fn render(args: &Render, call: &DeckCall<'_>, cancel: &dyn Cancel) -> Result<Done<Value>, ToolError> {
    let deck = call.deck;
    if args.pages.is_some() {
        let way_out = WayOut::options(vec![Value::from("slides")]).unwrap_or_else(|| WayOut::one(json!("slides")));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "pages is for documents; a deck takes slides",
            way_out,
        )
        .at("pages"));
    }
    let Some(items) = args.slides.as_ref().filter(|s| !s.is_empty()) else {
        return Err(no_slides(deck));
    };
    if let Some(asked) = args.sheet {
        return sheet::render_sheet(args, asked, call, cancel);
    }
    if items.len() > MAX_RENDER {
        return Err(ToolError::failure(
            Failure::Limit,
            format!("at most {MAX_RENDER} slides per render; sheet: {{}} tiles up to {MAX_TILES} into one image"),
        )
        .at("slides"));
    }
    let numbers = slides_of(deck, items)?;
    let drawing = drawing_of(call)?;
    // before drawing: a refused call costs nothing
    call.limits.check_images(numbers.len(), drawing.budgets())?;
    let explicit = args.width.and_then(|w| u32::try_from(w).ok());
    #[allow(clippy::cast_precision_loss)]
    let page_pt = deck.size().0 as f64 / EMU_PER_POINT;
    let mut done = Done::new(format!(
        "Rendered slide(s) {}",
        numbers.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")
    ));
    let (mut cached, mut fresh) = (Vec::new(), Vec::new());
    for &number in &numbers {
        crate::check::stopped(cancel, "render")?;
        let entry = entry_of(deck, number)?;
        let width = slide_width(deck, entry, page_pt, explicit);
        let label = format!("slide {number} (s:{})", entry.id);
        let drawn = draw(call, drawing, (number, entry), width, (&mut done.warnings, &mut fresh))?;
        if drawn.cached {
            cached.push(number);
        }
        done.files.push(File {
            name: label,
            format: "png".to_owned(),
            bytes: drawn.png.to_vec(),
        });
    }
    let mut data = Map::new();
    data.insert("cached".into(), json!(cached));
    with_facts(call, &numbers, (&mut done, data), cancel);
    Ok(done)
}

/// The slide numbers `items` name.
///
/// # Errors
/// `not_found` for a slide the deck does not have; `not_supported` for a layout or master.
fn slides_of(deck: &Deck, items: &[ooxml_tools::IntOrStr<1>]) -> Result<Vec<usize>, ToolError> {
    let mut numbers = Vec::new();
    for target in targets(deck, items)? {
        match target {
            Target::Slide(n) => numbers.push(n),
            Target::Template(_) => return Err(waiting("render of a layout or master on a deck")),
        }
    }
    Ok(numbers)
}

/// What the call draws with.
///
/// # Errors
/// `not_supported` where the host handed nothing to draw with.
fn drawing_of<'a>(call: &DeckCall<'a>) -> Result<&'a dyn DeckDrawing, ToolError> {
    call.drawing.ok_or_else(|| waiting("render without a raster"))
}

/// Slide `number` (1-based, one the deck has).
fn entry_of(deck: &Deck, number: usize) -> Result<&SlideEntry, ToolError> {
    deck.slides()
        .get(number - 1)
        .ok_or_else(|| ToolError::internal(format!("slide {number} is gone"), "render"))
}

/// Slide `number` drawn `width` px wide, what its drawing noted of its pictures warned as
/// `picture-…: slide 3, …`. `fresh` holds the images this call drew: one the store gives back
/// that this call drew (a slide like an earlier one) is not `cached`, as 0.1's drawing of
/// them at once did not find it.
fn draw(
    call: &DeckCall<'_>,
    drawing: &dyn DeckDrawing,
    (number, entry): (usize, &SlideEntry),
    width: u32,
    (warnings, fresh): (&mut Vec<String>, &mut Vec<ImageKey>),
) -> Result<DrawnSlide, ToolError> {
    let ask = SlideAsk {
        width,
        clock: call.clock(),
        language: call.language,
    };
    let mut drawn = drawing.slide(call.deck, entry, &ask).map_err(|e| {
        ToolError::internal(
            format!("slide {number} (s:{}) could not be drawn: {e}", entry.id),
            "render",
        )
    })?;
    if !drawn.cached {
        fresh.push(drawn.key);
    } else if fresh.contains(&drawn.key) {
        drawn.cached = false;
    }
    warnings.extend(
        drawn
            .notes
            .iter()
            .map(|(code, said)| format!("{code}: slide {number}, {said}")),
    );
    Ok(drawn)
}

/// The reply made of `data` with the check's facts of slides `numbers` (decision
/// render-with-check-facts-2026-12-06): `data.check` where any, and the summary's clause.
fn with_facts(
    call: &DeckCall<'_>,
    numbers: &[usize],
    (done, mut data): (&mut Done<Value>, Map<String, Value>),
    cancel: &dyn Cancel,
) {
    let ids: Vec<u32> = numbers
        .iter()
        .filter_map(|n| call.deck.slides().get(n - 1).map(|s| s.id))
        .collect();
    let (facts, said) = crate::check::image_facts(call, &ids, cancel);
    if let Some(facts) = facts {
        data.insert("check".into(), Value::Object(facts));
    }
    done.summary = format!("{}; {said}", done.summary);
    done.data = Some(Value::Object(data));
}

/// The width slide `entry` is drawn at: its smallest drawn text's (the face's cap-height
/// ratio, else Calibri's), or `explicit` held to the ceiling.
fn slide_width(deck: &Deck, entry: &SlideEntry, page_pt: f64, explicit: Option<u32>) -> u32 {
    let smallest = match explicit {
        Some(_) => None,
        None => resolve_slide(deck, entry)
            .ok()
            .flatten()
            .and_then(|slide| smallest_drawn(&slide))
            .map(|(size, face)| {
                let ratio = face
                    .as_deref()
                    .and_then(ooxml_fonts::cap_ratio)
                    .unwrap_or(ooxml_render::width::FALLBACK_CAP_RATIO);
                (size, ratio)
            }),
    };
    ooxml_render::width::render_width(page_pt, smallest, explicit)
}

/// No slides named: the slides there are (else the deck's layouts and masters) as the way out.
fn no_slides(deck: &Deck) -> ToolError {
    let count = deck.slides().len();
    let mut options: Vec<Value> = (1..=count).take(50).map(Value::from).collect();
    if options.is_empty() {
        let templates = deck
            .masters()
            .and_then(|m| Ok(m.into_iter().chain(deck.layouts()?).collect::<Vec<_>>()))
            .unwrap_or_default();
        options = templates
            .iter()
            .take(50)
            .map(|t| Value::from(format!("{} ({})", t.key, t.name)))
            .collect();
    }
    let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    ToolError::refusal(
        Refusal::InvalidArguments,
        format!(
            "name the slides to render, at most {MAX_RENDER}, e.g. [1], or a layout, L2; with sheet, up to {MAX_TILES}"
        ),
        way_out,
    )
    .at("slides")
}

/// `form` refused as not supported yet, the tools a deck is served by as the way out.
fn waiting(form: &str) -> ToolError {
    let way_out = WayOut::names(SERVED).unwrap_or_else(|| WayOut::one(Value::from(SERVED[0])));
    ToolError::not_supported(form, way_out)
}

#[cfg(test)]
mod tests;
