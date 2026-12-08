#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::{Limits, Package};
use serde_json::json;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// The fixture as pptx-agent 0.1.27's `describe` gives it (its reply, abridged).
#[test]
fn a_deck_is_described_as_0_1_describes_it() {
    let deck = Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap();
    let arguments = Map::new();
    let call = DeckCall {
        deck: &deck,
        doc: "d1",
        tool: "describe",
        arguments: &arguments,
        baseline: &[],
        language: "en-US",
        limits: &ooxml_tools::Limits::default(),
        date: "2026-01-05T09:00:00Z",
        editor: None,
        batch: false,
        written: &[],
        blobs: None,
        pictures: ooxml_tools_pictures::PictureInputs::default(),
        sources: crate::call::DeckSources::NONE,
        checking: crate::call::DeckChecking::NONE,
        opened: None,
        others: crate::call::DeckOthers::NONE,
    };
    let done = describe(&Describe { doc: "d1".into() }, &call, &Never).unwrap();
    assert_eq!(done.summary, "1 slide(s), 1 layout(s)");
    let data = done.data.unwrap();
    assert_eq!(
        data["slides"],
        json!([{"id": "s:256", "n": 1, "title": null, "layout": "Authoring Contract Layout", "shapes": 6,
            "content_area": {"x": 28.8, "y": 97.2, "w": 662.4, "h": 279.0}, "notes": false}])
    );
    assert_eq!(
        data["masters"],
        json!([{"id": "M0", "name": "Authoring Contract Master", "text": [{"id": "M0.1", "text": "MASTER CONTRACT"}]}])
    );
    assert_eq!(
        data["layouts"],
        json!([{"id": "L1", "name": "Authoring Contract Layout", "placeholders": [],
            "text": [{"id": "L1.1", "text": "LAYOUT CONTRACT"}]}])
    );
    assert_eq!(
        data["properties"],
        json!({"title": null, "author": "pptx-glimpse", "language": "en-US"})
    );
    assert_eq!(data["size"], json!({"w": 720.0, "h": 405.0}));
    assert_eq!(
        data["theme"]["roles"],
        json!({"primary": "dk2", "secondary": "accent1", "neutral": "lt2", "highlight": "accent2"})
    );
    assert_eq!(data["baseline_problems"], json!([]));
    assert!(data.get("comments").is_none());
}

fn body(kind: Option<&str>, bounds: Frame) -> Placeholder {
    Placeholder {
        kind: kind.map(str::to_owned),
        idx: None,
        bounds: Some(bounds),
        local: None,
        prompt: None,
    }
}

#[test]
fn the_content_area_is_the_body_placeholders_else_the_band_under_the_title() {
    let size = (12_192_000, 6_858_000);
    let bodies = [
        body(None, (100, 200, 300, 400)),
        body(Some("body"), (500, 100, 100, 100)),
    ];
    assert_eq!(content_area(size, &bodies, &[]), (100, 100, 500, 500));
    let title = [body(Some("title"), (457_200, 274_320, 11_277_600, 914_400))];
    // a rule under the title lowers the top; a footer band raises the bottom
    let frames = [
        (457_200, 1_300_000, 11_277_600, 0),
        (457_200, 6_200_000, 2_000_000, 300_000),
    ];
    let top = 1_300_000 + INCH * 15 / 100;
    assert_eq!(
        content_area(size, &title, &frames),
        (457_200, top, 11_277_600, 6_200_000 - INCH * 8 / 100 - top)
    );
    assert_eq!(
        content_area(size, &[], &[]),
        (
            365_760,
            INCH * 12 / 10 + INCH * 15 / 100,
            12_192_000 - 2 * 365_760,
            6_858_000 - 365_760 - 1_234_440
        )
    );
}
