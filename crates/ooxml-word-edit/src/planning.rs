//! Owns: what a tool plans its edit from, read in the edit's transaction on the version the
//! edit is applied to, with what it depends on recorded there: the one place a text occurs
//! ([`anchor_in`], as [`crate::anchor`] finds it), the reads of a find the caller made on the
//! transaction's version itself ([`read_matching`], [`read_pattern`], [`read_ranges`]), what a
//! find's scope holds ([`read_scope`]), a heading's section ([`section_in`]) and
//! the body's last block ([`last_block_in`], what `end` is after) and a theme colour's value
//! ([`theme_colour_in`]). A commit meanwhile that
//! changes what was read is a conflict, and the plan is made again where the edit is
//! prepared again -- never applied as worked out on the version before that commit.
//!
//! Must not: change anything.

use crate::doc::{Key, WordDoc};
use crate::find::{HoldsMatch, Literal, Pattern};
use crate::format::ThemeColours;
use crate::text_range::{anchor_range, range_id};
use crate::Result;
use ooxml_store::Txn;
use ooxml_word_model::address::{scope_paragraphs, Address};
use ooxml_word_model::docx::controls::controls;
use ooxml_word_model::docx::outline::body_blocks;
use ooxml_word_model::docx::Docx;
use ooxml_word_model::ids::Entry;
use std::sync::Arc;

/// The one place `text` occurs on the transaction's version, as a range id ([`crate::anchor`]:
/// every story's paragraphs, or the paragraphs `within` holds; case-sensitive, not across
/// paragraphs), its reads recorded in `tx` ([`read_matching`], [`read_ranges`]).
///
/// # Errors
/// As [`crate::anchor`]'s.
pub fn anchor_in(tx: &mut Txn<'_, WordDoc>, text: &str, within: Option<&str>) -> Result<String> {
    let docx = tx.doc().docx()?;
    let pattern = Literal::new(text, true, false, "")?;
    // read before the find: a refusal (found nowhere, or more than once) reads it too
    tx.read_where(Arc::new(HoldsMatch::new(Arc::new(pattern.clone()))));
    let found = anchor_range(tx.doc(), &docx, (&pattern, text), within).map(|r| range_id(&r))?;
    read_paragraphs(tx, &docx, [found.as_str()]);
    Ok(found)
}

/// Record in `tx` that a plan read where `text` occurs (case-sensitive, within paragraphs):
/// every paragraph that holds a match where a commit is applied, by condition -- so a write
/// that makes a match is a conflict. With [`read_ranges`] of what it found, a write that
/// takes a found match away or moves it is one too.
///
/// # Errors
/// `nothing to find` for empty text.
pub fn read_matching(tx: &mut Txn<'_, WordDoc>, text: &str) -> Result<()> {
    read_pattern(tx, Arc::new(Literal::new(text, true, false, "")?));
    Ok(())
}

/// [`read_matching`] of any pattern (a regular expression the tool layer matches): every
/// paragraph that holds a match of `pattern` where a commit is applied, by condition.
pub fn read_pattern(tx: &mut Txn<'_, WordDoc>, pattern: Arc<dyn Pattern>) {
    tx.read_where(Arc::new(HoldsMatch::new(pattern)));
}

/// Record in `tx` that a plan read what `within` holds (any form a find's scope takes: a
/// story, a block or span, a row, a cell, a section, a bookmark, a range): each of its
/// paragraphs by key -- a block put into the scope is put beside one of them, writing its
/// key, so a commit that changes what the scope holds is a conflict. A story read whole is
/// its part.
///
/// # Errors
/// `within`'s refusal; when a story part is not XML.
pub fn read_scope(tx: &mut Txn<'_, WordDoc>, within: &Address) -> Result<()> {
    let docx = tx.doc().docx()?;
    if let Some(story) = docx.story(within.as_str()) {
        tx.read(Key::part(story.part.as_str()));
        return Ok(());
    }
    let (story, places) = scope_paragraphs(&docx, within).map_err(crate::EditError::Address)?;
    for k in places {
        if let Some(paragraph) = story.ids.paragraphs().get(k) {
            tx.read(Key::block(story.part.as_str(), paragraph.id.as_str()));
        }
    }
    Ok(())
}

