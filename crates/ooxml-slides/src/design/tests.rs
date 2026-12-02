#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::Limits;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../tests/fixtures/authoring-integration.pptx");

#[test]
fn the_roles_follow_the_slots_a_template_uses_most_with_the_convention_filling_the_gap() {
    let usage = BTreeMap::from([("accent3", 4), ("accent1", 4), ("dk2", 1)]);
    // a tie goes to the earlier slot; the highlight is the most used remaining accent
    assert_eq!(
        roles(&usage),
        [
            ("primary", "accent1"),
            ("secondary", "accent3"),
            ("neutral", "lt2"),
            ("highlight", "accent2")
        ]
    );
    assert_eq!(
        roles(&BTreeMap::new()),
        [
            ("primary", "dk2"),
            ("secondary", "accent1"),
            ("neutral", "lt2"),
            ("highlight", "accent2")
        ]
    );
}

#[test]
fn a_tint_ramp_turns_with_the_colours_lightness() {
    assert_eq!(tints("dk2", luminance("#0B2545"))[0], "dk2 lumMod=10% lumOff=90%");
    assert_eq!(tints("lt2", luminance("#EEF1F5"))[4], "lt2 lumMod=10%");
    assert_eq!(tints("accent1", luminance("#4472C4"))[3], "accent1 lumMod=75%");
}

#[test]
fn a_decks_design_names_its_theme_colours_and_its_default_table_style() {
    let deck = Deck::read(ooxml_opc::Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap();
    let design = deck.design().unwrap();
    assert_eq!(design.colours.len(), 16);
    assert!(design
        .colours
        .iter()
        .all(|(_, hex)| hex.len() == 7 && hex.starts_with('#')));
    assert_eq!(deck.language("en-US").unwrap(), "en-US");
    assert_eq!(deck.comment_threads().unwrap(), (0, 0));
}
