//! A deck opened with a redline (round 68): the deck held never has its copies -- every read,
//! find, check, the changes feed and a move's `to` see its own slides only -- and a save
//! writes them, hidden, at the end, `app.xml` counting them; the same save twice, the same
//! bytes; a file that holds copies opened again is cleaned and says what it held; a
//! refresh's file is cleaned with a redline or without; `list`, `accept` (of all, of some
//! slides) and `off`; the per-slide base rule of a refresh (a slide only the other editor
//! changed is compared with their version from then on, one both changed keeps its base);
//! a redline asked of another kind is refused. Made-up decks only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{call, session, DECK};
use ooxml_opc::Package;
use ooxml_session::{
    CallContext, DocId, DocKind, Format, PackageFormat, RedlineAsk, RedlineOpen, RefreshFrom, Session, SessionError,
};
use ooxml_slides::redline::{without_copies, Kind};
use ooxml_slides::Deck;
use serde_json::{json, Value};
use std::sync::Arc;

fn open(s: &Session, bytes: &[u8], redline: Option<RedlineOpen>) -> DocId {
    s.open_as(
        Arc::from(bytes),
        DocKind::Pptx,
        "deck.pptx",
        None,
        None,
        redline.as_ref(),
    )
    .unwrap()
}

fn on() -> Option<RedlineOpen> {
    Some(RedlineOpen::default())
}

fn ok(reply: Value) -> Value {
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

fn set_text(s: &Session, doc: &str, target: &str, text: &str) {
    ok(call(
        s,
        "ppt_set_text",
        json!({"doc": doc, "items": [{"target": target, "text": text}]}),
    ));
}

/// A slide added, with a text box saying `text`: its `s:<id>`.
fn add_slide(s: &Session, doc: &str, text: &str) -> String {
    let added = ok(call(
        s,
        "ppt_add_slide",
        json!({"doc": doc, "layout": "Authoring Contract Layout"}),
    ));
    let slide = added["created"][0].as_str().unwrap().to_owned();
    let id = slide.trim_start_matches("s:");
    ok(call(
        s,
        "ppt_add_shape",
        json!({"doc": doc, "slide": id, "items": [{"preset": "rect", "box": {"x": 10, "y": 10, "w": 50, "h": 40}, "text": text}]}),
    ));
    slide
}

/// The shape a slide added by [`add_slide`] says its text in.
fn text_of(slide: &str) -> String {
    format!("{}.2", slide.trim_start_matches("s:"))
}

fn package(bytes: &[u8]) -> Package {
    Package::open(Arc::from(bytes), &ooxml_base::Limits::default()).unwrap()
}

/// The deck saved, and what the save said of its redline.
fn saved(s: &Session, d: &DocId) -> (Vec<u8>, Option<ooxml_session::RedlineSaved>) {
    let head = s.snapshot(d).unwrap();
    let saved = s.save_at(d, head.any(), ooxml_session::SaveHow::default()).unwrap();
    (saved.data, saved.facts.redline)
}

/// Each slide of `bytes`: its id, whether it is hidden, the kind its mark names.
fn slides(bytes: &[u8]) -> Vec<(u32, bool, Option<Kind>)> {
    let package = package(bytes);
    let deck = Deck::read(package.clone()).unwrap();
    deck.slides()
        .iter()
        .map(|slide| {
            let xml = String::from_utf8(package.read(&slide.part).unwrap().unwrap().to_vec()).unwrap();
            let mark = ooxml_slides::redline::marker::read(&package, &slide.part).unwrap();
            (slide.id, xml.contains("show=\"0\""), mark.map(|m| m.kind))
        })
        .collect()
}

/// The base file, three slides: the made-up deck's, and two added with texts.
fn three() -> (Vec<u8>, String, String) {
    let s = session();
    let d = open(&s, DECK, None);
    let doc = d.to_string();
    let b = add_slide(&s, &doc, "Bee words");
    let c = add_slide(&s, &doc, "Sea words");
    (s.save(&d).unwrap(), b, c)
}

fn redline(s: &Session, d: &DocId, ask: &RedlineAsk) -> Result<Value, ooxml_tools::ToolError> {
    s.format_doc(d).unwrap().redline(ask).unwrap()
}

type Listed = Vec<(String, String, String)>;

/// The copies `list` says the next save writes: `(kind, slide, base)`.
fn listed(s: &Session, d: &DocId) -> Listed {
    let list = redline(s, d, &RedlineAsk::List).unwrap();
    list["copies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let text = |k: &str| c[k].as_str().unwrap().to_owned();
            (text("kind"), text("slide"), text("base"))
        })
        .collect()
}

