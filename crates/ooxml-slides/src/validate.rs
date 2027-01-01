//! Owns: a deck's structural problems as pptx-agent 0.1's `validate.check()` finds them
//! ([`check`]): what PowerPoint repairs, or refuses, when it is wrong. The package's own
//! (content types, dangling relationships, orphans: `ooxml_opc::problems`, shared with Word),
//! and the deck's: a part that does not parse (`not-well-formed`), an `r:` attribute naming
//! no relationship of its part (`unknown-relationship-id`), an `mc:Ignorable` prefix not
//! declared, children out of their sequence in a slide, layout or master (`child-order`, the
//! generated orders of `ooxml_schema::orders::checked::DECK`), a table whose rows or merges
//! do not fit its grid (`table-grid`), one whose style id is no GUID (`table-style`, not in
//! 0.1: PowerPoint does not open the file), and a slide list or sections that do not resolve or
//! partition (`slide-list`). Each a [`PackageProblem`], sorted, once each.
//!
//! A deck's problems found again after an edit ([`Validator`]): the last version's part and
//! package problems kept, and found again only for the parts that differ from it (a part's
//! with its relationships part's; the package's where a part was added or removed, or the
//! content types or a relationships part changed); what it finds is what [`check`] finds.
//!
//! Must not: change a part, or word a problem otherwise than 0.1 does (`describe` prints them).
//! A `not-well-formed` problem's detail is this parser's message, not libxml2's.

use crate::table::format::has_broken_style_id;
use crate::Deck;
use ooxml_base::pyfmt::repr_str;
use ooxml_opc::name::rels_owner;
pub use ooxml_opc::problems::PackageProblem;
use ooxml_opc::problems::{ignorable_problems, package_problems};
use ooxml_opc::{Package, CONTENT_TYPES_PART};
use ooxml_schema::orders::{checked, NAMESPACES, ORDERS};
use ooxml_xml::orders::Orders;
use ooxml_xml::view::{attr, child, children, elements, local};
use ooxml_xml::Element;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

/// The relationships namespace (`r:id`, `r:embed`...).
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The DrawingML namespace (`a:tbl`).
const DRAWINGML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// The `p:ext` URI of PowerPoint's sections (`p14:sectionLst`).
const SECTIONS_URI: &str = "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}";

/// The parts whose children's order is checked.
const ORDERED_PARTS: [&str; 3] = ["ppt/slides/", "ppt/slideLayouts/", "ppt/slideMasters/"];

/// A deck's orders: the generated tables' parents a deck checks.
static DECK_ORDERS: LazyLock<Orders> = LazyLock::new(|| Orders::new(NAMESPACES, ORDERS, checked::DECK));

/// Every problem `deck` has, sorted, once each.
#[must_use]
pub fn check(deck: &Deck) -> Vec<PackageProblem> {
    Validator::default().check(deck)
}

/// The problems of the last version a [`Validator`] checked: that version, each XML or
/// relationships part's own problems, and the package's.
#[derive(Debug, Default, Clone)]
struct Kept {
    package: Option<Package>,
    parts: HashMap<String, Arc<[PackageProblem]>>,
    found: Arc<[PackageProblem]>,
}

/// A deck's problems found version after version (an open deck's, which its session holds):
/// the last version checked and its part and package problems kept, so that a version finds
/// again only those of the parts that differ from it (`Package::changed_parts`: what the
/// edits between them wrote), a part's with its relationships part's, and the package's
/// where a part was added or removed or the content types or a relationships part changed.
/// A presentation's slide list is checked each time.
#[derive(Debug, Default)]
pub struct Validator(Mutex<Arc<Kept>>);

impl Validator {
    /// Every problem `deck` has, sorted, once each ([`check`]).
    pub fn check(&self, deck: &Deck) -> Vec<PackageProblem> {
        // taken while it is checked: a check of another version meanwhile starts afresh
        let taken = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        let mut kept = Arc::unwrap_or_clone(taken);
        let package = deck.package();
        match kept.package.take() {
            Some(was) => {
                let mut again = BTreeSet::new();
                let mut whole = false;
                for name in package.changed_parts(&was) {
                    whole |= name == CONTENT_TYPES_PART
                        || name.ends_with(".rels")
                        || !package.has_part(&name)
                        || !was.has_part(&name);
                    if let Some(owner) = rels_owner(&name) {
                        again.insert(owner);
                    }
                    again.insert(name);
                }
                for name in again {
                    kept.parts.remove(&name);
                    if checked(&name) && package.has_part(&name) {
                        kept.parts
                            .insert(name.clone(), Arc::from(part_problems(package, &name)));
                    }
                }
                if whole {
                    kept.found = Arc::from(package_problems(package));
                }
            }
            None => {
                kept.parts = package
                    .part_names()
                    .into_iter()
                    .filter(|n| checked(n))
                    .map(|n| {
                        let found = Arc::from(part_problems(package, &n));
                        (n, found)
                    })
                    .collect();
                kept.found = Arc::from(package_problems(package));
            }
        }
        kept.package = Some(package.clone());
        let mut out: Vec<PackageProblem> = kept
            .parts
            .values()
            .chain([&kept.found])
            .flat_map(|found| found.iter().cloned())
            .collect();
        out.extend(slide_list_problems(deck));
        out.sort();
        out.dedup();
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(kept);
        out
    }
}

