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
use ooxml_opc::release::release;
use ooxml_opc::write::{unused_name, with_copy_sharing, with_override, with_relationship, Copied};
use ooxml_opc::Package;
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
/// relationship to it and the parts only that led to.
///
/// # Errors
/// The package's, where a part is not XML.
pub fn without_layout(
    package: &Package,
    master: &str,
    layout: &str,
    moving: &[&str],
    onto: Option<&str>,
) -> Result<Package, SlidesError> {
    let mut out = package.clone();
    if let Some(onto) = onto {
        for slide in moving {
            out = with_layout(&out, slide, onto)?;
        }
    }
    let Some(rel_id) = entry_of(&out, master, layout)? else {
        return Ok(out);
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
    Ok(release(&out, master, &[rel_id])?.package)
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
    let whole = |e: &Element| {
        attr(e, "id")
            .filter(|v| v.chars().all(|c| c.is_ascii_digit()))
            .and_then(|v| v.parse::<u64>().ok())
    };
    let mut used = vec![TEMPLATE_ID_BASE - 1];
    let Some(tree) = package.tree(presentation)? else {
        return Ok(TEMPLATE_ID_BASE);
    };
    let related = package.relationships(presentation)?;
    for entry in child(tree.root(), "sldMasterIdLst")
        .into_iter()
        .flat_map(|l| elements(l).filter(|e| local(e) == "sldMasterId"))
    {
        used.extend(whole(entry));
        let master = attr_ns(entry, R, "id")
            .and_then(|id| related.get(id))
            .and_then(|r| r.target_part.clone());
        let Some(root) = master.map(|m| package.tree(&m)).transpose()?.flatten() else {
            continue;
        };
        for layout in child(root.root(), "sldLayoutIdLst")
            .into_iter()
            .flat_map(|l| elements(l).filter(|e| local(e) == "sldLayoutId"))
        {
            used.extend(whole(layout));
        }
    }
    Ok(used.into_iter().max().unwrap_or(TEMPLATE_ID_BASE - 1) + 1)
}
