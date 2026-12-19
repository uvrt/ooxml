//! Owns: the redline diff of one slide against its base version ([`SlideDiff::of`]) and its
//! marks put on a changed slide's copy ([`SlideDiff::applied`], [`Diff`], the
//! [`super::ChangedSlide`] a save hands [`super::with_copies`]).
//!
//! - Shapes are paired by their local ids ([`crate::ids::ShapeIndex`]), the rest by
//!   [`crate::matching::match_shapes`] (placeholder, name, kind and position); a group's
//!   members the same way within the pair ([`shapes`]).
//! - A text body whose text changed is marked word by word
//!   ([`ooxml_drawingml::redline::marked_body`]); a shape only the new version has is marked
//!   inserted whole and named on a label line ("Added: picture 'Logo'"); one only the base
//!   has is not drawn again, only named ("Removed: shape 'Note'").
//! - A table's rows and columns are aligned by their texts and marked cell by cell, rows and
//!   columns the base had put back struck ([`table`]); a table that cannot be aligned is
//!   named on a line instead.
//! - The notes page's body, a chart's title (in the copy's own chart part) are marked; a
//!   chart's data, a SmartArt's texts, a picture's image, the slide's design are lines
//!   ([`parts`]); shapes changed in formatting or position only are named on one line.
//! - "Moved from N" where the slide also changed and its place among the slides both
//!   versions have changed ([`Diff::between`]).
//!
//! A diff with no marks and no lines is empty: the slide gets no copy.
//!
//! Must not: decide which slides to compare (`super::plan`), or list, hide or label a copy
//! (`super::with_copies`).

mod parts;
mod shapes;
mod table;

use super::{ChangedSlide, Slide};
use crate::{Deck, SlidesError};
use ooxml_opc::Package;
use ooxml_xml::{Element, Tree};
use std::collections::BTreeSet;
use std::sync::Arc;

/// What one changed slide's copy shows: the marks to put on it and the label's lines.
#[derive(Debug, Clone, Default)]
pub struct SlideDiff {
    /// Shapes of the new version replaced, by their index path (the copy's are the same).
    shapes: Vec<(Vec<usize>, Element)>,
    /// Charts' parts replaced, by the relationship id the slide names them with.
    charts: Vec<(String, Element)>,
    /// The notes page's body placeholder's new text body.
    notes: Option<Element>,
    /// The label's lines.
    lines: Vec<String>,
}

impl SlideDiff {
    /// The diff of the slide `now` against `base`; `moved`: its place among the slides both
    /// versions have changed.
    ///
    /// # Errors
    /// A part that cannot be read.
    pub fn of(base: Slide<'_>, now: Slide<'_>, moved: bool) -> Result<SlideDiff, SlidesError> {
        let mut diff = SlideDiff::default();
        let design = parts::design_changed(base, now)?;
        let mut found = shapes::compare(base, now)?;
        let notes = parts::notes(base, now)?;
        diff.shapes = std::mem::take(&mut found.shapes);
        diff.charts = std::mem::take(&mut found.charts);
        let shown = !diff.shapes.is_empty() || !diff.charts.is_empty() || !found.lines.is_empty();
        let changed = shown || design || !found.formatted.is_empty() || notes.is_some();
        if design {
            diff.lines.push("Design changed".to_owned());
        }
        if moved && changed {
            diff.lines.push(format!("Moved from {}", base.number));
        }
        diff.lines.append(&mut found.lines);
        if !found.formatted.is_empty() {
            diff.lines
                .push(format!("Formatting/position changed: {}", found.formatted.join(", ")));
        }
        if let Some(body) = notes {
            diff.notes = body;
            diff.lines.push("Notes changed".to_owned());
        }
        Ok(diff)
    }

    /// Whether it shows nothing: no marks, no lines.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty() && self.charts.is_empty() && self.notes.is_none() && self.lines.is_empty()
    }

    /// The label's lines.
    #[must_use]
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// `package` with its marks put on the copy `copy` (made from the new version's slide).
    ///
    /// # Errors
    /// A copy without a shape, a chart or a notes page the new version's slide has; a part
    /// that is not XML.
    pub fn applied(&self, package: Package, copy: &str) -> Result<Package, SlidesError> {
        let mut package = package;
        if !self.shapes.is_empty() {
            let tree = tree_of(&package, copy)?;
            let mut root = tree.root().as_ref().clone();
            for (path, shape) in &self.shapes {
                let found = crate::reshape::node_path(&root, path)
                    .and_then(|nodes| crate::reshape::replaced_at(&root, &nodes, shape.clone()));
                root =
                    found.ok_or_else(|| SlidesError::Unwritable(format!("{copy} has no shape at {path:?} to mark")))?;
            }
            package = package.with_tree(copy, tree.with_root(Arc::new(root)))?;
        }
        let rels = package.relationships(copy)?;
        for (rid, chart) in &self.charts {
            let part = rels
                .get(rid)
                .and_then(|r| r.target_part.clone())
                .ok_or_else(|| SlidesError::Unwritable(format!("{copy} has no chart {rid} to mark")))?;
            let tree = tree_of(&package, &part)?;
            package = package.with_tree(&part, tree.with_root(Arc::new(chart.clone())))?;
        }
        if let Some(body) = &self.notes {
            package = parts::with_notes_body(&package, copy, body)?;
        }
        Ok(package)
    }
}

