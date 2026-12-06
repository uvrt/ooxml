//! A call that looks at a slide and keeps it still gets that slide checked (`Done::checked`,
//! 0.1's `call.touch`): `delete_empty_placeholders` that deletes nothing lists the slide's
//! empty placeholders in its checks, and says it touched nothing.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use serde_json::json;

/// test_slide_numbers' deck: four slides, s:256 to s:259.
const DECK: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/1de2f0dba5bf8e0c8e82e4b03c7f46c06e0714f48ec6e6112a95f15f24ccfcb9.pptx"
);

#[test]
fn a_slide_kept_as_it_was_is_still_checked() {
    let s = session(DECK);
    // an empty title placeholder: kept (fill it), so nothing changes
    let added = call(
        &s,
        "ppt_add_slide",
        json!({"doc": "d1", "layout": "Title Only", "at": 1}),
    );
    assert_eq!(added["ok"], json!(true), "{added:#}");
    let slide = added["data"]["slide"].as_str().unwrap().to_owned();
    let reply = call(
        &s,
        "ppt_manage_slides",
        json!({"doc": "d1", "action": "delete_empty_placeholders", "slide": slide}),
    );
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert_eq!(reply["data"]["deleted"], json!([]), "{reply:#}");
    assert_eq!(reply["checks"]["slides"], json!([slide]), "{reply:#}");
    let empty = reply["checks"]["empty_placeholders"].as_array().expect("listed");
    assert_eq!(empty.len(), 1, "{reply:#}");
    assert_eq!(empty[0]["type"], json!("title"), "{reply:#}");
    // checked, not touched: nothing changed, so the application is told of no change
    assert!(reply["changed"].as_array().is_none_or(Vec::is_empty), "{reply:#}");
    let app = s
        .call(
            "ppt_manage_slides",
            json!({"doc": "d1", "action": "delete_empty_placeholders", "slide": slide}),
            &ooxml_host::CallAs::default(),
        )
        .unwrap();
    assert!(app.app.touched.is_empty(), "{:?}", app.app.touched);
    assert!(app.app.changed_parts.is_empty(), "{:?}", app.app.changed_parts);
}
