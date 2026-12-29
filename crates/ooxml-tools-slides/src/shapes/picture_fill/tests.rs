//! Round 63 (R4, R5) on a made-up deck (`read/media.pptx`, built by
//! agent-work/round63/pptx/build_media.py from the tools' own pictures.pptx): on slide 256 a
//! video picture (256.2, played by the slide's timing), a sound known only by its `p14:media`
//! (256.3), a tiled picture fill (256.4), an OLE frame as PowerPoint writes one (256.5), a
//! table with a merged cell and a long text (256.6), a 60-row table (256.7), a text box in a
//! face no machine has with Japanese text and a bullet (256.8), a plain rectangle (256.9).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::args::{AddPicture, Arrange, ReadSlides, SetShape};
use crate::call::DeckCall;
use crate::read::faces::{Drawing, Drawn};
use crate::recorder::{Parts, Recorder};
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_slides_render::SlideRaster;
use ooxml_tools::blobs::{Blob, BlobList};
use ooxml_tools::{Outcome, ToolArgs, ToolResult};
use ooxml_tools_pictures::PictureInputs;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../read/media.pptx");

struct Never;
impl ooxml_base::Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}
const SLIDE: &str = "ppt/slides/slide1.xml";

fn package() -> Package {
    Package::open(Arc::from(DECK), &Limits::default()).unwrap()
}

/// `b1` a made-up PNG (the deck's own image), `b2` text.
fn blobs() -> BlobList {
    let png = package().read("ppt/media/image1.png").unwrap().unwrap();
    BlobList(vec![
        Blob {
            handle: "b1".into(),
            name: "photo.png".into(),
            mime: "image/png".into(),
            data: png,
        },
        Blob {
            handle: "b2".into(),
            name: "notes.txt".into(),
            mime: "text/plain".into(),
            data: Arc::from(&b"made-up notes"[..]),
        },
    ])
}

/// The faces of the ooxml-fonts bundle, as a host with a bundle draws with.
fn raster() -> SlideRaster {
    let bundle = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    SlideRaster::folders(&[bundle], false)
}

/// The reply of a tool run through `run`, or its refusal, and the parts it wrote.
fn edit<A: ToolArgs>(tool: &str, arguments: Value, run: impl Fn(&A, &DeckCall<'_>) -> ToolResult) -> (Value, Parts) {
    let (reply, recorder) = recorded(tool, arguments, run);
    (reply, recorder.parts())
}

fn recorded<A: ToolArgs>(
    tool: &str,
    arguments: Value,
    run: impl Fn(&A, &DeckCall<'_>) -> ToolResult,
) -> (Value, Recorder) {
    let package = package();
    let deck = Deck::read(package.clone()).unwrap();
    let recorder = Recorder::new(package);
    let blobs = blobs();
    let map = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        editor: Some(&recorder),
        blobs: Some(&blobs),
        ..DeckCall::bare(&deck, tool, &map)
    };
    let (args, _) = A::accept(arguments, Some("pptx")).unwrap();
    let result = run(&args, &call);
    let warnings = result.warnings.clone();
    let reply = match result.outcome {
        Outcome::Done(done) => json!({
            "summary": done.summary, "changed": done.changed, "removed": done.removed,
            "warnings": warnings,
        }),
        Outcome::Failed(error) => error.to_json(),
    };
    (reply, recorder)
}

fn part<'p>(parts: &'p Parts, name: &str) -> Option<&'p Option<Vec<u8>>> {
    parts.iter().find(|(n, _)| n == name).map(|(_, b)| b)
}

fn text(parts: &Parts, name: &str) -> String {
    String::from_utf8(part(parts, name).unwrap().clone().unwrap()).unwrap()
}

/// The shape named `name` in a slide's XML.
fn shape<'x>(xml: &'x str, name: &str) -> &'x str {
    let at = xml.find(&format!("name=\"{name}\"")).unwrap();
    let start = xml[..at]
        .rfind("<p:sp>")
        .or_else(|| xml[..at].rfind("<p:pic>"))
        .unwrap();
    let end = ["</p:sp>", "</p:pic>"]
        .iter()
        .filter_map(|close| xml[at..].find(close))
        .min()
        .map_or(xml.len(), |e| at + e);
    &xml[start..end]
}

#[test]
fn a_blob_as_fill_gives_a_stretched_picture_fill() {
    let (reply, parts) = edit::<SetShape>(
        "ppt_set_shape",
        json!({"doc": "d1", "items": [{"target": "256.9", "fill": "b1"}]}),
        crate::shapes::set_shape::set_shape,
    );
    assert_eq!(reply["changed"], json!(["256.9"]), "{reply}");
    let slide = text(&parts, SLIDE);
    let plain = shape(&slide, "Plain");
    assert!(!plain.contains("solidFill"), "{plain}");
    let id = plain.split("r:embed=\"").nth(1).unwrap().split('"').next().unwrap();
    assert!(
        plain.contains(&format!(
            r#"<a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="{id}"/><a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"#
        )),
        "{plain}"
    );
    // the same bytes as the deck's image: its part and relationship reused, nothing stored
    assert_eq!(id, "rId2");
    assert!(part(&parts, "ppt/slides/_rels/slide1.xml.rels").is_none());
}

