//! Owns: `new_document` of a deck as pptx-agent 0.1's handler makes one: the size it names
//! (`16:9`, `4:3`), the session's locale's language for a blank deck, a template blob read as
//! a deck (a macro-enabled one refused), and the reply 0.1 gives of the deck made (its
//! slides, size and layouts).
//!
//! Must not: write a part (`ooxml_slides::new_deck`), or open the deck in the session (the
//! host does).

use ooxml_base::pyfmt::{repr_str, round2};
use ooxml_opc::Package;
use ooxml_session::{NewDocument, OpenEnv};
use ooxml_slides::new_deck::{blank, from_template, macro_enabled, NewDeck};
use ooxml_slides::new_parts::FALLBACK_LANGUAGE;
use ooxml_slides::slide_size::SIZES;
use ooxml_slides::{Deck, EMU_PER_POINT};
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{Map, Value};
use std::sync::Arc;

const WHERE: &str = "session-slides:new_document";

/// The bytes of the deck `made` asks for.
///
/// # Errors
/// A size the deck does not name, a template that is no deck or holds macros, at their
/// argument; an internal error where the deck cannot be written.
pub fn new_deck(made: &NewDocument<'_>, env: &OpenEnv<'_>) -> Result<Vec<u8>, ToolError> {
    let size = match made.size {
        None => None,
        Some(name) => Some(SIZES.iter().find(|(n, _)| *n == name).map(|(_, s)| *s).ok_or_else(|| {
            let names: Vec<&str> = SIZES.iter().map(|(n, _)| *n).collect();
            let message = format!("a deck's size is 16:9 or 4:3, not {}", repr_str(name));
            let way_out = WayOut::names(names).unwrap_or_else(|| WayOut::call(made.retry.clone()));
            ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("size")
        })?),
    };
    let new = NewDeck {
        size,
        title: made.title,
        author: made.author,
        created: made.created,
    };
    let limits = &env.context.limits;
    let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
    let Some(template) = made.template else {
        let language = made
            .locale
            .map_or_else(|| FALLBACK_LANGUAGE.to_owned(), |l| l.language.to_string());
        return blank(&new, &language, limits).map_err(|e| internal(&e));
    };
    let refused = |message: String| {
        ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(made.retry.clone())).at("template_blob")
    };
    let deck = Package::open(Arc::from(template), limits)
        .map_err(|e| e.to_string())
        .and_then(|p| Deck::read(p).map_err(|e| e.to_string()))
        .map_err(|e| refused(format!("the blob is not a PowerPoint deck or template: {e}")))?;
    if macro_enabled(&deck) {
        let message = "a macro-enabled template cannot be used: macros are out of scope";
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            message,
            WayOut::call(made.retry.clone()),
        ));
    }
    from_template(&deck, &new).map_err(|e| internal(&e))
}

/// What 0.1 replies of the deck `id` made: `Made d1: a new deck`, and its id, kind, slides,
/// size (points) and layouts by name.
pub fn made_reply(deck: &Deck, id: &str) -> Option<(String, Map<String, Value>)> {
    let (width, height) = deck.size();
    #[allow(clippy::cast_precision_loss)] // slide sides are far below 2^52 EMU
    let points = |emu: i64| Value::from(round2(emu as f64 / EMU_PER_POINT));
    let mut size = Map::new();
    size.insert("w".into(), points(width));
    size.insert("h".into(), points(height));
    let layouts: Vec<Value> = deck.layouts().ok()?.into_iter().map(|l| Value::from(l.name)).collect();
    let mut data = Map::new();
    data.insert("doc".into(), Value::from(id));
    data.insert("kind".into(), Value::from("pptx"));
    data.insert("slides".into(), Value::from(deck.slides().len()));
    data.insert("size".into(), Value::Object(size));
    data.insert("layouts".into(), Value::from(layouts));
    Some((format!("Made {id}: a new deck"), data))
}
