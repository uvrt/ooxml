//! `word_drawings insert_picture`'s R136 forms on docx-agent's chart fixture: an SVG stored as
//! Word stores one (its PNG fallback twice its size, kept once per SVG by the session), a tint
//! refused as not supported with the call without it (rule 2); a picture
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
use ooxml_tools_word::{word_drawings, Blob, BlobList, CallEditor, Editing, PictureInputs, WordDrawings};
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
fn a_tinted_svg_is_refused_with_the_call_without_its_tint() {
    let tinted = json!({"action": "insert_picture", "image": "b1", "at": "p@body/0@0", "alt_text": "x",
                        "color": "accent2"});
    let (results, _, _) = calls(&[tinted], false);
    let error = &reply(&results[0])["error"];
    assert_eq!(
        error["details"]["not_supported"],
        "word_drawings insert_picture color (a tinted SVG)"
    );
    assert_eq!(error["field"], "color");
    assert!(error["try_call"]["arguments"].get("color").is_none(), "{error}");
    assert_eq!(error["try_call"]["arguments"]["image"], "b1");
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
