use crate::common::{call, minimal, session, session_of, DECK};
use ooxml_base::Limits;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::Package;
use ooxml_session::DocKind;
use ooxml_session_slides::exports;
use serde_json::{json, Value};
use std::sync::Arc;

#[test]
fn opens_and_saves_a_deck_byte_for_byte_and_closes_it() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let opened = s.snapshot(&d).unwrap();
    let summary = s.format_doc(&d).unwrap().summary(opened.any()).unwrap();
    assert_eq!(
        Value::Object(summary),
        json!({"slides": 1, "title": null, "size": {"w": 720.0, "h": 405.0}, "next": "call describe"})
    );
    let saved = s.save(&d).unwrap();
    let given = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let again = Package::open(Arc::from(saved.as_slice()), &Limits::default()).unwrap();
    assert_eq!(again.part_names(), given.part_names());
    for part in given.part_names() {
        assert_eq!(
            again.read_saved(&part).unwrap(),
            given.read_saved(&part).unwrap(),
            "{part}"
        );
    }
    s.close(&d).unwrap();
    assert!(s.snapshot(&d).is_err());
}

#[test]
fn every_tool_not_served_is_refused_not_supported_and_changes_nothing() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let mut asked = 0;
    for export in exports(false) {
        let name = export["name"].as_str().unwrap();
        if matches!(
            name,
            "undo"
                | "read_batch"
                | "describe"
                | "ppt_read_slides"
                | "find_text"
                | "replace_text"
                | "check"
                | "render"
                | "save_document"
                | "set_properties"
                | "ppt_design_facts"
                | "ppt_compare_slides"
                | "ppt_set_text"
                | "ppt_format_text"
                | "ppt_add_shape"
                | "ppt_tiles"
                | "ppt_add_svg"
                | "ppt_add_connector"
                | "ppt_set_shape"
                | "ppt_arrange"
                | "ppt_add_picture"
                | "ppt_add_table"
                | "ppt_edit_table"
                | "edit_chart"
                | "edit_smartart"
                | "ppt_add_slide"
                | "ppt_draft_slides"
                | "ppt_manage_slides"
                | "ppt_edit_master"
                | "ppt_set_theme"
                | "ppt_comments"
                | "style_by_value"
                // its sample and copies are settled (and refused) before it waits
                | "ppt_follow_sample"
        ) {
            continue;
        }
        let reply = call(&s, name, minimal(&export, &d.to_string()));
        assert_eq!(reply["ok"], json!(false), "{name}: {reply}");
        let form = reply["error"]["details"]["not_supported"].as_str().unwrap_or_default();
        assert!(
            form.starts_with(name) && form.ends_with(" on a deck"),
            "{name}: {reply}"
        );
        asked += 1;
    }
    assert_eq!(asked, 0);
    assert_eq!(s.snapshot(&d).unwrap().number(), 0);
    let undone = call(&s, "undo", json!({"doc": d.to_string()}));
    assert_eq!(undone["ok"], json!(false), "{undone}");
}

#[test]
fn describe_reads_the_deck_at_a_glance() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let reply = call(&s, "describe", json!({"doc": d.to_string()}));
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert_eq!(reply["summary"], json!("1 slide(s), 1 layout(s)"));
    assert_eq!(reply["data"]["slides"][0]["id"], json!("s:256"));
    assert_eq!(reply["data"]["baseline_problems"], json!([]));
    assert_eq!(s.snapshot(&d).unwrap().number(), 0);
}

