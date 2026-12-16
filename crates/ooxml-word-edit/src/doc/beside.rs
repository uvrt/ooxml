//! Owns: the keys of the blocks beside the place a splice's inverse puts removed children
//! back ([`beside`]). An edit's splice that only adds children is keyed with its neighbours
//! (`sink::stretch`): a transaction that read which block follows or precedes one (an
//! insertion's "is the anchor last", a tracked deletion's join) conflicts with it. The
//! inverse of a splice that only removed children adds them back, so an undo putting a
//! deleted block back is keyed so too; else a transaction prepared before the undo commits
//! by rebase on what it read beside the gap, and its step records reads a serial run would
//! not (p5-flake: the undo seeds' `Entangled`).
//!
//! Must not: key anything but blocks of the story index (a part with none adds no key), or
//! decide where the children go back (the patch does).

use super::{Key, WordDoc};
use ooxml_word_model::docx::{at_path, Docx};
use ooxml_xml::Patch;

/// The keys of the nearest blocks before and after the children `patch` (made on `doc`)
/// removes, in `part`: where its inverse puts them back. Empty where the patch inserts
/// anything (a replacement is keyed with what it replaces), removes nothing, or `part` is
/// not a story.
pub(super) fn beside(doc: &WordDoc, part: &str, patch: &Patch) -> Vec<Key> {
    if patch.removed().is_empty() || !patch.inserted().is_empty() {
        return Vec::new();
    }
    let Ok(docx) = doc.docx() else {
        return Vec::new();
    };
    // the patch's parent counts the root element first; the index's paths start below it
    let Some(parent) = patch.parent().0.split_first().and_then(|(_, below)| {
        below
            .iter()
            .map(|&k| u32::try_from(k).ok())
            .collect::<Option<Vec<u32>>>()
    }) else {
        return Vec::new();
    };
    let Some(count) = children(&docx, part, &parent) else {
        return Vec::new();
    };
    let (start, end) = (patch.start(), patch.start() + patch.removed().len());
    let mut keys = Vec::new();
    let before = (0..start).rev().find_map(|k| blocks_at(&docx, part, &parent, k));
    let after = (end..count).find_map(|k| blocks_at(&docx, part, &parent, k));
    keys.extend(before.into_iter().flatten());
    keys.extend(after.into_iter().flatten());
    keys
}

/// How many children the element at `parent` of `part` has.
fn children(docx: &Docx, part: &str, parent: &[u32]) -> Option<usize> {
    let story = docx.part(part)?;
    let root = story.root();
    let element = at_path(root, parent)?;
    Some(element.children().len())
}

/// The keys of the blocks at child `k` of `parent` (its own, a control's too, not those in a
/// table's cells); `None` where it holds none (a bookmark, a section's properties).
fn blocks_at(docx: &Docx, part: &str, parent: &[u32], k: usize) -> Option<Vec<Key>> {
    let story = docx.part(part)?;
    let k = u32::try_from(k).ok()?;
    let (paragraphs, tables) = story.ids.within_stretch(parent, (k, k));
    let blocks: Vec<(usize, &str)> = paragraphs
        .iter()
        .map(|p| (p.path.len(), p.id.as_str()))
        .chain(tables.iter().map(|t| (t.path.len(), t.id.as_str())))
        .collect();
    let depth = blocks.iter().map(|(d, _)| *d).min()?;
    Some(
        blocks
            .into_iter()
            .filter(|(d, _)| *d == depth)
            .map(|(_, id)| Key::block(part, id))
            .collect(),
    )
}
