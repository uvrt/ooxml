//! `word_drawings insert_picture`'s R136 forms on docx-agent's chart fixture: an SVG stored as
//! Word stores one (its PNG fallback twice its size, kept once per SVG by the session), a
//! tinted one stored tinted with a fallback of its own (`picture_tint` compares it with
//! docx-agent 0.1); a picture
//! from the application's catalogue by its id (its text for screen readers from the id) and
//! each refusal of one; `ref` naming what an insert made. Their equality with docx-agent 0.1
//! is the objects gate's (SVG, `ref`) and docx-agent's tests (the catalogue).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{Never, Still, Unlimited};
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_store::{Caller, StoreConfig};
use ooxml_tools::assets::{Asset, Assets, Fetched};
use ooxml_tools::blobs::Kept;
use ooxml_tools::{Refusal, ToolArgs, ToolError, ToolResult, TryCall, WayOut};
use ooxml_tools_pictures::PictureInputs;
use ooxml_tools_word::{
    word_drawings, word_insert_markdown, Blob, BlobList, CallEditor, Editing, WordDrawings, WordInsertMarkdown,
};
use ooxml_word_edit::Editor;
use ooxml_word_model::WordPackage;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const FIXTURE: &[u8] = include_bytes!("../../../../crates/ooxml-oracle/fixtures/generated/charts/chart-places.docx");

const ICON: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\">\
<circle cx=\"12\" cy=\"12\" r=\"10\" fill=\"#000000\"/></svg>";

/// A catalogue of one icon, `icon/alert-circle`.
struct Icons;

impl Assets for Icons {
    fn find(&self, _query: &str, _limit: usize) -> Result<Vec<Asset>, ToolError> {
        Ok(Vec::new())
    }

    fn fetch(&self, id: &str, field: &str, search_tool: &str) -> Result<Fetched, ToolError> {
        if id == "icon/alert-circle" {
            return Ok(Fetched {
                data: Arc::from(ICON),
                mime: "image/svg+xml".to_owned(),
            });
        }
        let call = TryCall {
            tool: search_tool.to_owned(),
            arguments: serde_json::Map::new(),
            fill: Vec::new(),
        };
        Err(ToolError::refusal(Refusal::NotFound, format!("no asset {id:?}"), WayOut::call(call)).at(field))
    }
}

/// Bytes kept once per content, counting what is drawn.
#[derive(Default)]
struct Counted(Mutex<HashMap<[u8; 32], Arc<[u8]>>>);

impl Kept for Counted {
    fn get(&self, key: &[u8; 32]) -> Option<Arc<[u8]>> {
        self.0.lock().unwrap().get(key).cloned()
    }

    fn keep(&self, key: [u8; 32], data: Arc<[u8]>) -> Arc<[u8]> {
        Arc::clone(self.0.lock().unwrap().entry(key).or_insert(data))
    }
}

/// Each of `calls` in turn on a fresh copy of the fixture, with an SVG blob `b1`, the icon
/// catalogue where `catalogue`: the results, the package as left, and the bytes kept.
fn calls(calls: &[Value], catalogue: bool) -> (Vec<ToolResult<Value>>, WordPackage, usize) {
    let package = Package::open(Arc::from(FIXTURE), &Limits::default()).unwrap();
    let editor = Editor::open(
        package.clone(),
        StoreConfig::default(),
        Arc::new(Still),
        Arc::new(Unlimited),
    )
    .unwrap();
    let opened = editor.store().snapshot().doc().clone();
    let caller = Caller::anonymous();
    let blobs = BlobList(vec![Blob {
        handle: "b1".to_owned(),
        name: "icon.svg".to_owned(),
        mime: "image/svg+xml".to_owned(),
        data: Arc::from(ICON),
    }]);
    let kept = Counted::default();
    let call_editor = CallEditor::new(&editor);
    let pictures = PictureInputs {
        assets: catalogue.then_some(&Icons as &dyn Assets),
        kept: Some(&kept),
        fonts: None,
    };
    let mut results = Vec::new();
    for arguments in calls {
        let mut arguments = crate::common::now(&package, arguments.clone());
        arguments["doc"] = json!("d1");
        let given = arguments.as_object().cloned().unwrap();
        let (args, _) = WordDrawings::accept(arguments, Some("docx")).unwrap();
        let editing = Editing::new(&call_editor, &caller, &opened, "d1", &Never, "2026-11-17T10:00:00Z")
            .with_blobs(Some(&blobs))
            .with_pictures(pictures)
            .with_arguments(Some(&given));
        results.push(word_drawings(&args, &editing));
    }
    let head = editor.store().snapshot().doc().package().clone();
    let count = kept.0.lock().unwrap().len();
    (results, head, count)
}

