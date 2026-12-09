//! Owns: Excel's Clear All on every cell of a sheet ([`clear_sheet`]), as xlsx-agent 0.1.43's
//! `edit/sheets.py` does it (measured by 0.1, Excel for Mac 16.106, 2026-11-08: `clear range`
//! of `1:1048576`): the cells go -- values, formulas and formats, a row's and a column's
//! format too -- with the merged areas, conditional formats, data validations (the `x14` ones
//! too), comments, hyperlinks, tables and pivot tables on the sheet, and the parts only they
//! used. What stays: column widths and custom row heights, the sheet's views, sheet format,
//! print settings, header and footer, page breaks, its drawing, extensions Excel does not
//! know, and every defined name and reference into the sheet. A formula elsewhere naming a
//! table on the sheet is a referent: refused unless `force`, which writes `#REF!` into it.
//!
//! Must not: name a cell's value in a change or a refusal.

use super::delete::{drop_unused_caches, pivot_tables, referents, referred, tables_on};
use super::sites::{rewritten, sites, Site, SiteKind};
use super::{guard, opened, place_of, places_of, unchanged, Managed, Referent, Refused, SheetChange, SheetError, NS_R};
use crate::address::quote_sheet;
use crate::formula::sheets::drop_tables;
use crate::items::local;
use crate::policy::Allowed;
use crate::write::after_cells_removed;
use crate::{SheetsError, Workbook};
use ooxml_opc::release::release;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::{Attribute, Children, Element, Head, Node};
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

/// The `x14` extensions a clear removes.
const CLEARED_EXT: [&str; 2] = ["conditionalFormattings", "dataValidations"];

/// Clear every cell of the worksheet at `which`, as Excel's Clear All does (see the module).
/// A sheet holding nothing to clear: nothing to do.
///
/// # Errors
/// `not_a_worksheet`, `protected`, a strict workbook, a sheet `allowed` does not cover whole,
/// `referred` (a formula elsewhere naming a table on it, without `force`); a part that cannot
/// be read.
pub fn clear_sheet(book: &Workbook, which: usize, force: bool, allowed: Option<&Allowed>) -> Result<Managed, Refused> {
    let sheet = book.sheets().get(which).ok_or(SheetsError::NotAWorkbook)?;
    let part = check_clear(book, which, force, allowed)?;
    let package = book.package();
    let tree = package.tree(part)?.ok_or(SheetsError::NotAWorkbook)?;
    if empty(tree.root(), &pivot_tables(package, part)?) {
        return Ok(unchanged("clear", sheet, "the sheet holds nothing to clear"));
    }
    let on_it = tables_on(book, sheet)?;
    let tables: BTreeSet<String> = on_it.keys().cloned().collect();
    let mut changes: Vec<(&Site, String)> = Vec::new();
    let mut done: Vec<Referent> = Vec::new();
    let words: Vec<&str> = tables.iter().map(String::as_str).collect();
    let found = if tables.is_empty() {
        Vec::new()
    } else {
        sites(book, &words)?
    };
    for site in &found {
        let own = site.part == part || on_it.values().any(|p| *p == site.part);
        if own || matches!(site.kind, SiteKind::PivotCache | SiteKind::Hyperlink) {
            continue;
        }
        if let Some(text) = drop_tables(&site.text, &tables) {
            changes.push((site, text));
            done.push(Referent {
                kind: site.kind.as_str(),
                address: site.address.clone(),
            });
        }
    }
    let (out, cells, removed) = cleared_sheet(book, rewritten(package, &changes)?, part)?;
    let mut seen = HashSet::new();
    done.retain(|r| seen.insert(r.clone()));
    Ok(Managed {
        change: SheetChange {
            action: "clear",
            sheet: sheet.stored_name().to_owned(),
            id: sheet.id,
            changed: true,
            rewritten: done,
            removed,
            cells,
            ..SheetChange::default()
        },
        package: Some(after_cells_removed(out)?),
    })
}

/// A clear's refusals (0.1's `clear_sheet` before it changes anything); the sheet's part.
fn check_clear<'b>(
    book: &'b Workbook,
    which: usize,
    force: bool,
    allowed: Option<&Allowed>,
) -> Result<&'b str, Refused> {
    let sheet = book.sheets().get(which).ok_or(SheetsError::NotAWorkbook)?;
    let address = format!("{}!", quote_sheet(sheet.stored_name()).unwrap_or_default());
    let refuse = |code: &'static str| {
        Refused::Sheet(SheetError {
            code,
            detail: None,
            addresses: vec![address.clone()],
            referents: Vec::new(),
        })
    };
    let part = match sheet.part.as_deref() {
        Some(part) if sheet.kind.as_deref() == Some("worksheet") => part,
        _ => return Err(refuse("not_a_worksheet")),
    };
    guard(book, Some(sheet), allowed, false)?;
    if book.protected_without_cells(sheet)? {
        return Err(refuse("protected"));
    }
    if !force && !tables_on(book, sheet)?.is_empty() {
        let found = referents(book, which, true, false)?;
        if !found.is_empty() {
            return Err(referred(
                format!(
                    "{} formula(s) elsewhere name a table on the sheet, which Clear All removes (they would read \
                     #REF!): write the sheet's cells instead, or clear with force",
                    found.len()
                ),
                found,
            ));
        }
    }
    Ok(part)
}

