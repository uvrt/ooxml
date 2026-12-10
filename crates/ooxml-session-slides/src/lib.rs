//! PowerPoint's format of the session (design phase 3, section 3; layer 5.1; phase 4, S1).
//!
//! Owns: [`SlidesFormat`], how a session opens decks and their tools -- detected as
//! pptx-agent detected them, held as packages through the shared store (ids, versions, undo
//! and redo), saved losslessly, summarised as pptx-agent's `open_document` summarised them --
//! and one open deck as the session holds it ([`SlidesDoc`], its versions [`DeckDoc`]s: the
//! package and the ids seen since it was opened), whose tool calls run their
//! handlers on the deck at the version the call reads ([`SlidesCall`]), their edits committed
//! through the store (or a host's batch's transaction) as [`DeckChange`]s; and the definitions
//! a session of decks serves ([`exports`]).
//!
//! Must not: hold a session's table of documents or dispatch a call (`ooxml-session` does),
//! implement a tool's logic (`ooxml-tools-slides` does), or depend on `ooxml-host`.
#![forbid(unsafe_code)]

mod arrival;
mod call;
mod check_memo;
mod deck_reads;
mod drawing;
mod editor;
mod feed;
mod field_key;
mod format;
mod model;
mod new_deck;
mod refresh;
mod sheet_patch;
mod undo_scope;

pub use call::SlidesCall;
pub use format::{SlidesDoc, SlidesFormat};
pub use model::{DeckChange, DeckDoc, DeckError, DeckKey, Landing, Merge};

use ooxml_session::{DocKind, Format, Registry};
use std::sync::Arc;

/// The definitions a session of decks serves (as [`Registry::export`]), with the
/// application's asset catalogue where `assets` (`ppt_add_picture` taking `asset`, and the
/// catalogue's search tool, `ppt_find_asset`, after the others).
#[must_use]
pub fn exports(assets: bool) -> Vec<serde_json::Value> {
    let format = SlidesFormat {
        assets,
        ..SlidesFormat::default()
    };
    let formats: Vec<Arc<dyn Format>> = vec![Arc::new(format.clone())];
    let mut out = Registry::of(&formats).export(DocKind::Pptx);
    if let Some(search) = format.asset_search() {
        out.push(search.spec().export(Some(&[DocKind::Pptx.as_str()])));
    }
    out
}
