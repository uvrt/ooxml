#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::recorder::{Parts, Recorder};
use crate::shapes::one_stamp_prefix;
use ooxml_opc::{Limits, Package};
use ooxml_tools::assets::{Answer, Assets, Fetched, Wanted};
use ooxml_tools::blobs::{Blob, BlobList};
use ooxml_tools::{Outcome, ToolArgs};
use serde_json::Map;

/// A deck made by 0.1 (ph4-t2/t3e/ref/build.py): on slide 256 a PNG picture (256.2), an SVG
/// picture (256.3), a rectangle (256.4) and a picture sharing 256.2's image (256.5); on
/// slide 257 (Picture with Caption) a title (257.2), an empty picture placeholder (257.3) and
/// a body (257.4).
const DECK: &[u8] = include_bytes!("pictures.pptx");
/// 0.1.27's `ppt_add_picture` on that deck, with an asset catalogue
/// (ph4-t2/t3e/ref/ref_add_picture.py, compact.py): each case's blobs (name, type, image),
/// arguments, the parts it changed (a slide's as hunks `[from, to, new text]` against the
/// deck's, others whole as `[0, 0, text]`, a binary part as `{"base64"}` or as the deck's
/// part it copies), and
/// its reply, or its refusal.
const REFERENCE: &str = include_str!("add_picture-0.1.json");
/// The made-up images those cases place (ph4-t2/t3e/ref/images.py, export_images.py), as
/// base64, and the catalogue (`ICONS`).
const IMAGES: &str = include_str!("images.json");

/// The cases that depart from 0.1: an SVG's fallback drawn at a size 0.1 drew one at before
/// is stored anew, where 0.1 reused the part holding its bytes. 0.1 reuses media by its bytes
/// (`find_part_with_bytes`); the fallback's pixels are 0.1's, but its PNG bytes are not
/// (resvg-py 0.5.0 compresses them otherwise: main's ruling for T3e-1, the encoders' bytes
/// may differ), so the bytes 0.1 matched are never ours. Compared by the reply alone.
const DEPARTED: [&str; 1] = ["rep_svg_on_png"];
/// The cases round 63 answers otherwise (R4, rule 1): a shape that is no picture and no
/// placeholder given the image as its picture fill, where 0.1 refused it
/// ([`a_shape_target_gets_a_picture_fill`]).
const FILLED: [&str; 1] = ["rep_not_picture"];

/// Standard base64 decoded (the fixtures hold their images so).
fn decoded(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut bits, mut held) = (Vec::new(), 0u32, 0u32);
    for byte in text.bytes().filter(|b| *b != b'=' && !b.is_ascii_whitespace()) {
        let value = u32::try_from(ALPHABET.iter().position(|a| *a == byte).unwrap()).unwrap();
        bits = (bits << 6) | value;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push(u8::try_from(bits >> held).unwrap());
            bits &= (1 << held) - 1;
        }
    }
    out
}

/// The catalogue the reference ran with (0.1's `FolderCatalogue` over images.ICONS); an id
/// it lacks refused in the session catalogue's words (`ooxml_session::assets`), which own that
/// refusal.
struct Icons(Map<String, Value>);

impl Assets for Icons {
    fn find(&self, _wanted: &Wanted) -> Result<Answer, ToolError> {
        Ok(Answer::default())
    }

    fn fetch(&self, id: &str, field: &str, search_tool: &str) -> Result<Fetched, ToolError> {
        let Some(icon) = self.0.get(id) else {
            let message = format!(
                "no asset {} in the catalogue; find ids with {search_tool}",
                ooxml_base::pyfmt::repr_str(id)
            );
            return Err(
                ToolError::refusal(Refusal::NotFound, message, WayOut::one(Value::from(search_tool))).at(field),
            );
        };
        let data = decoded(icon["data"].as_str().unwrap());
        let mime = if looks_like_svg(&data) {
            "image/svg+xml"
        } else {
            "image/png"
        };
        Ok(Fetched {
            data: Arc::from(data),
            mime: mime.to_owned(),
        })
    }
}

