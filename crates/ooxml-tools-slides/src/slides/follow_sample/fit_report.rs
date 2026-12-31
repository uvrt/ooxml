//! Owns: `ppt_follow_sample`'s fit report, as pptx-agent 0.1.27's: each copy's problems
//! measured before and after following (text that overflows, collisions, shapes past the
//! slide's edge, as `ppt_check` finds them: `ooxml_slides_layout::checks`), and the new ones
//! under the copy's `overflows`, by `ppt_check`'s kinds -- `text`, `overlap`, `off_slide`.
//!
//! Must not: measure (`crate::checks`) or follow.

use crate::checks::{covered, measured_slide, Measuring};
use crate::read::sheet::Sheet;
use crate::read::template_ids::TemplateIds;
use ooxml_base::pyfmt::round2;
use ooxml_slides::{Deck, SlideEntry, EMU_PER_POINT};
use ooxml_slides_layout::checks::{slide_report_with, Problem};
use serde_json::{json, Value};

/// What tells one problem from another: its kind, shape, other shape and detail.
type Key = (&'static str, String, Option<String>, Option<&'static str>);

/// One slide's problems, each by its key, in the order the check finds them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Problems(Vec<(Key, Value)>);

/// The problems of the slide `entry` of `deck` as `measuring` measures it (0.1's
/// `_problems` of one slide); none where the slide cannot be resolved.
#[must_use]
pub fn slide_problems(deck: &Deck, entry: &SlideEntry, measuring: Measuring<'_>) -> Problems {
    let (width, height) = deck.size();
    #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
    let size = (width as f64, height as f64);
    let ids = Sheet::of(deck, &entry.part).map(|sheet| sheet.addresses(entry.id));
    let ids = ids.unwrap_or_default();
    let found = measured_slide(deck, entry, measuring, |fitting, slide, context| {
        let report = slide_report_with(fitting, slide, context, size, false);
        let covered = covered::of_slide((deck, entry), (slide, context), fitting, &report, &ids);
        (report.problems, covered)
    });
    let (problems, covered) = found.unwrap_or_default();
    let id = |path: &Vec<usize>| ids.get(path).cloned().unwrap_or_default();
    let mut out: Vec<(Key, Value)> = Vec::new();
    let mut add = |(key, entry): (Key, Value)| {
        // a key met again keeps its place with the later problem, as a dict does
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = entry,
            None => out.push((key, entry)),
        }
    };
    for problem in &problems {
        add(match problem {
            Problem::Overflow { path, fit } => (
                ("text", id(path), None, None),
                json!({"shape": id(path), "kind": "text", "by": points(fit.overflow),
                       "why": "its text no longer fits after following"}),
            ),
            Problem::Overlap {
                detail, shape, other, ..
            } => (
                ("overlap", id(shape), Some(id(other)), Some(detail.name())),
                json!({"shape": id(shape), "kind": "overlap", "with": id(other),
                       "why": "it overlaps another shape after following"}),
            ),
            // (by the table: other cells under the same shape are no new problem)
            Problem::OverCells(over) => (
                (
                    "overlap",
                    id(&over.shape),
                    Some(id(&over.table)),
                    Some(over.detail.name()),
                ),
                json!({"shape": id(&over.shape), "kind": "overlap", "with": id(&over.table),
                       "why": "it lies over the text of a table's cells after following"}),
            ),
            Problem::OffSlide { path, past, rows, .. } => (
                ("off_slide", id(path), None, rows.map(|_| "rows")),
                json!({"shape": id(path), "kind": "off_slide", "by": points(*past),
                       "why": "it runs past the slide's edge after following"}),
            ),
        });
    }
    let templates = TemplateIds::new(deck);
    for on in covered {
        let other = on.other(deck, &templates);
        let entry = json!({"shape": on.shape, "kind": "overlap", "with": other,
                           "why": "it lies over a text of its layout or master after following"});
        add((("overlap", on.shape, other, Some(on.detail.name())), entry));
    }
    Problems(out)
}

/// The problems `after` has that `before` did not, as a copy's `overflows` lists them.
#[must_use]
pub fn new_problems(before: &Problems, after: &Problems) -> Vec<Value> {
    after
        .0
        .iter()
        .filter(|(key, _)| before.0.iter().all(|(old, _)| old != key))
        .map(|(_, entry)| entry.clone())
        .collect()
}

/// EMU as points, two decimals (0.1's `_points`).
fn points(emu: i64) -> f64 {
    #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
    let points = emu as f64 / EMU_PER_POINT;
    round2(points)
}
