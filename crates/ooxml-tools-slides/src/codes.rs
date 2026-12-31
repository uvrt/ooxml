//! Owns: the references to a value (`{{d:x/#1/y}}`) that stand on a slide as text: found in the
//! texts of its shapes and table cells and in its speaker notes ([`of_slide`]) and told by the
//! checks (`unresolved_references`, [`list`]). One written as text (`\{{d:x/#1/y}}`) looks the same
//! and is told as well: the note says so.
//!
//! Must not: resolve a reference, or tell of braces that name no source.

use crate::slide_refs::PREFIX;
use crate::text::facts::body_text;
use ooxml_opc::Package;
use ooxml_slides::new_parts::notes;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::table::{own_cells, table_of};
use ooxml_slides::{ShapeIndex, SlideEntry, SlidesError};
use ooxml_tools::datasets::DATASET_PREFIX;
use ooxml_tools::references::references;
use ooxml_xml::view::{child, elements, local};
use ooxml_xml::{Element, Node};
use serde_json::{Map, Value};

/// The entries.
pub(crate) const NAME: &str = "unresolved_references";
/// At most this many in one reply.
const LISTED: usize = 12;
const NOTE: &str = "unresolved_references: [place, code]: a code or literal text. For its value write that text again (ppt_set_text puts it in)";

/// A reference that stands as text: its shape's, cell's or notes' address, and the code.
pub(crate) type Left = (String, String);

/// The references in `text`, each once.
fn codes(text: &str) -> Vec<String> {
    if !text.contains("{{") {
        return Vec::new();
    }
    let known = [DATASET_PREFIX, "t:", PREFIX].map(str::to_owned);
    let mut out: Vec<String> = Vec::new();
    for (reference, _) in references(text, &known) {
        let code = format!("{{{{{}}}}}", reference.inside);
        if !out.contains(&code) {
            out.push(code);
        }
    }
    out
}

/// Whether a text below `element` has an opening brace: a look at each text, far cheaper than
/// reading the texts of a slide's shapes (a code's two braces may be in two runs).
fn braced(element: &Element) -> bool {
    let mut left = vec![element];
    while let Some(element) = left.pop() {
        let texts = element.children().iter().filter_map(|n| match n {
            Node::Text(text) => Some(text),
            _ => None,
        });
        if local(element) == "t" && texts.into_iter().any(|text| text.contains('{')) {
            return true;
        }
        left.extend(elements(element));
    }
    false
}

/// The references in the text of `shape`, or of each of its table's cells: after its address, and which.
fn in_shape(shape: &Element) -> Vec<(String, String)> {
    let cells = table_of(shape).into_iter().flat_map(own_cells);
    let cells = cells.map(|((row, column), cell)| (format!("/cell{row},{column}"), cell));
    std::iter::once((String::new(), shape))
        .chain(cells)
        .flat_map(|(at, holder)| {
            let found = codes(&body_text(child(holder, "txBody")));
            found.into_iter().map(move |code| (at.clone(), code))
        })
        .collect()
}

/// The references in the speaker notes page `part`.
fn in_notes(package: &Package, part: &str) -> Result<Vec<String>, SlidesError> {
    let Some(tree) = package.tree(part)? else {
        return Ok(Vec::new());
    };
    let body = notes::body_path(tree.root()).and_then(|path| shape_at(tree.root(), &path));
    Ok(body.map_or_else(Vec::new, |body| codes(&body_text(child(body, "txBody")))))
}

/// The references that stand as text on the slide `entry` and in its notes,
/// at the places `told` asks for.
///
/// # Errors
/// A part that is not XML.
pub(crate) fn of_slide(
    package: &Package,
    entry: &SlideEntry,
    told: &dyn Fn(&str) -> bool,
) -> Result<Vec<Left>, SlidesError> {
    let mut out = Vec::new();
    let Some(tree) = package.tree(&entry.part)? else {
        return Ok(out);
    };
    let root = tree.root();
    let index = braced(root).then(|| ShapeIndex::of_part(root));
    for indexed in index.iter().flat_map(|index| index.shapes()) {
        let shape = shape_at(root, &indexed.path).filter(|shape| braced(shape));
        let found = shape.map(in_shape).unwrap_or_default();
        let placed = found
            .into_iter()
            .map(|(at, code)| (format!("{}.{}{at}", entry.id, indexed.local), code));
        out.extend(placed.filter(|(at, _)| told(at)));
    }
    let at = format!("{}/notes", entry.id);
    if let Some(part) = notes::notes_part(package, &entry.part).filter(|_| told(&at)) {
        let found = in_notes(package, &part)?;
        out.extend(found.into_iter().map(|code| (at.clone(), code)));
    }
    Ok(out)
}

/// `left` in `out`: at most [`LISTED`], how many more, and what it means; nothing of none.
pub(crate) fn list(left: &[Left], out: &mut Map<String, Value>) {
    if left.is_empty() {
        return;
    }
    let listed = left
        .iter()
        .take(LISTED)
        .map(|(at, code)| Value::from(vec![at.as_str(), code]));
    out.insert(NAME.into(), listed.collect());
    if left.len() > LISTED {
        out.insert(format!("{NAME}_left_out"), Value::from(left.len() - LISTED));
    }
    out.insert(format!("{NAME}_note"), Value::from(NOTE));
}
