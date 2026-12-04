//! `word_drawings insert_picture` with `color` against docx-agent 0.1.147 (the gates' frozen
//! reference): `golden/picture_tint/reference-0.1.json`, written by 0.1's tool on the made-up
//! documents beside it (`themed.docx`; `plain.docx`, the same without its theme) with
//! made-up icons. Each case's reply (ok, data, summary, error, created, warnings) and every
//! part it wrote: the tinted SVG as text, the other parts by their bytes' digest, the PNG
//! fallback by its size and decoded pixels (the same resvg draws both; the PNG encoders
//! differ, so its bytes are not compared).
//!
//! What Word makes of a tinted SVG: `crates/ooxml-oracle/word/observations/svg-tint-word.json`
//! (`word/probes/svg_tint_probe.py`): Word draws the recoloured SVG, not its fallback, and keeps
//! the theme colour's class on a save.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{Never, Still, Unlimited};
use ooxml_base::sha256::sha256;
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_store::{Caller, StoreConfig};
use ooxml_tools::ToolArgs;
use ooxml_tools_pictures::PictureInputs;
use ooxml_tools_word::{word_drawings, Blob, BlobList, CallEditor, Editing, WordDrawings};
use ooxml_word_edit::Editor;
use ooxml_word_model::WordPackage;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

const REFERENCE: &str = include_str!("../golden/picture_tint/reference-0.1.json");
const THEMED: &[u8] = include_bytes!("../golden/picture_tint/themed.docx");
const PLAIN: &[u8] = include_bytes!("../golden/picture_tint/plain.docx");
const WORD: &str = include_str!("../../../ooxml-oracle/word/observations/svg-tint-word.json");

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The parts of `package` whose bytes differ from `before`'s, as the reference describes them.
fn written(before: &WordPackage, after: &WordPackage) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for name in after.part_names() {
        let body = after.read(&name).unwrap().unwrap();
        if before.read(&name).ok().flatten().as_deref() == Some(&body[..]) {
            continue;
        }
        let described = if name.ends_with(".png") {
            let decoder = png::Decoder::new(std::io::Cursor::new(body.to_vec()));
            let mut reader = decoder.read_info().unwrap();
            let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut pixels).unwrap();
            assert_eq!(
                (info.color_type, info.bit_depth),
                (png::ColorType::Rgba, png::BitDepth::Eight)
            );
            json!({"size": [info.width, info.height], "pixels": hex(&sha256(&pixels[..info.buffer_size()]))})
        } else if name.starts_with("word/media/") {
            json!({"text": String::from_utf8(body.to_vec()).unwrap()})
        } else {
            json!({"sha256": hex(&sha256(&body))})
        };
        out.insert(name.to_string(), described);
    }
    out
}

/// One reference case run on a fresh copy of its document: the reply as the reference keeps
/// it, and the parts written.
fn run(case: &Value, reference: &Value) -> (Value, BTreeMap<String, Value>) {
    let input = if case["input"] == "themed" { THEMED } else { PLAIN };
    let package = Package::open(Arc::from(input), &Limits::default()).unwrap();
    let editor = Editor::open(
        package.clone(),
        StoreConfig::default(),
        Arc::new(Still),
        Arc::new(Unlimited),
    )
    .unwrap();
    let opened = editor.store().snapshot().doc().clone();
    let (data, name, mime) = match case["blob"].as_str().unwrap() {
        "png" => (decode64(reference["png"].as_str().unwrap()), "a.png", "image/png"),
        svg => (
            reference["svgs"][svg].as_str().unwrap().as_bytes().to_vec(),
            "icon.svg",
            "image/svg+xml",
        ),
    };
    let blobs = BlobList(vec![Blob {
        handle: case["arguments"]["image"].as_str().unwrap().to_owned(),
        name: name.to_owned(),
        mime: mime.to_owned(),
        data: Arc::from(data),
    }]);
    let call_editor = CallEditor::new(&editor);
    let caller = Caller::anonymous();
    let mut arguments = crate::common::now(&package, case["arguments"].clone());
    arguments["doc"] = json!("d1");
    let given = arguments.as_object().cloned().unwrap();
    let (args, _) = WordDrawings::accept(arguments, Some("docx")).unwrap();
    let editing = Editing::new(&call_editor, &caller, &opened, "d1", &Never, "2026-11-17T10:00:00Z")
        .with_blobs(Some(&blobs))
        .with_pictures(PictureInputs::default())
        .with_arguments(Some(&given));
    let result = word_drawings(&args, &editing);
    let mut reply = Value::Object(result.to_json());
    // 0.1's Toolbox result has no try_call: its host added the listing call on the way out
    // (the host goldens of test_icons_minsizes hold it)
    if let Some(error) = reply.get_mut("error").and_then(Value::as_object_mut) {
        error.remove("try_call");
    }
    let kept: Map<String, Value> = ["ok", "data", "summary", "error", "created", "warnings"]
        .iter()
        .map(|k| ((*k).to_owned(), reply.get(*k).cloned().unwrap_or(Value::Null)))
        .collect();
    let head = editor.store().snapshot().doc().package().clone();
    let parts = if reply["ok"] == true {
        written(opened.package(), &head)
    } else {
        BTreeMap::new()
    };
    (Value::Object(kept), parts)
}

