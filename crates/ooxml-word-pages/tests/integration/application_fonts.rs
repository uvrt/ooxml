//! A page is drawn with the application's copy of a face, not with an installed one, where both
//! are handed to the rasteriser (decision application-fonts-first-2026-12-29).
#![allow(clippy::unwrap_used)]

use ooxml_fonts::testing::{font_folder, MadeCut, REPO_BUNDLE};
use ooxml_raster::{Families, FontLoader};
use ooxml_word_pages::png::{Fit, PageRaster};
use ooxml_word_pages::DiskFonts;
use std::path::Path;

const PAGE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="40"><text x="5" y="30" font-size="24" font-family="Open Sans">Harbour</text></svg>"#;

#[test]
fn an_applications_face_draws_before_an_installed_copy() {
    let cut = MadeCut {
        from: "OpenSans-Regular.ttf",
        names: ("Open Sans", "Regular"),
        weight: 400,
        advances: 500,
    };
    let folder = font_folder("page-order", &[("theirs.ttf", cut.file())]);
    let mut loader = FontLoader::new(Families::platform_default());
    loader
        .file(&Path::new(REPO_BUNDLE).join("OpenSans-Regular.ttf"))
        .unwrap();
    let installed = loader.build();
    let drawn = |system: Option<_>, folders: &[String]| {
        let raster = PageRaster::new(&DiskFonts, system, (&[], folders), None);
        // and as a document's raster is made of it, its faces found in no file
        let missing = ooxml_word_pages::png::faces::RasterFaces {
            missing: vec!["Nosuchface".to_owned()],
            ..Default::default()
        };
        let document = raster.for_faces(&DiskFonts, &missing);
        let [one, two] = [&raster, &document].map(|r| r.png(PAGE, Fit::Original, None).unwrap());
        assert_eq!(one, two);
        one
    };
    let folders = [folder];
    let theirs = drawn(None, &folders);
    assert_eq!(drawn(Some(&installed), &folders), theirs);
    assert!(drawn(Some(&installed), &[]) != theirs, "the copies differ");
}
