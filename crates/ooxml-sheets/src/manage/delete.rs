//! Owns: what refers to a sheet ([`referents`]) and a sheet deleted as Excel deletes it
//! ([`delete_sheet`]), as xlsx-agent 0.1.43's `edit/sheets.py` does both: every reference to
//! it `#REF!` (a run ending at it shrunk inward), a structured reference to a table on it
//! `#REF!`, a chart series' `c:f` `#REF!`; the defined names local to it gone and the others'
//! `localSheetId` moved down; the views moved as Excel moves them; the sheet's part released
//! with what only it led to, the pivot caches no pivot table uses any more with it; then the
//! calculation chain dropped, a full recalculation asked for and the shared strings
//! recounted. A hyperlink's location and a pivot cache's source are left as they are and
//! listed (`not_rewritten`).
//!
//! Must not: name a formula's text in a change or a refusal.

use super::sites::{rewritten, sites, Site, SiteKind};
use super::{guard, location_names, moved_views, opened, place_of, places_of, refused, selected};
use super::{Managed, Referent, Refused, SheetChange, SheetError, NS_R};
use crate::book::{decode_xstring, fold_name, SheetEntry};
use crate::formula::sheets::{delete, drop_tables, local_names, refers_to, tables_named};
use crate::policy::Allowed;
use crate::write::after_cells_removed;
use crate::{SheetsError, Workbook};
use ooxml_base::pystr::casefold;
use ooxml_base::pystr::py_int;
use ooxml_opc::release::release;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

/// The tables on `sheet`: their names (display name and name) case folded, to their parts
/// (0.1's `_tables_on`).
///
/// # Errors
/// A part that cannot be read.
pub fn tables_on(book: &Workbook, sheet: &SheetEntry) -> Result<BTreeMap<String, String>, SheetsError> {
    let package = book.package();
    let mut out = BTreeMap::new();
    let Some(part) = sheet.part.as_deref() else {
        return Ok(out);
    };
    for rel in package.relationships(part)?.iter() {
        let Some(target) = rel
            .target_part
            .as_deref()
            .filter(|t| !rel.external && package.has_part(t))
        else {
            continue;
        };
        if !rel.rel_type.ends_with("/table") {
            continue;
        }
        if let Some(tree) = package.tree(target)? {
            for attr in ["displayName", "name"] {
                if let Some(name) = tree.root().attribute(None, attr).filter(|n| !n.is_empty()) {
                    out.insert(casefold(&decode_xstring(name)), target.to_owned());
                }
            }
        }
    }
    Ok(out)
}

/// Everything outside the sheet at `which` that refers to it, each once, by address, in the
/// package's order (0.1's `_referents`): with `cells`, what names the sheet; with `tables`,
/// formulas naming a table on it.
///
/// # Errors
/// A part that cannot be read.
pub fn referents(book: &Workbook, which: usize, tables: bool, cells: bool) -> Result<Vec<Referent>, SheetsError> {
    let sheet = book.sheets().get(which).ok_or(SheetsError::NotAWorkbook)?;
    let on_it = if tables {
        tables_on(book, sheet)?
    } else {
        BTreeMap::new()
    };
    let name = sheet.stored_name();
    let order: Vec<&str> = book.sheets().iter().map(SheetEntry::stored_name).collect();
    let names: BTreeSet<String> = on_it.keys().cloned().collect();
    let mut words: Vec<&str> = if cells { vec![name] } else { Vec::new() };
    words.extend(on_it.keys().map(String::as_str));
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for site in sites(book, &words)? {
        if own(&site, sheet, &on_it) || local_to(book, &site, sheet) {
            continue;
        }
        let mut hit = cells
            && match site.kind {
                SiteKind::PivotCache => fold_name(&site.text) == fold_name(name),
                SiteKind::Hyperlink => location_names(&site.text, name),
                _ => refers_to(&site.text, name, &order),
            };
        if !hit && !names.is_empty() && !matches!(site.kind, SiteKind::PivotCache | SiteKind::Hyperlink) {
            hit = tables_named(&site.text, &names);
        }
        let referent = Referent {
            kind: site.kind.as_str(),
            address: site.address.clone(),
        };
        if hit && seen.insert(referent.clone()) {
            found.push(referent);
        }
    }
    Ok(found)
}