/// `case` run on the deck: its reply (or refusal) and the parts it wrote.
fn run(case: &Value, images: &Map<String, Value>) -> (Result<Value, ToolError>, Parts) {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let mut blobs = BlobList::default();
    for (n, blob) in case["blobs"].as_array().unwrap().iter().enumerate() {
        blobs.0.push(Blob {
            handle: format!("b{}", n + 1),
            name: blob[0].as_str().unwrap().to_owned(),
            mime: blob[1].as_str().unwrap().to_owned(),
            data: Arc::from(decoded(images[blob[2].as_str().unwrap()].as_str().unwrap())),
        });
    }
    let icons = Icons(images["ICONS"].as_object().unwrap().clone());
    let recorder = Recorder::new(package);
    let arguments = case["arguments"].as_object().unwrap().clone();
    let call = DeckCall {
        editor: Some(&recorder),
        blobs: Some(&blobs),
        pictures: PictureInputs {
            assets: Some(&icons),
            kept: None,
            fonts: None,
        },
        ..DeckCall::bare(&deck, "ppt_add_picture", &arguments)
    };
    let reply = AddPicture::accept(case["arguments"].clone(), Some("pptx")).and_then(|(args, _)| {
        let result = add_picture(&args, &call);
        match result.outcome {
            Outcome::Done(done) => Ok(json!({
                "summary": done.summary,
                "created": done.created,
                "changed": done.changed,
                "removed": done.removed,
                "warnings": result.warnings,
                "data": done.data,
            })),
            Outcome::Failed(error) => Err(error),
        }
    });
    let parts = recorder.parts();
    (reply, parts)
}

/// A part's XML from its root element on.
fn body(xml: &str) -> &str {
    let xml = xml.find("?>").map_or(xml, |at| &xml[at + 2..]);
    &xml[xml.find('<').unwrap()..]
}

/// A PNG's size and pixels, decoded (premultiplied RGBA).
fn pixels(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let pixmap = tiny_skia::Pixmap::decode_png(png).unwrap();
    (pixmap.width(), pixmap.height(), pixmap.data().to_vec())
}

/// What 0.1 wrote of the slide part `part` of `package`: its `hunks` applied to the part's
/// stored bytes.
fn patched(package: &Package, part: &str, hunks: &Value) -> String {
    let base = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let base = body(&base).as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);
    for hunk in hunks.as_array().unwrap() {
        let (from, to) = (
            usize::try_from(hunk[0].as_u64().unwrap()).unwrap(),
            usize::try_from(hunk[1].as_u64().unwrap()).unwrap(),
        );
        out.extend_from_slice(&base[at..from]);
        out.extend_from_slice(hunk[2].as_str().unwrap().as_bytes());
        at = to;
    }
    out.extend_from_slice(&base[at..]);
    String::from_utf8(out).unwrap()
}

/// Where `ours` is not what 0.1 wrote of `part` (`expected`): XML compared with every stamp
/// spelled `pa`; a PNG by its size and decoded pixels (main's ruling for T3e-1: the encoders'
/// bytes may differ, the pixels may not), any other binary by its bytes.
fn differs(name: &str, part: &str, ours: Option<&[u8]>, expected: &Value, package: &Package) -> Option<String> {
    let Some(ours) = ours else {
        return (!expected.is_null()).then(|| format!("{name} {part}: removed, 0.1 kept it"));
    };
    if let Some(copied) = expected.get("copy_of") {
        let theirs = package.read(copied.as_str().unwrap()).unwrap().unwrap();
        return (*theirs != *ours).then(|| format!("{name} {part}: not a copy of {copied}"));
    }
    if let Some(encoded) = expected.get("base64") {
        let theirs = decoded(encoded.as_str().unwrap());
        if theirs == ours || (part.ends_with(".png") && pixels(&theirs) == pixels(ours)) {
            return None;
        }
        let (a, b) = (pixels(ours), pixels(&theirs));
        let same = a.2.iter().zip(&b.2).filter(|(x, y)| x == y).count();
        return Some(format!(
            "{name} {part}: PNG {}x{} where 0.1 drew {}x{} ({same} of {} bytes equal)",
            a.0,
            a.1,
            b.0,
            b.1,
            b.2.len()
        ));
    }
    let theirs = match expected.get("hunks") {
        Some(hunks) => patched(package, part, hunks),
        // any other part whole: `[0, 0, text]`
        None => expected[2].as_str().unwrap().to_owned(),
    };
    let ours = String::from_utf8(ours.to_vec()).unwrap();
    let (ours, theirs) = (one_stamp_prefix(body(&ours)), one_stamp_prefix(body(&theirs)));
    if ours == theirs {
        return None;
    }
    let at = ours.bytes().zip(theirs.bytes()).position(|(a, b)| a != b).unwrap_or(0);
    let from = at.saturating_sub(150);
    Some(format!(
        "{name} {part}: differs at {at}\n ours {}\n 0.1  {}",
        &ours[from..(at + 150).min(ours.len())],
        &theirs[from..(at + 150).min(theirs.len())]
    ))
}