fn copy(kind: &str, slide: &str, base: &str) -> (String, String, String) {
    (kind.to_owned(), slide.to_owned(), base.to_owned())
}

fn refresh(s: &Session, d: &DocId, base: &[u8], file: &[u8]) -> ooxml_session::Refreshed {
    s.refresh(
        d,
        &RefreshFrom::data(Arc::from(base)),
        Arc::from(file),
        "Ada",
        &CallContext::default(),
    )
    .unwrap()
}

#[test]
fn a_save_writes_the_copies_at_the_end_hidden_and_counted() {
    let (base, b, _) = three();
    let s = session();
    let d = open(&s, &base, on());
    let doc = d.to_string();
    set_text(&s, &doc, "256.2", "Ours now");
    add_slide(&s, &doc, "Fresh words");
    ok(call(
        &s,
        "ppt_manage_slides",
        json!({"doc": doc, "action": "delete", "slide": b.trim_start_matches("s:")}),
    ));
    let (bytes, facts) = saved(&s, &d);
    assert_eq!(
        facts,
        Some(ooxml_session::RedlineSaved {
            copies: 3,
            removed: 0,
            kept_from_file: 0
        })
    );
    let slides = slides(&bytes);
    assert_eq!(slides.len(), 6, "{slides:?}");
    let shown: Vec<_> = slides
        .iter()
        .take(3)
        .map(|(_, hidden, mark)| (*hidden, *mark))
        .collect();
    assert_eq!(shown, vec![(false, None); 3]);
    let copies: Vec<_> = slides
        .iter()
        .skip(3)
        .map(|(_, hidden, mark)| (*hidden, *mark))
        .collect();
    assert_eq!(
        copies,
        vec![
            (true, Some(Kind::Changed)),
            (true, Some(Kind::Removed)),
            (true, Some(Kind::New))
        ]
    );
    assert!(slides.iter().skip(3).all(|(id, ..)| *id > 2_147_483_000));
    let app = String::from_utf8(package(&bytes).read("docProps/app.xml").unwrap().unwrap().to_vec()).unwrap();
    if app.contains("<Slides>") {
        assert!(app.contains("<Slides>6</Slides>"), "{app}");
    }
    // the same version saved again: the same bytes
    assert_eq!(saved(&s, &d).0, bytes);
    // the agent's save writes them too, and says nothing of them
    let reply = ok(call(
        &s,
        "save_document",
        json!({"doc": doc, "name": "out.pptx", "format": "pptx"}),
    ));
    assert!(!reply.to_string().contains("cop"), "{reply}");
}