/// Whether a site is on the sheet itself or one of its tables.
fn own(site: &Site, sheet: &SheetEntry, on_it: &BTreeMap<String, String>) -> bool {
    sheet.part.as_deref() == Some(site.part.as_str()) || on_it.values().any(|p| *p == site.part)
}

/// Whether a defined name's site is local to `sheet` (0.1's `_local_to`).
fn local_to(book: &Workbook, site: &Site, sheet: &SheetEntry) -> bool {
    site.kind == SiteKind::Name
        && site
            .local_sheet
            .as_deref()
            .and_then(|v| usize::try_from(py_int(v).unwrap_or(-1)).ok())
            .and_then(|i| book.sheets().get(i))
            .is_some_and(|s| s.stored_name() == sheet.stored_name())
}

/// The refusal of an operation something refers to (`referred`), every referent with it.
pub(super) fn referred(detail: String, found: Vec<Referent>) -> Refused {
    Refused::Sheet(SheetError {
        code: "referred",
        detail: Some(detail),
        addresses: found.iter().map(|r| r.address.clone()).collect(),
        referents: found,
    })
}

/// Delete the sheet at `which`. Refused while anything outside it refers to it (`referred`,
/// each referent listed) unless `force`, which deletes it as Excel does: each reference
/// `#REF!`.
///
/// # Errors
/// The last sheet, the last visible sheet, a locked structure, a strict workbook, a sheet
/// `allowed` does not cover whole, `referred`; a part that cannot be read.
pub fn delete_sheet(book: &Workbook, which: usize, force: bool, allowed: Option<&Allowed>) -> Result<Managed, Refused> {
    let sheet = book.sheets().get(which).ok_or(SheetsError::NotAWorkbook)?;
    check_delete(book, which, force, allowed)?;
    let words = words(book, sheet)?;
    let found = sites(book, &words.iter().map(String::as_str).collect::<Vec<_>>())?;
    let rewrite = rewrite(book, sheet, &found)?;
    let changes: Vec<(&Site, String)> = rewrite
        .changes
        .into_iter()
        .filter_map(|(at, text)| found.get(at).map(|site| (site, text)))
        .collect();
    let out = rewritten(book.package(), &changes)?;
    let (out, kept, mut removed) = without_sheet(book, out, which, &rewrite.named)?;
    let pivots = match sheet.part.as_deref() {
        Some(part) => pivot_tables(book.package(), part)?,
        None => Vec::new(),
    };
    let (after, gone) = drop_unused_caches(out, book.part(), &pivots)?;
    removed.extend(gone);
    let mut done = rewrite.done;
    done.extend(kept);
    let mut seen = HashSet::new();
    done.retain(|r| seen.insert(r.clone()));
    Ok(Managed {
        change: SheetChange {
            action: "delete",
            sheet: sheet.stored_name().to_owned(),
            id: sheet.id,
            changed: true,
            rewritten: done,
            not_rewritten: rewrite.stale,
            removed,
            ..SheetChange::default()
        },
        package: Some(after_cells_removed(after)?),
    })
}

/// A delete's refusals (0.1's `delete_sheet` before it changes anything).
fn check_delete(book: &Workbook, which: usize, force: bool, allowed: Option<&Allowed>) -> Result<(), Refused> {
    let sheets = book.sheets();
    guard(book, sheets.get(which), allowed, true)?;
    if sheets.len() == 1 {
        return Err(refused(
            "last_sheet",
            "a workbook keeps at least one sheet: add another first".to_owned(),
        ));
    }
    let visible: Vec<usize> = (0..sheets.len())
        .filter(|i| sheets.get(*i).is_some_and(SheetEntry::visible))
        .collect();
    if visible == [which] {
        return Err(refused(
            "last_visible",
            "it is the only visible sheet: show another first (set_sheet_state)".to_owned(),
        ));
    }
    let found = referents(book, which, true, true)?;
    if !found.is_empty() && !force {
        return Err(referred(
            format!(
                "{} referent(s) refer to the sheet or a table on it; Excel would write #REF! into each. To regenerate \
                 the sheet, clear it (clear_sheet) and write it again; or delete with force",
                found.len()
            ),
            found,
        ));
    }
    Ok(())
}

