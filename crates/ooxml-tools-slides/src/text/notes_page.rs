//! Owns: a slide's speaker notes page: found ([`notes_page`]), its text read ([`notes_text`]), made
//! where a slide has none ([`notes_made`]), written as a plain text ([`write_notes`]).
//!
//! Must not: write a page's text itself (`super::rewrite` does), or address it.

use super::holder::Place;
use super::{facts, missing_slide, rewrite};
use crate::edit::Working;
use ooxml_drawingml::text_edit::NewText;
use ooxml_slides::new_parts::{default_language, notes};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::view::child;
use serde_json::Value;

/// The notes page of `slide` as the edit has left it, where it has one.
pub(crate) fn notes_page(working: &Working, slide: u32) -> Result<Option<String>, ToolError> {
    let deck = working.deck_now()?;
    let slide = deck.slide(slide);
    Ok(slide.and_then(|slide| notes::notes_part(deck.package(), &slide.part)))
}

/// The text of the speaker notes of `slide` as the edit has left them (0.1's notes
/// `TextFrame.text`): empty where it has no notes page.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn notes_text(working: &mut Working, slide: u32) -> Result<String, ToolError> {
    let Some(part) = notes_page(working, slide)? else {
        return Ok(String::new());
    };
    let tree = working.tree(&part)?;
    let root = tree.root();
    Ok(notes::body_path(root)
        .and_then(|path| ooxml_slides::reshape::shape_at(root, &path))
        .map(|shape| facts::body_text(child(shape, "txBody")))
        .unwrap_or_default())
}

/// The speaker notes of `slide` written as `text` (0.1's notes host): its notes page made
/// first where it has none, with the deck's notes master where it has none
/// (`ooxml_slides::new_parts::notes`). Its notes page's part.
///
/// # Errors
/// As [`Working::tree`]; a notes page without a notes placeholder, as 0.1 refuses it.
pub(crate) fn write_notes(working: &mut Working, slide: u32, text: &str, language: &str) -> Result<String, ToolError> {
    let part = notes_made(working, slide, language)?;
    rewrite(working, Place::Notes(&part), &NewText::Plain(text))?;
    Ok(part)
}

/// The notes page of `slide`, made first where it has none (with the deck's notes master
/// where it has none).
///
/// # Errors
/// As [`write_notes`].
pub(crate) fn notes_made(working: &mut Working, slide: u32, language: &str) -> Result<String, ToolError> {
    let deck = working.deck_now()?;
    let package = deck.package();
    let Some(number) = deck.slides().iter().position(|s| s.id == slide) else {
        // (another writer took the slide out since the call read the deck)
        return Err(missing_slide(
            &deck,
            &slide.to_string(),
            &format!("s:{slide}"),
            "target",
        ));
    };
    let slide_part = deck.slides().get(number).map(|s| s.part.clone()).unwrap_or_default();
    let language = default_language(package, deck.presentation(), Some(language));
    let (after, part) = notes::add_notes(
        package,
        deck.presentation(),
        &slide_part,
        number + 1,
        &language,
        deck.size(),
    )
    .map_err(|e| {
        ToolError::refusal(
            Refusal::InvalidArguments,
            e.to_string(),
            WayOut::one(Value::from("describe")),
        )
    })?;
    working.adopt(&after)?;
    Ok(part)
}