/// Standard base64 (the reference's PNG).
fn decode64(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    for c in text.bytes().filter(|c| *c != b'=') {
        let value = ALPHABET.iter().position(|a| *a == c).unwrap();
        bits = (bits << 6) | u32::try_from(value).unwrap();
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push(u8::try_from((bits >> count) & 0xFF).unwrap());
        }
    }
    out
}

/// A part as the reference describes it, a PNG by its size and pixels alone: its encoding is
/// the PNG writer's (ooxml-raster's, not resvg-py's), its pixels resvg's.
fn drawn(described: &Value) -> Value {
    let mut out = described.clone();
    if out.get("pixels").is_some() {
        out.as_object_mut().unwrap().remove("sha256");
    }
    out
}

/// The reference's reply with its ids as the document names them now.
fn expected_reply(case: &Value) -> Value {
    let package = Package::open(
        Arc::from(if case["input"] == "themed" { THEMED } else { PLAIN }),
        &Limits::default(),
    )
    .unwrap();
    crate::common::now(&package, case["reply"].clone())
}

#[test]
fn a_tinted_svg_is_what_docx_agent_0_1_wrote() {
    let reference: Value = serde_json::from_str(REFERENCE).unwrap();
    let cases = reference["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 21);
    let mut failures = Vec::new();
    for (k, case) in cases.iter().enumerate() {
        let (reply, parts) = run(case, &reference);
        let expected = expected_reply(case);
        if reply != expected {
            failures.push(format!(
                "case {k} {}: reply\n  ours {reply}\n  0.1  {expected}",
                case["arguments"]
            ));
        }
        let want: BTreeMap<String, Value> = case
            .get("parts")
            .and_then(Value::as_object)
            .map(|m| m.iter().map(|(k, v)| (k.clone(), drawn(v))).collect())
            .unwrap_or_default();
        if parts != want {
            failures.push(format!(
                "case {k} {}: parts\n  ours {}\n  0.1  {}",
                case["arguments"],
                json!(parts),
                json!(want)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Word's screen (svg-tint-word.json): the tinted icons drawn in their tints, the untinted one
/// as given, none of the fallbacks (solid red in the second document) drawn, and the class kept
/// on Word's save: the SVG is what Word shows, so a tint is in the SVG.
#[test]
fn word_draws_the_tinted_svg_not_its_fallback() {
    let word: Value = serde_json::from_str(WORD).unwrap();
    for shown in ["tinted", "red_fallbacks"] {
        let colours = &word[shown]["colours"];
        assert_eq!(word[shown]["outcome"], "done", "{shown}");
        for drawn in ["accent2", "00B050", "as given (blue)"] {
            assert!(colours[drawn]["pixels"].as_u64().unwrap() > 1000, "{shown} {drawn}");
        }
        assert_eq!(colours["red"]["pixels"], 0, "{shown}");
    }
    assert_eq!(word["resaved"]["accent2_class_kept"], true);
    assert_eq!(word["resaved"]["rgb_kept"], true);
}
