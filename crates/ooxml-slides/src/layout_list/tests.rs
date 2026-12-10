#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use std::collections::BTreeSet;

/// One master, eleven layouts: ids 2147483648 (the master) to 2147483659.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
const PRESENTATION: &str = "ppt/presentation.xml";

/// The sample with its layouts' ids (by place, from 1) and its master's id as given.
fn deck(layouts: &[(usize, u64)], master: Option<u64>) -> Package {
    let package = Package::open(std::sync::Arc::from(SAMPLE), &ooxml_base::Limits::default()).unwrap();
    let edit = |package: Package, part: &str, entry: &str, ids: &[(usize, u64)]| {
        let xml = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
        let mut out = String::new();
        let mut rest = xml.as_str();
        let mut at = 0;
        while let Some(k) = rest.find(&format!("<p:{entry} id=\"")) {
            at += 1;
            let start = k + entry.len() + 8;
            out.push_str(&rest[..start]);
            let end = start + rest[start..].find('"').unwrap();
            match ids.iter().find(|(place, _)| *place == at) {
                Some((_, id)) => out.push_str(&id.to_string()),
                None => out.push_str(&rest[start..end]),
            }
            rest = &rest[end..];
        }
        out.push_str(rest);
        let tree = ooxml_xml::parse(out.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
        package.with_tree(part, tree).unwrap()
    };
    let package = edit(package, MASTER, "sldLayoutId", layouts);
    match master {
        Some(id) => edit(package, PRESENTATION, "sldMasterId", &[(1, id)]),
        None => package,
    }
}

/// The ids `clashing` gives where every entry but the layout at `later` (from 1) is kept.
fn renumbered(package: &Package, later: usize) -> Vec<(String, u64, u64)> {
    let listed = template_ids(package, PRESENTATION).unwrap();
    let layout = format!("ppt/slideLayouts/slideLayout{later}.xml");
    let kept: BTreeSet<(String, u64)> = listed
        .iter()
        .filter(|e| e.target != layout)
        .map(|e| (e.target.clone(), e.id))
        .collect();
    clashing(package, PRESENTATION, &kept)
        .unwrap()
        .into_iter()
        .map(|c| (c.target, c.was, c.is))
        .collect()
}

const BASE: u64 = 2_147_483_648;
const HIGH: u64 = 2_147_483_700;

#[test]
fn a_clash_takes_one_more_than_the_largest_id_before_it_as_powerpoint_repairs() {
    // the four decks of observation deck-template-ids-2026-12-10, and the id PowerPoint's
    // repair gave the later entry of each
    let layout = |n: usize| format!("ppt/slideLayouts/slideLayout{n}.xml");
    assert_eq!(
        renumbered(&deck(&[(11, BASE + 2)], None), 11),
        [(layout(11), BASE + 2, BASE + 11)]
    );
    assert_eq!(
        renumbered(&deck(&[(2, HIGH), (9, HIGH)], None), 9),
        [(layout(9), HIGH, HIGH + 1)]
    );
    assert_eq!(renumbered(&deck(&[(5, BASE)], None), 5), [(layout(5), BASE, BASE + 5)]);
    assert_eq!(
        renumbered(&deck(&[(5, HIGH)], Some(HIGH)), 5),
        [(layout(5), HIGH, HIGH + 1)]
    );
}

#[test]
fn ids_of_their_own_and_ids_kept_are_no_clash() {
    let package = deck(&[], None);
    let every: BTreeSet<(String, u64)> = BTreeSet::new();
    assert!(clashing(&package, PRESENTATION, &every).unwrap().is_empty());
    assert_eq!(next_template_id(&package, PRESENTATION).unwrap(), BASE + 12);
}
