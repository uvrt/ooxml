//! A page is drawn with the application's copy of a face, not with an installed one, where both
//! are handed to the rasteriser (decision application-fonts-first-2026-12-29).
#![allow(clippy::unwrap_used)]

use ooxml_fonts::testing::{font_folder, BoxFace, MadeCut, REPO_BUNDLE};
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

/// A regular and its Display cut, of one typographic family, weight and style: a page draws each
/// where it is named, whichever file is first (the drawing plan tells them apart).
#[test]
fn a_page_draws_a_display_cut_and_its_regular_each_as_itself() {
    let face = |family, typographic, height| BoxFace {
        family,
        typographic,
        class: (400, 5),
        height,
        advance: 1200,
        kern: None,
    };
    let regular = face("Harbour", None, 1400).file();
    let display = face("Harbour Display", Some(("Harbour", "Display")), 300).file();
    let drawn = |name: &str, files: &[(&str, Vec<u8>)], families: &str| {
        let folder = font_folder(&format!("page-display-{name}"), files);
        let page = PAGE.replace("\"Open Sans\"", &format!("\"{families}\""));
        let raster = PageRaster::new(&DiskFonts, None, (&[], &[folder]), None);
        raster.png(&page, Fit::Original, None).unwrap()
    };
    let (low, tall) = ("Harbour Display, Harbour", "Harbour");
    let alone = [
        drawn("regular", &[("a.ttf", regular.clone())], tall),
        drawn("display", &[("a.ttf", display.clone())], low),
    ];
    assert!(alone[0] != alone[1]);
    for (name, first, second) in [("one", "a.ttf", "b.ttf"), ("two", "b.ttf", "a.ttf")] {
        let files = [(first, regular.clone()), (second, display.clone())];
        assert!([tall, low].map(|f| drawn(name, &files, f)) == alone, "{name}");
    }
}