/// Record in `tx` the paragraphs the range ids `ranges` start and end in (`p:A@4:11`,
/// `p:A@3..p:B@8`), by key.
///
/// # Errors
/// When a story part is not XML.
pub fn read_ranges<'a>(tx: &mut Txn<'_, WordDoc>, ranges: impl IntoIterator<Item = &'a str>) -> Result<()> {
    let docx = tx.doc().docx()?;
    read_paragraphs(tx, &docx, ranges);
    Ok(())
}

/// The ids of the heading `heading`'s section on the transaction's version
/// ([`crate::section_blocks`]), recorded in `tx` as read: each block of it by key -- a block
/// put into it is put beside one of them, writing its key --, the block after it (whether it
/// is a heading that ends the section), and the styles part (which styles are headings).
///
/// # Errors
/// As [`crate::section_blocks`]'.
pub fn section_in(tx: &mut Txn<'_, WordDoc>, heading: &str) -> Result<Vec<String>> {
    let ids = crate::section_blocks(tx.doc(), heading)?;
    let docx = tx.doc().docx()?;
    let blocks = body_ids(&docx);
    let after = ids
        .last()
        .and_then(|last| blocks.iter().position(|b| b == last))
        .and_then(|k| blocks.get(k + 1));
    for id in ids.iter().chain(after) {
        tx.read(Key::block(docx.main.as_str(), id.as_str()));
    }
    let styles = ooxml_word_model::parts::related(tx.doc().package(), &docx.main, crate::styles::REL_STYLES);
    if let Ok(Some(styles)) = styles {
        tx.read(Key::part(styles.as_str()));
    }
    Ok(ids)
}

/// The id of the body's last block on the transaction's version (what `end` is after; none
/// in an empty body), recorded in `tx` as read: a block put after it writes its key, so an
/// append meanwhile is a conflict and the edit lands after it, in the order of the commits.
/// An empty body, or a last block not named by a durable id (custom XML, a control named
/// by condition), has no block key a splice there writes -- nor does a splice write the
/// part's or the root's key -- so it reads everything (lane fix-move-read-2).
///
/// # Errors
/// When the body is not XML.
pub fn last_block_in(tx: &mut Txn<'_, WordDoc>) -> Result<Option<String>> {
    let docx = tx.doc().docx()?;
    let blocks = body_blocks(&docx, &controls(&docx));
    match blocks.last().and_then(|b| b.id.as_deref()) {
        Some(id) if crate::address_keys::names_by_id(id) => tx.read(Key::block(docx.main.as_str(), id)),
        _ => tx.read_everything(),
    }
    Ok(blocks.into_iter().filter_map(|b| b.id).next_back())
}

/// The ids of the body's top-level blocks, in order (docx-agent's `blocks()` ids).
fn body_ids(docx: &Docx) -> Vec<String> {
    body_blocks(docx, &controls(docx))
        .into_iter()
        .filter_map(|b| b.id)
        .collect()
}

/// The keys of the paragraphs the range ids `ranges` start and end in (`p:A@4:11`,
/// `p:A@3..p:B@8`), read in `tx`.
fn read_paragraphs<'a>(tx: &mut Txn<'_, WordDoc>, docx: &Docx, ranges: impl IntoIterator<Item = &'a str>) {
    for range in ranges {
        for end in range.split("..") {
            let id = end.split('@').next().unwrap_or(end);
            let part = docx
                .parts
                .iter()
                .find(|story| matches!(story.ids.get(id), Some(Entry::Paragraph(_))));
            if let Some(story) = part {
                tx.read(Key::block(story.part.as_str(), id));
            }
        }
    }
}

/// The value of the theme colour `name` (one of Word's `w:themeColor` names, as
/// [`crate::theme_color_name`] gives it) on the transaction's version, as docx-agent's
/// `_theme_color` reads it: `RRGGBB` upper-cased, or `None` where the theme gives none. The
/// theme and settings parts read are recorded in `tx`.
///
/// # Errors
/// When the main part's relationships, the theme or the settings cannot be read.
pub fn theme_colour_in(tx: &mut Txn<'_, WordDoc>, name: &str) -> Result<Option<String>> {
    let docx = tx.doc().docx()?;
    let (theme, settings) = ThemeColours::parts(tx.doc(), &docx)?;
    for part in theme.iter().chain(settings.iter()) {
        tx.read(Key::part(part.as_str()));
    }
    Ok(ThemeColours::read(tx.doc(), &docx)?.value(name))
}