fn reply(result: &ToolResult<Value>) -> Value {
    Value::Object(result.to_json())
}

fn text(package: &WordPackage, part: &str) -> String {
    String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap()
}

#[test]
fn an_svg_is_stored_with_its_fallback_drawn_once() {
    let at = |a: &str| json!({"action": "insert_picture", "image": "b1", "at": a, "alt_text": "An icon"});
    let (results, package, kept) = calls(
        &[
            at("p@body/0@0"),
            json!({"action": "insert_picture", "image": "b1", "at": "p@body/0@0", "alt_text": "Wide", "width": 36}),
        ],
        false,
    );
    let first = reply(&results[0]);
    assert_eq!(first["data"]["size"], json!([18.0, 18.0]), "{first}");
    assert_eq!(reply(&results[1])["data"]["size"], json!([36.0, 36.0]));
    assert_eq!(kept, 1, "one fallback for both");
    let media: Vec<String> = package
        .part_names()
        .into_iter()
        .filter(|n| n.starts_with("word/media/"))
        .collect();
    assert_eq!(media.iter().filter(|n| n.ends_with(".svg")).count(), 1, "{media:?}");
    let fallbacks = media.iter().filter(|n| {
        let png = package.read(n).unwrap().unwrap();
        png.starts_with(b"\x89PNG") && png[16..24] == [0, 0, 0, 48, 0, 0, 0, 48]
    });
    assert_eq!(
        fallbacks.count(),
        1,
        "one fallback, twice the SVG's own size: {media:?}"
    );
    let main = text(&package, "word/document.xml");
    assert!(main.contains("name=\"Graphic "), "{main}");
    assert!(main.contains("<asvg:svgBlip"));
}

#[test]
fn a_tinted_svg_is_stored_tinted_with_a_fallback_of_its_own() {
    let tinted = json!({"action": "insert_picture", "image": "b1", "at": "p@body/0@0", "alt_text": "x",
                        "color": "accent2"});
    let plain = json!({"action": "insert_picture", "image": "b1", "at": "p@body/0@0", "alt_text": "y"});
    let (results, package, kept) = calls(&[tinted.clone(), plain, tinted], false);
    assert!(results.iter().all(|r| reply(r)["ok"] == true), "{}", reply(&results[0]));
    assert_eq!(kept, 2, "one fallback for the tinted SVG, one for the SVG as given");
    let svgs: Vec<String> = package
        .part_names()
        .into_iter()
        .filter(|n| n.starts_with("word/media/") && n.ends_with(".svg"))
        .map(|n| text(&package, &n))
        .collect();
    assert_eq!(svgs.len(), 2, "the tinted SVG's part shared by both tinted pictures");
    assert_eq!(
        svgs.iter()
            .filter(|s| s.contains("class=\"MsftOfcThm_Accent2_Fill_v2\""))
            .count(),
        1
    );
}

#[test]
fn a_catalogue_asset_by_its_id() {
    let (results, package, _) = calls(
        &[
            json!({"action": "insert_picture", "asset": "icon/alert-circle", "at": "p@body/0@0", "size_pt": 12,
                   "ref": "icon"}),
            json!({"action": "insert_picture", "asset": "icon/none", "at": "p@body/0@0"}),
            json!({"action": "insert_picture", "asset": "icon/alert-circle", "image": "b1", "at": "p@body/0@0"}),
        ],
        true,
    );
    let made = reply(&results[0]);
    assert_eq!(made["data"]["size"], json!([12.0, 12.0]), "{made}");
    let ooxml_tools::Outcome::Done(done) = &results[0].outcome else {
        panic!()
    };
    let id = made["data"]["id"].as_str().unwrap();
    assert_eq!(done.refs, [("icon".to_owned(), id.to_owned())], "ref names the picture");
    assert!(text(&package, "word/document.xml").contains("descr=\"alert circle\""));
    assert_eq!(reply(&results[1])["error"]["field"], "asset");
    assert_eq!(reply(&results[1])["error"]["try_call"]["tool"], "word_find_asset");
    assert_eq!(reply(&results[2])["error"]["message"], "give image or asset, not both");
    let (without, _, _) = calls(
        &[json!({"action": "insert_picture", "asset": "icon/alert-circle", "at": "p@body/0@0"})],
        false,
    );
    assert_eq!(
        reply(&without[0])["error"]["details"]["not_supported"],
        "word_drawings insert_picture asset without the application's catalogue"
    );
}

