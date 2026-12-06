//! Owns: rich text as a cell is written with it (ooxml-edit's `RichText`, `_rich_item` and
//! `_run_properties`): a string item of runs (ECMA-376 Part 1, 18.4.4 `r`), each run given
//! the cell's whole font as its properties (`rPr`: the `font` of the cell's format, `name`
//! as `rFont`) with bold, italic and strikethrough added where the run asks, in the order
//! Excel writes them. Measured (Excel for Mac 16.106; set-cells-excel.json, 2026-12-06): a
//! run whose `rPr` holds only `<b/>` shows in Excel's default font, not the cell's; a run
//! with the whole font keeps the cell's look, and Excel's save keeps it. A workbook without
//! cell formats has no font to copy: a run is then given only its marks.
//!
//! Must not: read Markdown (the caller gives the runs).

use super::nodes::{element, text_element};
use crate::SML_NS;
use ooxml_xml::{Element, Node, QName};
use std::sync::Arc;

/// Text with its marks: one run of a cell's rich text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RichRun {
    /// Its characters.
    pub text: String,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Struck through.
    pub strike: bool,
}

/// The run properties in the order Excel writes them: CT_Font's sequence (18.8.22) with
/// `rFont` for `name`.
const RUN_ORDER: [&str; 15] = [
    "b",
    "i",
    "strike",
    "condense",
    "extend",
    "outline",
    "shadow",
    "u",
    "vertAlign",
    "sz",
    "color",
    "rFont",
    "family",
    "charset",
    "scheme",
];

/// A boolean property's value (ST_Boolean `val`, true when left out).
fn on(node: &Element) -> bool {
    matches!(
        node.attribute(None, "val").map(|v| v.trim().to_lowercase()).as_deref(),
        None | Some("1" | "true")
    )
}

/// The string item `runs` are written as under `parent` (for its namespace prefix), each
/// with `font` (the cell format's) and its marks.
pub(crate) fn rich_item(parent: &Element, font: Option<&Element>, runs: &[RichRun]) -> Element {
    let children = runs
        .iter()
        .map(|run| {
            let mut parts = Vec::new();
            if let Some(properties) = run_properties(parent, font, run) {
                parts.push(Node::Element(Arc::new(properties)));
            }
            parts.push(Node::Element(Arc::new(text_element(parent, &run.text))));
            Node::Element(Arc::new(element(parent, "r", &[], parts)))
        })
        .collect();
    element(parent, "si", &[], children)
}

/// A run's `rPr`: the cell's `font` with the run's marks added; `None` for an unmarked run
/// when there is no font.
fn run_properties(parent: &Element, font: Option<&Element>, run: &RichRun) -> Option<Element> {
    let mut marks = [("b", run.bold), ("i", run.italic), ("strike", run.strike)];
    let mut found: Vec<(&str, Element)> = Vec::new();
    for child in font.into_iter().flat_map(|f| f.child_elements()) {
        if child.name().namespace() != Some(SML_NS) {
            continue;
        }
        let local = child.name().local();
        if let Some(mark) = marks.iter_mut().find(|(m, _)| *m == local) {
            mark.1 = mark.1 || on(child);
            continue;
        }
        let local = if local == "name" { "rFont" } else { local };
        let Some(ordered) = RUN_ORDER.iter().find(|o| **o == local) else {
            continue;
        };
        if found.iter().any(|(l, _)| l == ordered) {
            continue;
        }
        let renamed = Element::new(
            Arc::new(QName::new(child.name().prefix(), ordered, Some(SML_NS))),
            child.namespaces().to_vec(),
            child.attributes().to_vec(),
            child.children().iter().cloned().collect(),
        );
        found.push((ordered, renamed));
    }
    for (local, set) in marks {
        if set {
            found.push((local, element(parent, local, &[], Vec::new())));
        }
    }
    if found.is_empty() {
        return None;
    }
    let ordered = RUN_ORDER
        .iter()
        .filter_map(|o| found.iter().find(|(l, _)| l == o))
        .map(|(_, e)| Node::Element(Arc::new(e.clone())))
        .collect();
    Some(element(parent, "rPr", &[], ordered))
}

/// Whether two string items hold the same runs (`_canonical`, the item's own tag aside).
pub(crate) fn same_item(a: &Element, b: &Element) -> bool {
    let body = |e: &Element| -> Vec<u8> { e.child_elements().flat_map(|c| c.write()).collect() };
    body(a) == body(b)
}
