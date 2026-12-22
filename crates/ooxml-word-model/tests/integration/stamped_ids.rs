//! The ids a document is given when it opens are those every release before gave it: a file
//! saved unstamped, or an id a host kept, still names the same block. A made-up document of
//! every case -- ids missing, repeated (across parts and spellings), not hex and out of
//! range; tables in tables; text boxes in both branches of an `mc:AlternateContent`;
//! drawings; a prefix of its own; a header, a footer, notes and comments -- stamped part by
//! part as release v2026.12.21 stamped it (pinned), and the walk that finds what lacks an id
//! against the block index.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::support::{raw_package, Parts, W};
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_word_model::ids::{sha256, used_long_hex, Lacking, PartIds, Places};
use ooxml_word_model::WordPackage;
use std::fmt::Write;
use std::sync::Arc;

const DRAWING: &str = r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape""#;

fn paragraph(attributes: &str, text: &str) -> String {
    format!("<w:p {attributes}><w:r><w:t>{text}</w:t></w:r></w:p>")
}

/// A text box in the Choice the readers read and again in the Fallback.
fn text_box() -> String {
    let inner = paragraph(r#"w14:paraId="0000001A""#, "in a box") + &paragraph("", "and again");
    format!(
        r#"<w:p><w:r><mc:AlternateContent {DRAWING}><mc:Choice Requires="wps"><w:drawing><wp:anchor><wp:docPr id="7"/><wps:txbx><w:txbxContent>{inner}</w:txbxContent></wps:txbx></wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict><w:txbxContent>{inner}</w:txbxContent></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>"#
    )
}

fn table(depth: usize) -> String {
    let nested = if depth > 0 { table(depth - 1) } else { String::new() };
    let own = r#"<w:tr w14:paraId="00000B01" w14:textId="00000B02"><w:tc><w:p/></w:tc></w:tr>"#;
    format!(
        r#"<w:tbl><w:tr><w:tc><w:p/>{nested}<w:p w14:paraId="NOTHEX"/></w:tc><w:tc><w:p/></w:tc></w:tr>{own}<w:tr w14:paraId="0"><w:tc>{nested}<w:p/></w:tc></w:tr></w:tbl>"#
    )
}

/// Made-up blocks, `n` plain ones among them.
fn blocks(n: usize) -> String {
    let mut out = String::new();
    out += &paragraph(r#"w14:paraId="1A" w14:textId="1B""#, "its own");
    out += &paragraph(r#"w14:paraId="0000001a" w14:textId="1C""#, "the same value");
    out += &paragraph(r#"w14:paraId="80000000" w14:textId="77777777""#, "out of range");
    out += &paragraph(r#"w14:paraId="FFFFFFFFF""#, "too long");
    out += &paragraph(r#"w14:textId="0000AAAA""#, "a text id alone");
    out += &paragraph(
        r#"xmlns:own="http://schemas.microsoft.com/office/word/2010/wordml" own:paraId="" "#,
        "a prefix of its own",
    );
    out += &table(2);
    out += &text_box();
    out += &format!(
        r#"<w:p><w:r><w:drawing><wp:inline {DRAWING} xmlns:wp14="http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing" wp14:anchorId="0BADF00D"><wp:docPr id="9"/></wp:inline></w:drawing></w:r></w:p>"#
    );
    out += "<w:sdt><w:sdtContent><w:p/><w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl></w:sdtContent></w:sdt>";
    for k in 0..n {
        out += &paragraph("", &format!("made up {k}"));
    }
    out
}

/// The document, its body of `n` plain blocks beside the others.
fn document(n: usize) -> Package {
    let story = |root: &str, content: &str| -> Arc<[u8]> {
        Arc::from(format!("<w:{root} {W}>{content}</w:{root}>").into_bytes())
    };
    let kind = |kind: &str, k: usize| {
        format!(
            r#"<Relationship Id="r{k}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{kind}.xml"/>"#
        )
    };
    let rels: String = ["header", "footer", "footnotes", "endnotes", "comments"]
        .iter()
        .zip(1..)
        .map(|(name, k)| kind(name, k))
        .collect();
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#
    );
    let note = |name: &str, content: &str| format!(r#"<w:{name} w:id="1">{content}</w:{name}>"#);
    raw_package(&Parts {
        body: blocks(n),
        ..Parts::default()
    })
    .with_bytes("word/_rels/document.xml.rels", Arc::from(rels.into_bytes()))
    .with_bytes("word/header.xml", story("hdr", &blocks(1)))
    .with_bytes("word/footer.xml", story("ftr", &(paragraph("", "foot") + &table(0))))
    .with_bytes("word/footnotes.xml", story("footnotes", &note("footnote", &blocks(0))))
    .with_bytes("word/endnotes.xml", story("endnotes", &note("endnote", "<w:p/>")))
    .with_bytes(
        "word/comments.xml",
        story(
            "comments",
            &note("comment", &(paragraph(r#"w14:paraId="1A""#, "c") + "<w:p/>")),
        ),
    )
}

/// Each story part's bytes as `package` reads it, digested.
fn digests(package: &WordPackage) -> Vec<(String, String)> {
    let mut parts = package.part_names();
    parts.retain(|name| name.starts_with("word/") && !name.contains("_rels"));
    parts.sort();
    let digest = |part: &str| {
        let bytes = package.read(part).unwrap().unwrap();
        sha256(&bytes).iter().take(8).fold(String::new(), |mut out, byte| {
            write!(out, "{byte:02x}").unwrap();
            out
        })
    };
    parts.into_iter().map(|part| (digest(&part), part)).collect()
}

/// What v2026.12.21 gave the parts of `document(2)` and `document(100)`.
const PINNED: [[&str; 6]; 2] = [
    [
        "65d00f5397198b28",
        "9d3567f0b78b1d0e",
        "bd6e6c756d5781eb",
        "8e03db25cdf488df",
        "1bd3ca69c7169b3e",
        "3dcedad2959baff0",
    ],
    [
        "65d00f5397198b28",
        "26195af1518c71c0",
        "bd6e6c756d5781eb",
        "8e03db25cdf488df",
        "1bd3ca69c7169b3e",
        "3dcedad2959baff0",
    ],
];

#[test]
fn every_part_is_stamped_as_the_releases_before_stamped_it() {
    let found = [2, 100].map(|n| {
        let (package, _) = WordPackage::open(document(n));
        assert_eq!(package.unwritten().len(), 6);
        // written, saved and opened again: the same ids, none given
        let saved = package.written().save().unwrap();
        let again = Package::open(Arc::from(saved), &Limits::default()).unwrap();
        let (again, _) = WordPackage::open(again);
        assert!(again.unwritten().is_empty());
        assert_eq!(digests(&again), digests(&package));
        digests(&package)
            .into_iter()
            .map(|(digest, _)| digest)
            .collect::<Vec<_>>()
    });
    assert_eq!(found, PINNED);
}

#[test]
fn a_part_opened_and_its_index_name_the_same_blocks_without_an_id() {
    let package = document(40);
    let places = |found: &Places| found.iter().map(<[u32]>::to_vec).collect::<Vec<_>>();
    for part in ["document", "header", "footer", "footnotes", "endnotes", "comments"] {
        let tree = package.tree(&format!("word/{part}.xml")).unwrap().unwrap();
        let walked = Lacking::of(tree.root());
        let indexed = PartIds::new(part, tree.root()).lacking();
        assert_eq!(places(&walked.paragraphs), places(&indexed.paragraphs), "{part}");
        assert_eq!(places(&walked.rows), places(&indexed.rows), "{part}");
        assert!(!walked.paragraphs.is_empty(), "{part}");
        assert_eq!(walked.rows.len(), walked.rows.iter().count(), "{part}");
    }
}

#[test]
fn a_part_stamped_still_tells_the_ids_they_hold() {
    let raw = document(3);
    let (package, _) = WordPackage::open(raw.clone());
    for part in ["document", "header", "comments"] {
        let part = format!("word/{part}.xml");
        let tree = raw.tree(&part).unwrap().unwrap();
        let expected = used_long_hex(&[&**tree.root()]);
        // read from what the open noted, an edited version's too
        for version in [&package, &package.succeeded(package.package().clone())] {
            let mut found = std::collections::HashSet::new();
            version.saved_ids(&part, &mut found).unwrap();
            assert_eq!(found, expected, "{part}");
            assert!(version.saves_id(&part, 0x1A), "{part}");
        }
        // a version with the part written holds those given too
        let written = package.succeeded(package.written());
        let mut found = std::collections::HashSet::new();
        written.saved_ids(&part, &mut found).unwrap();
        assert!(found.len() > expected.len(), "{part}");
    }
    let mut none = std::collections::HashSet::new();
    package.saved_ids("word/none.xml", &mut none).unwrap();
    assert!(none.is_empty() && !package.saves_id("word/none.xml", 1));
}
