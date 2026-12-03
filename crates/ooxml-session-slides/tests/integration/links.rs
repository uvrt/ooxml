//! Hyperlinks on a deck's text as pptx-agent 0.1.27 writes them (`links-0.1.json`, recorded
//! from the frozen reference by ph4-t2/scripts/ref_links.py): each case's calls run through a
//! session, then the edited shape's `p:txBody`, its part's relationships and
//! `[Content_Types].xml` compared with 0.1's bytes -- a link added, changed, set again,
//! taken off; links in a text spec (one address twice, two addresses); text replaced in a
//! link and rewritten over one; an empty address refused.
//!
//! One case departs on purpose: a link in the speaker notes is related to the notes page,
//! where 0.1 related it to the slide and left the notes' `r:id` naming nothing.

use crate::common::{call, session};
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_session::DocKind;
use serde_json::{json, Value};
use std::sync::Arc;

const PLAN: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
);
const NOTED: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/notes-by-pptx-agent-0.1.pptx");
const RECORDED: &str = include_str!("links-0.1.json");

fn text(package: &Package, part: &str) -> String {
    String::from_utf8(package.read_saved(part).unwrap().unwrap().to_vec()).unwrap()
}

/// The `p:txBody` of the shape `id` (or, `notes`, of the notes placeholder) in `xml`.
fn body(xml: &str, notes: bool) -> String {
    let shape = xml
        .split("<p:sp>")
        .find(|s| {
            if notes {
                s.contains(r#"type="body""#)
            } else {
                s.contains(r#"<p:cNvPr id="2""#)
            }
        })
        .unwrap();
    let start = shape.find("<p:txBody>").unwrap();
    let end = shape.find("</p:txBody>").unwrap() + "</p:txBody>".len();
    shape[start..end].to_owned()
}

#[test]
fn links_are_written_related_and_let_go_as_0_1_does() {
    let cases: Vec<Value> = serde_json::from_str(RECORDED).unwrap();
    assert_eq!(cases.len(), 11);
    for case in &cases {
        let name = case["case"].as_str().unwrap();
        let notes = name == "notes";
        let bytes = if case["deck"] == json!("noted") { NOTED } else { PLAN };
        let s = session();
        let d = s.open(Arc::from(bytes), DocKind::Pptx, "plan.pptx").unwrap();
        for (given, (tool, arguments)) in case["replies"].as_array().unwrap().iter().zip(
            case["calls"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| (c[0].as_str().unwrap(), &c[1])),
        ) {
            let mut arguments = arguments.clone();
            arguments["doc"] = json!(d.to_string());
            let reply = call(&s, tool, arguments);
            assert_eq!(reply["ok"], given["ok"], "{name} {tool}: {reply}");
            if given["ok"] == json!(false) {
                assert_eq!(reply["error"]["code"], given["error"]["code"], "{name}: {reply}");
                assert_eq!(reply["error"]["message"], given["error"]["message"], "{name}: {reply}");
            }
        }
        let saved = Package::open(Arc::from(s.save(&d).unwrap().as_slice()), &Limits::default()).unwrap();
        let part = case["part"].as_str().unwrap();
        assert_eq!(
            body(&text(&saved, part), notes),
            case["body"].as_str().unwrap(),
            "{name}"
        );
        assert_eq!(
            text(&saved, "[Content_Types].xml"),
            case["types"].as_str().unwrap(),
            "{name}"
        );
        let rels = ooxml_opc::name::rels_for(part);
        if notes {
            // the departure: the link's relationship on the notes page, the slide's untouched
            let given = Package::open(Arc::from(NOTED), &Limits::default()).unwrap();
            let slide_rels = "ppt/slides/_rels/slide1.xml.rels";
            assert_eq!(text(&saved, slide_rels), text(&given, slide_rels), "{name}");
            let mine = text(&saved, &rels);
            assert!(
                mine.contains(r#"<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.org/a" TargetMode="External"/>"#),
                "{mine}"
            );
        } else {
            assert_eq!(text(&saved, &rels), case["rels"].as_str().unwrap(), "{name}");
        }
    }
}