#[test]
fn ppt_read_slides_reads_the_outline_compact_and_svg() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let reply = call(
        &s,
        "ppt_read_slides",
        json!({"doc": d.to_string(), "detail": "outline"}),
    );
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert_eq!(reply["summary"], json!("Outline of slide(s) 1"));
    assert!(reply["data"].as_str().unwrap().starts_with("<!-- s:256 "), "{reply}");
    let compact = call(
        &s,
        "ppt_read_slides",
        json!({"doc": d.to_string(), "detail": "compact"}),
    );
    assert_eq!(compact["total"], json!(6), "{compact}");
    let svg = call(&s, "ppt_read_slides", json!({"doc": d.to_string(), "detail": "svg"}));
    assert_eq!(svg["ok"], json!(true), "{svg}");
    assert_eq!(svg["summary"], json!("SVG view of slide(s) 1"), "{svg}");
}

/// The deck with one more text box on its slide: a short date field (`datetime1`) in a box
/// one line high, too narrow for some dates on one line.
fn deck_with_a_date_field() -> Vec<u8> {
    let given = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let slide = String::from_utf8(given.read("ppt/slides/slide1.xml").unwrap().unwrap().to_vec()).unwrap();
    let field = r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="Date box"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="6000000" y="400000"/><a:ext cx="700000" cy="420000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr wrap="square" lIns="0" rIns="0" tIns="0" bIns="0"/><a:lstStyle/><a:p><a:fld id="{B2C3D4E5-0000-4000-8000-000000000001}" type="datetime1"><a:rPr lang="en-US" sz="1800"/><a:t>1/1/70</a:t></a:fld><a:endParaRPr lang="en-US" sz="1800"/></a:p></p:txBody></p:sp></p:spTree>"#;
    let slide = slide.replacen("</p:spTree>", field, 1);
    given
        .with_bytes("ppt/slides/slide1.xml", Arc::from(slide.into_bytes()))
        .save()
        .unwrap()
}

#[test]
fn the_checks_lay_date_fields_out_at_the_call_date_not_the_session_clock() {
    use ooxml_session::CallContext;
    let s = session();
    let d = s
        .open(Arc::from(deck_with_a_date_field()), DocKind::Pptx, "deck.pptx")
        .unwrap();
    let format = s.format_doc(&d).unwrap();
    let head = s.snapshot(&d).unwrap();
    let at = |date: Option<&str>| {
        let context = CallContext {
            date: date.map(str::to_owned),
            ..CallContext::default()
        };
        format.checks(head.any(), None, &["256".to_owned()], &context).unwrap()
    };
    // the session's clock stands at the epoch: a check that read it would give the epoch's
    // facts for every call
    let epoch = at(None);
    let late = at(Some("2025-12-31T09:00:00Z"));
    assert_eq!(at(Some("1970-01-01T00:00:00Z")), epoch);
    assert_ne!(late, epoch, "{late:?}");
    assert_eq!(at(Some("2025-12-31T23:00:00Z")), late);
}

