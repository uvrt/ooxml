#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use serde_json::json;
use std::sync::Arc;

/// pptx2svg's frozen sample: its theme's fonts are Calibri (major and minor), its master's
/// title style `+mj-lt`, its first slide on the title slide layout.
const SAMPLE: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

/// The sample with its first slide's shapes `shapes`, and each part's text replaced as
/// `parts` says (`part`, `from`, `to`).
fn deck(shapes: &str, parts: &[(&str, &str, &str)]) -> Deck {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let mut package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    for (part, from, to) in parts {
        let read = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
        let text = String::from_utf8(read.read(part).unwrap().unwrap().to_vec()).unwrap();
        assert!(text.contains(from), "{part} has {from}");
        let changed = text.replacen(from, to, 1);
        package = package.with_bytes(part, Arc::from(changed.into_bytes()));
    }
    Deck::read(package).unwrap()
}

/// A text box `id` holding one paragraph: its `a:pPr` (`""`: none) and runs (`rPr` inner
/// XML, text).
fn text_box(id: u32, list: &str, paragraph: &str, runs: &[(&str, &str)]) -> String {
    let runs: String = runs
        .iter()
        .map(|(props, text)| format!(r#"<a:r><a:rPr lang="en-US">{props}</a:rPr><a:t>{text}</a:t></a:r>"#))
        .collect();
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="3657600" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle>{list}</a:lstStyle><a:p>{paragraph}{runs}</a:p></p:txBody></p:sp>"#
    )
}

fn latin(face: &str) -> String {
    format!(r#"<a:latin typeface="{face}"/>"#)
}

/// A 1x2 table `id`, each cell's run properties given, in table style `style` (none: the
/// deck's default).
fn table(id: u32, cells: [&str; 2], style: Option<&str>) -> String {
    let cells: String = cells
        .iter()
        .map(|props| {
            format!(
                r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US">{props}</a:rPr><a:t>Cell</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>"#
            )
        })
        .collect();
    let style = style
        .map(|s| format!("<a:tableStyleId>{s}</a:tableStyleId>"))
        .unwrap_or_default();
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Table {id}"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="914400" y="3657600"/><a:ext cx="3657600" cy="740664"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" bandRow="1">{style}</a:tblPr><a:tblGrid><a:gridCol w="1828800"/><a:gridCol w="1828800"/></a:tblGrid><a:tr h="370840">{cells}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

/// The first slide's `non_theme_fonts` as a check lists them.
fn listed(deck: &Deck) -> Value {
    let entry = &deck.slides()[0];
    Value::from(typefaces_json(&slide_typefaces(deck, repo_office(), entry), PER_SLIDE).0)
}

#[test]
fn a_face_typed_on_a_run_is_listed_with_its_fix() {
    let shapes = text_box(2, "", "", &[("", "Themed")]) + &text_box(3, "", "", &[(&latin("Verdana"), "Typed")]);
    assert_eq!(
        listed(&deck(&shapes, &[])),
        json!([{"at": "256.3", "face": "Verdana", "source": "run", "replaces": "+mn-lt Calibri",
                "fix": {"target": "256.3", "font": "theme"}}])
    );
}

#[test]
fn theme_faces_symbol_faces_and_unseen_slots_are_not_listed() {
    let shapes = [
        text_box(2, "", "", &[(&latin("Calibri"), "theme name")]),
        text_box(3, "", "", &[(&latin("+mj-lt"), "pointer")]),
        text_box(4, "", "", &[(&latin("Wingdings"), "x")]),
        // an East Asian or complex-script face over Latin text draws nothing
        text_box(
            5,
            "",
            "",
            &[(r#"<a:ea typeface="MS Mincho"/><a:cs typeface="Arial"/>"#, "Latin text")],
        ),
        // the theme's own Japanese face
        text_box(6, "", "", &[("<a:ea typeface=\"ＭＳ Ｐゴシック\"/>", "日本語")]),
        // a face typed on an empty run
        text_box(7, "", "", &[(&latin("Verdana"), " ")]),
    ]
    .concat();
    assert_eq!(listed(&deck(&shapes, &[])), json!([]));
}

#[test]
fn each_slot_by_its_script_and_where_it_is_set() {
    let shapes = [
        text_box(2, "", "", &[(r#"<a:ea typeface="MS Mincho"/>"#, "日本語")]),
        text_box(
            3,
            "",
            r#"<a:pPr><a:defRPr><a:latin typeface="Georgia"/></a:defRPr></a:pPr>"#,
            &[("", "Para")],
        ),
        text_box(
            4,
            r#"<a:lvl1pPr><a:defRPr><a:latin typeface="Georgia"/></a:defRPr></a:lvl1pPr>"#,
            "",
            &[("", "List")],
        ),
    ]
    .concat();
    let found = listed(&deck(&shapes, &[]));
    let brief: Vec<(String, String, String)> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let text = |k: &str| e[k].as_str().unwrap().to_owned();
            (text("at"), text("face"), text("source"))
        })
        .collect();
    assert_eq!(
        brief,
        [
            ("256.2".into(), "MS Mincho".into(), "run".into()),
            ("256.3".into(), "Georgia".into(), "paragraph".into()),
            ("256.4".into(), "Georgia".into(), "list style lvl1".into()),
        ]
    );
}

#[test]
fn a_face_the_master_types_is_the_templates_choice() {
    let title = |props: &str| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="ctrTitle"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US">{props}</a:rPr><a:t>Title</a:t></a:r></a:p></p:txBody></p:sp>"#
        )
    };
    let master = [(
        "ppt/slideMasters/slideMaster1.xml",
        r#"<a:latin typeface="+mj-lt"/>"#,
        r#"<a:latin typeface="Georgia"/>"#,
    )];
    // inherited from the master, or typed as the master types it: not drift
    assert_eq!(listed(&deck(&title(""), &master)), json!([]));
    assert_eq!(listed(&deck(&title(&latin("georgia")), &master)), json!([]));
    // typed over the master's face: listed, with the master's face it replaces
    assert_eq!(
        listed(&deck(&title(&latin("Verdana")), &master)),
        json!([{"at": "256.2", "face": "Verdana", "source": "run", "replaces": "Georgia",
                "fix": {"target": "256.2", "font": "theme"}}])
    );
}

#[test]
fn a_tables_cells_are_one_entry() {
    let typed = latin("Verdana");
    assert_eq!(
        listed(&deck(&table(4, [&typed, &typed], None), &[])),
        json!([{"at": "256.4", "cells": "all", "face": "Verdana", "source": "run", "replaces": "+mn-lt Calibri",
                "fix": {"target": "256.4", "font": "theme"}}])
    );
    let one = listed(&deck(&table(4, ["", &typed], None), &[]));
    assert_eq!(one[0]["cells"], json!(["cell0,1"]));
}

#[test]
fn a_table_styles_face_is_fixed_with_the_pointer_it_stands_for() {
    let id = "{00000000-0000-0000-0000-00000000AB01}";
    let styles = format!(
        r#""><a:tblStyle styleId="{id}" styleName="Made up"><a:wholeTbl><a:tcTxStyle><a:font><a:latin typeface="Georgia"/><a:ea typeface=""/><a:cs typeface=""/></a:font></a:tcTxStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#
    );
    let found = deck(
        &table(4, ["", ""], Some(id)),
        &[("ppt/tableStyles.xml", "\"/>", &styles)],
    );
    assert_eq!(
        listed(&found),
        json!([{"at": "256.4", "cells": "all", "face": "Georgia", "source": "table style", "replaces": "+mn-lt Calibri",
                "fix": {"target": "256.4", "font": "+mn-lt"}}])
    );
}