#[test]
fn pictures_are_placed_as_0_1_places_them() {
    let images: Map<String, Value> = serde_json::from_str(IMAGES).unwrap();
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let (mut done, mut refused) = (0, 0);
    let mut differ = Vec::new();
    for case in &cases {
        let name = case["case"].as_str().unwrap();
        if FILLED.contains(&name) {
            continue;
        }
        let (reply, parts) = run(case, &images);
        match (reply, case.get("error")) {
            (Ok(out), None) => {
                for key in ["summary", "created", "changed", "removed", "warnings", "data"] {
                    assert_eq!(out[key], case[key], "{name}: {key}");
                }
                done += 1;
                if DEPARTED.contains(&name) {
                    continue;
                }
                let expected = case["parts"].as_object().unwrap();
                for (part, ours) in &parts {
                    match expected.get(part) {
                        Some(theirs) => differ.extend(differs(name, part, ours.as_deref(), theirs, &package)),
                        None => differ.push(format!("{name} {part}: written, 0.1 left it")),
                    }
                }
                for part in expected.keys() {
                    if !parts.iter().any(|(p, _)| p == part) {
                        differ.push(format!("{name} {part}: not written"));
                    }
                }
            }
            (Err(error), Some(expected)) => {
                assert_eq!(error.message(), expected["message"].as_str().unwrap(), "{name}");
                assert_eq!(error.code().as_str(), expected["code"].as_str().unwrap(), "{name}");
                assert_eq!(error.field(), expected["field"].as_str(), "{name}: field");
                refused += 1;
            }
            (outcome, expected) => panic!(
                "{name}: {:?} where 0.1 {expected:?}",
                outcome.map(|o| o["summary"].clone())
            ),
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    assert_eq!((done, refused), (30, 13));
}

#[test]
fn a_frame_kept_follows_the_image_from_its_anchor() {
    let bounds = Transform {
        x: 100,
        y: 200,
        cx: 1000,
        cy: 500,
        ..Transform::default()
    };
    let frame = kept_frame(
        &bounds,
        (20.0, 60.0),
        AddPictureKeep::Height,
        AddPictureAnchor::TopRight,
    );
    assert_eq!((frame.x, frame.y, frame.cx, frame.cy), (933, 200, 167, 500));
    let frame = kept_frame(&bounds, (30.0, 30.0), AddPictureKeep::None, AddPictureAnchor::Center);
    assert_eq!((frame.cx, frame.cy), (285_750, 285_750));
}

/// The PNG `ppt_add_picture` stores beside an SVG holds nothing of a file the SVG links to.
#[test]
fn an_svgs_stored_png_holds_no_linked_file() {
    let file = std::env::temp_dir().join(format!("ooxml-add-picture-link-{}.png", std::process::id()));
    let mut picture = tiny_skia::Pixmap::new(4, 4).unwrap();
    picture.fill(tiny_skia::Color::from_rgba8(0, 128, 0, 255));
    std::fs::write(&file, picture.encode_png().unwrap()).unwrap();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><image width="96" height="96" href="{}"/></svg>"#,
        file.display()
    );
    let encoded = ooxml_base::base64::encode(svg.as_bytes());
    let images = json!({"ICONS": {}, "linking": encoded}).as_object().unwrap().clone();
    let case = json!({
        "blobs": [["linking.svg", "image/svg+xml", "linking"]],
        "arguments": {"doc": "d1", "image": "b1", "slide": "s:256", "box": {"x": 100, "y": 120, "w": 72, "h": 72}},
    });
    let (reply, parts) = run(&case, &images);
    std::fs::remove_file(&file).unwrap();
    reply.unwrap();
    let stored: Vec<_> = parts
        .iter()
        .filter(|(name, _)| name.ends_with(".png"))
        .filter_map(|(_, data)| data.as_deref())
        .collect();
    assert_eq!(stored.len(), 1);
    assert!(pixels(stored[0]).2.iter().all(|b| *b == 0), "the linked file is drawn");
}