/// Each Markdown text in turn through `word_insert_markdown` at the fixture's end, with the
/// session's blobs (`b1` the SVG icon, `b2` a 3000 px wide PNG, `b3` text) and the icon
/// catalogue: the results and the main part as left.
fn markdown(texts: &[&str]) -> (Vec<ToolResult<Value>>, String) {
    let package = Package::open(Arc::from(FIXTURE), &Limits::default()).unwrap();
    let editor = Editor::open(
        package.clone(),
        StoreConfig::default(),
        Arc::new(Still),
        Arc::new(Unlimited),
    )
    .unwrap();
    let opened = editor.store().snapshot().doc().clone();
    let caller = Caller::anonymous();
    let mut wide = b"\x89PNG\r\n\x1a\n".to_vec();
    wide.extend_from_slice(&13u32.to_be_bytes());
    wide.extend_from_slice(b"IHDR");
    wide.extend_from_slice(&3000u32.to_be_bytes());
    wide.extend_from_slice(&1000u32.to_be_bytes());
    wide.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
    let blob = |handle: &str, name: &str, mime: &str, data: &[u8]| Blob {
        handle: handle.to_owned(),
        name: name.to_owned(),
        mime: mime.to_owned(),
        data: Arc::from(data),
    };
    let blobs = BlobList(vec![
        blob("b1", "icon.svg", "image/svg+xml", ICON),
        blob("b2", "wide.png", "image/png", &wide),
        blob("b3", "notes.txt", "text/plain", b"words"),
    ]);
    let kept = Counted::default();
    let call_editor = CallEditor::new(&editor);
    let pictures = PictureInputs {
        assets: Some(&Icons as &dyn Assets),
        kept: Some(&kept),
        fonts: None,
    };
    let mut results = Vec::new();
    for text in texts {
        let editing = Editing::new(&call_editor, &caller, &opened, "d1", &Never, "2026-11-17T10:00:00Z")
            .with_blobs(Some(&blobs))
            .with_pictures(pictures);
        let (args, _) =
            WordInsertMarkdown::accept(json!({"doc": "d1", "at": "end", "markdown": text}), Some("docx")).unwrap();
        results.push(word_insert_markdown(&args, &editing));
    }
    let head = editor.store().snapshot().doc().package().clone();
    (results, text(&head, "word/document.xml"))
}

#[test]
fn pictures_in_markdown_from_blobs_assets_and_data() {
    let (results, xml) = markdown(&[
        "An icon ![Alert](b1 \"Brand icon\") here.",
        "![Wide](wide.png)",
        "![](asset:icon/alert-circle)",
        "![Dot](data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7)",
    ]);
    for result in &results {
        assert!(!result.is_error(), "{}", reply(result));
    }
    assert!(
        xml.contains("name=\"Brand icon\" descr=\"Alert\""),
        "the title names it: {xml}"
    );
    let named: Vec<&str> = xml
        .match_indices("<wp:docPr ")
        .map(|(at, _)| &xml[at..at + 90])
        .collect();
    assert_eq!(xml.matches("<asvg:svgBlip").count(), 2, "two SVGs: {named:?}");
    assert!(xml.contains("descr=\"Dot\""), "a data URI's picture: {named:?}");
    assert!(
        xml.contains("<wp:extent cx=\"228600\" cy=\"228600\"/>"),
        "the icon at its own size"
    );
    // 3000 px at 96 dpi is 2250 pt: capped to the text width, the height in proportion
    let cx: Vec<i64> = xml
        .match_indices("<wp:extent cx=\"")
        .filter_map(|(at, m)| xml[at + m.len()..].split('"').next()?.parse().ok())
        .collect();
    assert!(cx.iter().any(|w| *w < 2250 * 12700 && *w > 3_000_000), "{cx:?}");
    assert!(xml.contains("name=\"Picture "), "no title: Picture N");
}

#[test]
fn a_picture_source_that_cannot_be_read_is_refused_with_the_way_out() {
    let (results, xml) = markdown(&[
        "![x](b9)",
        "![x](b3)",
        "![x](http://example.com/a.png)",
        "![x](asset:icon/none)",
        "![x](data:image/png;base64,abc)",
    ]);
    let error = |k: usize| reply(&results[k])["error"].clone();
    assert_eq!(error(0)["code"], "not_found");
    assert_eq!(
        error(0)["message"],
        "no image blob 'b9': use a blob handle as the image source"
    );
    assert_eq!(error(0)["valid_options"], json!(["b1 (icon.svg)", "b2 (wide.png)"]));
    assert_eq!(error(1)["message"], "b3 is a text/plain blob, not an image");
    assert_eq!(
        error(2)["message"],
        "'http://example.com/a.png' is remote: pass fetch= to read it (nothing is fetched otherwise)"
    );
    assert_eq!(error(3)["try_call"]["tool"], "word_find_asset");
    assert_eq!(
        error(4)["message"],
        "'data:image/png;base64,abc'... is not a readable data URI"
    );
    assert!(!xml.contains("<pic:pic"), "nothing written");
}
