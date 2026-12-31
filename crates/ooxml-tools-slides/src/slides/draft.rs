//! Owns: `ppt_draft_slides` ([`draft_slides`]), pptx-agent 0.1.27's tool over its
//! `insert_outline`: slides drafted from a Markdown outline into the deck's own layouts, at
//! `at` (default last), in one step; the reply lists each new slide with its position, title
//! and layout; a chart or a SmartArt diagram in the outline is said and left out. A picture's
//! source names an image blob of the session (`![alt](b2)`), read before any layout is chosen; the
//! values its texts name by reference are put in ([`values`]).
//!
//! Must not: change the deck but through the call's editor.

mod build;
mod layouts;
mod objects;
mod outline;
mod values;
mod write;

use super::{new_slide_in, place_again, position, WHERE};
use crate::args::DraftSlides;
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::place::layout_again;
use crate::read::markdown::Inline;
use crate::shapes::add_picture::Image;
use build::{Build, Sheets};
use objects::Images;
use ooxml_base::pyfmt::repr_str;
use ooxml_slides::new_parts::default_language;
use ooxml_slides::{Deck, Template};
use ooxml_tools::sources::thousands;
use ooxml_tools::{Done, Failure, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_tools_pictures::PictureInputs;
use outline::{read_outline, Block, ItemKind, SlideDraft};
use serde_json::{Map, Value};
use values::{Kept, Values};

/// At most so many characters of Markdown (0.1's `Limits.max_markdown_chars`).
const MAX_MARKDOWN_CHARS: usize = 200_000;
/// At most so many slides per call.
const MAX_SLIDES: usize = 200;

/// `ppt_draft_slides`: slides drafted from a Markdown outline.
#[must_use]
pub fn draft_slides(args: &DraftSlides, call: &DeckCall<'_>) -> ToolResult {
    match drafted(args, call) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

fn internal(e: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(e.to_string(), WHERE)
}

fn drafted(args: &DraftSlides, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let markdown = args.markdown.as_str();
    if markdown.chars().count() > MAX_MARKDOWN_CHARS {
        let message = format!("at most {} characters", thousands(MAX_MARKDOWN_CHARS));
        return Err(ToolError::failure(Failure::Limit, message).at("markdown"));
    }
    if markdown.matches("\n#").count() + usize::from(markdown.starts_with('#')) > MAX_SLIDES {
        return Err(ToolError::failure(Failure::Limit, format!("at most {MAX_SLIDES} slides per call")).at("markdown"));
    }
    let deck = call.deck;
    let index = position(call, args.at, "at")?;
    let (markdown, values) = Values::hide(markdown, call.markup);
    let mut drafts = read_outline(&markdown).map_err(|_| {
        ToolError::refusal(
            Refusal::InvalidArguments,
            "an outline starts with a '#' heading: each slide is one",
            WayOut::one(Value::from("# Title\n\n- a point")),
        )
    })?;
    let told = values.settle(&mut drafts, call)?;
    let images = images(&drafts, call)?;
    let start = index.unwrap_or(deck.slides().len());
    let all = deck.layouts().map_err(|e| internal(&e))?;
    let mut chosen = Vec::new();
    for (k, draft) in drafts.iter_mut().enumerate() {
        let layout = layouts::layout_for(deck, &all, draft, start + k == 0).map_err(|e| internal(&e))?;
        chosen.push(layout.ok_or_else(|| {
            ToolError::refusal(
                Refusal::InvalidArguments,
                "the presentation has no slide layouts",
                WayOut::one(Value::from("describe")),
            )
        })?);
    }
    let edit = DraftEdit {
        drafts: &drafts,
        values: &values,
        images: &images,
        pictures: call.pictures,
        layouts: &chosen,
        index,
        language: &default_language(deck.package(), deck.presentation(), Some(call.language)),
    };
    let edited = call.editor()?.run(&edit)?;
    let slides = edited
        .out
        .get("slides")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut done = Done::new(format!("Drafted {} slide(s)", slides.len()));
    done.created = slides
        .iter()
        .filter_map(|s| s.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    for kind in drafts.iter().flat_map(|d| &d.skipped) {
        done.warnings
            .push(format!("OutlineWarning: a {kind} in the outline is not drafted"));
    }
    let mut data = Map::new();
    data.insert("slides".into(), Value::from(slides));
    values::tell(&told, &mut data, &mut done.warnings);
    done.data = Some(Value::Object(data).into());
    Ok(done)
}

/// The images the outline's pictures name, each an image blob of the session (0.1's
/// `images`: the blobs of an `image/` type, by handle).
///
/// # Errors
/// A source naming no such blob, with the image blobs there are and the call to send again.
fn images(drafts: &[SlideDraft], call: &DeckCall<'_>) -> Result<Images, ToolError> {
    let image = |handle: &str| {
        call.blobs
            .and_then(|b| b.blob(handle))
            .filter(|b| b.mime.starts_with("image/") && !b.data.is_empty())
    };
    let mut found = Images::new();
    for item in drafts
        .iter()
        .flat_map(|d| &d.items)
        .filter(|i| i.kind == ItemKind::Picture)
    {
        let Some(Block::P(inline, _)) = item.blocks.first() else {
            continue;
        };
        let Some(Inline::Img(_, src, _)) = inline.first() else {
            continue;
        };
        match image(src) {
            Some(blob) => {
                found.insert(src.clone(), Image::read(blob.data));
            }
            None => {
                let message = format!(
                    "cannot read the image {}; pass images= a directory, a mapping, a callable or the deck it came from",
                    repr_str(src)
                );
                let listed = call.blobs.map(|b| b.listed()).unwrap_or_default();
                let handles = listed
                    .into_iter()
                    .filter(|(h, _)| image(h).is_some())
                    .map(|(h, n)| format!("{h} ({n})"));
                let again = TryCall {
                    tool: call.tool.to_owned(),
                    arguments: call.arguments.clone(),
                    fill: vec!["markdown".to_owned()],
                };
                let way_out =
                    WayOut::names(handles).map_or_else(|| WayOut::call(again.clone()), |n| n.and_call(again.clone()));
                return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out));
            }
        }
    }
    Ok(found)
}

/// One `ppt_draft_slides` call's edit.
struct DraftEdit<'a> {
    drafts: &'a [SlideDraft],
    /// The values the drafts' texts name.
    values: &'a Values<'a>,
    images: &'a Images,
    pictures: PictureInputs<'a>,
    /// The layouts chosen, each found again by each prepare on the version it runs on.
    layouts: &'a [Template],
    /// Where the first new slide goes, 0-based; `None`: last, where each prepare finds the end.
    index: Option<usize>,
    language: &'a str,
}

