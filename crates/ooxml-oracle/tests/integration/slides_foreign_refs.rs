//! A host's ref (`$card`) made before another editor's version came in with a shape and a slide
//! of its own under the ids ours have: a call by it reaches ours, never theirs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session as host_with};
use ooxml_host::HostSession;
use serde_json::json;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

/// A box `$card` with `text` on the first slide, and a slide `$page` with `text` on it.
fn added(host: &HostSession, text: &str) {
    let on = |slide: &str, name: &str| {
        json!({"doc": "d1", "slide": slide, "items": [{"preset": "rect", "ref": name, "text": text,
            "box": {"x": 1, "y": 1, "w": 50, "h": 50}}]})
    };
    for (tool, arguments) in [
        ("ppt_add_shape", on("s:256", "card")),
        (
            "ppt_add_slide",
            json!({"doc": "d1", "layout": "Authoring Contract Layout", "ref": "page"}),
        ),
        ("ppt_add_shape", on("$page", "box")),
    ] {
        let reply = call(host, tool, arguments);
        assert_eq!(reply["ok"], json!(true), "{tool}: {reply:#}");
    }
}

#[test]
fn a_ref_of_ours_never_reaches_what_theirs_brought_under_its_id() {
    let (ours, theirs) = (host_with(DECK), host_with(DECK));
    added(&ours, "our words");
    added(&theirs, "their words");
    let id = ooxml_session::DocId::parse("d1").unwrap();
    let file = theirs.save(&id).unwrap().data;
    let from = ooxml_session::RefreshFrom::data(Arc::from(DECK));
    ours.refresh("d1", &from, Arc::from(file), "Ada").unwrap();
    let count = || {
        let package = ours.session().snapshot(&id).unwrap().package().clone();
        let slides = package
            .part_names()
            .into_iter()
            .filter(|p| p.starts_with("ppt/slides/slide"));
        slides
            .map(|p| String::from_utf8(package.read(&p).unwrap().unwrap().to_vec()).unwrap())
            .map(|xml| xml.matches("<a:t>their words</a:t>").count())
            .sum::<usize>()
    };
    assert_eq!(count(), 2);
    let text = json!({"doc": "d1", "items": [{"target": "$card", "text": "written"}]});
    let reply = call(&ours, "ppt_set_text", text);
    assert_eq!(count(), 2, "$card: {reply:#}");
    let delete = json!({"doc": "d1", "action": "delete", "slide": "$page"});
    let reply = call(&ours, "ppt_manage_slides", delete);
    assert_eq!(count(), 2, "$page: {reply:#}");
}
