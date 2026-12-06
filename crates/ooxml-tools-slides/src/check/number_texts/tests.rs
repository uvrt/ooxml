#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::{Limits, Package};
use serde_json::json;
use std::sync::Arc;

const SAMPLE: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

fn sp(id: u32, placeholder: &str, text: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="S{id}"/><p:cNvSpPr/><p:nvPr>{placeholder}</p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

fn deck(shapes: &str) -> Deck {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    Deck::read(package).unwrap()
}

#[test]
fn shapes_and_cells_are_read_and_the_slides_furniture_is_not() {
    let table = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="457200"/><a:gridCol w="457200"/></a:tblGrid><a:tr h="370840"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Doors</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>2.7</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#;
    let shapes = sp(2, "", "Revenue rose 12%") + &sp(3, r#"<p:ph type="sldNum" idx="12"/>"#, "1") + table;
    let deck = deck(&shapes);
    let id = deck.slides()[0].id;
    let found = number_texts(&deck, &json!({"slides": [1]}).as_object().unwrap().clone()).unwrap();
    let read: Vec<(&str, &str)> = found.iter().map(|t| (t.at.as_str(), t.text.as_str())).collect();
    assert_eq!(
        read,
        [
            (format!("{id}.2").as_str(), "Revenue rose 12%"),
            (format!("{id}.4/cell0,0").as_str(), "Doors"),
            (format!("{id}.4/cell0,1").as_str(), "2.7"),
        ]
    );
    assert!(found
        .iter()
        .all(|t| t.written.is_empty() && t.slide == format!("s:{id}")));
}

#[test]
fn a_documents_scope_is_refused_with_the_way_out() {
    let deck = deck("");
    let refused = number_texts(&deck, &json!({"pages": [1]}).as_object().unwrap().clone()).unwrap_err();
    let error = refused.to_json();
    assert_eq!(error["code"], "invalid_arguments");
    assert_eq!(error["field"], "pages");
    assert_eq!(error["message"], "a deck has slides, not pages: give slides");
}
