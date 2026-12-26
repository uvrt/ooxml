//! Owns: `render` of a deck's slides (pptx-agent 0.1's `shared_tools.render`): the slides
//! asked (numbers, ids, refs), each its own image, drawn as wide as its smallest text needs
//! (`ooxml_render::width`, decision render-width-smallest-text-2026-12-06: an explicit width
//! wins, held to the ceiling), labelled `slide 3 (s:258)`; the reply's `cached` (the slides
//! the session's store held); refusals with their way out. A layout or master (`L2`, `M0`) is
//! drawn as its template view ([`View::Template`]: what a slide on it starts as, its
//! placeholders a wireframe), by the same width rule, labelled `layout L2 'Title and Content'`,
//! kept by its key in `cached`, with 0.1's `data.template_note`. The images travel as the call's
//! files; the host turns each into an image of the reply with its token descriptor.
//! What draws them is the session's ([`DeckDrawing`], the port `DeckCall::drawing`). With
//! `sheet`, the slides are tiled into one labelled image ([`sheet`]).
//!
//! Each reply carries the check's facts of the slides drawn (decision
//! render-with-check-facts-2026-12-06, [`crate::check::image_facts`]): `data.check` and the
//! summary's clause, `check: no issues` only where the check ran clean.
//!
//! Must not: draw or keep images (the port does), or change the deck.

mod sheet;

use crate::call::{DeckCall, SERVED};
use crate::checks::smallest_drawn;
use crate::read::faces::{boldless_in, boldless_said, stand_ins_in, stand_ins_said, Drawing};
use crate::read::read_slides::{targets, Target};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::Cancel;
use ooxml_fonts::OfficeTables;
use ooxml_numfmt::Locale;
use ooxml_slides::{Deck, Sheet, SlideEntry, Template, EMU_PER_POINT};
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_layout::{resolve_slide, resolve_template, ResolvedSlide};
use ooxml_tools::tiles::{Tile, Tiling};
use ooxml_tools::{Done, Failure, File, ImageBudget, Refusal, ToolError, WayOut};
use ooxml_tools_shared::images::{ImageKey, PictureNotes};
use ooxml_tools_shared::Render;
use serde_json::{json, Map, Value};
use std::sync::Arc;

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

    /// The template view of `template`, a layout or master of `deck`, drawn as `ask` says:
    /// from the store where it holds the same drawing, else drawn and kept.
    ///
    /// # Errors
    /// Why the view could not be drawn.
    fn template(&self, deck: &Deck, template: &Template, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String>;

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
    /// The call's locale: a chart's numbers and dates are written in it.
    pub numbers: &'a Locale,
}

/// What 0.1 says of a layout's or master's image, for the model reading it.
pub const TEMPLATE_NOTE: &str = "a layout or master is drawn as a new slide on it starts, its placeholders \
    as dashed boxes tagged with type and idx (a wireframe, not PowerPoint's drawing); describe lists the layouts";

/// One view a render draws: a slide by its number, or a layout's or master's template view.
#[derive(Debug, Clone)]
pub(crate) enum View<'d> {
    Slide(usize, &'d SlideEntry),
    Template(Template),
}

impl View<'_> {
    /// Its image's label: `slide 2 (s:257)`, `layout L2 'Title and Content'` (0.1's).
    fn label(&self) -> String {
        match self {
            View::Slide(number, entry) => format!("slide {number} (s:{})", entry.id),
            View::Template(t) => format!("{} {} {}", template_kind(t), t.key, repr_str(&t.name)),
        }
    }

    /// What `cached` lists it as: its number, or its key.
    pub(crate) fn listed(&self) -> Value {
        match self {
            View::Slide(number, _) => Value::from(*number),
            View::Template(t) => Value::from(t.key.to_string()),
        }
    }

    /// What a sheet lists it as: `s:256`, or its key.
    pub(crate) fn shown(&self) -> String {
        match self {
            View::Slide(_, entry) => format!("s:{}", entry.id),
            View::Template(t) => t.key.to_string(),
        }
    }

    /// The width it is drawn at (see [`smallest_width`]).
    fn width(&self, (deck, office): (&Deck, &Arc<OfficeTables>), page_pt: f64, explicit: Option<u32>) -> u32 {
        let resolved = match (explicit, self) {
            (Some(_), _) => None,
            (None, View::Slide(_, entry)) => resolve_slide(deck, office, entry).ok().flatten(),
            (None, View::Template(t)) => resolve_template(deck, office, t).ok().flatten().map(|r| r.view),
        };
        smallest_width(office, resolved.as_ref(), page_pt, explicit)
    }
}

