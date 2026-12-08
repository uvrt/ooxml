#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::call::{DeckChecking, DeckSources};
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_tools::ToolArgs;
use serde_json::json;
use std::sync::Arc;

/// pptx2svg's frozen sample: six slides on one master's layouts.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn sample() -> Deck {
    Deck::read(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()).unwrap()
}

/// The sample with its first slide holding `shapes` alone.
fn with_first_slide(shapes: &str) -> Deck {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    Deck::read(package).unwrap()
}

/// A text box `id`, `height` EMU tall, of `lines` paragraphs at 18 pt.
fn text_box(id: u32, height: u32, lines: usize) -> String {
    let body: String = (0..lines)
        .map(|n| format!("<a:p><a:r><a:rPr lang=\"en-US\" sz=\"1800\"/><a:t>Line {n}</a:t></a:r></a:p>"))
        .collect();
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="3657600" cy="{height}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{body}</p:txBody></p:sp>"#
    )
}

/// The reply to `save_document` with `arguments` of `deck`, and the file it gave.
fn save(deck: &Deck, arguments: Value) -> (Value, Option<File>) {
    let map = arguments.as_object().unwrap().clone();
    let limits = ooxml_tools::Limits::default();
    let call = DeckCall {
        deck,
        doc: "d1",
        tool: "save_document",
        arguments: &map,
        baseline: &[],
        language: "en-US",
        limits: &limits,
        date: "2026-01-05T09:00:00Z",
        editor: None,
        batch: false,
        written: &[],
        blobs: None,
        pictures: ooxml_tools_pictures::PictureInputs::default(),
        sources: DeckSources::NONE,
        checking: DeckChecking::NONE,
        opened: Some(deck),
        others: crate::call::DeckOthers::NONE,
    };
    let (args, _) = SaveDocument::accept(arguments, Some("pptx")).unwrap();
    match save_document(&args, &call, &Never) {
        Ok(mut done) => {
            let file = done.files.pop();
            (json!({"summary": done.summary, "data": done.data}), file)
        }
        Err(error) => (error.to_json(), None),
    }
}

fn main_type(bytes: &[u8]) -> String {
    let deck = Deck::read(Package::open(Arc::from(bytes), &Limits::default()).unwrap()).unwrap();
    deck.package()
        .content_types()
        .unwrap()
        .of(deck.presentation())
        .unwrap()
        .to_owned()
}

#[test]
fn a_deck_is_saved_as_a_presentation_or_a_template_for_the_application() {
    let deck = sample();
    let (reply, file) = save(&deck, json!({"doc": "d1", "name": "out.pptx", "format": "pptx"}));
    let file = file.unwrap();
    assert_eq!((file.name.as_str(), file.format.as_str()), ("out.pptx", "pptx"));
    assert_eq!(
        reply["summary"],
        format!("Saved out.pptx (pptx, {} bytes)", grouped(file.bytes.len()))
    );
    assert!(main_type(&file.bytes).ends_with("presentationml.presentation.main+xml"));
    let (_, template) = save(&deck, json!({"doc": "d1", "name": "out.potx", "format": "potx"}));
    assert!(main_type(&template.unwrap().bytes).ends_with("presentationml.template.main+xml"));
}

#[test]
fn an_outline_is_every_slide_as_ppt_read_slides_reads_it() {
    let deck = sample();
    let (reply, file) = save(&deck, json!({"doc": "d1", "name": "out.md", "format": "outline"}));
    let text = String::from_utf8(file.unwrap().bytes).unwrap();
    let slides: Vec<_> = deck.slides().iter().collect();
    assert_eq!(text, outline(&deck, &slides).unwrap());
    assert!(text.starts_with("<!-- s:"), "{text}");
    assert!(reply["summary"]
        .as_str()
        .unwrap()
        .starts_with("Saved out.md (outline, "));
}

#[test]
fn what_is_left_in_the_deck_is_listed_and_counted() {
    let deck = with_first_slide(&text_box(2, 300_000, 8));
    let (reply, _) = save(&deck, json!({"doc": "d1", "name": "out.pptx", "format": "pptx"}));
    let overflows = reply["data"]["unresolved"]["overflows"].as_array().unwrap();
    assert_eq!(overflows[0]["shape"], "256.2");
    let summary = reply["summary"].as_str().unwrap();
    assert!(
        summary.contains("; still in the deck: 1 overflows") && summary.ends_with(" (unresolved, listed)"),
        "{summary}"
    );
    // a deck with nothing left says nothing more
    let (fine, _) = save(
        &with_first_slide(&text_box(2, 3_000_000, 1)),
        json!({"doc": "d1", "name": "a.pptx", "format": "pptx"}),
    );
    assert!(fine["data"].get("unresolved").is_none(), "{fine}");
}