/// The part's tree.
fn tree_of(package: &Package, part: &str) -> Result<Tree, SlidesError> {
    package
        .tree(part)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{part} is not XML")))
}

/// The redline diff a save marks changed slides' copies with ([`super::ChangedSlide`]).
#[derive(Debug, Clone, Default)]
pub struct Diff {
    /// The new version's slides whose place among the slides both versions have changed.
    moved: BTreeSet<u32>,
}

impl Diff {
    /// The diff of the version `now` against `base`.
    ///
    /// # Errors
    /// A deck that cannot be read.
    pub fn between(now: &Package, base: &Package) -> Result<Diff, SlidesError> {
        let (now, base) = (Deck::read(now.clone())?, Deck::read(base.clone())?);
        Ok(Diff {
            moved: moved(&now, &base),
        })
    }

    /// The diff with the slides `moved` (their place among the slides both versions have
    /// changed).
    pub(super) fn from_moved(moved: BTreeSet<u32>) -> Diff {
        Diff { moved }
    }

    /// The diff of `now`'s slide against `base`'s.
    ///
    /// # Errors
    /// As [`SlideDiff::of`].
    pub fn slide(&self, base: Slide<'_>, now: Slide<'_>) -> Result<SlideDiff, SlidesError> {
        SlideDiff::of(base, now, self.moved.contains(&now.id))
    }
}

impl ChangedSlide for Diff {
    fn marked(
        &self,
        package: Package,
        copy: &str,
        base: Slide<'_>,
        now: Slide<'_>,
    ) -> Result<(Package, Vec<String>), SlidesError> {
        let diff = self.slide(base, now)?;
        let package = diff.applied(package, copy)?;
        Ok((package, diff.lines))
    }
}

/// The slides of `now` both versions have that moved: among the slides both have, the one
/// before it and the one after it are both others than in the base (a slide the others only
/// shifted past keeps one of its neighbours).
pub(super) fn moved(now: &Deck, base: &Deck) -> BTreeSet<u32> {
    let was: BTreeSet<u32> = base.slides().iter().map(|s| s.id).collect();
    let is: BTreeSet<u32> = now.slides().iter().map(|s| s.id).collect();
    let common = |deck: &Deck, other: &BTreeSet<u32>| -> Vec<u32> {
        deck.slides()
            .iter()
            .map(|s| s.id)
            .filter(|id| other.contains(id))
            .collect()
    };
    let (old, new) = (common(base, &is), common(now, &was));
    let neighbours = |list: &[u32], id: u32| {
        let at = list.iter().position(|s| *s == id);
        let before = at.and_then(|k| k.checked_sub(1)).and_then(|k| list.get(k)).copied();
        let after = at.and_then(|k| list.get(k + 1)).copied();
        (before, after)
    };
    new.iter()
        .copied()
        .filter(|&id| {
            let ((b0, a0), (b1, a1)) = (neighbours(&old, id), neighbours(&new, id));
            b0 != b1 && a0 != a1
        })
        .collect()
}

/// A shape's name for a line: `'Title 1'`, or its kind where it has none.
pub(super) fn named(element: &Element) -> String {
    let name = ooxml_xml::view::elements(element)
        .find(|e| ooxml_xml::view::local(e).starts_with("nv"))
        .and_then(|nv| ooxml_xml::view::child(nv, "cNvPr"))
        .and_then(|p| ooxml_xml::view::attr(p, "name"))
        .filter(|n| !n.is_empty());
    match name {
        Some(name) => format!("'{name}'"),
        None => kind_word(element).to_owned(),
    }
}

/// A shape's kind as a line names it.
pub(super) fn kind_word(element: &Element) -> &'static str {
    match crate::matching::kind_of(element) {
        "smartart" => "SmartArt",
        "graphic_frame" => "graphic frame",
        other => other,
    }
}

#[cfg(test)]
mod tests;
