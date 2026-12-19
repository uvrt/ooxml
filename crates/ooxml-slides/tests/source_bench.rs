//! A deck read over its file (`Package::open_source`) against the deck read from its bytes:
//! a small one read alike both ways; and, by hand, a made-up deck of 2,000 slides, each with its own 64 KB picture, is opened, read as a
//! deck, and one slide's part read, by a child process each way, timed by the caller
//! (`/usr/bin/time -l`). Run by hand, release:
//!
//! ```text
//! OOXML_SLIDES_BENCH="build /tmp/deck.pptx" cargo test --release -p ooxml-slides --test source_bench -- --ignored
//! OOXML_SLIDES_BENCH="bytes /tmp/deck.pptx" /usr/bin/time -l <test binary> --ignored --exact deck_over_its_file
//! OOXML_SLIDES_BENCH="path /tmp/deck.pptx"  /usr/bin/time -l <test binary> --ignored --exact deck_over_its_file
//! ```
//!
//! Every byte here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use std::fmt::Write as _;
use std::sync::Arc;

const BENCH: &str = "OOXML_SLIDES_BENCH";
const SLIDES: usize = 2_000;
const PICTURE: usize = 64 << 10;

const FIXTURE: &[u8] = include_bytes!("fixtures/authoring-integration.pptx");
const SLIDE_TYPE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";
const SLIDE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";

/// A made-up picture of `PICTURE` bytes for slide `n`: a PNG signature, then noise.
fn picture(n: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_u32 ^ n as u32;
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend((8..PICTURE).map(|_| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as u8
    }));
    out
}

/// The fixture deck with its one slide copied to `slides`, each copy with its own picture.
fn build(slides: usize) -> Vec<u8> {
    let given = Package::open(Arc::from(FIXTURE), &Limits::default()).unwrap();
    let text = |p: &str| String::from_utf8(given.read(p).unwrap().unwrap().to_vec()).unwrap();
    let (slide, rels) = (text("ppt/slides/slide1.xml"), text("ppt/slides/_rels/slide1.xml.rels"));
    let (mut ids, mut links, mut types) = (String::new(), String::new(), String::new());
    let mut package = given.clone();
    for n in 1..=slides {
        let _ = write!(ids, r#"<p:sldId id="{}" r:id="rIdS{n}"/>"#, 255 + n);
        let _ = write!(
            links,
            r#"<Relationship Id="rIdS{n}" Type="{SLIDE_REL}" Target="slides/slide{n}.xml"/>"#
        );
        let _ = write!(
            types,
            r#"<Override PartName="/ppt/slides/slide{n}.xml" ContentType="{SLIDE_TYPE}"/>"#
        );
        let own = rels.replace("../media/image1.png", &format!("../media/picture{n}.png"));
        package = package
            .with_bytes(
                &format!("ppt/slides/slide{n}.xml"),
                Arc::from(slide.clone().into_bytes()),
            )
            .with_bytes(
                &format!("ppt/slides/_rels/slide{n}.xml.rels"),
                Arc::from(own.into_bytes()),
            )
            .with_bytes(&format!("ppt/media/picture{n}.png"), Arc::from(picture(n)));
    }
    let presentation = text("ppt/presentation.xml").replace(r#"<p:sldId id="256" r:id="rId2"/>"#, &ids);
    let presentation_rels = text("ppt/_rels/presentation.xml.rels").replace(
        &format!(r#"<Relationship Id="rId2" Type="{SLIDE_REL}" Target="slides/slide1.xml"/>"#),
        &links,
    );
    let content_types = text("[Content_Types].xml").replace(
        &format!(r#"<Override PartName="/ppt/slides/slide1.xml" ContentType="{SLIDE_TYPE}"/>"#),
        &types,
    );
    package
        .with_bytes("ppt/presentation.xml", Arc::from(presentation.into_bytes()))
        .with_bytes(
            "ppt/_rels/presentation.xml.rels",
            Arc::from(presentation_rels.into_bytes()),
        )
        .with_bytes("[Content_Types].xml", Arc::from(content_types.into_bytes()))
        .save()
        .unwrap()
}

/// Open the deck and read one slide's part: the slide in the middle.
fn read_one(package: Package) {
    let deck = Deck::read(package).unwrap();
    assert_eq!(deck.slides().len(), SLIDES);
    let part = deck.slides()[SLIDES / 2].part.clone();
    assert!(deck.slide_part(&part).unwrap().is_some());
}

#[test]
fn a_small_deck_reads_alike_both_ways() {
    let built = build(40);
    let from_bytes = Deck::read(Package::open(Arc::from(&built[..]), &Limits::default()).unwrap()).unwrap();
    let over = Deck::read(Package::open_source(ooxml_zip::InMemory(built), &Limits::default()).unwrap()).unwrap();
    let parts = |d: &Deck| d.slides().iter().map(|s| s.part.clone()).collect::<Vec<_>>();
    assert_eq!(parts(&from_bytes), parts(&over));
    assert_eq!(parts(&over).len(), 40);
    let middle = &from_bytes.slides()[20].part;
    assert_eq!(
        from_bytes.package().read(middle).unwrap(),
        over.package().read(middle).unwrap()
    );
}

/// Builds the deck (`build <path>`), or reads it from its bytes (`bytes <path>`) or over its
/// file (`path <path>`); does nothing unless `OOXML_SLIDES_BENCH` is set.
#[test]
#[ignore = "a benchmark, run by hand in a child process each way"]
fn deck_over_its_file() {
    let Ok(what) = std::env::var(BENCH) else { return };
    let (how, path) = what.split_once(' ').unwrap();
    match how {
        "build" => std::fs::write(path, build(SLIDES)).unwrap(),
        "bytes" => read_one(Package::open(Arc::from(std::fs::read(path).unwrap()), &Limits::default()).unwrap()),
        "path" => read_one(Package::open_source(std::fs::File::open(path).unwrap(), &Limits::default()).unwrap()),
        other => panic!("{other}: build, bytes or path"),
    }
}