/// Whether part `name`'s own problems are looked for: an XML or relationships part.
fn checked(name: &str) -> bool {
    name.ends_with(".xml") || name.ends_with(".rels")
}

fn problem(code: &'static str, part: &str, detail: impl Into<String>) -> PackageProblem {
    PackageProblem {
        code,
        part: part.to_owned(),
        detail: detail.into(),
    }
}

/// What one part alone decides: whether it parses, and for an XML part (not the content
/// types) its relationship ids, `mc:Ignorable` prefixes, child order and table grids.
fn part_problems(package: &Package, name: &str) -> Vec<PackageProblem> {
    let tree = match package.tree(name) {
        Ok(Some(tree)) => tree,
        Ok(None) => return Vec::new(),
        Err(error) => return vec![problem("not-well-formed", name, error.to_string())],
    };
    if !name.ends_with(".xml") || name == CONTENT_TYPES_PART {
        return Vec::new();
    }
    let root = tree.root();
    let mut out = relationship_id_problems(package, name, root);
    out.extend(ignorable_problems(name, root));
    if ORDERED_PARTS.iter().any(|p| name.starts_with(p)) {
        order_problems(name, root, &mut out);
        style_problems(name, root, &mut out);
    }
    if name.starts_with("ppt/slides/") {
        table_problems(name, root, &mut out);
    }
    out
}

/// Each `r:` attribute whose value is not one of the part's relationship ids.
fn relationship_id_problems(package: &Package, name: &str, root: &Element) -> Vec<PackageProblem> {
    let known: HashSet<String> = package
        .relationships(name)
        .map(|rels| rels.iter().map(|r| r.id.clone()).collect())
        .unwrap_or_default();
    let mut out = Vec::new();
    every_element(root, &mut |element| {
        for attribute in element.attributes() {
            let value: &str = &attribute.value;
            if attribute.name.namespace() == Some(R) && !value.is_empty() && !known.contains(value) {
                out.push(problem(
                    "unknown-relationship-id",
                    name,
                    format!(
                        "{}/@r:{}={value}",
                        DECK_ORDERS.prefixed(element),
                        attribute.name.local()
                    ),
                ));
            }
        }
    });
    out
}

/// `child-order`: for each element with a checked sequence, its first child out of it.
fn order_problems(name: &str, root: &Element, out: &mut Vec<PackageProblem>) {
    every_element(root, &mut |element| {
        if let Some(child) = DECK_ORDERS.out_of_order(element) {
            let parent = DECK_ORDERS.prefixed(element);
            out.push(problem("child-order", name, format!("{child} in {parent}")));
        }
    });
}

/// `table-grid`: a row whose cell count is not the grid's, or a merge past the table.
fn table_problems(name: &str, root: &Element, out: &mut Vec<PackageProblem>) {
    let a = Some(DRAWINGML);
    every_element(root, &mut |table| {
        if !table.name().is(a, "tbl") {
            return;
        }
        let columns = table.find(a, "tblGrid").map_or(0, |grid| {
            grid.child_elements().filter(|c| c.name().is(a, "gridCol")).count()
        });
        let rows: Vec<_> = table.child_elements().filter(|c| c.name().is(a, "tr")).collect();
        for (r, row) in rows.iter().enumerate() {
            let cells: Vec<_> = row.child_elements().filter(|c| c.name().is(a, "tc")).collect();
            if cells.len() != columns {
                out.push(problem(
                    "table-grid",
                    name,
                    format!("a row has {} cells for {columns} grid columns", cells.len()),
                ));
                continue;
            }
            for (c, cell) in cells.iter().enumerate() {
                let span = |key| span(cell.attribute(None, key));
                if c as i64 + span("gridSpan") > columns as i64 || r as i64 + span("rowSpan") > rows.len() as i64 {
                    out.push(problem("table-grid", name, "a merge runs past the table"));
                }
            }
        }
    });
}