impl DeckEdit for DraftEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        // the layouts and the place found again on the version this prepare runs on, before
        // any id is drawn (a picture refused is refused after, as in 0.1)
        let layouts = self
            .layouts
            .iter()
            .map(|layout| layout_again(working.deck(), &layout.part, "markdown"))
            .collect::<Result<Vec<_>, _>>()?;
        let start = place_again(working, self.index, "at")?.unwrap_or(working.deck().slides().len());
        let mut made = Vec::new();
        for (k, (draft, layout)) in self.drafts.iter().zip(&layouts).enumerate() {
            let (id, part) = new_slide_in(working, &layout.part, Some(start + k), self.language)?;
            let sheets = sheets(working, layout)?;
            Build {
                working: &mut *working,
                slide: id,
                part,
                sheets,
                language: self.language.to_owned(),
                values: self.values,
                kept: Kept::default(),
                images: self.images,
                pictures: self.pictures,
                look: None,
            }
            .build(draft)?;
            made.push(id);
        }
        let deck = working.deck_now()?;
        let layouts = deck.layouts().map_err(|e| internal(&e))?;
        let slides: Vec<Value> = made.iter().map(|id| listed(&deck, &layouts, *id)).collect();
        let mut out = Map::new();
        out.insert("slides".into(), Value::from(slides));
        Ok(Value::Object(out))
    }
}

/// The parts a slide on `layout` draws from.
fn sheets(working: &mut Working, layout: &Template) -> Result<Sheets, ToolError> {
    let master = layout.master.clone();
    let presentation = working.deck().presentation().to_owned();
    let theme = working
        .deck()
        .theme_of(master.as_deref().unwrap_or(&layout.part))
        .map(str::to_owned);
    Ok(Sheets {
        theme,
        layout: Some(working.tree(&layout.part)?),
        master: master.map(|m| working.tree(&m)).transpose()?,
        presentation: Some(working.tree(&presentation)?),
        size: working.deck().size(),
    })
}

/// A drafted slide as the reply lists it: its id, position, title and layout.
fn listed(deck: &Deck, layouts: &[Template], id: u32) -> Value {
    let mut entry = Map::new();
    entry.insert("id".into(), Value::from(format!("s:{id}")));
    let n = deck.slides().iter().position(|s| s.id == id);
    entry.insert("n".into(), Value::from(n.map_or(0, |n| n + 1)));
    let slide = deck.slide(id);
    let title = slide.and_then(|s| super::title_of(deck, s));
    entry.insert("title".into(), title.map_or(Value::Null, Value::from));
    let layout = slide
        .and_then(|s| s.layout.as_ref())
        .and_then(|part| layouts.iter().find(|l| &l.part == part))
        .map(|l| Value::from(l.name.clone()));
    entry.insert("layout".into(), layout.unwrap_or(Value::Null));
    Value::Object(entry)
}
