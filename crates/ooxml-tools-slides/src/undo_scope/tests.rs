#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::Limits;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/real-financial-report.pptx");

fn deck() -> Deck {
    Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap()
}

#[test]
fn a_slide_scope_is_its_parts_then_its_layout_and_master() {
    let deck = deck();
    let first = &deck.slides()[0];
    let parts = slide_scope(&deck, &format!("s:{}", first.id)).unwrap();
    assert_eq!(parts[0], first.part);
    assert_eq!(parts[1], rels_for(&first.part));
    let layout = first.layout.clone().unwrap();
    let master = first.master.clone().unwrap();
    let tail: Vec<&str> = parts[parts.len() - 4..].iter().map(String::as_str).collect();
    assert_eq!(
        tail,
        [layout.as_str(), &rels_for(&layout), master.as_str(), &rels_for(&master)]
    );
    // nothing shared is followed: no other slide, layout, master or theme among its own
    let own = &parts[..parts.len() - 4];
    assert!(own
        .iter()
        .all(|p| !p.contains("slideLayout") && !p.contains("slideMaster") && !p.contains("theme")));
    assert_eq!(
        parts,
        slide_scope(&deck, &first.id.to_string()).unwrap(),
        "the bare id too"
    );
}

#[test]
fn a_scope_that_names_no_slide_is_not_found_by_its_id() {
    let deck = deck();
    let error = slide_scope(&deck, "s:999").unwrap_err();
    assert_eq!(error.message(), "no slide '999'");
    assert_eq!(error.field(), Some("scope"));
    assert_eq!(error.code().as_str(), "not_found");
}

#[test]
fn every_layout_and_master_is_shared() {
    let deck = deck();
    let shared = template_parts(&deck).unwrap();
    let templates = deck.masters().unwrap().len() + deck.layouts().unwrap().len();
    assert_eq!(shared.len(), 2 * templates);
    assert!(shared.iter().any(|p| p.starts_with("ppt/slideMasters/")));
    assert!(shared.iter().any(|p| p.starts_with("ppt/slideLayouts/_rels/")));
}
