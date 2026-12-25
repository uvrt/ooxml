//! How a document's drawing names a face: bold in a face that is not bold is that face, with a
//! line round its letters (decision bold-without-cut-2026-12-25).

#![allow(clippy::unwrap_used)]

use ooxml_fonts::testing::RepoDisk;
use ooxml_fonts::{DrawingFonts, DrawingIndex, Folder, Location, WordFontOptions};
use std::sync::Arc;

#[test]
fn bold_in_a_face_that_is_not_bold_is_thickened() {
    let folder = Folder {
        location: Location::Folder,
        path: concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../python/ooxml-fonts/src/ooxml_fonts/files"
        )
        .into(),
    };
    let index = Arc::new(DrawingIndex::new(Arc::new(RepoDisk), &[folder]));
    let fonts = DrawingFonts::new(index, &[], Default::default(), WordFontOptions::default());
    let named = |family, bold| fonts.drawing_name(family, bold, false).unwrap();
    let light = named("Open Sans Light", true);
    assert_eq!((light.weight, light.thickened), (300, true));
    assert!(!named("Open Sans Light", false).thickened);
    let semibold = named("Open Sans SemiBold", true);
    assert_eq!((semibold.weight, semibold.thickened), (600, false));
    // the family has a bold: reached by the document's own name
    assert_eq!(fonts.drawing_name("Open Sans", true, false), None);
}
