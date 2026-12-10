#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use super::{lasting_extensions, references, relationship_sources, release};
use crate::{Limits, Package};
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

const TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n  <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n  <Default Extension=\"png\" ContentType=\"image/png\"/>\n  <Override PartName=\"/ppt/slides/slide1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>\n  <Override PartName=\"/ppt/tags/tag1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.tags+xml\"/>\n</Types>";
const SLIDE_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"urn:image\" Target=\"../media/a.png\"/><Relationship Id=\"rId2\" Type=\"urn:tags\" Target=\"../tags/tag1.xml\"/></Relationships>";
const SLIDE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:sld xmlns:p=\"urn:p\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><p:pic r:embed=\"rId1\"/></p:sld>";
const TAG: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:tagLst xmlns:p=\"urn:p\"/>";

fn deck() -> Package {
    let mut w = Writer::new();
    for (name, data) in [
        ("[Content_Types].xml", TYPES.as_bytes()),
        ("ppt/slides/slide1.xml", SLIDE.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS.as_bytes()),
        ("ppt/tags/tag1.xml", TAG.as_bytes()),
        ("ppt/media/a.png", b"\x89PNG".as_slice()),
    ] {
        let entry = NewEntry {
            name: name.into(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 0x21,
            external_attr: 0,
            create_system: 0,
        };
        w.add(&entry, data).unwrap();
    }
    Package::open(Arc::from(w.finish(b"").unwrap()), &Limits::default()).unwrap()
}

fn text(package: &Package, part: &str) -> String {
    String::from_utf8(package.tree(part).unwrap().unwrap().write()).unwrap()
}

#[test]
fn an_unused_relationship_goes_and_its_part_is_reaped_keeping_the_layout() {
    let deck = deck();
    let slide = "ppt/slides/slide1.xml";
    assert_eq!(
        references(deck.tree(slide).unwrap().unwrap().root())
            .into_iter()
            .collect::<Vec<_>>(),
        ["rId1"]
    );
    assert_eq!(
        relationship_sources(&deck, "ppt/tags/tag1.xml"),
        [(slide.to_owned(), "rId2".to_owned())]
    );
    // still used: nothing changes
    let kept = release(&deck, slide, &["rId1".into()]).unwrap();
    assert!(kept.changed.is_empty() && kept.removed.is_empty());
    let out = release(&deck, slide, &["rId2".into(), "rId9".into()]).unwrap();
    assert_eq!(out.removed.iter().collect::<Vec<_>>(), ["ppt/tags/tag1.xml"]);
    assert_eq!(
        out.changed.iter().collect::<Vec<_>>(),
        ["[Content_Types].xml", "ppt/slides/_rels/slide1.xml.rels"]
    );
    assert!(!out.package.has_part("ppt/tags/tag1.xml"));
    assert!(
        text(&out.package, "ppt/slides/_rels/slide1.xml.rels").ends_with("Target=\"../media/a.png\"/></Relationships>")
    );
    // the last override's tail (the closing indentation) goes to the one before
    assert!(text(&out.package, "[Content_Types].xml").ends_with("slide+xml\"/>\n</Types>"));
}

#[test]
fn a_release_says_what_its_reaping_decided_on() {
    // the tags part asked about: what relates to it read (the slide's relationships, and
    // the tag's own); the slide's own picture is no candidate
    let deck = deck();
    let slide = "ppt/slides/slide1.xml";
    let out = release(&deck, slide, &["rId2".into()]).unwrap();
    assert_eq!(out.unreferenced.iter().collect::<Vec<_>>(), ["ppt/tags/tag1.xml"]);
    assert_eq!(
        out.read.iter().collect::<Vec<_>>(),
        [
            "ppt/slides/_rels/slide1.xml.rels",
            slide,
            "ppt/tags/_rels/tag1.xml.rels"
        ]
    );
    // a relationship still used: nothing asked about
    let kept = release(&deck, slide, &["rId1".into()]).unwrap();
    assert!(kept.unreferenced.is_empty());
}

#[test]
fn a_relationships_part_left_empty_goes_and_an_unused_extension_with_it() {
    let deck = deck();
    let slide = "ppt/slides/slide1.xml";
    let bare = deck
        .with_tree(
            slide,
            deck.tree(slide)
                .unwrap()
                .unwrap()
                .with_root(Arc::new(ooxml_xml::Element::new(
                    Arc::new(ooxml_xml::QName::new(Some("p"), "sld", Some("urn:p"))),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                ))),
        )
        .unwrap();
    let out = release(&bare, slide, &["rId1".into(), "rId2".into()]).unwrap();
    assert_eq!(
        out.removed.iter().collect::<Vec<_>>(),
        [
            "ppt/media/a.png",
            "ppt/slides/_rels/slide1.xml.rels",
            "ppt/tags/tag1.xml"
        ]
    );
    let types = text(&out.package, "[Content_Types].xml");
    assert!(!types.contains("png") && !types.contains("tag1"));
    assert!(types.ends_with("slide+xml\"/>\n</Types>"));
    // decided on: the `png` Default, which no part needs any more (`xml` has none here)
    assert_eq!(out.extensions.iter().collect::<Vec<_>>(), ["png"]);
}

#[test]
fn a_default_kept_for_another_part_is_decided_on_too_and_a_lasting_one_never() {
    // another `.png` left: the Default stays, the decision rested on that part
    let deck = deck().with_bytes("ppt/media/b.png", Arc::from(&b"\x89PNG b"[..]));
    let slide = "ppt/slides/slide1.xml";
    let bare = deck
        .with_tree(
            slide,
            deck.tree(slide)
                .unwrap()
                .unwrap()
                .with_root(Arc::new(ooxml_xml::Element::new(
                    Arc::new(ooxml_xml::QName::new(Some("p"), "sld", Some("urn:p"))),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                ))),
        )
        .unwrap();
    let out = release(&bare, slide, &["rId1".into()]).unwrap();
    assert!(text(&out.package, "[Content_Types].xml").contains("png"));
    assert_eq!(out.extensions.iter().collect::<Vec<_>>(), ["png"]);
    // the package's relationships part's, and its start part's, are never pruned
    assert_eq!(lasting_extensions(&deck).iter().collect::<Vec<_>>(), ["rels"]);
    let started = deck
        .with_new_tree(
            "_rels/.rels",
            ooxml_xml::parse(
                br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.XML"/></Relationships>"#,
                &ooxml_xml::Limits::default(),
            )
            .unwrap(),
        );
    assert_eq!(lasting_extensions(&started).iter().collect::<Vec<_>>(), ["rels", "xml"]);
}
