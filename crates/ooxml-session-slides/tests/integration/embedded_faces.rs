//! A deck's embedded faces draw its text (decision deck-embedded-faces-drawn-2026-12-09):
//! `render` draws a family the deck embeds and the host's folders lack from the deck, ahead
//! of the folders, as pptx2svg 0.3.10 handed a deck's faces to resvg and as PowerPoint draws
//! them; the same deck listing the family without its data draws it as a missing face. The
//! embedded face is the made-up probe face of the fallback tests, wrapped as a `.fntdata`
//! part (an EOT header over the plain TrueType file). A document whose cache budget cannot
//! hold the faces draws them all the same.

use crate::common::{session_budgeted, DECK};
use ooxml_base::CacheBudget;
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_opc::{Limits, Package};
use ooxml_session::{CallContext, DocKind, SessionConfig};
use ooxml_session_slides::SlidesFormat;
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts, SlideRaster};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const FAMILY: &str = "Fontdirs Probe Mono";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The made-up probe face (a frozen stream's input), in no folder the host hands over.
fn probe() -> Vec<u8> {
    std::fs::read(root().join(
        "crates/ooxml-oracle/frozen/pptx-agent/streams/inputs/\
         573e46378c5ebb51c30b9e13556eaa9574f754a013407dd32e5ff547a94cbfe4.ttf",
    ))
    .unwrap()
}

/// `font` as a `.fntdata` payload: a version 2.2 EOT header, no names, the face plain.
fn eot(font: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 84];
    out[0..4].copy_from_slice(&u32::try_from(84 + font.len()).unwrap().to_le_bytes());
    out[4..8].copy_from_slice(&u32::try_from(font.len()).unwrap().to_le_bytes());
    out[8..12].copy_from_slice(&0x0002_0002u32.to_le_bytes());
    out[34..36].copy_from_slice(&0x504Cu16.to_le_bytes());
    out.extend_from_slice(font);
    out
}

fn replaced(package: &Package, part: &str, from: &str, to: &str) -> Package {
    let xml = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    assert_eq!(xml.matches(from).count(), 1, "{part}: {from}");
    package.with_bytes(part, Arc::from(xml.replacen(from, to, 1).into_bytes()))
}

/// The made-up deck with its title in the probe family, the family listed as embedded and,
/// with `data`, its regular cut carried.
fn deck(data: bool) -> Vec<u8> {
    carrying(data.then(probe).as_deref())
}

/// [`deck`], its regular cut the file `font`.
fn carrying(font: Option<&[u8]>) -> Vec<u8> {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let package = replaced(
        &package,
        "ppt/slides/slide1.xml",
        "<a:r><a:t>Authoring integration fixture</a:t></a:r>",
        &format!(
            r#"<a:r><a:rPr lang="en-US"><a:latin typeface="{FAMILY}"/></a:rPr><a:t>Authoring integration fixture</a:t></a:r>"#
        ),
    );
    let cut = if font.is_some() {
        r#"<p:regular r:id="rId90"/>"#
    } else {
        ""
    };
    let mut package = replaced(
        &package,
        "ppt/presentation.xml",
        "<p:defaultTextStyle>",
        &format!(
            r#"<p:embeddedFontLst><p:embeddedFont><p:font typeface="{FAMILY}"/>{cut}</p:embeddedFont></p:embeddedFontLst><p:defaultTextStyle>"#
        ),
    );
    if let Some(font) = font {
        package = replaced(
            &package,
            "ppt/_rels/presentation.xml.rels",
            "</Relationships>",
            r#"<Relationship Id="rId90" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/font" Target="fonts/font1.fntdata"/></Relationships>"#,
        );
        package = replaced(
            &package,
            "[Content_Types].xml",
            "</Types>",
            r#"<Default Extension="fntdata" ContentType="application/x-fontdata"/></Types>"#,
        );
        package = package.with_bytes("ppt/fonts/font1.fntdata", Arc::from(eot(font)));
    }
    package.save().unwrap()
}

/// A budget that gives nothing: every cache does without.
struct Refusing;

impl CacheBudget for Refusing {
    fn reserve(&self, _: usize) -> bool {
        false
    }

    fn release(&self, _: usize) {}

    fn used(&self) -> usize {
        0
    }
}

/// A budget that gives all it is asked.
struct Giving;

impl CacheBudget for Giving {
    fn reserve(&self, _: usize) -> bool {
        true
    }

    fn release(&self, _: usize) {}