/// `package` with the worksheet `part` cleared: its cells, then what is on it, the parts only
/// they used released (0.1's `_clear_cells` and `_clear_parts`). The package, how many cells
/// went and what else went.
fn cleared_sheet(book: &Workbook, package: Package, part: &str) -> Result<(Package, usize, Vec<String>), Refused> {
    let (tree, mut root) = opened(&package, part)?;
    let cells = clear_cells(&mut root);
    let rels = package.relationships(part)?;
    let mut ids: Vec<String> = Vec::new();
    let mut removed = clear_parts(&mut root, &mut ids, |id| {
        let rel = rels.get(id)?;
        let target = rel.target_part.as_deref().filter(|t| package.has_part(t))?;
        let table = package.tree(target).ok()??;
        let root = table.root();
        let name = [root.attribute(None, "displayName"), root.attribute(None, "name")]
            .into_iter()
            .flatten()
            .find(|n| !n.is_empty());
        Some(format!("table:{}", name.unwrap_or("None")))
    });
    let comments: Vec<String> = rels
        .iter()
        .filter(|r| matches!(r.rel_type.rsplit('/').next(), Some("comments" | "threadedComment")))
        .map(|r| r.id.clone())
        .collect();
    if let Some(legacy) = place_of(&root, "legacyDrawing").filter(|_| !comments.is_empty()) {
        removed.push("comments".to_owned());
        ids.extend(comments);
        ids.extend(
            root.read(legacy)
                .and_then(|e| e.attribute(Some(NS_R), "id").map(str::to_owned)),
        );
        root.remove_with_tail(legacy);
    }
    let pivots = pivot_tables(&package, part)?;
    ids.extend(
        rels.iter()
            .filter(|r| r.target_part.as_ref().is_some_and(|t| pivots.contains(t)))
            .map(|r| r.id.clone()),
    );
    if let Some(dimension) = place_of(&root, "dimension").and_then(|p| root.at(p)) {
        dimension.set_attr("ref", "A1");
    }
    let mut out = package.with_tree(part, tree.with_root(Arc::new(root.close())))?;
    ids.retain(|id| !id.is_empty());
    out = release(&out, part, &ids)?.package;
    if !pivots.is_empty() {
        let (after, gone) = drop_unused_caches(out, book.part(), &pivots)?;
        out = after;
        removed.extend(gone);
    }
    Ok((out, cells, removed))
}

/// Whether the worksheet `root` holds nothing a clear removes (0.1's `_empty`).
fn empty(root: &Element, pivots: &[String]) -> bool {
    let child = |name: &str| root.child_elements().find(|e| super::is(e, name));
    if let Some(data) = child("sheetData") {
        let rows = || data.child_elements().filter(|r| super::is(r, "row"));
        if rows().any(|r| r.child_elements().any(|c| super::is(c, "c"))) {
            return false;
        }
        if data.child_elements().any(|r| r.attribute(None, "s").is_some()) {
            return false;
        }
    }
    let parts = [
        "mergeCells",
        "conditionalFormatting",
        "dataValidations",
        "hyperlinks",
        "tableParts",
        "legacyDrawing",
    ];
    if parts.iter().any(|p| child(p).is_some()) {
        return false;
    }
    if child("cols").is_some_and(|cols| cols.child_elements().any(|c| c.attribute(None, "style").is_some())) {
        return false;
    }
    pivots.is_empty() && !child("extLst").is_some_and(|ext| ext.child_elements().any(|e| cleared(e)))
}

/// Whether an extension holds what a clear removes.
fn cleared(ext: &Element) -> bool {
    ext.child_elements().any(|c| CLEARED_EXT.contains(&local(c)))
}