/// The image and the relationship a fill found, its commit depends on: they may go with their last picture.
#[test]
fn a_fill_of_an_image_the_deck_has_depends_on_its_file() {
    let fill = json!({"doc": "d1", "items": [{"target": "256.9", "fill": "b1"}]});
    let (_, recorder) = recorded::<SetShape>("ppt_set_shape", fill, crate::shapes::set_shape::set_shape);
    let there: Vec<String> = recorder.there().into_iter().collect();
    assert_eq!(there, ["ppt/media/image1.png", "ppt/slides/_rels/slide1.xml.rels"]);
}

#[test]
fn a_tiled_picture_fill_keeps_its_tile() {
    let (_, parts) = edit::<SetShape>(
        "ppt_set_shape",
        json!({"doc": "d1", "items": [{"target": "256.4", "fill": "b1"}]}),
        crate::shapes::set_shape::set_shape,
    );
    let slide = text(&parts, SLIDE);
    let tiled = shape(&slide, "Tiled");
    assert!(
        tiled.contains(r#"<a:tile tx="0" ty="0" sx="50000" sy="50000" flip="none" algn="tl"/>"#),
        "{tiled}"
    );
    assert!(!tiled.contains("a:stretch"), "{tiled}");
}

#[test]
fn a_picture_fill_is_refused_with_the_way_out() {
    let refused = |target: &str, fill: &str| {
        edit::<SetShape>(
            "ppt_set_shape",
            json!({"doc": "d1", "items": [{"target": target, "fill": fill}]}),
            crate::shapes::set_shape::set_shape,
        )
        .0
    };
    let picture = refused("256.2", "b1");
    assert_eq!(picture["code"], "invalid_arguments", "{picture}");
    assert_eq!(picture["field"], "items[0].fill", "{picture}");
    assert_eq!(picture["try_call"]["tool"], "ppt_add_picture", "{picture}");
    assert_eq!(picture["try_call"]["arguments"]["target"], "256.2", "{picture}");
    let table = refused("256.6", "b1");
    assert!(
        table["message"].as_str().unwrap().contains("takes no picture fill"),
        "{table}"
    );
    let text = refused("256.9", "b2");
    assert_eq!(text["message"], "b2 is text/plain, not an image", "{text}");
    // a name that is no colour and no blob stays a colour's refusal
    let unknown = refused("256.9", "b7");
    assert_eq!(unknown["code"], "invalid_arguments", "{unknown}");
}

#[test]
fn add_picture_on_a_shape_gives_it_a_picture_fill() {
    let (reply, parts) = edit::<AddPicture>(
        "ppt_add_picture",
        json!({"doc": "d1", "image": "b1", "target": "256.9"}),
        crate::shapes::add_picture::add_picture,
    );
    assert_eq!(reply["summary"], "Gave a picture fill of 256.9", "{reply}");
    assert!(
        reply["warnings"][0]
            .as_str()
            .unwrap()
            .contains("is a shape, not a picture"),
        "{reply}"
    );
    assert!(shape(&text(&parts, SLIDE), "Plain").contains("<a:stretch><a:fillRect/></a:stretch>"));
}

/// The video's parts and timing gone: nothing left that relates to the media, no part left
/// that nothing relates to.
fn no_media_left(parts: &Parts) {
    assert_eq!(
        part(parts, "ppt/media/media1.mp4"),
        Some(&None),
        "the video's part stays"
    );
    let rels = text(parts, "ppt/slides/_rels/slide1.xml.rels");
    assert!(!rels.contains("media1.mp4"), "{rels}");
    let slide = text(parts, SLIDE);
    assert!(!slide.contains("p:timing") && !slide.contains("videoFile"), "{slide}");
    // the sound on the same slide keeps its part
    assert!(rels.contains("media2.mp3") && part(parts, "ppt/media/media2.mp3").is_none());
}

#[test]
fn replacing_a_videos_image_makes_it_a_still_picture() {
    let (reply, parts) = edit::<AddPicture>(
        "ppt_add_picture",
        json!({"doc": "d1", "image": "b1", "target": "256.2"}),
        crate::shapes::add_picture::add_picture,
    );
    assert!(
        reply["warnings"][0].as_str().unwrap().contains("played a video"),
        "{reply}"
    );
    no_media_left(&parts);
    let clip = shape(&text(&parts, SLIDE), "Clip").to_owned();
    assert!(
        !clip.contains("ppaction://media") && !clip.contains("p14:media"),
        "{clip}"
    );
}

#[test]
fn deleting_a_video_drops_its_media_and_timing() {
    let (reply, parts) = edit::<Arrange>(
        "ppt_arrange",
        json!({"doc": "d1", "action": "delete", "targets": ["256.2"]}),
        crate::shapes::arrange::arrange,
    );
    assert_eq!(reply["removed"], json!(["256.2"]), "{reply}");
    no_media_left(&parts);
}

/// `ppt_read_slides` geometry of slide 1, by shape id, with the bundle's faces or none.
fn geometry(fonts: bool) -> Vec<Value> {
    let deck = Deck::read(package()).unwrap();
    let arguments = json!({"doc": "d1", "detail": "geometry", "slides": [1]});
    let map = arguments.as_object().unwrap().clone();
    let raster = raster();
    let call = DeckCall {
        pictures: PictureInputs {
            fonts: fonts.then(|| raster.fonts()),
            ..PictureInputs::default()
        },
        ..DeckCall::bare(&deck, "ppt_read_slides", &map)
    };
    let (args, _) = ReadSlides::accept(arguments, Some("pptx")).unwrap();
    let done = crate::read::read_slides::read_slides(&args, &call, &Never).unwrap();
    done.data.unwrap().into_value().as_array().unwrap().clone()
}

fn entry<'e>(entries: &'e [Value], id: &str) -> &'e Value {
    entries.iter().find(|e| e["id"] == id).unwrap()
}

