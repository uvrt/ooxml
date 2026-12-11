#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::comments::without_unused_authors;
use crate::Deck;
use ooxml_opc::write::with_relationship;
use ooxml_opc::Limits;

const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const CORE: &str =
    "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>Quarterly Plan</dc:title><dc:creator>Pat Example</dc:creator>\
<cp:lastModifiedBy>Pat Example</cp:lastModifiedBy><cp:revision>3</cp:revision></cp:coreProperties>";
const APP_TAIL: &str = "<Company>Example Holdings</Company><Manager>Lee Manager</Manager>\
<HyperlinkBase>https://intranet.example.org/</HyperlinkBase><Template>Example Brand</Template>";
const CUSTOM: &str = "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/custom-properties\" \
xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"><property \
fmtid=\"{D5CDD505-2E9C-101B-9397-08002B2CF9AE}\" pid=\"2\" name=\"Client\"><vt:lpwstr>Example Client</vt:lpwstr>\
</property></Properties>";
const ITEM: &str = "<p:properties xmlns:p=\"http://schemas.microsoft.com/office/2006/metadata/properties\">\
<Owner>Pat Example</Owner></p:properties>";

fn tree(xml: &str) -> Tree {
    ooxml_xml::parse(xml.as_bytes(), &Limits::default().xml).unwrap()
}

/// The sample deck with every property that names people or origin: core, app's company and
/// the like, custom properties, a thumbnail, custom XML data and revision information.
fn named_deck() -> (Package, String) {
    let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let presentation = Deck::read(package.clone()).unwrap().presentation().to_owned();
    let package = with_core(&package, &[("dc:title", Some("x"))]).unwrap();
    let core = core_part(&package).unwrap().unwrap();
    let mut package = package.with_tree(&core, tree(CORE)).unwrap();
    let app = package
        .relationships("")
        .unwrap()
        .iter()
        .find(|r| r.rel_type == REL_APP)
        .and_then(|r| r.target_part.clone())
        .unwrap();
    let xml = String::from_utf8(package.read(&app).unwrap().unwrap().to_vec()).unwrap();
    let xml = xml.replacen("</Properties>", &format!("{APP_TAIL}</Properties>"), 1);
    package = package.with_tree(&app, tree(&xml)).unwrap();
    let parts: [(&str, &str, &str, bool, Option<&str>); 4] = [
        (
            "docProps/custom.xml",
            REL_CUSTOM,
            "application/vnd.openxmlformats-officedocument.custom-properties+xml",
            false,
            Some(CUSTOM),
        ),
        ("docProps/thumbnail.jpeg", REL_THUMBNAIL, "image/jpeg", false, None),
        (
            "customXml/item1.xml",
            REL_CUSTOM_XML,
            "application/xml",
            true,
            Some(ITEM),
        ),
        (
            "ppt/revisionInfo.xml",
            REL_REVISION,
            "application/vnd.ms-powerpoint.revinfo+xml",
            true,
            Some("<p1510:revInfo xmlns:p1510=\"http://schemas.microsoft.com/office/powerpoint/2015/10/main\"/>"),
        ),
    ];
    for (part, rel, content_type, from_presentation, xml) in parts {
        package = match xml {
            Some(xml) => package.with_new_tree(part, tree(xml)),
            None => package.with_bytes(part, Arc::from(&[0xFF_u8, 0xD8, 0xFF, 0xD9][..])),
        };
        package = ooxml_opc::write::with_override(&package, part, content_type).unwrap();
        let source = if from_presentation { presentation.as_str() } else { "" };
        package = with_relationship(&package, source, rel, part).unwrap().0;
    }
    (package, presentation)
}

#[test]
fn every_property_naming_people_or_origin_is_cleared_with_its_parts() {
    let (package, presentation) = named_deck();
    assert_eq!(
        core_text(&package, "cp:lastModifiedBy").unwrap().as_deref(),
        Some("Pat Example")
    );
    let cleared = without_properties(&package, &presentation).unwrap();
    assert_eq!(
        cleared.cleared,
        [
            "core",
            "company",
            "manager",
            "hyperlink_base",
            "template",
            "custom",
            "thumbnail",
            "custom_xml",
            "revision_info"
        ]
    );
    let after = cleared.package;
    for part in [
        "docProps/custom.xml",
        "docProps/thumbnail.jpeg",
        "customXml/item1.xml",
        "ppt/revisionInfo.xml",
    ] {
        assert!(!after.has_part(part), "{part}");
    }
    let core = core_part(&after).unwrap().unwrap();
    assert_eq!(after.tree(&core).unwrap().unwrap().root().child_elements().count(), 0);
    let bytes = after.save().unwrap();
    let again = Package::open(Arc::from(bytes.as_slice()), &Limits::default()).unwrap();
    for part in again.part_names() {
        let data = again.read_saved(&part).unwrap().unwrap();
        for word in [
            "Pat Example",
            "Example Holdings",
            "Lee Manager",
            "intranet",
            "Example Brand",
            "Example Client",
        ] {
            assert!(
                !data.windows(word.len()).any(|w| w == word.as_bytes()),
                "{word} in {part}"
            );
        }
        if part.ends_with(".rels") || part == "[Content_Types].xml" {
            let text = String::from_utf8_lossy(&data);
            for name in ["custom.xml", "thumbnail", "customXml", "revisionInfo"] {
                assert!(!text.contains(name), "{name} named in {part}");
            }
        }
    }
    let before = crate::validate::check(&Deck::read(package.clone()).unwrap());
    assert_eq!(crate::validate::check(&Deck::read(again).unwrap()), before);
    // cleared again: nothing is left to clear
    let twice = without_properties(&after, &presentation).unwrap();
    assert!(twice.cleared.is_empty());
    assert!(twice.package.changed_parts(&after).is_empty());
}

#[test]
fn a_deck_without_comments_keeps_no_authors() {
    let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let presentation = deck.presentation().to_owned();
    let authors = "<p188:authorLst xmlns:p188=\"http://schemas.microsoft.com/office/powerpoint/2018/8/main\">\
<p188:author id=\"{A}\" name=\"Sam Commenter\" initials=\"SC\" userId=\"Sam Commenter\" providerId=\"None\"/>\
</p188:authorLst>";
    let package = package.with_new_tree("ppt/authors.xml", tree(authors));
    let package = ooxml_opc::write::with_override(&package, "ppt/authors.xml", crate::comments::CT_AUTHORS).unwrap();
    let package = with_relationship(&package, &presentation, crate::comments::REL_AUTHORS, "ppt/authors.xml")
        .unwrap()
        .0;
    let tidied = without_unused_authors(&package, &presentation, deck.slides()).unwrap();
    assert!(!tidied.package.has_part("ppt/authors.xml"));
    assert!(tidied.removed.contains("ppt/authors.xml"));
    let types = String::from_utf8(tidied.package.read("[Content_Types].xml").unwrap().unwrap().to_vec()).unwrap();
    assert!(!types.contains("authors"), "{types}");
}
