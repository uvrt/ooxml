//! What another editor's version needs where this side took a part away ([`ooxml_opc::brought`]), on made-up packages:
//! a chart brought with its workbook and their types, and nothing at all where nobody took anything away.

use ooxml_opc::brought::{brought, typed};
use ooxml_opc::{Limits, Package};
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CHART: &str = "word/charts/chart1.xml";
const BOOK: &str = "word/embeddings/book1.xlsx";
const BODY_RELS: &str = "word/_rels/document.xml.rels";
const HEADER_RELS: &str = "word/_rels/header1.xml.rels";

fn with(package: &Package, part: &str, text: &str) -> Package {
    package.with_bytes(part, Arc::from(text.as_bytes()))
}

fn related(package: &Package, rels: &str, entries: &[(&str, &str)]) -> Package {
    let entry =
        |(id, target): &(&str, &str)| format!(r#"<Relationship Id="{id}" Type="{R}/chart" Target="{target}"/>"#);
    let entries: String = entries.iter().map(entry).collect();
    with(
        package,
        rels,
        &format!(r#"<Relationships xmlns="{RELS}">{entries}</Relationships>"#),
    )
}

/// A header that shows a chart with its workbook, beside a body that shows none.
fn base() -> Package {
    let mut zip = Writer::new();
    let entry = NewEntry {
        name: "[Content_Types].xml".into(),
        method: Method::Deflated,
        dos_time: 0,
        dos_date: 33,
        external_attr: 0,
        create_system: 0,
    };
    zip.add(&entry, b"<Types/>").unwrap();
    let mut package = Package::open(Arc::from(zip.finish(b"").unwrap()), &Limits::default()).unwrap();
    let types = [("word/header1.xml", "h"), (CHART, "chart"), (BOOK, "book")];
    let types: String = types
        .iter()
        .map(|(part, kind)| format!(r#"<Override PartName="/{part}" ContentType="made/{kind}"/>"#))
        .collect();
    for (part, text) in [
        (
            "[Content_Types].xml",
            format!(r#"<Types xmlns="{TYPES}">{types}</Types>"#),
        ),
        ("word/document.xml", "<d/>".to_owned()),
        ("word/header1.xml", format!(r#"<h xmlns:r="{R}"><c r:id="rId1"/></h>"#)),
        (CHART, "<c/>".to_owned()),
        (BOOK, "a workbook".to_owned()),
    ] {
        package = with(&package, part, &text);
    }
    package = related(&package, BODY_RELS, &[]);
    package = related(&package, HEADER_RELS, &[("rId1", "charts/chart1.xml")]);
    related(
        &package,
        "word/charts/_rels/chart1.xml.rels",
        &[("rId1", "../embeddings/book1.xlsx")],
    )
}

#[test]
fn a_chart_comes_back_with_its_workbook_and_their_types() {
    let base = base();
    let header = with(&base, "word/header1.xml", "<h/>");
    let ours = ooxml_opc::release::release(&header, "word/header1.xml", &["rId1".to_owned()])
        .unwrap()
        .package;
    assert!(!ours.has_part(CHART) && !ours.has_part(BOOK));
    let theirs = with(
        &base,
        "word/document.xml",
        &format!(r#"<d xmlns:r="{R}"><c r:id="rId7"/></d>"#),
    );
    let theirs = related(&theirs, BODY_RELS, &[("rId7", "charts/chart1.xml")]);
    let found = brought(&base, &ours, &theirs).unwrap();
    let parts: Vec<&str> = found.parts.iter().map(String::as_str).collect();
    assert_eq!(parts, ["word/charts/_rels/chart1.xml.rels", CHART, BOOK]);
    assert!(found.moved.is_empty() && found.links.is_empty());
    let landed = found
        .parts
        .iter()
        .fold(ours, |p, part| p.with_bytes(part, theirs.read(part).unwrap().unwrap()));
    let types = typed(&landed, &theirs, &found.parts).unwrap().unwrap();
    let landed = landed.with_tree("[Content_Types].xml", types).unwrap();
    let types = landed.content_types().unwrap();
    assert_eq!(
        (types.of(CHART), types.of(BOOK)),
        (Some("made/chart"), Some("made/book"))
    );
    assert!(
        typed(&landed, &theirs, &found.parts).unwrap().is_none(),
        "declared once"
    );
}

#[test]
fn nothing_is_brought_where_nobody_took_anything_away() {
    let base = base();
    let ours = related(&base, BODY_RELS, &[("rId1", "https://example.com/ours")]);
    let theirs = related(&base, BODY_RELS, &[("rId1", "https://example.com/theirs")]);
    let theirs = with(
        &theirs,
        "word/document.xml",
        &format!(r#"<d xmlns:r="{R}"><c r:id="rId1"/></d>"#),
    );
    let found = brought(&base, &ours, &theirs).unwrap();
    assert!(found.moved.is_empty() && found.parts.is_empty() && found.links.is_empty());
}

/// Ours gave the file under a name other bytes, by the entry both keep: the entry of theirs that shows the old one once
/// more takes it, ours moves.
#[test]
fn a_file_shown_again_by_an_entry_both_keep_moves_ours() {
    const FILE: &str = "word/media/image1.png";
    let shown = |n: usize| format!(r#"<d xmlns:r="{R}">{}</d>"#, r#"<c r:id="rId1"/>"#.repeat(n));
    let base = with(&with(&base(), FILE, "old"), "word/document.xml", &shown(1));
    let base = related(&base, BODY_RELS, &[("rId1", "media/image1.png")]);
    let ours = with(&base, FILE, "new");
    let theirs = with(&base, "word/document.xml", &shown(2));
    let found = brought(&base, &ours, &theirs).unwrap();
    assert_eq!(found.moved.get(FILE).map(String::as_str), Some("word/media/image2.png"));
    assert!(found.parts.contains(FILE) && found.links.contains_key(BODY_RELS));
    // the version merged, theirs come in once more: nothing left to do
    let merged = with(
        &with(&base, "word/media/image2.png", "new"),
        "word/document.xml",
        &shown(3),
    );
    let entries = [("rId1", "media/image1.png"), ("rId2", "media/image2.png")];
    let again = brought(&base, &related(&merged, BODY_RELS, &entries), &theirs).unwrap();
    assert!(again.moved.is_empty() && again.parts.is_empty() && again.links.is_empty());
}

/// An ordinary edit of a chart here, while theirs changed only the text of the part that shows it and their program wrote
/// its relationships anew (other ids, the part named from the root): one chart, and nothing moves.
#[test]
fn a_chart_edited_here_stays_one_where_theirs_changed_the_text() {
    let base = base();
    let ours = with(&with(&base, CHART, "<c edited='1'/>"), BOOK, "an edited workbook");
    let text = format!(r#"<h xmlns:r="{R}">Other words<c r:id="rId9"/></h>"#);
    let theirs = related(
        &with(&base, "word/header1.xml", &text),
        HEADER_RELS,
        &[("rId9", "/word/charts/chart1.xml")],
    );
    let found = brought(&base, &ours, &theirs).unwrap();
    assert!(
        found.moved.is_empty() && found.parts.is_empty() && found.links.is_empty(),
        "{found:?}"
    );
}

/// Two entries of one part to one file, the first used nowhere: theirs shows the file no more than the base did, so the
/// one edited here stays one.
#[test]
fn two_entries_to_one_file_count_as_one() {
    let twice = [("rId1", "charts/chart1.xml"), ("rId2", "charts/chart1.xml")];
    let text = |words: &str| format!(r#"<h xmlns:r="{R}">{words}<c r:id="rId2"/></h>"#);
    let base = related(&with(&base(), "word/header1.xml", &text("")), HEADER_RELS, &twice);
    let ours = with(&base, CHART, "<c edited='1'/>");
    let theirs = with(&base, "word/header1.xml", &text("Other words"));
    let found = brought(&base, &ours, &theirs).unwrap();
    assert!(
        found.moved.is_empty() && found.parts.is_empty() && found.links.is_empty(),
        "{found:?}"
    );
}