/// `layout` or `master`.
fn template_kind(template: &Template) -> &'static str {
    if matches!(template.key, Sheet::Master(_)) {
        "master"
    } else {
        "layout"
    }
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
/// 0.1's refusals (`invalid_arguments` for pages or no slides, `limit` past the host's
/// `pages_per_render` (its `limit`, `given` and `setting` as details), a sheet's bounds or the image budgets, `not_found` for a slide the deck
/// does not have), each with its way out; `not_supported` for a call the host handed nothing
/// to draw with; `timeout` when `cancel` asks to stop.
pub fn render(args: &Render, call: &DeckCall<'_>, cancel: &dyn Cancel) -> Result<Done, ToolError> {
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
        return Err(no_slides(deck, call.limits.pages_per_render));
    };
    if let Some(asked) = args.sheet {
        return sheet::render_sheet(args, asked, call, cancel);
    }
    let most = call.limits.pages_per_render;
    if items.len() > most {
        return Err(ToolError::failure(
            Failure::Limit,
            format!("at most {most} slides per render; sheet: {{}} tiles up to {MAX_TILES} into one image"),
        )
        .with_limit(most, items.len())
        .with_detail("setting", Value::from("max_pages_per_render"))
        .at("slides"));
    }
    let views = views_of(deck, items)?;
    let drawing = drawing_of(call)?;
    // before drawing: a refused call costs nothing
    call.limits.check_images(views.len(), drawing.budgets())?;
    let explicit = args.width.and_then(|w| u32::try_from(w).ok());
    #[allow(clippy::cast_precision_loss)]
    let page_pt = deck.size().0 as f64 / EMU_PER_POINT;
    let mut done = Done::new(format!("Rendered {}", summarised(&views)));
    let (mut cached, mut fresh) = (Vec::new(), Vec::new());
    for view in &views {
        crate::check::stopped(cancel, "render")?;
        let width = view.width((deck, call.office), page_pt, explicit);
        let drawn = draw(call, drawing, view, width, (&mut done.warnings, &mut fresh))?;
        if drawn.cached {
            cached.push(view.listed());
        }
        done.files.push(File {
            name: view.label(),
            format: "png".to_owned(),
            bytes: drawn.png.to_vec(),
        });
    }
    done.warnings.extend(faces_said(call, &views));
    let glyphs: Vec<_> = views
        .iter()
        .filter_map(|v| match v {
            View::Slide(_, entry) => Some(crate::checks::glyphs::slide_missing_glyphs(
                call.deck,
                call.office,
                entry,
            )),
            View::Template(_) => None,
        })
        .flatten()
        .collect();
    done.warnings.extend(crate::checks::glyphs::warnings(&glyphs));
    let mut data = Map::new();
    data.insert("cached".into(), Value::Array(cached));
    with_facts(call, &views, (&mut done, data), cancel);
    Ok(done)
}

/// What a render says of the faces of `views`: one line of those this server draws in a stand-in
/// (round 63, R5; none without the raster's faces), one of those bold text is in with no bold.
fn faces_said(call: &DeckCall<'_>, views: &[View<'_>]) -> Vec<String> {
    let deck = call.deck;
    let resolved = views.iter().filter_map(|view| match view {
        View::Slide(_, entry) => resolve_slide(deck, call.office, entry).ok().flatten(),
        View::Template(t) => resolve_template(deck, call.office, t).ok().flatten().map(|r| r.view),
    });
    let resolved: Vec<ResolvedSlide> = resolved.collect();
    let faces = call.measuring().resolver(deck);
    let mut boldless = Vec::new();
    for slide in &resolved {
        boldless_in(&slide.elements, &faces, &mut boldless);
    }
    let stand_ins = said_of(call, resolved.into_iter());
    stand_ins.into_iter().chain(boldless_said(&boldless)).collect()
}

/// The line about the stand-ins of the slides `resolved`.
pub(crate) fn said_of(call: &DeckCall<'_>, resolved: impl Iterator<Item = ResolvedSlide>) -> Option<String> {
    let drawing = Drawing::of(call.deck, call.pictures.fonts?, &call.measuring());
    let mut found = Vec::new();
    for slide in resolved {
        stand_ins_in(&slide.elements, &drawing, &mut found);
    }
    stand_ins_said(&found)
}

/// What a render drew, as 0.1's summary says it: `slide(s) 1, 3, L2 (layout), M0 (master)`.
fn summarised(views: &[View<'_>]) -> String {
    let numbers: Vec<String> = views
        .iter()
        .filter_map(|v| match v {
            View::Slide(number, _) => Some(number.to_string()),
            View::Template(_) => None,
        })
        .collect();
    let slides = (!numbers.is_empty()).then(|| format!("slide(s) {}", numbers.join(", ")));
    let templates = views.iter().filter_map(|v| match v {
        View::Template(t) => Some(format!("{} ({})", t.key, template_kind(t))),
        View::Slide(..) => None,
    });
    slides.into_iter().chain(templates).collect::<Vec<_>>().join(", ")
}

/// The views `items` name: slides by number, layouts and masters by key.
///
/// # Errors
/// `not_found` for a slide, layout or master the deck does not have.
fn views_of<'d>(deck: &'d Deck, items: &[ooxml_tools::IntOrStr<1>]) -> Result<Vec<View<'d>>, ToolError> {
    targets(deck, items)?
        .into_iter()
        .map(|target| match target {
            Target::Slide(number) => Ok(View::Slide(number, entry_of(deck, number)?)),
            Target::Template(key) => Sheet::parse(&key)
                .and_then(|sheet| deck.template(&sheet).ok().flatten())
                .map(View::Template)
                .ok_or_else(|| ToolError::internal(format!("layout or master {key} is gone"), "render")),
        })
        .collect()
}