/// The words a part must hold to name `sheet` or a table on it.
fn words(book: &Workbook, sheet: &SheetEntry) -> Result<Vec<String>, SheetsError> {
    Ok(std::iter::once(sheet.stored_name().to_owned())
        .chain(tables_on(book, sheet)?.into_keys())
        .collect())
}

/// What a delete writes into the sites that name the sheet: each site's new text (by its
/// place among the sites), the referents rewritten and those left (hyperlinks, pivot
/// caches), and the names local to the sheet that a formula names (`Lists!Local`).
struct Rewrite {
    changes: Vec<(usize, String)>,
    done: Vec<Referent>,
    stale: Vec<Referent>,
    named: BTreeSet<String>,
}

fn rewrite(book: &Workbook, sheet: &SheetEntry, found: &[Site]) -> Result<Rewrite, SheetsError> {
    let name = sheet.stored_name();
    let order: Vec<&str> = book.sheets().iter().map(SheetEntry::stored_name).collect();
    let on_it = tables_on(book, sheet)?;
    let tables: BTreeSet<String> = on_it.keys().cloned().collect();
    let mut out = Rewrite {
        changes: Vec::new(),
        done: Vec::new(),
        stale: Vec::new(),
        named: BTreeSet::new(),
    };
    for (at, site) in found.iter().enumerate() {
        if own(site, sheet, &on_it) || local_to(book, site, sheet) {
            continue;
        }
        let referent = Referent {
            kind: site.kind.as_str(),
            address: site.address.clone(),
        };
        match site.kind {
            SiteKind::Hyperlink if location_names(&site.text, name) => out.stale.push(referent),
            SiteKind::PivotCache if fold_name(&site.text) == fold_name(name) => out.stale.push(referent),
            SiteKind::Hyperlink | SiteKind::PivotCache => {}
            _ => {
                out.named.extend(local_names(&site.text, name));
                let mut text = delete(&site.text, name, &order);
                if !tables.is_empty() {
                    text = drop_tables(text.as_deref().unwrap_or(&site.text), &tables).or(text);
                }
                if let Some(text) = text {
                    out.changes.push((at, text));
                    out.done.push(referent);
                }
            }
        }
    }
    Ok(out)
}

/// `package` without the sheet at `which`: its local names (but those a formula names, made
/// the workbook's), the views moved, its node gone and its part released. The package, the
/// local names kept and what went.
fn without_sheet(
    book: &Workbook,
    package: Package,
    which: usize,
    named: &BTreeSet<String>,
) -> Result<(Package, Vec<Referent>, Vec<String>), Refused> {
    let sheets = book.sheets();
    let (tree, mut root) = opened(&package, book.part())?;
    let (kept, removed) = drop_local(&mut root, which, named);
    let index = i64::try_from(which).unwrap_or(i64::MAX);
    super::shift_locals(&mut root, index + 1, -1);
    let states: Vec<&str> = sheets.iter().map(|s| s.state.as_str()).collect();
    let target = moved_views(&mut root, &states, which, true);
    let rel_id = super::r_id_prefix(tree.root(), which).map(|(_, id)| id);
    if let Some(holder) = place_of(&root, "sheets").and_then(|p| root.at(p)) {
        if let Some(place) = places_of(holder, "sheet").get(which).copied() {
            holder.remove_with_tail(place);
        }
    }
    let mut out = package.with_tree(book.part(), tree.with_root(Arc::new(root.close())))?;
    out = selected(book, out, target, which)?;
    if let Some(id) = rel_id.filter(|id| out.relationships(book.part()).is_ok_and(|r| r.get(id).is_some())) {
        out = release(&out, book.part(), &[id])?.package;
    }
    Ok((out, kept, removed))
}