#[test]
fn geometry_flags_media_ole_and_fill_modes() {
    let entries = geometry(false);
    assert_eq!(entry(&entries, "256.2")["image"]["media"], "video");
    assert_eq!(entry(&entries, "256.3")["image"]["media"], "audio");
    assert_eq!(entry(&entries, "256.5")["ole"], true);
    assert_eq!(
        entry(&entries, "256.4")["fill"],
        json!({"kind": "image", "mode": "tile"})
    );
    assert!(
        entries.iter().all(|e| e.get("faces").is_none()),
        "faces without a raster"
    );
}

#[test]
fn geometry_gives_a_tables_cell_texts_within_its_caps() {
    let entries = geometry(false);
    let small = entry(&entries, "256.6");
    assert_eq!(small["cells"][0], json!(["Region", null, "Q1"]));
    assert_eq!(small["cells"][1][1], "Line one\nLine two");
    let long = small["cells"][1][2].as_str().unwrap();
    assert_eq!(long.chars().count(), 201, "{long}");
    assert!(long.ends_with('…'));
    assert_eq!(
        small["cells_cut"],
        json!({"texts_cut": {"cells": 1, "at_chars": 200}, "read_whole": "ppt_read_slides detail=outline"})
    );
    let big = entry(&entries, "256.7");
    assert_eq!(big["cells"].as_array().unwrap().len(), 50);
    assert_eq!(big["cells"][49], json!(["r49c0", "r49c1", "r49c2"]));
    assert_eq!(big["cells_cut"]["rows_shown"], json!([50, 60]));
}

#[test]
fn geometry_says_how_each_face_asked_for_is_drawn() {
    let entries = geometry(true);
    let faces = &entry(&entries, "256.8")["faces"];
    assert_eq!(faces["latin"], json!({"Nosuchface Probe": "missing"}), "{faces}");
    assert_eq!(
        faces["east_asian"],
        json!({"MS Gothic": "substituted: Noto Sans JP"}),
        "{faces}"
    );
    assert_eq!(faces["bullet"], json!({"Arial": "substituted: Arimo"}), "{faces}");
    assert!(faces.get("complex").is_none(), "{faces}");
    // a table's cells ask for the theme's face
    assert!(entry(&entries, "256.6")["faces"]["latin"].is_object());
}

#[test]
fn a_face_is_installed_substituted_or_missing() {
    let deck = Deck::read(package()).unwrap();
    let raster = raster();
    let measuring = crate::checks::Measuring::at(ooxml_slides_layout::fields::Clock::from_unix(0), repo_office());
    let drawing = Drawing::of(&deck, raster.fonts(), &measuring);
    assert_eq!(drawing.drawn("Lato"), Drawn::Installed);
    assert_eq!(drawing.drawn("Calibri"), Drawn::Substituted("Carlito".into()));
    assert_eq!(
        drawing.drawn("Nosuchface Probe"),
        Drawn::Missing(Some("Carlito".into()))
    );
    let mut missing = Vec::new();
    let slide = ooxml_slides_layout::resolve_slide(&deck, repo_office(), &deck.slides()[0])
        .unwrap()
        .unwrap();
    crate::read::faces::stand_ins_in(&slide.elements, &drawing, &mut missing);
    assert_eq!(
        crate::read::faces::stand_ins_said(&missing).unwrap(),
        "face 'Nosuchface Probe' is not on this server: measured and drawn as Carlito"
    );
}