/// What the call draws with.
///
/// # Errors
/// `not_supported` where the host handed nothing to draw with.
fn drawing_of<'a>(call: &DeckCall<'a>) -> Result<&'a dyn DeckDrawing, ToolError> {
    call.drawing.ok_or_else(|| not_served("render without a raster"))
}

/// Slide `number` (1-based, one the deck has).
fn entry_of(deck: &Deck, number: usize) -> Result<&SlideEntry, ToolError> {
    deck.slides()
        .get(number - 1)
        .ok_or_else(|| ToolError::internal(format!("slide {number} is gone"), "render"))
}

/// `view` drawn `width` px wide, what its drawing noted of its pictures warned as
/// `picture-…: slide 3, …` (`L2, …` on a template view). `fresh` holds the images this call
/// drew: one the store gives back that this call drew (a slide like an earlier one) is not
/// `cached`, as 0.1's drawing of them at once did not find it.
fn draw(
    call: &DeckCall<'_>,
    drawing: &dyn DeckDrawing,
    view: &View<'_>,
    width: u32,
    (warnings, fresh): (&mut Vec<String>, &mut Vec<ImageKey>),
) -> Result<DrawnSlide, ToolError> {
    let ask = SlideAsk {
        width,
        clock: call.clock(),
        language: call.language,
        numbers: call.numbers(),
    };
    let (drawn, place) = match view {
        View::Slide(number, entry) => (drawing.slide(call.deck, entry, &ask), format!("slide {number}")),
        View::Template(t) => (drawing.template(call.deck, t, &ask), t.key.to_string()),
    };
    let mut drawn =
        drawn.map_err(|e| ToolError::internal(format!("{} could not be drawn: {e}", view.label()), "render"))?;
    if !drawn.cached {
        fresh.push(drawn.key);
    } else if fresh.contains(&drawn.key) {
        drawn.cached = false;
    }
    warnings.extend(
        drawn
            .notes
            .iter()
            .map(|(code, said)| format!("{code}: {place}, {said}")),
    );
    Ok(drawn)
}

/// The reply made of `data` with the check's facts of the slides among `views` (decision
/// render-with-check-facts-2026-12-06): `data.check` where any, and the summary's clause; a
/// template view's `data.template_note` (0.1's). A render of templates alone runs no check.
fn with_facts(
    call: &DeckCall<'_>,
    views: &[View<'_>],
    (done, mut data): (&mut Done, Map<String, Value>),
    cancel: &dyn Cancel,
) {
    let ids: Vec<u32> = views
        .iter()
        .filter_map(|v| match v {
            View::Slide(_, entry) => Some(entry.id),
            View::Template(_) => None,
        })
        .collect();
    if ids.len() < views.len() {
        data.insert("template_note".into(), Value::from(TEMPLATE_NOTE));
    }
    if !ids.is_empty() {
        let (facts, said) = crate::check::image_facts(call, &ids, cancel);
        if let Some(facts) = facts {
            data.insert("check".into(), Value::Object(facts));
        }
        done.summary = format!("{}; {said}", done.summary);
    }
    done.data = Some(Value::Object(data).into());
}

/// The width a view is drawn at: its smallest drawn text's in `resolved` (the face's
/// cap-height ratio in `office`, else Calibri's), or `explicit` held to the ceiling.
fn smallest_width(office: &OfficeTables, resolved: Option<&ResolvedSlide>, page_pt: f64, explicit: Option<u32>) -> u32 {
    let smallest = resolved.and_then(smallest_drawn).map(|(size, face)| {
        let ratio = face
            .as_deref()
            .and_then(|face| office.cap_ratio(face))
            .unwrap_or(ooxml_render::width::FALLBACK_CAP_RATIO);
        (size, ratio)
    });
    ooxml_render::width::render_width(page_pt, smallest, explicit)
}

/// No slides named: the slides there are (else the deck's layouts and masters) as the way out.
fn no_slides(deck: &Deck, most: usize) -> ToolError {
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
        format!("name the slides to render, at most {most}, e.g. [1], or a layout, L2; with sheet, up to {MAX_TILES}"),
        way_out,
    )
    .at("slides")
}

/// `form` refused as not supported yet, the tools a deck is served by as the way out.
fn not_served(form: &str) -> ToolError {
    let way_out = WayOut::names(SERVED).unwrap_or_else(|| WayOut::one(Value::from(SERVED[0])));
    ToolError::not_supported(form, way_out)
}

#[cfg(test)]
mod tests;