#[test]
fn the_deck_held_never_has_its_copies() {
    let (base, _, _) = three();
    let first = session();
    let d = open(&first, &base, on());
    set_text(&first, &d.to_string(), "256.2", "Ours now");
    let (file, _) = saved(&first, &d);
    assert_eq!(slides(&file).len(), 4);
    // opened again with a redline: three slides everywhere
    let s = session();
    let d = open(&s, &file, on());
    let doc = d.to_string();
    let outline = ok(call(&s, "ppt_read_slides", json!({"doc": doc, "detail": "outline"})));
    assert_eq!(outline["summary"], json!("Outline of slide(s) 1, 2, 3"), "{outline}");
    let found = ok(call(&s, "find_text", json!({"doc": doc, "text": "Ours now"})));
    assert_eq!(found["data"].as_array().map(Vec::len), Some(1), "{found}");
    // a move's `to`: as the deck held numbers its slides (a slide number by reference, the
    // host's, is ooxml-host's redline test)
    ok(call(&s, "check", json!({"doc": doc})));
    let feed = s.feed(&d, None, true, &CallContext::default()).unwrap().changes;
    assert_eq!(feed["pages"]["list"].as_array().unwrap().len(), 3);
    let past = call(
        &s,
        "ppt_manage_slides",
        json!({"doc": doc, "action": "move", "slide": "256", "to": 4}),
    );
    assert_eq!(past["ok"], json!(false), "{past}");
    let last = ok(call(
        &s,
        "ppt_manage_slides",
        json!({"doc": doc, "action": "move", "slide": "256", "to": 3}),
    ));
    assert_eq!(last["changed"], json!(["s:256"]), "{last}");
    undo(&s, &doc);
    // what the file held: one copy taken out, listed; nothing to write yet
    let list = redline(&s, &d, &RedlineAsk::List).unwrap();
    assert_eq!(list["cleaned"].as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list["copies"], json!([]));
    let (again, facts) = saved(&s, &d);
    assert_eq!(slides(&again).len(), 3);
    assert_eq!(facts.unwrap().removed, 1);
    // without a redline the file is held as it is: the copy is a hidden slide of it
    let plain = session();
    let d = open(&plain, &file, None);
    assert_eq!(slides(&plain.save(&d).unwrap()).len(), 4);
}

fn undo(s: &Session, doc: &str) {
    ok(call(s, "undo", json!({"doc": doc})));
}

#[test]
fn render_draws_the_slides_held() {
    let format = ooxml_session_slides::SlidesFormat {
        raster: Some(Arc::new(ooxml_slides_render::SlideRaster::folders(&[], false))),
        ..ooxml_session_slides::SlidesFormat::new(ooxml_fonts::testing::repo_office_tables())
    };
    let (base, _, _) = three();
    let first = session();
    let d = open(&first, &base, on());
    set_text(&first, &d.to_string(), "256.2", "Ours now");
    let (file, _) = saved(&first, &d);
    let s = crate::common::session_of(format);
    let d = open(&s, &file, on());
    let past = call(&s, "render", json!({"doc": d.to_string(), "slides": [4], "width": 200}));
    assert_eq!(past["ok"], json!(false), "{past}");
    ok(call(
        &s,
        "render",
        json!({"doc": d.to_string(), "slides": [3], "width": 200}),
    ));
}

#[test]
fn a_refresh_takes_the_copies_out_of_their_file_with_a_redline_or_without() {
    let (base, b, _) = three();
    // their file: a redlined save with a copy of the slide they changed
    let other = session();
    let o = open(&other, &base, on());
    set_text(&other, &o.to_string(), &text_of(&b), "Their words");
    let (file, _) = saved(&other, &o);
    assert_eq!(slides(&file).len(), 4);
    for redlined in [false, true] {
        let s = session();
        let d = open(&s, &base, if redlined { on() } else { None });
        assert!(refresh(&s, &d, &base, &file).changed);
        let now = s.snapshot(&d).unwrap();
        assert_eq!(
            Deck::read(now.any().package().clone()).unwrap().slides().len(),
            3,
            "{redlined}"
        );
        if redlined {
            // their change is theirs: no copy of ours
            assert_eq!(listed(&s, &d), Listed::new());
            let (_, facts) = saved(&s, &d);
            assert_eq!(facts.unwrap().removed, 1);
        }
    }
}

#[test]
fn a_slide_only_they_changed_moves_its_base_one_both_changed_keeps_it() {
    let (base, b, c) = three();
    let s = session();
    let d = open(&s, &base, on());
    let doc = d.to_string();
    // ours: the first slide and the third
    set_text(&s, &doc, "256.2", "Ours on one");
    set_text(&s, &doc, &text_of(&c), "Ours on three");
    // theirs: the second slide (theirs only) and the first, a shape of their own (both)
    let other = session();
    let o = open(&other, &base, None);
    let theirs = o.to_string();
    set_text(&other, &theirs, &text_of(&b), "Theirs on two");
    ok(call(
        &other,
        "ppt_add_shape",
        json!({"doc": theirs, "slide": "256", "items": [{"preset": "rect", "box": {"x": 300, "y": 300, "w": 50, "h": 40}, "text": "Theirs on one"}]}),
    ));
    let file = other.save(&o).unwrap();
    refresh(&s, &d, &base, &file);
    let mut copies = listed(&s, &d);
    copies.sort();
    let mut wanted = vec![copy("changed", "s:256", "whole"), copy("changed", &c, "whole")];
    wanted.sort();
    assert_eq!(copies, wanted);
    // ours on their slide after: compared with their version
    set_text(&s, &doc, &text_of(&b), "Ours on two");
    let copies = listed(&s, &d);
    assert!(copies.contains(&copy("changed", &b, "slide")), "{copies:?}");
}