#[test]
fn an_id_a_refused_call_drew_stays_drawn_with_no_new_version() {
    let shape = |fill: &str, d: &str| json!({"doc": d, "slide": "s:256", "items": [{"preset": "rect", "box": {"x": 10, "y": 10, "w": 100, "h": 50}, "fill": fill}]});
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap().to_string();
    let first = call(&s, "ppt_add_shape", shape("accent1", &d));
    let undone = call(&s, "undo", json!({"doc": d}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    let refused = call(&s, "ppt_add_shape", shape("notacolour", &d));
    assert_eq!(refused["ok"], json!(false), "{refused}");
    assert_eq!(refused["version"], json!(0), "{refused}");
    let again = call(&s, "ppt_add_shape", shape("accent1", &d));
    assert_eq!(again["version"], json!(2), "{again}");
    let id = |reply: &Value| {
        let address = reply["created"][0].as_str().unwrap().to_owned();
        address.rsplit('.').next().unwrap().parse::<u64>().unwrap()
    };
    // the undone shape's id and the refused call's both stay drawn
    assert_eq!(id(&again), id(&first) + 2, "{first} {again}");
}

#[test]
fn undo_by_scope_takes_a_slides_changes_from_under_the_others_numbered_as_0_1() {
    // pptx-agent 0.1's frozen test_undo_by_slide_leaves_the_other_slides_changes: 256, 257,
    // 256; the 257 change taken out (a new state), then 256's two (back to 0), then 257's
    // brought back (a new state)
    let shape = |d: &str, slide: &str| json!({"doc": d, "slide": slide, "items": [{"preset": "rect", "box": {"x": 10, "y": 10, "w": 100, "h": 50}}]});
    let s = session();
    let deck: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/notes-by-pptx-agent-0.1.pptx");
    let d = s.open(Arc::from(deck), DocKind::Pptx, "deck.pptx").unwrap().to_string();
    for slide in ["s:256", "s:257", "s:256"] {
        let reply = call(&s, "ppt_add_shape", shape(&d, slide));
        assert_eq!(reply["ok"], json!(true), "{reply}");
    }
    let reply = call(&s, "undo", json!({"doc": d, "scope": "257"}));
    assert_eq!(
        (&reply["version"], &reply["summary"], &reply["data"]),
        (
            &json!(4),
            &json!(format!("Undid 1 step(s) of 257 of {d}")),
            &json!({"scope": "257", "steps": 1, "version": 4})
        ),
        "{reply}"
    );
    let reply = call(&s, "undo", json!({"doc": d, "scope": "s:256", "steps": 2}));
    assert_eq!(reply["version"], json!(0), "{reply}");
    let reply = call(&s, "undo", json!({"doc": d, "scope": "257", "redo": true}));
    assert_eq!(
        (&reply["version"], &reply["summary"]),
        (&json!(5), &json!(format!("Redid 1 step(s) of 257 of {d}"))),
        "{reply}"
    );
    let reply = call(&s, "undo", json!({"doc": d, "scope": "s:999"}));
    assert_eq!(
        (
            &reply["error"]["code"],
            &reply["error"]["field"],
            &reply["error"]["message"]
        ),
        (&json!("not_found"), &json!("scope"), &json!("no slide '999'")),
        "{reply}"
    );
    assert_eq!(
        reply["error"]["valid_options"],
        json!(["s:256", "s:257", "s:258"]),
        "{reply}"
    );
}

#[test]
fn each_call_undo_and_redo_names_the_version_it_published_in_commit_order() {
    let shape = |d: &str| json!({"doc": d, "slide": "s:256", "items": [{"preset": "rect", "box": {"x": 10, "y": 10, "w": 100, "h": 50}}]});
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap().to_string();
    let context = ooxml_session::CallContext::default();
    let run = |name: &str, arguments: Value| {
        let result = s.call(name, arguments, &context);
        (result.version, result.app.commit)
    };
    let (one, a) = run("ppt_add_shape", shape(&d));
    let (two, b) = run("ppt_add_shape", shape(&d));
    let (undone, c) = run("undo", json!({"doc": d}));
    let (redone, e) = run("undo", json!({"doc": d, "redo": true}));
    // the state numbers repeat (an undo's is the state it returns to); the commits do not
    assert_eq!((one, two, undone, redone), (Some(1), Some(2), Some(1), Some(2)));
    let commits: Vec<u64> = [a, b, c, e].into_iter().map(Option::unwrap).collect();
    assert!(commits.windows(2).all(|w| w[0] < w[1]), "{commits:?}");
    assert_eq!(
        commits[3],
        s.snapshot(&ooxml_session::DocId::parse(&d).unwrap()).unwrap().version()
    );
    // a read publishes nothing; nor does a refusal
    assert_eq!(run("describe", json!({"doc": d})).1, None);
    assert_eq!(run("undo", json!({"doc": d, "redo": true})).1, None);
    // nor does it reach the model
    assert!(!call(&s, "ppt_add_shape", shape(&d))
        .as_object()
        .unwrap()
        .contains_key("commit"));
}

/// `render` draws a slide with the host's raster and keeps it: asked again of the same version,
/// the store answers (`cached`); a sheet tiles the kept image and is kept whole; without a raster it is refused with the tools served.
#[test]
fn render_draws_with_the_host_raster_and_keeps_the_image() {
    let format = ooxml_session_slides::SlidesFormat {
        raster: Some(Arc::new(ooxml_slides_render::SlideRaster::folders(&[], false))),
        ..ooxml_session_slides::SlidesFormat::new(repo_office_tables())
    };
    let s = session_of(format);
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let ask = json!({"doc": d.to_string(), "slides": [1], "width": 320});
    let first = call(&s, "render", ask.clone());
    assert_eq!(first["ok"], json!(true), "{first}");
    assert!(first["summary"]
        .as_str()
        .unwrap()
        .starts_with("Rendered slide(s) 1; check: "));
    assert_eq!(first["data"]["cached"], json!([]));
    let again = call(&s, "render", ask.clone());
    assert_eq!(again["data"]["cached"], json!([1]), "{again}");
    // a sheet of the same width: its tile is the one kept, the sheet drawn once and kept whole
    let sheet = json!({"doc": d.to_string(), "slides": [1], "width": 320, "sheet": {}});
    let tiled = call(&s, "render", sheet.clone());
    assert_eq!(tiled["data"]["cached"], json!(false), "{tiled}");
    assert_eq!(tiled["data"]["cached_tiles"], json!([1]));
    assert_eq!(tiled["data"]["sheet"]["width"], json!(320));
    let kept = call(&s, "render", sheet);
    assert_eq!(kept["data"]["cached"], json!(true));
    let bare = session();
    let d = bare.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let refused = call(&bare, "render", json!({"doc": d.to_string(), "slides": [1]}));
    assert_eq!(
        refused["error"]["details"]["not_supported"],
        json!("render without a raster")
    );
}

/// Still time for a made-up deck's store.
struct Still;

impl ooxml_store::Clock for Still {
    fn monotonic(&self) -> std::time::Duration {
        std::time::Duration::ZERO
    }
}

impl ooxml_base::Clock for Still {
    fn now(&self) -> ooxml_base::context::Timestamp {
        ooxml_base::context::Timestamp { seconds: 0, nanos: 0 }
    }

    fn monotonic(&self) -> std::time::Duration {
        std::time::Duration::ZERO
    }
}

/// `package`, a made-up deck no edit could leave (the editor refuses a version it cannot
/// read), as the head of a store of its own.
fn head_of(package: Package) -> ooxml_session::AnyVersion {
    let stored = ooxml_session::Stored::new(ooxml_store::Store::new(
        ooxml_session_slides::DeckDoc::opened(package),
        ooxml_store::StoreConfig::default(),
        Arc::new(Still),
    ));
    ooxml_session::Stored::<ooxml_session_slides::DeckDoc>::any(stored.head())
}

/// The save gate's validation of `package` ([`head_of`]), as `doc` sees it.
fn validation_of(doc: &dyn ooxml_session::FormatDoc, package: Package) -> Value {
    doc.validation(&head_of(package)).unwrap().to_json()
}

/// A changing call's checks and a batch's (from `before`) of `package` ([`head_of`]), as
/// `doc` sees them.
fn checks_of(doc: &dyn ooxml_session::FormatDoc, before: &Package, package: Package) -> (Value, Value) {
    let context = ooxml_session::CallContext::default();
    let (token, clock) = (ooxml_session::CancelToken::new(), Still);
    let cancel = ooxml_session::CallCancel::new(&context, &token, &clock);
    let (before, head) = (head_of(before.clone()), head_of(package));
    let touched = ["s:256".to_owned()];
    let call = doc.checks(&head, None, &touched, &context).unwrap();
    let batch = doc.batch_checks(Some(&before), &head, None, &context, &cancel).unwrap();
    (Value::Object(call), Value::Object(batch))
}

#[test]
fn a_version_that_cannot_be_read_as_a_deck_is_a_new_problem_naming_its_part_never_a_check_skipped() {
    const PRESENTATION: &str = "ppt/presentation.xml";
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let doc = s.format_doc(&d).unwrap();
    let given = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let clean = validation_of(doc.as_ref(), given.clone());
    assert_eq!(clean["new"], json!([]));
    let unreadable = json!({"new": [{"code": "unreadable_part", "part": PRESENTATION,
        "element": PRESENTATION,
        "message": "[unreadable_part] ppt/presentation.xml: it cannot be read, so it was not checked",
        "severity": "problem"}], "fixed": [], "baseline": clean["baseline"]});
    // its XML cut short: the error names the part
    let cut = given.with_bytes(PRESENTATION, Arc::from(&b"<p:presentation"[..]));
    assert_eq!(validation_of(doc.as_ref(), cut), unreadable);
    // gone: the error names none, so the presentation part as opened is named
    let gone = given.without(PRESENTATION).unwrap();
    assert_eq!(validation_of(doc.as_ref(), gone), unreadable);
}

#[test]
fn checks_of_a_version_that_cannot_be_read_say_they_did_not_run_naming_its_part_never_nothing() {
    const PRESENTATION: &str = "ppt/presentation.xml";
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let doc = s.format_doc(&d).unwrap();
    let given = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let (call, batch) = checks_of(doc.as_ref(), &given, given.clone());
    assert_eq!(call["validate"]["new"], json!([]));
    assert!(call["slides"].is_array());
    assert_eq!(batch["validate"]["new"], json!([]));
    let unreadable = json!({"validate": {"new": [{"code": "unreadable_part", "part": PRESENTATION,
        "element": PRESENTATION,
        "message": "[unreadable_part] ppt/presentation.xml: it cannot be read, so it was not checked",
        "severity": "problem"}], "fixed": [], "baseline": call["validate"]["baseline"]}});
    let unreadable = (unreadable.clone(), unreadable);
    // its XML cut short: the error names the part
    let cut = given.with_bytes(PRESENTATION, Arc::from(&b"<p:presentation"[..]));
    assert_eq!(checks_of(doc.as_ref(), &given, cut), unreadable);
    // gone: the error names none, so the presentation part as opened is named
    let gone = given.without(PRESENTATION).unwrap();
    assert_eq!(checks_of(doc.as_ref(), &given, gone), unreadable);
}

/// A picture added to a slide stays undoable by its slide's scope after a slide is added
/// (ph4-cf-fix3): keeping the slide numbers by reference current reads the deck's tags
/// parts (`DeckKey::Tags`), not every slide's relationships, so the new slide's step is not
/// entangled with the picture's.
#[test]
fn a_picture_added_stays_undoable_by_its_slide_after_a_slide_is_added() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap().to_string();
    let png: Arc<[u8]> = Arc::from(&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90wS\xde\0\0\0\x0cIDATx\x9cc\xf8\xcf\xc0\0\0\x03\x01\x01\0\xc9\xfe\x92\xef\0\0\0\0IEND\xaeB`\x82"[..]);
    let context = ooxml_session::CallContext {
        blobs: Some(Arc::new(ooxml_tools::blobs::BlobList(vec![ooxml_tools::blobs::Blob {
            handle: "b1".into(),
            name: "dot.png".into(),
            mime: "image/png".into(),
            data: png,
        }]))),
        ..ooxml_session::CallContext::default()
    };
    let arguments = json!({"doc": d, "image": "b1", "slide": "s:256", "box": {"x": 100, "y": 120, "w": 50, "h": 50}});
    let reply = crate::common::call_as(&s, "ppt_add_picture", arguments, &context);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let reply = call(
        &s,
        "ppt_add_slide",
        json!({"doc": d, "layout": "Authoring Contract Layout"}),
    );
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let reply = call(&s, "undo", json!({"doc": d, "scope": "s:256"}));
    assert_eq!(reply["ok"], json!(true), "{reply}");
}
