//! The problems a deck opened with, found the first time a call asks (efficiency audit E10):
//! open and a read never look for them; describe, check, render's facts and an edit's checks
//! give what a fresh validation gives; callers racing to ask first get the same problems,
//! found once. Every name here is made up.

use crate::common::{call, session, session_of, DECK};
use ooxml_base::Limits;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::Package;
use ooxml_session::{DocKind, Session};
use ooxml_session_slides::{SlidesDoc, SlidesFormat};
use ooxml_slides::Deck;
use ooxml_tools_slides::OpenedProblems;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Barrier};

/// The one-slide deck with made-up problems: an `r:` attribute naming no relationship of its
/// slide, and a part no relationship reaches that has no content type.
fn deck_with_problems() -> Vec<u8> {
    let given = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let slide = "ppt/slides/slide1.xml";
    let xml = String::from_utf8(given.read(slide).unwrap().unwrap().to_vec()).unwrap();
    assert!(xml.contains("<p:cSld"));
    let xml = xml.replacen("<p:cSld", r#"<p:cSld r:id="rIdMadeUp""#, 1);
    given
        .with_bytes(slide, Arc::from(xml.into_bytes()))
        .with_bytes("ppt/made-up.bin", Arc::from(&b"made up"[..]))
        .save()
        .unwrap()
}

/// What looking for the problems at open found (the deck read whole, then validated).
fn found_at_open(bytes: &[u8]) -> Vec<String> {
    let deck = Deck::read(Package::open(Arc::from(bytes), &Limits::default()).unwrap()).unwrap();
    ooxml_slides::validate::check(&deck)
        .iter()
        .map(|p| ooxml_tools_slides::problems::problem(p).message)
        .collect()
}

/// A session whose decks are drawn with the ooxml-fonts bundle's faces.
fn raster_session() -> Session {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    session_of(SlidesFormat {
        raster: Some(Arc::new(ooxml_slides_render::SlideRaster::folders(
            &[root.join("python/ooxml-fonts/src/ooxml_fonts/files")],
            false,
        ))),
        ..SlidesFormat::new(repo_office_tables())
    })
}

fn slides_doc(s: &Session, d: &ooxml_session::DocId) -> Arc<dyn ooxml_session::FormatDoc> {
    s.format_doc(d).unwrap()
}

fn found(doc: &Arc<dyn ooxml_session::FormatDoc>) -> bool {
    doc.as_any().downcast_ref::<SlidesDoc>().unwrap().problems_found()
}

#[test]
fn open_and_a_read_never_look_for_them_describe_finds_what_open_found() {
    let bytes = deck_with_problems();
    let expected = found_at_open(&bytes);
    assert!(expected.len() >= 2, "{expected:?}");
    let s = raster_session();
    let d = s.open(Arc::from(bytes), DocKind::Pptx, "deck.pptx").unwrap();
    let doc = slides_doc(&s, &d);
    assert!(!found(&doc));
    let read = call(
        &s,
        "ppt_read_slides",
        json!({"doc": d.to_string(), "detail": "compact"}),
    );
    assert_eq!(read["ok"], json!(true), "{read}");
    assert!(!found(&doc), "a read looked for the problems");
    let described = call(&s, "describe", json!({"doc": d.to_string()}));
    assert_eq!(described["data"]["baseline_problems"], json!(expected), "{described}");
    assert!(found(&doc));
    assert_eq!(
        doc.baseline().iter().map(|p| p.message.clone()).collect::<Vec<_>>(),
        expected
    );
}

/// The validation of `package` against what the deck opened with (`opened`), by a fresh
/// validator, as `check` words it: the delta and the problems now.
fn fresh_validation(package: &Package, opened: &[u8]) -> Value {
    let at_open = Deck::read(Package::open(Arc::from(opened), &Limits::default()).unwrap()).unwrap();
    let baseline: Vec<_> = ooxml_slides::validate::check(&at_open)
        .iter()
        .map(ooxml_tools_slides::problems::problem)
        .collect();
    let deck = Deck::read(package.clone()).unwrap();
    let (now, delta) = ooxml_tools_slides::problems::validation(&deck, &baseline);
    let mut out = delta.to_json();
    out["problems"] = Value::from(now.iter().map(|p| p.to_json()).collect::<Vec<_>>());
    out
}

/// What render's facts say of the validation, as `fresh` (a fresh validation) would have it
/// said: the new problems where there are any.
fn render_says(fresh: &Value) -> Value {
    match fresh["new"].as_array() {
        Some(new) if !new.is_empty() => fresh["new"].clone(),
        _ => Value::Null,
    }
}

#[test]
fn check_and_render_say_what_a_fresh_validation_says_as_the_deck_is_edited() {
    let bytes = deck_with_problems();
    let s = raster_session();
    let d = s.open(Arc::from(bytes.clone()), DocKind::Pptx, "deck.pptx").unwrap();
    let doc = d.to_string();
    let ok = |reply: Value| {
        assert_eq!(reply["ok"], json!(true), "{reply}");
        reply
    };
    let compare = |s: &Session, step: &str| {
        let fresh = fresh_validation(s.snapshot(&d).unwrap().package(), &bytes);
        let checked = ok(call(s, "check", json!({"doc": doc})));
        assert_eq!(checked["data"]["validate"], fresh, "{step}");
        let drawn = ok(call(s, "render", json!({"doc": doc, "slides": [1], "width": 200})));
        assert_eq!(
            drawn["data"]["check"]["new_problems"],
            render_says(&fresh),
            "{step}: {drawn}"
        );
        fresh
    };
    let unedited = compare(&s, "unedited");
    assert_eq!(unedited["baseline"], json!(found_at_open(&bytes).len()));
    for (step, tool, args) in [
        (
            "add",
            "ppt_add_slide",
            json!({"doc": doc, "layout": "Authoring Contract Layout"}),
        ),
        (
            "add again",
            "ppt_add_slide",
            json!({"doc": doc, "layout": "Authoring Contract Layout", "at": 1}),
        ),
        (
            "text",
            "ppt_set_text",
            json!({"doc": doc, "items": [{"target": "256.2", "text": "Made-up words"}]}),
        ),
        (
            "move",
            "ppt_manage_slides",
            json!({"doc": doc, "action": "move", "slide": "s:256", "to": 3}),
        ),
        (
            "delete",
            "ppt_manage_slides",
            json!({"doc": doc, "action": "delete", "slide": "s:256"}),
        ),
    ] {
        ok(call(&s, tool, args));
        compare(&s, step);
    }
    // the slide with the made-up problem is gone: fixed, as a fresh validation says
    let last = fresh_validation(s.snapshot(&d).unwrap().package(), &bytes);
    assert_ne!(last["fixed"], json!([]), "{last}");
}

#[test]
fn concurrent_first_render_and_check_find_the_problems_once_and_agree() {
    let bytes = deck_with_problems();
    let expected = found_at_open(&bytes);
    for _ in 0..3 {
        let s = raster_session();
        let d = s.open(Arc::from(bytes.clone()), DocKind::Pptx, "deck.pptx").unwrap();
        let doc = slides_doc(&s, &d);
        let fresh = fresh_validation(s.snapshot(&d).unwrap().package(), &bytes);
        let start = Barrier::new(2);
        let (drawn, checked) = std::thread::scope(|scope| {
            let drawn = scope.spawn(|| {
                start.wait();
                call(&s, "render", json!({"doc": d.to_string(), "slides": [1], "width": 200}))
            });
            let checked = scope.spawn(|| {
                start.wait();
                call(&s, "check", json!({"doc": d.to_string()}))
            });
            (drawn.join().unwrap(), checked.join().unwrap())
        });
        assert_eq!(checked["data"]["validate"], fresh, "{checked}");
        assert_eq!(drawn["data"]["check"]["new_problems"], render_says(&fresh), "{drawn}");
        assert!(found(&doc));
        assert_eq!(
            doc.baseline().iter().map(|p| p.message.clone()).collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn callers_racing_to_ask_first_get_the_same_problems_found_once() {
    let bytes = deck_with_problems();
    let expected = found_at_open(&bytes);
    for _ in 0..4 {
        let s = session();
        let d = s.open(Arc::from(bytes.clone()), DocKind::Pptx, "deck.pptx").unwrap();
        let doc = slides_doc(&s, &d);
        let slides = doc.as_any().downcast_ref::<SlidesDoc>().unwrap();
        let start = Barrier::new(2);
        let (a, b) = std::thread::scope(|scope| {
            let ask = || {
                start.wait();
                let problems = slides.problems();
                (
                    problems.as_ptr() as usize,
                    problems.iter().map(|p| p.message.clone()).collect::<Vec<_>>(),
                )
            };
            let a = scope.spawn(ask);
            let b = scope.spawn(ask);
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_eq!(a.0, b.0, "found twice");
        assert_eq!(a.1, expected);
        assert_eq!(b.1, expected);
    }
}
