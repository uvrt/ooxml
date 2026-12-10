//! Owns: a master's list of layouts changed as PowerPoint's Slide Master view changes it
//! (pptx-agent 0.1's `edit/templates.py`, measured there in PowerPoint 16): a layout listed on
//! its master after another or last, with a new `sldLayoutId` one more than the deck's largest
//! master or layout id ([`listed`], also what an imported layout is listed by); Insert Layout
//! ([`with_layout_added`]: a custom layout, `new_parts::layout`), Duplicate Layout
//! ([`with_layout_duplicated`]: the part copied, sharing all it relates to, listed right after
//! the original), Rename ([`with_layout_renamed`]: `cSld@name` alone) and Delete
//! ([`without_layout`]: its slides' layout relationship pointed at another layout first, then
//! the entry, the master's relationship and the part go; other ids stay).
//!
//! Must not: choose a name or refuse one (the tool keeps names unique), or decide whether a
//! layout in use may go.

use crate::ids::TEMPLATE_ID_BASE;
use crate::layout_change::with_layout;
use crate::new_parts::layout::{custom_layout, Placeholders};
use crate::new_parts::{p, unwritable, CT, R, REL};
use crate::SlidesError;
use ooxml_opc::release::{release, Released};
use ooxml_opc::write::{unused_name, with_copy_sharing, with_override, with_relationship, Copied};
use ooxml_opc::{OpcError, Package};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, attr_ns, child, elements, local};
use ooxml_xml::Element;
use std::collections::BTreeSet;
use std::sync::Arc;

/// A layout new on its master: its part and its `sldLayoutId`.
#[derive(Debug, Clone)]
pub struct Listed {
    /// The package with it.
    pub package: Package,
    /// Its part.
    pub part: String,
    /// Its `sldLayoutId`.
    pub id: u64,
    /// The parts it was copied from, with their relationships parts (a duplicate's,
    /// [`ooxml_opc::write::Copied::read`]; none for a new layout), which an edit that commits
    /// it has read.
    pub read: BTreeSet<String>,
}

/// `package` with the layout `part` related to its master `master` (and back, where it has
/// no master yet) and listed after the layout part `after`, else last (0.1's `_list_layout`);
/// its new `sldLayoutId`.
///
/// # Errors
/// The package's, where a part is not XML.
pub fn listed(
    package: &Package,
    presentation: &str,
    master: &str,
    part: &str,
    after: Option<&str>,
) -> Result<(Package, u64), SlidesError> {
    let (out, rel_id) = with_relationship(package, master, &format!("{REL}slideLayout"), part)?;
    let has_master = out
        .relationships(part)?
        .targets_of_type(&format!("{REL}slideMaster"))
        .next()
        .is_some();
    let out = if has_master {
        out
    } else {
        with_relationship(&out, part, &format!("{REL}slideMaster"), master)?.0
    };
    let id = next_template_id(&out, presentation)?;
    let entry = p("sldLayoutId")
        .with_attr("id", &id.to_string())
        .with_ns_attr(("r", R), "id", &rel_id);
    let after_id = match after {
        Some(layout) => entry_of(&out, master, layout)?,
        None => None,
    };
    let tree = out
        .tree(master)?
        .ok_or_else(|| unwritable(format!("{master} is not XML")))?;
    let mut root = Owned::open(tree.root());
    match root.place("sldLayoutIdLst") {
        Some(at) => {
            if let Some(list) = root.at(at) {
                let place = after_id.and_then(|rid| {
                    list.places("sldLayoutId").into_iter().find(|k| {
                        list.read(*k)
                            .is_some_and(|e| attr_ns(&e, R, "id") == Some(rid.as_str()))
                    })
                });
                match place {
                    Some(k) => list.insert(k + 1, entry),
                    None => match list.places("sldLayoutId").last() {
                        Some(k) => list.insert(k + 1, entry),
                        None => list.insert(0, entry),
                    },
                }
            }
        }
        None => {
            let at = root.place("clrMap").or_else(|| root.place("cSld")).map_or(0, |k| k + 1);
            root.insert(at, p("sldLayoutIdLst").with(entry));
        }
    }
    let out = out.with_tree(master, tree.with_root(Arc::new(root.close())))?;
    Ok((out, id))
}

