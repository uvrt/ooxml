#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::Limits;

/// A three-slide deck without notes (a frozen pptx-agent input, test_touched's plan.pptx).
const PLAN: &[u8] = include_bytes!(
    "../../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
);
/// PLAN after pptx-agent 0.1.27's `ppt_set_text` of `256/notes` ("Say it slowly"): its
/// frozen state.
const PLAN_NOTED: &[u8] = include_bytes!("../../../tests/fixtures/notes-by-pptx-agent-0.1.pptx");

fn open(bytes: &[u8]) -> Package {
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

fn bytes_of(package: &Package, part: &str) -> Vec<u8> {
    match package.part(part).unwrap() {
        ooxml_opc::PartVersion::Tree(tree) => tree.write(),
        _ => package.read(part).unwrap().unwrap().to_vec(),
    }
}

#[test]
fn a_first_note_adds_the_notes_master_its_theme_and_the_page_as_0_1_writes_them() {
    let package = open(PLAN);
    let (made, part) = add_notes(
        &package,
        "ppt/presentation.xml",
        "ppt/slides/slide1.xml",
        1,
        "en-US",
        (12_192_000, 6_858_000),
    )
    .unwrap();
    assert_eq!(part, "ppt/notesSlides/notesSlide1.xml");
    let reference = open(PLAN_NOTED);
    for name in [
        "[Content_Types].xml",
        "ppt/_rels/presentation.xml.rels",
        "ppt/presentation.xml",
        "ppt/notesMasters/notesMaster1.xml",
        "ppt/notesMasters/_rels/notesMaster1.xml.rels",
        "ppt/notesSlides/_rels/notesSlide1.xml.rels",
        "ppt/slides/_rels/slide1.xml.rels",
        "ppt/theme/theme2.xml",
    ] {
        assert_eq!(
            String::from_utf8_lossy(&bytes_of(&made, name)),
            String::from_utf8_lossy(&reference.read(name).unwrap().unwrap()),
            "{name}"
        );
    }
    let mut changed = made.changed_parts(&package);
    changed.sort();
    assert_eq!(
        changed,
        [
            "[Content_Types].xml",
            "ppt/_rels/presentation.xml.rels",
            "ppt/notesMasters/_rels/notesMaster1.xml.rels",
            "ppt/notesMasters/notesMaster1.xml",
            "ppt/notesSlides/_rels/notesSlide1.xml.rels",
            "ppt/notesSlides/notesSlide1.xml",
            "ppt/presentation.xml",
            "ppt/slides/_rels/slide1.xml.rels",
            "ppt/theme/theme2.xml",
        ]
    );
    // the page holds one empty paragraph in its notes placeholder
    let page = made.tree(&part).unwrap().unwrap();
    let place = body_place(page.root()).unwrap();
    assert_eq!(place, 3);
    assert_eq!(body_path(page.root()), Some(vec![1]));
}

#[test]
fn a_slide_with_notes_keeps_its_page_and_a_second_page_shares_the_master() {
    let (once, part) = add_notes(
        &open(PLAN),
        "ppt/presentation.xml",
        "ppt/slides/slide1.xml",
        1,
        "en-US",
        (12_192_000, 6_858_000),
    )
    .unwrap();
    let (again, same) = add_notes(
        &once,
        "ppt/presentation.xml",
        "ppt/slides/slide1.xml",
        1,
        "en-US",
        (1, 1),
    )
    .unwrap();
    assert_eq!(same, part);
    assert!(again.changed_parts(&once).is_empty());
    let (second, other) = add_notes(
        &once,
        "ppt/presentation.xml",
        "ppt/slides/slide2.xml",
        2,
        "en-US",
        (1, 1),
    )
    .unwrap();
    assert_eq!(other, "ppt/notesSlides/notesSlide2.xml");
    assert!(!second.has_part("ppt/notesMasters/notesMaster2.xml"));
    assert!(!second.has_part("ppt/theme/theme3.xml"));
    let page = String::from_utf8(bytes_of(&second, &other)).unwrap();
    assert!(page.contains("<a:t>2</a:t>"), "{page}");
}

#[test]
fn the_slide_image_is_the_slide_fitted_into_the_16_9_box() {
    assert_eq!(
        slide_image((12_192_000, 6_858_000)),
        [685_800, 1_143_000, 5_486_400, 3_086_100]
    );
    assert_eq!(
        slide_image((9_144_000, 6_858_000)),
        [1_371_600, 1_143_000, 4_114_800, 3_086_100]
    );
    assert_eq!(
        slide_image((7_315_200, 914_400)),
        [685_800, 2_343_150, 5_486_400, 685_800]
    );
}
