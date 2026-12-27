//! Owns: a thing found by its label as pptx-agent 0.1's `labels.find_label` finds one (a
//! table's row or column by its text, a slide by its title): its white space collapsed, else
//! loosely; exactly one, else `label_not_found` listing the labels there are.
//!
//! Must not: read a document.

use crate::text::waiting_form;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::py_flat;
use ooxml_tools::fold::loose;
use ooxml_tools::{Failure, ToolError, WayOut};
use std::collections::{BTreeSet, HashMap};

/// The one of `texts` (by position) that reads `label` (0.1's `find_label`; a hit shown as
/// `shown` gives it, the refusal of a text 0.1 could read otherwise `tool`'s): matched with its
/// white space collapsed, else -- where that finds none -- loosely (NFKC, case folded); either
/// pass must find exactly one.
///
/// # Errors
/// `label_not_found` in 0.1's words listing the labels; a text holding characters newer than
/// Unicode 15.0 (where the loose pass could differ from 0.1's) as not supported.
pub(crate) fn find_label(
    label: &str,
    texts: &[String],
    what: &str,
    place: &str,
    shown: &dyn Fn(usize) -> String,
    tool: &str,
) -> Result<usize, ToolError> {
    let candidates: Vec<String> = texts.iter().filter(|t| !t.is_empty()).map(|t| py_flat(t)).collect();
    let plural = format!("{what}s");
    for folding in [false, true] {
        let normalise = |text: &str| {
            let flat = py_flat(text);
            if folding {
                loose(&flat)
            } else {
                Some(flat)
            }
        };
        let Some(wanted) = normalise(label) else {
            return Err(newer_characters(tool));
        };
        let mut hits = Vec::new();
        for (k, text) in texts.iter().enumerate() {
            match normalise(text) {
                Some(have) if have == wanted => hits.push(k),
                Some(_) => {}
                None => return Err(newer_characters(tool)),
            }
        }
        match hits.as_slice() {
            [one] => return Ok(*one),
            [] => {}
            _ => {
                let listed: Vec<String> = hits.iter().map(|&k| shown(k)).collect();
                return Err(label_error(
                    format!(
                        "{place}: {} names {} {plural} ({}); give the position instead, or make the labels unique",
                        repr_str(label),
                        hits.len(),
                        listed.join(", ")
                    ),
                    &candidates,
                ));
            }
        }
    }
    let listed: Vec<String> = candidates.iter().map(|t| repr_str(t)).collect();
    let listed = if listed.is_empty() {
        "unlabelled".to_owned()
    } else {
        listed.join(", ")
    };
    Err(label_error(
        format!("{place}: no {what} {}; the {plural} are {listed}", repr_str(label)),
        &candidates,
    ))
}

/// The labels of a table's rows (or columns), each read from a cell: found by text as
/// [`find_label`] finds them, and following the writes of those cells.
#[derive(Debug, Default)]
pub(crate) struct Labels {
    texts: Vec<String>,
    /// The positions each cell is the label of (a merged cell's: more than one).
    of_cell: HashMap<(usize, usize), Vec<usize>>,
    /// The positions of each text, its white space collapsed.
    of_text: HashMap<String, BTreeSet<usize>>,
}

impl Labels {
    /// The labels `texts`, each read from the cell of `cells` in its place.
    pub(crate) fn new(cells: Vec<(usize, usize)>, texts: Vec<String>) -> Labels {
        let mut out = Labels::default();
        for (k, cell) in cells.into_iter().enumerate() {
            out.of_cell.entry(cell).or_default().push(k);
        }
        for (k, text) in texts.iter().enumerate() {
            out.of_text.entry(py_flat(text)).or_default().insert(k);
        }
        out.texts = texts;
        out
    }

    /// `cell` reads `text` from now on.
    pub(crate) fn written(&mut self, cell: (usize, usize), text: &str) {
        for &k in self.of_cell.get(&cell).into_iter().flatten() {
            let Some(held) = self.texts.get_mut(k) else { continue };
            let old = std::mem::replace(held, text.to_owned());
            if let Some(places) = self.of_text.get_mut(&py_flat(&old)) {
                places.remove(&k);
            }
            self.of_text.entry(py_flat(text)).or_default().insert(k);
        }
    }

    /// The position whose label reads `label`, as [`find_label`] says and refuses.
    ///
    /// # Errors
    /// As [`find_label`].
    pub(crate) fn find(&self, label: &str, what: &str, place: &str, tool: &str) -> Result<usize, ToolError> {
        // (what its first pass answers; everything else is its to say)
        let exact = self.of_text.get(&py_flat(label)).filter(|places| places.len() == 1);
        match exact.and_then(BTreeSet::first) {
            Some(only) => Ok(*only),
            None => find_label(label, &self.texts, what, place, &|k| k.to_string(), tool),
        }
    }
}

/// A label naming nothing, or more than one thing: `label_not_found` with the labels there
/// are (0.1's `LabelError` as its tools map it).
fn label_error(message: String, candidates: &[String]) -> ToolError {
    let error = ToolError::failure(Failure::LabelNotFound, message);
    match WayOut::names(candidates.iter().take(50).cloned()) {
        Some(way_out) => error.with_way_out(way_out),
        None => error,
    }
}

fn newer_characters(tool: &str) -> ToolError {
    waiting_form(tool, "with a label holding characters newer than Unicode 15.0")
}