/// `package` with a custom layout named `name` on `master` (Insert Layout: a title, and the
/// master's date, footer and slide-number placeholders), listed after `after`, else last; and
/// each placeholder it has as its shape id and type.
///
/// # Errors
/// The package's, where a part is not XML.
pub fn with_layout_added(
    package: &Package,
    presentation: &str,
    master: &str,
    name: &str,
    after: Option<&str>,
) -> Result<(Listed, Placeholders), SlidesError> {
    let part = unused_name(package, "ppt/slideLayouts/slideLayout{n}.xml");
    let (tree, placeholders) = custom_layout(package, master, name)?;
    let out = package.with_new_tree(&part, tree);
    let out = with_override(&out, &part, &format!("{CT}presentationml.slideLayout+xml"))?;
    let (package, id) = listed(&out, presentation, master, &part, after)?;
    Ok((
        Listed {
            package,
            part,
            id,
            read: BTreeSet::new(),
        },
        placeholders,
    ))
}

/// `package` with a copy of the layout `layout` of `master` named `name`, sharing its master
/// and pictures, listed right after it (Duplicate Layout).
///
/// # Errors
/// The package's, where a part is not XML or `layout` is missing.
pub fn with_layout_duplicated(
    package: &Package,
    presentation: &str,
    master: &str,
    layout: &str,
    name: &str,
) -> Result<Listed, SlidesError> {
    let Copied {
        package: out,
        part,
        read,
    } = with_copy_sharing(package, layout, &|_| true)?;
    let out = with_layout_renamed(&out, &part, name)?;
    let (package, id) = listed(&out, presentation, master, &part, Some(layout))?;
    Ok(Listed {
        package,
        part,
        id,
        read,
    })
}

/// `package` with the layout `layout` named `name` (`p:cSld@name` alone).
///
/// # Errors
/// The package's, where the part is not XML.
pub fn with_layout_renamed(package: &Package, layout: &str, name: &str) -> Result<Package, SlidesError> {
    let tree = package
        .tree(layout)?
        .ok_or_else(|| unwritable(format!("{layout} is not XML")))?;
    let mut root = Owned::open(tree.root());
    if let Some(sheet) = root.child("cSld") {
        sheet.set_attr("name", name);
    }
    Ok(package.with_tree(layout, tree.with_root(Arc::new(root.close())))?)
}

/// `package` without the layout `layout` of `master`: each slide part of `moving` put on
/// `onto` first (its layout relationship pointed there), then its `sldLayoutId`, the master's
/// relationship to it and the parts only that led to -- as the release says, with what it
/// decided on ([`ooxml_opc::release::Released`]), which an edit that commits it has read.
///
/// # Errors
/// The package's, where a part is not XML.
pub fn without_layout(
    package: &Package,
    master: &str,
    layout: &str,
    moving: &[&str],
    onto: Option<&str>,
) -> Result<Released, SlidesError> {
    let mut out = package.clone();
    if let Some(onto) = onto {
        for slide in moving {
            out = with_layout(&out, slide, onto)?;
        }
    }
    let Some(rel_id) = entry_of(&out, master, layout)? else {
        // not listed: nothing released
        return Ok(release(&out, master, &[])?);
    };
    let tree = out
        .tree(master)?
        .ok_or_else(|| unwritable(format!("{master} is not XML")))?;
    let mut root = Owned::open(tree.root());
    if let Some(list) = root.place("sldLayoutIdLst").and_then(|at| root.at(at)) {
        let found = list.places("sldLayoutId").into_iter().find(|k| {
            list.read(*k)
                .is_some_and(|e| attr_ns(&e, R, "id") == Some(rel_id.as_str()))
        });
        if let Some(k) = found {
            list.remove(k);
        }
    }
    let out = out.with_tree(master, tree.with_root(Arc::new(root.close())))?;
    Ok(release(&out, master, &[rel_id])?)
}

/// The relationship id of the master's `sldLayoutId` listing the layout part `layout`.
fn entry_of(package: &Package, master: &str, layout: &str) -> Result<Option<String>, SlidesError> {
    let Some(tree) = package.tree(master)? else {
        return Ok(None);
    };
    let related = package.relationships(master)?;
    let found = child(tree.root(), "sldLayoutIdLst")
        .into_iter()
        .flat_map(|l| elements(l).filter(|e| local(e) == "sldLayoutId"))
        .filter_map(|e| attr_ns(e, R, "id"))
        .find(|rid| related.get(rid).and_then(|r| r.target_part.as_deref()) == Some(layout));
    Ok(found.map(str::to_owned))
}

/// One more than the largest `sldMasterId` or `sldLayoutId` of the deck: they share one id
/// space (0.1's `_next_template_id`).
pub(crate) fn next_template_id(package: &Package, presentation: &str) -> Result<u64, SlidesError> {
    let largest = template_ids(package, presentation)?.into_iter().map(|e| e.id).max();
    Ok(largest.unwrap_or(TEMPLATE_ID_BASE - 1).max(TEMPLATE_ID_BASE - 1) + 1)
}

