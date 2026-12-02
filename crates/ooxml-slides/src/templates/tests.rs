#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_opc::Limits;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../tests/fixtures/authoring-integration.pptx");

#[test]
fn masters_and_layouts_are_keyed_from_their_list_ids() {
    let deck = Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap();
    let master = "ppt/slideMasters/slideMaster1.xml";
    assert_eq!(
        deck.masters().unwrap(),
        [Template {
            key: Sheet::Master(0),
            part: master.into(),
            name: "Authoring Contract Master".into(),
            master: None,
        }]
    );
    let layout = Template {
        key: Sheet::Layout(1),
        part: "ppt/slideLayouts/slideLayout1.xml".into(),
        name: "Authoring Contract Layout".into(),
        master: Some(master.into()),
    };
    assert_eq!(deck.layouts().unwrap(), std::slice::from_ref(&layout));
    assert_eq!(deck.template(&Sheet::Layout(1)).unwrap(), Some(layout));
    assert_eq!(deck.template(&Sheet::Layout(2)).unwrap(), None);
    assert_eq!(deck.template(&Sheet::Slide(256)).unwrap(), None);
}