    fn used(&self) -> usize {
        0
    }
}

/// Slide 1 of `deck` drawn by `render` with the ooxml-fonts bundle's raster, its caches
/// reserving from `budget`: its decoded pixels, twice (the second the store's, where it
/// keeps them).
fn rendered(deck: Vec<u8>, budget: Arc<dyn CacheBudget>) -> [Vec<u8>; 2] {
    let format = SlidesFormat {
        raster: Some(Arc::new(SlideRaster::folders(
            &[root().join("python/ooxml-fonts/src/ooxml_fonts/files")],
            false,
        ))),
        ..SlidesFormat::new(repo_office_tables())
    };
    let s = session_budgeted(format, SessionConfig::default(), budget);
    let d = s.open(Arc::from(deck), DocKind::Pptx, "deck.pptx").unwrap();
    let ask = json!({"doc": d.to_string(), "slides": [1], "width": 480});
    [0, 1].map(|_| {
        let result = s.call("render", ask.clone(), &CallContext::default());
        let png = &result.app.files.first().expect("one image").bytes;
        tiny_skia::Pixmap::decode_png(png).unwrap().data().to_vec()
    })
}

#[test]
fn a_deck_draws_its_text_with_the_faces_it_embeds() {
    let [embedded, kept] = rendered(deck(true), Arc::new(Giving));
    assert_eq!(embedded, kept, "the store's image is the one drawn");
    let [listed, _] = rendered(deck(false), Arc::new(Giving));
    assert!(embedded != listed, "the probe face draws the title, from the deck");
    // a budget that holds none of it: the faces are drawn, each time, and nothing is kept
    let [refused, again] = rendered(deck(true), Arc::new(Refusing));
    assert_eq!((&refused, &again), (&embedded, &embedded), "drawn without keeping");
    // what it draws with: the deck's one cut, and the table it measures with
    let package = Package::open(Arc::from(deck(true)), &Limits::default()).unwrap();
    let faces = ooxml_slides_layout::faces::deck_faces(&ooxml_slides::Deck::read(package).unwrap(), None);
    assert_eq!((faces.drawn().len(), faces.tables().len()), (1, 1));
    let kept = ooxml_slides_layout::faces::KeptFaces::of(&faces);
    let named = [FAMILY.to_owned(), "Calibri".to_owned()];
    assert_eq!(kept.wanted(&named).len(), 1, "of the families named, the one it embeds");
}

/// Where a line stands is the embedded file's to say, by the `OS/2` numbers Windows reads
/// (decision text-reaches-2026-12-30), for a family we have no row of: the same face with half its
/// reach above the baseline, and with three quarters of it.
#[test]
fn a_line_stands_as_the_embedded_face_reaches() {
    let title = |up: u16, down: u16| -> (f64, f64) {
        let mut font = probe();
        let word = |at: usize| usize::from(u16::from_be_bytes([font[at], font[at + 1]]));
        let entry = (0..word(4))
            .map(|i| 12 + 16 * i)
            .find(|at| font[*at..].starts_with(b"OS/2"));
        let entry = entry.unwrap();
        let os2 = (word(entry + 8) << 16) + word(entry + 10);
        for (at, value) in [(62, 0x40), (74, up), (76, down)] {
            font[os2 + at..os2 + at + 2].copy_from_slice(&value.to_be_bytes());
        }
        let package = Package::open(Arc::from(carrying(Some(&font))), &Limits::default()).unwrap();
        let deck = ooxml_slides::Deck::read(package).unwrap();
        let options = RenderOptions::at(ooxml_tools_slides::clock_at("2026-03-04T09:00:00Z"));
        let fonts = SlideFonts::of_deck(&deck, repo_office());
        let svg = render_slide(&deck, &deck.slides()[0], &fonts, &options)
            .unwrap()
            .unwrap()
            .svg;
        let text = svg.split("<text ").find(|t| t.contains("Authoring")).unwrap();
        let number = |name: &str| -> f64 {
            let from = text.find(name).unwrap() + name.len();
            text[from..from + text[from..].find('"').unwrap()].parse().unwrap()
        };
        (number("y=\""), number("font-size=\""))
    };
    let ((half, size), (most, _)) = (title(600, 600), title(900, 300));
    let lower = 1.2 * size * (0.75 - 0.5);
    assert!(
        (most - half - lower).abs() < 0.01,
        "{half} and {most}, {lower} apart at {size}"
    );
}