/// One entry of the deck's master list or of a master's layout list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateId {
    /// The part whose list holds it: the presentation, or a master.
    pub owner: String,
    /// The list: `sldMasterIdLst` or `sldLayoutIdLst`.
    pub list: &'static str,
    /// Its place among the list's children.
    pub place: usize,
    /// The part its relationship names (empty where it names none).
    pub target: String,
    /// Its id.
    pub id: u64,
}

/// Every `sldMasterId` and `sldLayoutId` of the deck whose id is a whole number, the masters
/// first, then each listed master's layouts, in list order.
///
/// # Errors
/// The package's, where a part is not XML.
pub fn template_ids(package: &Package, presentation: &str) -> Result<Vec<TemplateId>, OpcError> {
    let mut out = entries(package, presentation, MASTERS, "sldMasterId")?;
    let masters: Vec<String> = out.iter().map(|e| e.target.clone()).filter(|t| !t.is_empty()).collect();
    for master in masters {
        out.extend(entries(package, &master, LAYOUTS, "sldLayoutId")?);
    }
    Ok(out)
}

/// An entry of ours that clashes, with the id it takes ([`clashing`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clash {
    /// The part whose list holds it.
    pub owner: String,
    /// The list.
    pub list: &'static str,
    /// Its place among the list's children.
    pub place: usize,
    /// The part it names.
    pub target: String,
    /// Its id.
    pub was: u64,
    /// The id it takes.
    pub is: u64,
}

/// The master and layout entries of `package` whose id another entry holds too (two editors
/// each drew the next id of the one space), but for those `kept` lists as they are (by the
/// part each names and its id: the base's and the other editor's), each given an id of its
/// own as PowerPoint gives one. PowerPoint offers to repair a deck whose master or layout ids
/// clash; its repair gives the later of two one more than the largest id before it, in list
/// order, the masters first, then each master's layouts (observation
/// `deck-template-ids-2026-12-10`). Here the entry renumbered is always ours, theirs keeping
/// their ids, and the id it takes is the first after the largest before it that no entry
/// holds.
///
/// # Errors
/// The package's, where a part is not XML.
pub fn clashing(
    package: &Package,
    presentation: &str,
    kept: &std::collections::BTreeSet<(String, u64)>,
) -> Result<Vec<Clash>, OpcError> {
    let listed = template_ids(package, presentation)?;
    let mut taken: std::collections::BTreeSet<u64> = listed.iter().map(|e| e.id).collect();
    let mut largest = TEMPLATE_ID_BASE - 1;
    let mut out = Vec::new();
    for entry in &listed {
        let shared = listed.iter().filter(|e| e.id == entry.id).count() > 1;
        if !shared || kept.contains(&(entry.target.clone(), entry.id)) {
            largest = largest.max(entry.id);
            continue;
        }
        let is = (largest + 1..).find(|id| !taken.contains(id)).unwrap_or(largest + 1);
        taken.insert(is);
        largest = largest.max(is);
        out.push(Clash {
            owner: entry.owner.clone(),
            list: entry.list,
            place: entry.place,
            target: entry.target.clone(),
            was: entry.id,
            is,
        });
    }
    Ok(out)
}

/// The master list.
const MASTERS: &str = "sldMasterIdLst";
/// A master's layout list.
const LAYOUTS: &str = "sldLayoutIdLst";

/// The entries named `entry` of the list `list` of the part `owner`.
fn entries(package: &Package, owner: &str, list: &'static str, entry: &str) -> Result<Vec<TemplateId>, OpcError> {
    let Some(tree) = package.tree(owner)? else {
        return Ok(Vec::new());
    };
    let related = package.relationships(owner)?;
    let Some(listing) = child(tree.root(), list) else {
        return Ok(Vec::new());
    };
    let whole = |e: &Element| {
        attr(e, "id")
            .filter(|v| v.chars().all(|c| c.is_ascii_digit()))
            .and_then(|v| v.parse::<u64>().ok())
    };
    Ok(listing
        .children()
        .iter()
        .enumerate()
        .filter_map(|(place, node)| {
            let e = node.as_element().filter(|e| local(e) == entry)?;
            let target = attr_ns(e, R, "id")
                .and_then(|id| related.get(id))
                .and_then(|r| r.target_part.clone())
                .unwrap_or_default();
            Some(TemplateId {
                owner: owner.to_owned(),
                list,
                place,
                target,
                id: whole(e)?,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests;