/// `table-style`: a table whose style id is no GUID, as an empty one.
fn style_problems(name: &str, root: &Element, out: &mut Vec<PackageProblem>) {
    every_element(root, &mut |table| {
        if table.name().is(Some(DRAWINGML), "tbl") && has_broken_style_id(table) {
            let detail = "a table whose a:tableStyleId is no {GUID}, which PowerPoint does not open: take the element \
                          away or give the table a style (ppt_edit_table set_style)";
            out.push(problem("table-style", name, detail));
        }
    });
}

/// A span attribute as 0.1 reads it: `int(value or 1)`.
fn span(value: Option<&str>) -> i64 {
    match value {
        None | Some("") => 1,
        Some(text) => ooxml_base::pystr::py_int(text).unwrap_or(1),
    }
}

/// `slide-list`: an entry with no slide, a repeated or out-of-range id, two entries for one
/// slide, or sections that do not partition the slide list in order.
fn slide_list_problems(deck: &Deck) -> Vec<PackageProblem> {
    let package = deck.package();
    let presentation = deck.presentation();
    let Ok(Some(tree)) = package.tree(presentation) else {
        return Vec::new();
    };
    let root = tree.root();
    let rels = package.relationships(presentation).ok();
    let mut out = Vec::new();
    let mut ids: Vec<i64> = Vec::new();
    let mut parts: Vec<String> = Vec::new();
    for entry in child(root, "sldIdLst").into_iter().flat_map(|l| children(l, "sldId")) {
        let id_text = attr(entry, "id");
        let Some(slide_id) = id_text.and_then(ooxml_base::pystr::py_int) else {
            let shown = id_text.map_or_else(|| "None".to_owned(), repr_str);
            out.push(problem("slide-list", presentation, format!("sldId {shown}")));
            continue;
        };
        ids.push(slide_id);
        let target = entry
            .attribute(Some(R), "id")
            .and_then(|id| rels.as_ref().and_then(|r| r.get(id)))
            .and_then(|rel| rel.target_part.clone())
            .filter(|t| package.has_part(t));
        let Some(target) = target else {
            out.push(problem(
                "slide-list",
                presentation,
                format!("sldId {slide_id} has no slide"),
            ));
            continue;
        };
        parts.push(target);
        if !(256..2_147_483_648).contains(&slide_id) {
            out.push(problem(
                "slide-list",
                presentation,
                format!("sldId {slide_id} out of range"),
            ));
        }
    }
    for (slide_id, n) in counted(&ids) {
        if n > 1 {
            out.push(problem(
                "slide-list",
                presentation,
                format!("sldId {slide_id} repeated"),
            ));
        }
    }
    for (part, n) in counted(&parts) {
        if n > 1 {
            out.push(problem("slide-list", presentation, format!("two entries for {part}")));
        }
    }
    let in_sections = section_members(root);
    if !in_sections.is_empty() && in_sections != ids {
        out.push(problem(
            "slide-list",
            presentation,
            "sections no longer partition the slide list in order",
        ));
    }
    out
}

/// How often each value occurs, in value order.
fn counted<T: Ord + Clone>(values: &[T]) -> BTreeMap<T, usize> {
    let mut out = BTreeMap::new();
    for value in values {
        *out.entry(value.clone()).or_default() += 1;
    }
    out
}

/// The slide ids the sections list, in order (0.1's `sections`: every child of a section's
/// `p14:sldIdLst` with an `id`).
fn section_members(root: &Element) -> Vec<i64> {
    let mut out = Vec::new();
    let extensions = child(root, "extLst").into_iter().flat_map(|l| children(l, "ext"));
    for ext in extensions.filter(|e| attr(e, "uri") == Some(SECTIONS_URI)) {
        every_element(ext, &mut |section| {
            if local(section) != "section" {
                return;
            }
            for member in child(section, "sldIdLst").into_iter().flat_map(elements) {
                if let Some(id) = attr(member, "id").filter(|t| !t.is_empty()) {
                    out.extend(ooxml_base::pystr::py_int(id));
                }
            }
        });
    }
    out
}

/// `visit` on `root` and each element under it, in document order.
fn every_element<'a>(root: &'a Element, visit: &mut impl FnMut(&'a Element)) {
    visit(root);
    for child in root.child_elements() {
        every_element(child, visit);
    }
}

#[cfg(test)]
mod tests;
