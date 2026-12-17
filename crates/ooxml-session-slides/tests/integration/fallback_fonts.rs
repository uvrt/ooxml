//! An SVG picture with text: its PNG fallback drawn with the faces the host hands the deck
//! format ([`SlidesFormat::raster`]), pixel for pixel as pptx-agent 0.1.27 drew it
//! (ph4-t2/t3e1b/ref_fallback_fonts.py, PowerPoint's own faces off as on Linux): the
//! ooxml-fonts bundle alone (0.1 with no `font_dirs` and no `OOXML_FONT_DIRS`, or with
//! `font_dirs=[]` whatever the variable says), and a folder of the application's ahead of the
//! bundle (0.1 with `font_dirs=[folder]`, or `OOXML_FONT_DIRS=folder`). Which folders each
//! case hands over is pptx-agent's `deck_fonts` (its tests); the encoders' bytes may differ,
//! the size and decoded pixels may not (main's ruling for T3e-1).

use crate::common::{call_as, session_of};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::{Limits, Package};
use ooxml_session::{CallContext, DocKind};
use ooxml_session_slides::SlidesFormat;
use ooxml_slides_render::SlideRaster;
use ooxml_tools::blobs::{Blob, BlobList};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A deck made by 0.1 (ooxml-tools-slides' add_picture reference deck).
const DECK: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/shapes/add_picture/pictures.pptx");
/// The SVG: a line in the made-up face "Fontdirs Probe Mono", one in `sans-serif`, one in
/// Tinos bold.
const SVG: &[u8] = include_bytes!("fallback-text.svg");
/// 0.1's fallback with the bundle alone.
const BUNDLE: &[u8] = include_bytes!("fallback-bundle-0.1.png");
/// 0.1's fallback with the probe face's folder ahead of the bundle.
const GIVEN: &[u8] = include_bytes!("fallback-given-0.1.png");

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The ooxml-fonts bundle's files, where the repository keeps them.
fn bundle() -> PathBuf {
    root().join("python/ooxml-fonts/src/ooxml_fonts/files")
}

/// A folder holding only the made-up probe face (a frozen stream's input).
fn probe_folder() -> PathBuf {
    let folder = std::env::temp_dir().join(format!("ooxml-fallback-fonts-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::copy(
        root().join(
            "crates/ooxml-oracle/frozen/pptx-agent/streams/inputs/\
             573e46378c5ebb51c30b9e13556eaa9574f754a013407dd32e5ff547a94cbfe4.ttf",
        ),
        folder.join("probe.ttf"),
    )
    .unwrap();
    folder
}

/// The fallback PNG `ppt_add_picture` stores for the SVG at 0.1's box, with `raster`.
fn fallback(raster: Option<SlideRaster>) -> Vec<u8> {
    let format = SlidesFormat {
        raster: raster.map(Arc::new),
        ..SlidesFormat::new(repo_office_tables())
    };
    let s = session_of(format);
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "pictures.pptx").unwrap();
    let context = CallContext {
        blobs: Some(Arc::new(BlobList(vec![Blob {
            handle: "b1".into(),
            name: "text.svg".into(),
            mime: "image/svg+xml".into(),
            data: Arc::from(SVG),
        }]))),
        ..CallContext::default()
    };
    let arguments = json!({"doc": d.to_string(), "image": "b1", "slide": "s:256",
                           "box": {"x": 100, "y": 120, "w": 200, "h": 100}});
    let reply = call_as(&s, "ppt_add_picture", arguments, &context);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let before = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let saved = Package::open(Arc::from(s.save(&d).unwrap().as_slice()), &Limits::default()).unwrap();
    let mut added = saved
        .part_names()
        .into_iter()
        .filter(|n| n.ends_with(".png") && before.read(n).unwrap().is_none())
        .collect::<Vec<_>>();
    assert_eq!(added.len(), 1, "{added:?}");
    saved.read(&added.remove(0)).unwrap().unwrap().to_vec()
}

/// A PNG's size and decoded pixels.
fn pixels(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let pixmap = tiny_skia::Pixmap::decode_png(png).unwrap();
    (pixmap.width(), pixmap.height(), pixmap.data().to_vec())
}

#[test]
fn an_svg_fallback_draws_its_text_with_the_bundle_as_0_1_does() {
    let drawn = fallback(Some(SlideRaster::folders(&[bundle()], false)));
    assert!(
        pixels(&drawn) == pixels(BUNDLE),
        "the bundle's fallback differs from 0.1's"
    );
}

#[test]
fn an_svg_fallback_draws_with_the_applications_folder_first_as_0_1_does() {
    let probe = probe_folder();
    let drawn = fallback(Some(SlideRaster::folders(&[probe.clone(), bundle()], false)));
    let _ = std::fs::remove_dir_all(&probe);
    assert!(
        pixels(&drawn) == pixels(GIVEN),
        "the given folder's fallback differs from 0.1's"
    );
    assert!(pixels(GIVEN) != pixels(BUNDLE), "the probe face draws its line");
}

#[test]
fn an_svg_fallback_without_faces_still_draws_its_shapes() {
    let drawn = fallback(None);
    let (width, height, _) = pixels(&drawn);
    assert_eq!((width, height), (pixels(BUNDLE).0, pixels(BUNDLE).1));
    assert!(pixels(&drawn) != pixels(BUNDLE), "with no faces the text is not drawn");
}
