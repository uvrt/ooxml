#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use super::{Importer, Route, Rules};
use crate::{Limits, OpcError, Package, Relationship};
use ooxml_zip::{Method, NewEntry, Writer, ZipError};
use std::sync::Arc;

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const TYPES: &str = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Override PartName=\"/ppt/slides/slide1.xml\" ContentType=\"urn:slide+xml\"/><Override PartName=\"/ppt/charts/chart1.xml\" ContentType=\"urn:chart+xml\"/></Types>";
const SLIDE: &str = "<p:sld xmlns:p=\"urn:p\"/>";

fn rels(items: &str) -> String {
    format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{items}</Relationships>")
}

fn package(parts: &[(&str, &[u8])]) -> Package {
    let mut w = Writer::new();
    for (name, data) in parts {
        let entry = NewEntry {
            name: (*name).into(),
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

/// A source deck: a slide with a picture, a chart (with its own picture, the same bytes) and
/// a link to the web; the target holding the picture already.
fn decks(slide_rels: &str) -> (Package, Package) {
    let types = format!("{HEAD}{TYPES}");
    let chart_rels = rels("<Relationship Id=\"rId1\" Type=\"urn:image\" Target=\"../media/image7.png\"/>");
    let source = package(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("ppt/slides/slide1.xml", SLIDE.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", slide_rels.as_bytes()),
        ("ppt/charts/chart1.xml", b"<c:chartSpace xmlns:c=\"urn:c\"/>"),
        ("ppt/charts/_rels/chart1.xml.rels", chart_rels.as_bytes()),
        ("ppt/media/image7.png", b"\x89PNG red"),
    ]);
    let target = package(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("ppt/slides/slide1.xml", SLIDE.as_bytes()),
        ("ppt/charts/chart1.xml", b"<c:chartSpace xmlns:c=\"urn:c\"/>"),
        ("ppt/media/image1.png", b"\x89PNG red"),
    ]);
    (source, target)
}

fn none(_: &Relationship) -> bool {
    false
}

fn media(path: &str) -> bool {
    path.starts_with("ppt/media/")
}

/// The slide placed at `ppt/slides/slide2.xml` with every relationship followed.
fn imported(source: &Package, target: &Package, rules: Rules<'_>) -> Result<Package, OpcError> {
    let mut importer = Importer::new(source, rules)?;
    let bytes = importer.bytes(target, "ppt/slides/slide1.xml")?;
    let out = importer.placed(target, "ppt/slides/slide2.xml", "ppt/slides/slide1.xml", bytes)?;
    importer.relationships(out, "ppt/slides/slide1.xml", "ppt/slides/slide2.xml", &mut |i, p, r| {
        if r.rel_type == "urn:drop" {
            return Ok((p.clone(), Route::Drop));
        }
        i.followed(p, r)
    })
}

fn targets(package: &Package, part: &str) -> Vec<(String, String)> {
    package
        .relationships(part)
        .unwrap()
        .iter()
        .map(|r| (r.id.clone(), r.target.clone()))
        .collect()
}

#[test]
fn parts_are_copied_once_media_shared_by_bytes_and_ids_kept() {
    let slide_rels = rels(concat!(
        "<Relationship Id=\"rId1\" Type=\"urn:image\" Target=\"../media/image7.png\"/>",
        "<Relationship Id=\"rId2\" Type=\"urn:chart\" Target=\"../charts/chart1.xml\"/>",
        "<Relationship Id=\"rId3\" Type=\"urn:link\" Target=\"https://example.com/\" TargetMode=\"External\"/>",
        "<Relationship Id=\"rId4\" Type=\"urn:drop\" Target=\"../charts/chart1.xml\"/>",
        "<Relationship Id=\"rId5\" Type=\"urn:gone\" Target=\"../missing.xml\"/>"
    ));
    let (source, target) = decks(&slide_rels);
    let rules = Rules {
        refused: &none,
        shared_by_bytes: &media,
    };
    let out = imported(&source, &target, rules).unwrap();
    assert_eq!(
        targets(&out, "ppt/slides/slide2.xml"),
        [
            ("rId1", "../media/image1.png"),
            ("rId2", "../charts/chart2.xml"),
            ("rId3", "https://example.com/"),
            ("rId5", "../missing.xml"),
        ]
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
    );
    assert_eq!(
        targets(&out, "ppt/charts/chart2.xml"),
        [("rId1".to_owned(), "../media/image1.png".to_owned())]
    );
    assert!(!out.has_part("ppt/media/image2.png"));
    let types = out.content_types().unwrap();
    assert_eq!(types.of("ppt/slides/slide2.xml"), Some("urn:slide+xml"));
    assert_eq!(types.of("ppt/charts/chart2.xml"), Some("urn:chart+xml"));
    // the source is only read
    assert!(!source.has_part("ppt/slides/slide2.xml"));
}

#[test]
fn media_not_held_is_copied_beside_the_rest() {
    let slide_rels = rels("<Relationship Id=\"rId1\" Type=\"urn:image\" Target=\"../media/image7.png\"/>");
    let (source, target) = decks(&slide_rels);
    let target = target.without("ppt/media/image1.png").unwrap();
    let rules = Rules {
        refused: &none,
        shared_by_bytes: &media,
    };
    let out = imported(&source, &target, rules).unwrap();
    assert_eq!(
        out.read("ppt/media/image1.png").unwrap().unwrap().as_ref(),
        b"\x89PNG red"
    );
}

#[test]
fn a_refused_kind_and_a_target_leaving_the_package_are_refused() {
    let slide_rels = rels("<Relationship Id=\"rId2\" Type=\"urn:chart\" Target=\"../charts/chart1.xml\"/>");
    let (source, target) = decks(&slide_rels);
    let images = |r: &Relationship| r.rel_type == "urn:image";
    let rules = Rules {
        refused: &images,
        shared_by_bytes: &media,
    };
    let refused = imported(&source, &target, rules).unwrap_err();
    assert!(
        matches!(&refused, OpcError::Refused(m) if m.contains("ppt/charts/chart1.xml relates to ppt/media/image7.png"))
    );
    let leaving = rels("<Relationship Id=\"rId1\" Type=\"urn:x\" Target=\"../../../etc/passwd\"/>");
    let (source, target) = decks(&leaving);
    let rules = Rules {
        refused: &none,
        shared_by_bytes: &media,
    };
    let refused = imported(&source, &target, rules).unwrap_err();
    assert!(matches!(&refused, OpcError::Refused(m) if m.contains("leaves the package")));
}

#[test]
fn xml_is_parsed_and_sizes_held_under_the_target_s_limits() {
    let slide_rels = rels("<Relationship Id=\"rId2\" Type=\"urn:chart\" Target=\"../charts/chart1.xml\"/>");
    let (source, target) = decks(&slide_rels);
    // a chart that is not XML
    let broken = source.with_bytes("ppt/charts/chart1.xml", Arc::from(&b"<c:chartSpace"[..]));
    let rules = Rules {
        refused: &none,
        shared_by_bytes: &media,
    };
    assert!(
        matches!(imported(&broken, &target, rules), Err(OpcError::Xml { part, .. }) if part == "ppt/charts/chart1.xml")
    );
    // a target that takes no part larger than its content types
    let types = format!("{HEAD}{TYPES}");
    let mut limits = Limits::default();
    limits.zip.max_entry_size = types.len() as u64;
    let small = Package::open(Arc::from(target.save().unwrap()), &limits).unwrap();
    let big = format!(
        "<c:chartSpace xmlns:c=\"urn:c\">{}</c:chartSpace>",
        "<c:x/>".repeat(200)
    );
    let large = source.with_bytes("ppt/charts/chart1.xml", Arc::from(big.into_bytes()));
    let rules = Rules {
        refused: &none,
        shared_by_bytes: &media,
    };
    assert!(matches!(
        imported(&large, &small, rules),
        Err(OpcError::Zip(ZipError::Limit {
            what: "imported part size",
            ..
        }))
    ));
}

/// The nightly fuzz crash's shape, made up: a part copied with its relationships in order,
/// one to a chart (copied, its picture shared) and then one of a refused kind. The refusal
/// takes back everything the failed copy recorded, so a later copy of the chart is put in the
/// package it returns, and the refused part stays refused.
#[test]
fn a_refused_copy_leaves_the_import_as_it_was() {
    let slide_rels = rels(concat!(
        "<Relationship Id=\"rId1\" Type=\"urn:chart\" Target=\"../charts/chart1.xml\"/>",
        "<Relationship Id=\"rId2\" Type=\"urn:refused\" Target=\"../media/image7.png\"/>"
    ));
    let (source, target) = decks(&slide_rels);
    let refused = |r: &Relationship| r.rel_type == "urn:refused";
    let rules = Rules {
        refused: &refused,
        shared_by_bytes: &media,
    };
    let mut importer = Importer::new(&source, rules).unwrap();
    let error = importer.part(&target, "ppt/slides/slide1.xml").unwrap_err();
    assert!(matches!(&error, OpcError::Refused(m) if m.contains("relates to ppt/media/image7.png")));
    assert!(importer.imported.is_empty() && importer.journal.is_empty());
    assert_eq!(importer.copied, 0);
    let (out, chart) = importer.part(&target, "ppt/charts/chart1.xml").unwrap();
    assert_eq!(chart, "ppt/charts/chart2.xml");
    assert!(out.has_part(&chart));
    assert_eq!(
        targets(&out, &chart),
        [("rId1".to_owned(), "../media/image1.png".to_owned())]
    );
    // what the import kept from the chart's copy stays
    assert_eq!(importer.part(&out, "ppt/charts/chart1.xml").unwrap().1, chart);
    assert!(matches!(
        importer.part(&out, "ppt/slides/slide1.xml"),
        Err(OpcError::Refused(_))
    ));
    assert!(!importer.imported.contains_key("ppt/slides/slide1.xml"));
}