/// Every cell removed; a row kept only for its height, hidden state or outline level (its
/// format goes), a column's format gone, its width kept (0.1's `_clear_cells`). How many
/// cells went.
fn clear_cells(root: &mut Owned) -> usize {
    let mut count = 0;
    if let Some(at) = place_of(root, "sheetData") {
        if let Some(data) = root.read(at) {
            let cleared = rebuilt(&data, |row| {
                if !super::is(row, "row") {
                    return Some(Node::Element(Arc::clone(row)));
                }
                let row = rebuilt(row, |c| {
                    if super::is(c, "c") {
                        count += 1;
                        None
                    } else {
                        Some(Node::Element(Arc::clone(c)))
                    }
                });
                let custom = matches!(row.attribute(None, "customHeight"), Some("1" | "true"));
                let row = with_attributes(&row, |a| {
                    let plain = a.name.namespace().is_none();
                    !(plain
                        && (["s", "customFormat", "spans"].contains(&a.name.local())
                            || (!custom && a.name.local() == "ht")))
                });
                let kept = row
                    .attributes()
                    .iter()
                    .any(|a| !["r", "dyDescent"].contains(&a.name.local()));
                let holds = row.children().iter().any(|n| !matches!(n, Node::Text(_)));
                (kept || holds).then(|| Node::Element(Arc::new(row)))
            });
            root.remove(at);
            root.insert(at, Owned::open(&cleared));
        }
    }
    if let Some(at) = place_of(root, "cols") {
        if let Some(cols) = root.read(at) {
            let kept = rebuilt(&cols, |col| {
                let col = with_attributes(col, |a| !(a.name.namespace().is_none() && a.name.local() == "style"));
                let only_span = col
                    .attributes()
                    .iter()
                    .all(|a| a.name.namespace().is_none() && ["min", "max"].contains(&a.name.local()));
                (!only_span).then(|| Node::Element(Arc::new(col)))
            });
            if kept.children().iter().any(|n| !matches!(n, Node::Text(_))) {
                root.remove(at);
                root.insert(at, Owned::open(&kept));
            } else {
                root.remove_with_tail(at);
            }
        }
    }
    count
}

/// The sheet's merged areas, rules, validations, hyperlinks, `x14` rules and validations and
/// tables removed from `root` (0.1's `_clear_parts` up to the comments); the relationships
/// they used added to `ids`; what went, a table named by `table` (its relationship's id).
fn clear_parts(root: &mut Owned, ids: &mut Vec<String>, table: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut removed = Vec::new();
    for name in ["mergeCells", "dataValidations"] {
        if let Some(at) = place_of(root, name) {
            removed.push(name.to_owned());
            root.remove_with_tail(at);
        }
    }
    let rules = places_of(root, "conditionalFormatting");
    if !rules.is_empty() {
        removed.push("conditionalFormatting".to_owned());
        for at in rules.into_iter().rev() {
            root.remove_with_tail(at);
        }
    }
    if let Some(at) = place_of(root, "hyperlinks") {
        removed.push("hyperlinks".to_owned());
        if let Some(links) = root.read(at) {
            ids.extend(r_ids(&links));
        }
        root.remove_with_tail(at);
    }
    if let Some(at) = place_of(root, "extLst") {
        if let Some(extensions) = root.read(at) {
            let kept = rebuilt(&extensions, |ext| {
                if !cleared(ext) {
                    return Some(Node::Element(Arc::clone(ext)));
                }
                let ext = rebuilt(ext, |child| {
                    if CLEARED_EXT.contains(&local(child)) {
                        removed.push(format!("x14:{}", local(child)));
                        None
                    } else {
                        Some(Node::Element(Arc::clone(child)))
                    }
                });
                let holds = ext.child_elements().next().is_some();
                holds.then(|| Node::Element(Arc::new(ext)))
            });
            if kept.children().iter().any(|n| !matches!(n, Node::Text(_))) {
                root.remove(at);
                root.insert(at, Owned::open(&kept));
            } else {
                root.remove_with_tail(at);
            }
        }
    }
    if let Some(at) = place_of(root, "tableParts") {
        if let Some(parts) = root.read(at) {
            for id in r_ids(&parts) {
                removed.extend(table(&id));
                ids.push(id);
            }
        }
        root.remove_with_tail(at);
    }
    removed
}

/// The `r:id` of each element child of `element`.
fn r_ids(element: &Element) -> Vec<String> {
    element
        .child_elements()
        .filter_map(|e| e.attribute(Some(NS_R), "id").map(str::to_owned))
        .collect()
}

/// `element` with each element child given to `each`: `None` takes it out with its tail (as
/// lxml removes one), `Some` keeps or replaces it.
fn rebuilt(element: &Element, mut each: impl FnMut(&Arc<Element>) -> Option<Node>) -> Element {
    let mut out = Vec::with_capacity(element.children().len());
    let mut tail = false;
    for node in element.children().iter() {
        match node {
            Node::Element(child) => match each(child) {
                Some(kept) => {
                    tail = false;
                    out.push(kept);
                }
                None => tail = true,
            },
            Node::Text(_) if tail => {}
            other => {
                tail = false;
                out.push(other.clone());
            }
        }
    }
    element.with_children(Children::from_vec(out))
}

/// `element` with only the attributes `keep` keeps, in their order.
fn with_attributes(element: &Element, keep: impl Fn(&Attribute) -> bool) -> Element {
    element.with_head(Head {
        name: element.name().clone(),
        namespaces: element.namespaces().into(),
        attributes: element.attributes().iter().filter(|a| keep(a)).cloned().collect(),
    })
}
