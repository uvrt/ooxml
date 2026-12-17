//! Owns: where redline copies go in the deck -- their `p:sldId`s, drawn from the top of the
//! id space down past the ids the presentation names ([`top_ids`]), so they never meet the
//! ids an editor draws from below; and their section: where the deck has sections, one more
//! named [`SECTION`] last, holding them ([`with_section`]), which goes again once the copies
//! have ([`without_empty_section`]).
//!
//! Must not: list a slide (`slide_list`), or touch the deck's ledger.

use crate::slide_list::SECTIONS_URI;
use crate::{slide_ids_in, SlidesError, MAX_SLIDE_ID, MIN_SLIDE_ID};
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::attr;
use std::collections::BTreeSet;
use std::sync::Arc;

/// The section the copies go in, where the deck has sections.
pub const SECTION: &str = "Redline";
/// PowerPoint 2010's namespace (`p14:`).
const P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";

/// `count` slide ids for copies: the highest the presentation `root` does not name, from
/// [`MAX_SLIDE_ID`] down.
///
/// # Errors
/// Where the id space down to [`MIN_SLIDE_ID`] has too few left.
pub fn top_ids(root: &ooxml_xml::Element, count: usize) -> Result<Vec<u32>, SlidesError> {
    let used: BTreeSet<u32> = slide_ids_in(root).into_iter().collect();
    let ids: Vec<u32> = (MIN_SLIDE_ID..=MAX_SLIDE_ID)
        .rev()
        .filter(|id| !used.contains(id))
        .take(count)
        .collect();
    if ids.len() < count {
        return Err(SlidesError::Unwritable(format!(
            "no slide ids left for {count} redline copies"
        )));
    }
    Ok(ids)
}

/// The sections' `p14:sectionLst` of the presentation `root`, opened; `None` where the deck
/// has no section.
fn section_list(root: &mut Owned) -> Option<&mut Owned> {
    let extensions = root.child("extLst")?;
    let at = extensions.places("ext").into_iter().find(|&k| {
        extensions
            .read(k)
            .is_some_and(|e| attr(&e, "uri") == Some(SECTIONS_URI))
    })?;
    let list = extensions.at(at)?.child("sectionLst")?;
    (!list.places("section").is_empty()).then_some(list)
}

/// A section's GUID made from the save token `save`: the same save, the same section.
fn section_guid(save: &str) -> String {
    let word = |salt: &str| ooxml_zip::crc32(format!("{salt}:{save}").as_bytes());
    let (a, b, c, d) = (word("a"), word("b"), word("c"), word("d"));
    format!(
        "{{{a:08X}-{:04X}-{:04X}-{:04X}-{:04X}{c:08X}}}",
        b >> 16,
        b & 0xFFFF,
        d >> 16,
        d & 0xFFFF
    )
}

/// `package` with the copies `ids` taken out of the sections they were listed into and put
/// in a section of their own, [`SECTION`], last; as it is where the deck has no section.
///
/// # Errors
/// The package's.
pub fn with_section(package: &Package, presentation: &str, ids: &[u32], save: &str) -> Result<Package, SlidesError> {
    let Some(tree) = package.tree(presentation)? else {
        return Ok(package.clone());
    };
    let mut root = Owned::open(tree.root());
    let Some(list) = section_list(&mut root) else {
        return Ok(package.clone());
    };
    let wanted: BTreeSet<String> = ids.iter().map(u32::to_string).collect();
    for at in list.places("section") {
        let Some(entries) = list.at(at).and_then(|s| s.child("sldIdLst")) else {
            continue;
        };
        for k in entries.places("sldId").into_iter().rev() {
            if entries
                .read(k)
                .is_some_and(|e| attr(&e, "id").is_some_and(|id| wanted.contains(id)))
            {
                entries.remove(k);
            }
        }
    }
    let mut entries = Owned::named(Some("p14"), "sldIdLst", Some(P14));
    for id in ids {
        entries.push(Owned::named(Some("p14"), "sldId", Some(P14)).with_attr("id", &id.to_string()));
    }
    let section = Owned::named(Some("p14"), "section", Some(P14))
        .with_attr("name", SECTION)
        .with_attr("id", &section_guid(save))
        .with(entries);
    let last = list.places("section").last().copied();
    match last {
        Some(at) => {
            let after = list.after(at);
            list.insert(after, section);
        }
        None => list.push(section),
    }
    Ok(package.with_tree(presentation, tree.with_root(Arc::new(root.close())))?)
}

/// `package` without a section named [`SECTION`] that holds no slide (the copies it held
/// gone); as it is where there is none.
///
/// # Errors
/// The package's.
pub fn without_empty_section(package: &Package, presentation: &str) -> Result<Package, SlidesError> {
    let Some(tree) = package.tree(presentation)? else {
        return Ok(package.clone());
    };
    let mut root = Owned::open(tree.root());
    let Some(list) = section_list(&mut root) else {
        return Ok(package.clone());
    };
    let empty = |section: &ooxml_xml::Element| {
        attr(section, "name") == Some(SECTION)
            && ooxml_xml::view::child(section, "sldIdLst")
                .is_none_or(|l| ooxml_xml::view::children(l, "sldId").next().is_none())
    };
    let gone: Vec<usize> = list
        .places("section")
        .into_iter()
        .filter(|&at| list.read(at).is_some_and(|s| empty(&s)))
        .collect();
    if gone.is_empty() {
        return Ok(package.clone());
    }
    for at in gone.into_iter().rev() {
        list.remove(at);
    }
    Ok(package.with_tree(presentation, tree.with_root(Arc::new(root.close())))?)
}
