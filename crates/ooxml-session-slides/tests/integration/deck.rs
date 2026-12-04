use crate::common::{call, minimal, session, DECK};
use ooxml_base::Limits;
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
                | "ppt_design_facts"
                | "ppt_set_text"
                | "ppt_format_text"
                | "ppt_add_shape"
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
    assert_eq!(asked, 21);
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
fn ppt_read_slides_reads_the_outline_and_compact_and_refuses_svg() {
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
    assert_eq!(
        svg["error"]["details"]["not_supported"],
        json!("ppt_read_slides svg on a deck"),
        "{svg}"
    );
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