#[test]
fn accept_moves_the_base_and_off_writes_no_more_copies() {
    let (base, b, c) = three();
    let s = session();
    let d = open(&s, &base, on());
    let doc = d.to_string();
    set_text(&s, &doc, &text_of(&b), "Two changed");
    set_text(&s, &doc, &text_of(&c), "Three changed");
    assert_eq!(listed(&s, &d).len(), 2);
    let accepted = redline(
        &s,
        &d,
        &RedlineAsk::Accept {
            of: Some(vec![b.clone()]),
        },
    )
    .unwrap();
    assert_eq!(accepted["accepted"], json!([b]));
    assert_eq!(listed(&s, &d), vec![copy("changed", &c, "whole")]);
    let wrong = redline(
        &s,
        &d,
        &RedlineAsk::Accept {
            of: Some(vec!["257".to_owned()]),
        },
    )
    .unwrap_err();
    assert_eq!(wrong.code().as_str(), "not_found");
    assert!(wrong.message().contains("s:256"), "{}", wrong.message());
    redline(&s, &d, &RedlineAsk::Accept { of: None }).unwrap();
    assert_eq!(listed(&s, &d), Listed::new());
    // undo leaves the redline as it is: the step taken back is a change against the base
    ok(call(&s, "undo", json!({"doc": doc})));
    assert_eq!(listed(&s, &d), vec![copy("changed", &c, "whole")]);
    redline(&s, &d, &RedlineAsk::Off).unwrap();
    let (bytes, facts) = saved(&s, &d);
    assert_eq!(facts, None);
    assert_eq!(slides(&bytes).len(), 3);
    assert!(redline(&s, &d, &RedlineAsk::List).is_err());
}

#[test]
fn a_base_given_as_bytes_is_cleaned_and_compared_with() {
    let (base, b, _) = three();
    // the file opened holds a change to the second slide since the base
    let s0 = session();
    let d0 = open(&s0, &base, None);
    set_text(&s0, &d0.to_string(), &text_of(&b), "Since the base");
    let file = s0.save(&d0).unwrap();
    let s = session();
    let d = open(
        &s,
        &file,
        Some(RedlineOpen {
            base: Some(Arc::from(base.as_slice())),
        }),
    );
    assert_eq!(listed(&s, &d), vec![copy("changed", &b, "whole")]);
    let (bytes, _) = saved(&s, &d);
    let cleaned = without_copies(&package(&bytes)).unwrap();
    assert_eq!(cleaned.removed.len(), 1);
}

#[test]
fn a_redline_of_another_kind_is_refused() {
    let formats: Vec<Arc<dyn Format>> = vec![Arc::new(PackageFormat(DocKind::Docx))];
    let s = Session::new(
        ooxml_session::SessionConfig::default(),
        crate::common::context(),
        formats,
    );
    let refused = s
        .open_as(Arc::from(DECK), DocKind::Docx, "doc.docx", None, None, on().as_ref())
        .unwrap_err();
    assert!(matches!(refused, SessionError::NoRedline(DocKind::Docx)), "{refused:?}");
    assert_eq!(
        refused.to_tool_error().not_supported_form(),
        Some("a redline of a docx document")
    );
}