#[test]
fn another_kinds_format_and_clean_are_refused_with_the_way_out() {
    let deck = sample();
    let (refused, _) = save(&deck, json!({"doc": "d1", "name": "out.docx", "format": "docx"}));
    assert_eq!(refused["message"], "a deck saves as pptx, potx or outline, not docx");
    assert_eq!(refused["field"], "format");
    assert_eq!(refused["valid_options"], json!(["pptx", "potx", "outline"]));
    let (clean, _) = save(
        &deck,
        json!({"doc": "d1", "name": "a.pptx", "format": "pptx", "clean": true}),
    );
    assert_eq!(
        clean["message"],
        "clean is for documents (docx, dotx); this file is saved as it is: leave clean out"
    );
    assert_eq!(clean["field"], "clean");
    assert_eq!(
        clean["try_call"],
        json!({"tool": "save_document", "arguments": {"doc": "d1", "name": "a.pptx", "format": "pptx"}})
    );
}

/// The sample with a text box on its first slide reading "See slide {written}", whose
/// number is written by reference to the third slide (a tags part's fact, as 0.1 keeps it).
fn with_reference(written: &str) -> (Deck, u32) {
    let third = sample().slides()[2].id;
    let shape = format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Ref"/><p:cNvSpPr txBox="1"/><p:nvPr><p:custDataLst><p:tags r:id="rIdTags"/></p:custDataLst></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="3657600" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>See slide {written}</a:t></a:r></a:p></p:txBody></p:sp>"#
    );
    let tags = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:tagLst {NS}><p:tag name="UVRT_TEXT_FACTS" val="{{&quot;v&quot;:1,&quot;facts&quot;:[{{&quot;source&quot;:&quot;slide:s:{third}&quot;,&quot;slide&quot;:{third},&quot;text&quot;:&quot;{written}&quot;,&quot;p&quot;:0,&quot;at&quot;:10}}]}}"/></p:tagLst>"#
    );
    let package = with_first_slide(&shape).package().clone();
    let rels = "ppt/slides/_rels/slide1.xml.rels";
    let old = String::from_utf8(package.read(rels).unwrap().unwrap().to_vec()).unwrap();
    let new = old.replacen(
        "</Relationships>",
        r#"<Relationship Id="rIdTags" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/tags" Target="../tags/tag1.xml"/></Relationships>"#,
        1,
    );
    let package = package
        .with_bytes(rels, Arc::from(new.into_bytes()))
        .with_bytes("ppt/tags/tag1.xml", Arc::from(tags.into_bytes()));
    (Deck::read(package).unwrap(), third)
}

#[test]
fn a_save_writes_slide_numbers_by_reference_as_the_slides_are_now_and_lists_them() {
    // written when the slide was the 9th, it is the 3rd now
    let (deck, third) = with_reference("9");
    let (reply, file) = save(&deck, json!({"doc": "d1", "name": "a.pptx", "format": "pptx"}));
    assert_eq!(
        reply["data"]["slide_numbers"],
        json!([{"shape": format!("{}.2", sample().slides()[0].id), "slide": format!("s:{third}"), "text": "3", "was": "9"}])
    );
    let saved = Deck::read(Package::open(Arc::from(file.unwrap().bytes), &Limits::default()).unwrap()).unwrap();
    let slide = String::from_utf8(saved.package().read("ppt/slides/slide1.xml").unwrap().unwrap().to_vec()).unwrap();
    assert!(slide.contains("<a:t>See slide 3</a:t>"), "{slide}");
    // already current: nothing renumbered, nothing listed (rule 3: a no-op is no error)
    let (reply, file) = save(&saved, json!({"doc": "d1", "name": "a.pptx", "format": "pptx"}));
    assert!(reply["data"].get("slide_numbers").is_none(), "{reply}");
    assert!(file.is_some());
}

#[test]
fn bytes_are_grouped_by_thousands() {
    assert_eq!(grouped(0), "0");
    assert_eq!(grouped(999), "999");
    assert_eq!(grouped(29_181), "29,181");
    assert_eq!(grouped(1_234_567), "1,234,567");
}

#[test]
fn a_macro_enabled_deck_saved_as_pptx_stays_macro_enabled_as_in_0_1() {
    // 0.1's to_bytes(template=False) leaves macro as the deck has it: kept, not refused
    let opened = sample();
    let macros = "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml";
    let pptm = ooxml_opc::write::with_retyped(opened.package(), opened.presentation(), macros).unwrap();
    let deck = Deck::read(pptm).unwrap();
    let (reply, file) = save(&deck, json!({"doc": "d1", "name": "out.pptx", "format": "pptx"}));
    assert_eq!(reply["data"].get("unresolved"), None, "{reply}");
    assert_eq!(main_type(&file.unwrap().bytes), macros);
    let (_, template) = save(&deck, json!({"doc": "d1", "name": "out.potx", "format": "potx"}));
    assert_eq!(
        main_type(&template.unwrap().bytes),
        "application/vnd.ms-powerpoint.template.macroEnabled.main+xml"
    );
}
