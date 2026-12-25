//! A deck's embedded faces and the recorded symbol tables (`ooxml-slides-layout`'s `faces`,
//! `ooxml-fonts`' `eot`, `mtx` and `measured`) against pptx2svg 0.3.10's, frozen by
//! `python/frozen_faces.py` for every deck of the pptx VRT and the pptx-agent fixtures and trial
//! decks that embeds a font (`frozen/pptx2svg/faces/`): per family and cut the decoded TrueType
//! file's SHA-256 and length, or the problem's code, and per family the measure table, number
//! for number; and Symbol's and Wingdings' recorded tables.

#![allow(clippy::unwrap_used, clippy::panic)]

use ooxml_fonts::testing::repo_office;
use ooxml_oracle::slides_faces::compare_tree;
use std::path::Path;

#[test]
fn every_embedded_face_decodes_and_measures_as_pptx2svg_did() {
    let frozen = Path::new(env!("CARGO_MANIFEST_DIR")).join("frozen/pptx2svg");
    let summary = compare_tree(&frozen.join("faces"), &frozen.join("decks"));
    let [cuts, cuts_equal, tables, tables_equal] = summary.counts;
    eprintln!("embedded faces: {cuts} cuts, {cuts_equal} equal; {tables} tables, {tables_equal} equal");
    assert!(cuts >= 4 && tables >= 4, "the frozen faces are there");
    assert!(summary.skipped.is_empty(), "decks not compared: {:?}", summary.skipped);
    assert!(
        summary.differences.is_empty(),
        "faces that differ from 0.3.10's: {:#?}",
        summary.differences.iter().take(5).collect::<Vec<_>>()
    );
}

/// A family a deck lists in `p:embeddedFontLst` without carrying its data (the BetterOffice
/// decks exported from Google Slides list Inter so) is measured as PowerPoint draws it: as the
/// missing face it is, in Calibri, and a cloud face in its own table, whether listed or not
/// (`powerpoint/observations/embedded-list.json`, `probes/embedded_list_probe.py`).
#[test]
fn a_family_listed_without_its_data_measures_as_powerpoint_draws_it() {
    use ooxml_text::{DrawingMeasure, Faces, Style};
    use std::sync::Arc;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let observed: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("powerpoint/observations/embedded-list.json")).unwrap(),
    )
    .unwrap();
    let text = observed["text"].as_str().unwrap();
    let size = observed["size_pt"].as_f64().unwrap();
    let sample = std::fs::read(root.join("frozen/pptx2svg/decks/vrt/sample.pptx")).unwrap();
    let plain = ooxml_opc::Package::open(Arc::from(sample), &ooxml_opc::Limits::default()).unwrap();
    for (name, deck) in observed["decks"].as_object().unwrap() {
        let boxes = deck["boxes"].as_object().unwrap();
        let package = if name == "listed" {
            let xml = String::from_utf8(plain.read("ppt/presentation.xml").unwrap().unwrap().to_vec()).unwrap();
            let entries: String = boxes
                .keys()
                .map(|face| format!(r#"<p:embeddedFont><p:font typeface="{face}"/></p:embeddedFont>"#))
                .collect();
            let xml = xml.replacen(
                "<p:defaultTextStyle>",
                &format!("<p:embeddedFontLst>{entries}</p:embeddedFontLst><p:defaultTextStyle>"),
                1,
            );
            plain.with_bytes("ppt/presentation.xml", Arc::from(xml.into_bytes()))
        } else {
            plain.clone()
        };
        let deck = ooxml_slides::Deck::read(package).unwrap();
        assert_eq!(
            deck.properties().embedded_fonts.len(),
            0,
            "{name}: an entry without a cut is not a face"
        );
        let measure = ooxml_slides_render::SlideFonts::of_deck(&deck, repo_office()).measure;
        for (face, seen) in boxes {
            let powerpoint = seen["line_width_pt"].as_f64().unwrap();
            let faces = Faces {
                latin: Some(face),
                east_asian: None,
                complex: None,
                symbol: None,
            };
            // the measure answers CSS pixels
            let ours = measure.width(text, size, Style::REGULAR, faces) * 0.75;
            // PowerPoint's line bounds round to its layout grid; the widths agree within 0.5 %
            assert!(
                (ours - powerpoint).abs() / powerpoint < 0.005,
                "{name} {face}: {ours} pt, PowerPoint {powerpoint} pt"
            );
        }
    }
}

/// A deck's faces kept across its versions (`FaceMemo`) are its faces' tables, decoded once:
/// a version whose edit wrote no font part reads the same tables; one that wrote a font part
/// (here the same bytes again) decodes them again.
#[test]
fn kept_faces_are_decoded_again_only_for_a_changed_font_part() {
    use ooxml_slides_layout::faces::{deck_faces, FaceMemo};
    use std::sync::Arc;

    let bytes =
        std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("frozen/pptx2svg/decks/vrt/real-basic-theme.pptx"))
            .unwrap();
    let opened = ooxml_opc::Package::open(Arc::from(bytes), &ooxml_opc::Limits::default()).unwrap();
    let deck = |package: &ooxml_opc::Package| ooxml_slides::Deck::read(package.clone()).unwrap();
    let memo = FaceMemo::default();
    let first = memo.tables(&deck(&opened));
    assert!(first.len() >= 2, "the deck embeds Lato and Raleway");
    assert_eq!(first, deck_faces(&deck(&opened), None).tables());
    let slide = "ppt/slides/slide1.xml";
    let text_edit = opened.with_bytes(slide, opened.read(slide).unwrap().unwrap().to_vec().into());
    let kept = memo.tables(&deck(&text_edit));
    assert!(
        first.iter().zip(&kept).all(|((_, a), (_, b))| Arc::ptr_eq(a, b)),
        "not decoded again"
    );
    let font = "ppt/fonts/Lato-regular.fntdata";
    let font_edit = text_edit.with_bytes(font, opened.read(font).unwrap().unwrap().to_vec().into());
    let again = memo.tables(&deck(&font_edit));
    assert_eq!(again, first, "the same faces");
    assert!(!Arc::ptr_eq(&again["lato"], &first["lato"]), "decoded again");
}