/// `bytes` with a text box holding a slide number field on every slide (its cached text `#`, so
/// that a number read back is PowerPoint's own) and the slides `hidden` (from 1) hidden.
fn numbered(bytes: &[u8], hidden: &[usize]) -> Vec<u8> {
    let mut out = package(bytes);
    let deck = Deck::read(out.clone()).unwrap();
    for (k, slide) in deck.slides().iter().enumerate() {
        let xml = String::from_utf8(out.read(&slide.part).unwrap().unwrap().to_vec()).unwrap();
        let field = format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="900" name="Number"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="457200" y="457200"/><a:ext cx="1828800" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2{k}}}" type="slidenum"><a:t>#</a:t></a:fld></a:p></p:txBody></p:sp></p:spTree>"#
        );
        let mut xml = xml.replacen("</p:spTree>", &field, 1);
        if hidden.contains(&(k + 1)) {
            xml = xml.replacen("<p:sld ", "<p:sld show=\"0\" ", 1);
        }
        out = out.with_bytes(&slide.part, Arc::from(xml.into_bytes()));
    }
    out.save().unwrap()
}

/// The decks `powerpoint/probes/redline_session_probe.py` has PowerPoint open (round 68 PR3):
/// Q5's four-slide decks with a slide number field on each, the second slide hidden
/// (`q5-middle`) or the last (`q5-end`); and a deck saved by a session with a redline, a
/// slide changed, one added and one deleted (`session-saved`: three copies at the end).
///
///     OOXML_REDLINE_DECKS=<dir> cargo test -p ooxml-session-slides --test integration -- --ignored redline_decks_for_the_session_probe
#[test]
#[ignore = "writes the probe's decks; run by hand before the probe"]
fn redline_decks_for_the_session_probe() {
    let dir = std::path::PathBuf::from(std::env::var("OOXML_REDLINE_DECKS").expect("OOXML_REDLINE_DECKS"));
    std::fs::create_dir_all(&dir).unwrap();
    let (base, b, _) = three();
    let s = session();
    let d = open(&s, &base, None);
    add_slide(&s, &d.to_string(), "Dee words");
    let four = s.save(&d).unwrap();
    std::fs::write(dir.join("q5-middle.pptx"), numbered(&four, &[2])).unwrap();
    std::fs::write(dir.join("q5-end.pptx"), numbered(&four, &[4])).unwrap();
    let s = session();
    let d = open(&s, &base, on());
    let doc = d.to_string();
    set_text(&s, &doc, "256.2", "Ours now");
    add_slide(&s, &doc, "Fresh words");
    ok(call(
        &s,
        "ppt_manage_slides",
        json!({"doc": doc, "action": "delete", "slide": b.trim_start_matches("s:")}),
    ));
    let (bytes, facts) = saved(&s, &d);
    assert_eq!(facts.unwrap().copies, 3);
    std::fs::write(dir.join("session-saved.pptx"), bytes).unwrap();
}

/// The save of a made-up 100-slide deck with 30 slides changed, a redline on (round 68 PR3's
/// target: under 100 ms in a release build): the fastest of five saves, and the same version's
/// save with the redline off beside it.
///
///     cargo test --release -p ooxml-session-slides --test integration -- --ignored redline_save_bench --nocapture
#[test]
#[ignore = "a benchmark: run by hand, in a release build"]
fn redline_save_bench() {
    let made = session();
    let d = open(&made, DECK, None);
    let doc = d.to_string();
    let slides: Vec<String> = (0..99)
        .map(|k| add_slide(&made, &doc, &format!("Slide words {k}")))
        .collect();
    let base = made.save(&d).unwrap();
    let s = session();
    let d = open(&s, &base, on());
    let doc = d.to_string();
    for (k, slide) in slides.iter().enumerate().step_by(3).take(30) {
        set_text(&s, &doc, &text_of(slide), &format!("Changed words {k} here"));
    }
    let fastest = |s: &Session, d: &DocId| {
        (0..5)
            .map(|_| {
                let start = std::time::Instant::now();
                let (_, facts) = saved(s, d);
                (start.elapsed(), facts.map(|f| f.copies))
            })
            .min()
            .unwrap()
    };
    let (with, copies) = fastest(&s, &d);
    redline(&s, &d, &RedlineAsk::Off).unwrap();
    let (without, _) = fastest(&s, &d);
    println!("redline save: 100 slides, {copies:?} copies: {with:?}; without a redline: {without:?}");
    assert_eq!(copies, Some(30));
}