/// The defined names local to the sheet at `index` removed (the holder with them when it is
/// left empty), as 0.1's `_drop_local`; but one a formula names (`named`) where the workbook
/// has no name of its own so called is kept as the workbook's, `#REF!` (measured: Excel for
/// Mac 16.106, excel/observations/delete-sheet-excel.json). The names kept, and those gone.
fn drop_local(root: &mut Owned, index: usize, named: &BTreeSet<String>) -> (Vec<Referent>, Vec<String>) {
    let (mut kept, mut removed) = (Vec::new(), Vec::new());
    let Some(holder_at) = place_of(root, "definedNames") else {
        return (kept, removed);
    };
    let Some(holder) = root.at(holder_at) else {
        return (kept, removed);
    };
    let places = places_of(holder, "definedName");
    let mut globals = BTreeSet::new();
    let mut local = Vec::new();
    for place in &places {
        let Some(node) = holder.read(*place) else { continue };
        let name = node.attribute(None, "name").map(str::to_owned);
        match node.attribute(None, "localSheetId") {
            None => globals.extend(name.as_deref().map(casefold)),
            Some(at) if usize::try_from(py_int(at).unwrap_or(0)).ok() == Some(index) => local.push((*place, name)),
            Some(_) => {}
        }
    }
    for (place, name) in local.into_iter().rev() {
        let folded = name.as_deref().map(casefold).unwrap_or_default();
        if named.contains(&folded) && !globals.contains(&folded) {
            if let Some(node) = holder.at(place) {
                node.remove_attr("localSheetId");
                node.set_text("#REF!");
            }
            kept.push(Referent {
                kind: "name",
                address: name.unwrap_or_default(),
            });
        } else {
            removed.push(format!("name:{}", name.as_deref().unwrap_or("None")));
            holder.remove_with_tail(place);
        }
    }
    kept.reverse();
    removed.reverse();
    if holder.elements().is_empty() {
        root.remove_with_tail(holder_at);
    }
    (kept, removed)
}

/// The pivot tables `part` relates to (0.1's `_pivot_tables`).
pub(super) fn pivot_tables(package: &Package, part: &str) -> Result<Vec<String>, SheetsError> {
    Ok(package
        .relationships(part)?
        .iter()
        .filter(|r| r.rel_type.ends_with("/pivotTable") && !r.external)
        .filter_map(|r| r.target_part.clone())
        .collect())
}

/// After `pivots` went: the caches no pivot table uses any more removed with their
/// `pivotCache` entries (0.1's `_drop_unused_caches`); the package, and what went.
pub(super) fn drop_unused_caches(
    package: Package,
    book_part: &str,
    pivots: &[String],
) -> Result<(Package, Vec<String>), Refused> {
    let mut removed: Vec<String> = pivots.iter().map(|p| format!("pivot_table:{p}")).collect();
    let types = package.content_types()?;
    let mut used = HashSet::new();
    for part in package.part_names() {
        if types.of(&part).unwrap_or_default().ends_with("pivotTable+xml") {
            for rel in package.relationships(&part)?.iter() {
                if rel.rel_type.ends_with("/pivotCacheDefinition") {
                    used.extend(rel.target_part.clone());
                }
            }
        }
    }
    let rels: Vec<(String, Option<String>)> = package
        .relationships(book_part)?
        .iter()
        .filter(|r| r.rel_type.ends_with("/pivotCacheDefinition"))
        .map(|r| (r.id.clone(), r.target_part.clone()))
        .collect();
    let mut out = package;
    for (id, target) in rels {
        if target.as_ref().is_some_and(|t| used.contains(t)) {
            continue;
        }
        let (tree, mut root) = opened(&out, book_part)?;
        if let Some(holder_at) = place_of(&root, "pivotCaches") {
            if let Some(holder) = root.at(holder_at) {
                let mine: Vec<usize> = (0..holder.len())
                    .filter(|p| {
                        holder
                            .read(*p)
                            .is_some_and(|e| e.attribute(Some(NS_R), "id") == Some(id.as_str()))
                    })
                    .collect();
                for place in mine.into_iter().rev() {
                    holder.remove_with_tail(place);
                }
                if holder.elements().is_empty() {
                    root.remove_with_tail(holder_at);
                }
            }
        }
        out = out.with_tree(book_part, tree.with_root(Arc::new(root.close())))?;
        out = release(&out, book_part, &[id])?.package;
        removed.push(format!("pivot_cache:{}", target.as_deref().unwrap_or("None")));
    }
    Ok((out, removed))
}
