//! Page reads on made-up documents: every page (text, next cursor, the length on the last)
//! is what paging the whole read gives, in every view, read in order, again, and cold from a
//! cursor; a range's pages too; and a first page reads no group past the page and a chunk.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use super::{from, PROJECTED, WHOLE};
use crate::address::Address;
use crate::docx::Docx;
use crate::markdown::{to_markdown, Stories};
use crate::view::View;
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_zip::{Method, NewEntry, Writer};
use std::fmt::Write as _;
use std::sync::Arc;

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";

const STYLES: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/></w:style><w:style w:type="paragraph" w:styleId="SourceCode"><w:name w:val="Source Code"/></w:style><w:style w:type="paragraph" w:styleId="ListBullet"><w:name w:val="List Bullet"/></w:style><w:style w:type="paragraph" w:styleId="Odd"><w:name w:val="Odd Style"/></w:style>"#;

const NUMBERING: &str = r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1.%2"/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="-"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="3"><w:abstractNumId w:val="0"/></w:num>"#;

fn package(body: &str, notes: usize) -> Vec<u8> {
    let entry = |name: &str| NewEntry {
        name: name.into(),
        method: Method::Deflated,
        dos_time: 0x6000,
        dos_date: 0x5a21,
        external_attr: 0,
        create_system: 0,
    };
    let rels = |inner: String| {
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{inner}</Relationships>"#
        )
    };
    let mut footnotes =
        String::from(r#"<w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>"#);
    for n in 1..=notes {
        let _ = write!(
            footnotes,
            r#"<w:footnote w:id="{n}"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> Made-up note {n}.</w:t></w:r></w:p></w:footnote>"#
        );
    }
    let files = [
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/></Types>"#.to_owned()),
        ("_rels/.rels", rels(format!(r#"<Relationship Id="rId1" Type="{REL}officeDocument" Target="word/document.xml"/>"#))),
        ("word/_rels/document.xml.rels", rels(format!(r#"<Relationship Id="rIdS" Type="{REL}styles" Target="styles.xml"/><Relationship Id="rIdN" Type="{REL}numbering" Target="numbering.xml"/><Relationship Id="rIdF" Type="{REL}footnotes" Target="footnotes.xml"/>"#))),
        ("word/styles.xml", format!("<w:styles {W}>{STYLES}</w:styles>")),
        ("word/numbering.xml", format!("<w:numbering {W}>{NUMBERING}</w:numbering>")),
        ("word/footnotes.xml", format!("<w:footnotes {W}>{footnotes}</w:footnotes>")),
        ("word/document.xml", format!("<w:document {W}><w:body>{body}<w:sectPr/></w:body></w:document>")),
    ];
    let mut writer = Writer::new();
    for (name, data) in files {
        writer.add(&entry(name), data.as_bytes()).unwrap();
    }
    writer.finish(b"").unwrap()
}

fn open(bytes: &[u8]) -> Docx {
    let package = Package::open(Arc::from(bytes.to_vec()), &Limits::default()).unwrap();
    Docx::open(
        &crate::WordPackage::open(package).0,
        Arc::new(ooxml_derive::Limit::new(usize::MAX)),
    )
    .unwrap()
}

/// A made-up document of `blocks` blocks of every kind a page read carries something over:
/// numbered headings and lists (two instances, two levels), bullets, lists by style, quotes,
/// code, empty paragraphs between lists, tables, controls, fields, notes, tracked changes
/// (a deleted mark joining paragraphs, one joining a paragraph into a table). Ids from
/// `10000000` on, in order.
#[allow(clippy::too_many_lines)]
fn document(blocks: usize) -> (String, usize) {
    let mut body = String::new();
    let mut id = 0x1000_0000_u32;
    let mut next = || {
        id += 1;
        format!("{id:08X}")
    };
    let mut notes = 0;
    let p = |id: String, ppr: &str, runs: &str| format!(r#"<w:p w14:paraId="{id}"><w:pPr>{ppr}</w:pPr>{runs}</w:p>"#);
    let t = |text: &str| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#);
    let numbered =
        |num: u32, level: u32| format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr>"#);
    for k in 0..blocks {
        let words = format!("Block {k} of made-up text, kappa lambda mu");
        match k % 23 {
            0 => body.push_str(&p(
                next(),
                &format!(r#"<w:pStyle w:val="Heading1"/>{}"#, numbered(3, 0)),
                &t(&words),
            )),
            1..=3 => body.push_str(&p(next(), &numbered(1, (k % 2) as u32), &t(&words))),
            4 => body.push_str(&p(next(), "", "")),
            5 | 6 => body.push_str(&p(next(), &numbered(2, 0), &t(&words))),
            7 => {
                notes += 1;
                let runs = format!(
                    r#"{}<w:r><w:footnoteReference w:id="{notes}"/></w:r>{}"#,
                    t(&words),
                    t(" and after.")
                );
                body.push_str(&p(next(), "", &runs));
            }
            8 | 9 => body.push_str(&p(next(), r#"<w:pStyle w:val="Quote"/>"#, &t(&words))),
            10..=12 => body.push_str(&p(
                next(),
                r#"<w:pStyle w:val="SourceCode"/>"#,
                &t(&format!("let x{k} = {k};")),
            )),
            13 => body.push_str(&p(next(), r#"<w:pStyle w:val="ListBullet"/>"#, &t(&words))),
            14 => {
                let row = |a: String, b: String| {
                    format!(
                        r#"<w:tr><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr>"#,
                        p(a, "", &t("cell a")),
                        p(b, "", &t(&format!("cell {k}")))
                    )
                };
                let rows = [row(next(), next()), row(next(), next())].concat();
                body.push_str(&format!(
                    r#"<w:tbl><w:tblGrid><w:gridCol/><w:gridCol/></w:tblGrid>{rows}</w:tbl>"#
                ));
            }
            15 => {
                let inner = [
                    p(next(), "", &t(&words)),
                    p(next(), &numbered(1, 0), &t("in a control")),
                ]
                .concat();
                body.push_str(&format!(
                    r#"<w:sdt><w:sdtPr><w:id w:val="{k}"/><w:tag w:val="made-up"/></w:sdtPr><w:sdtContent>{inner}</w:sdtContent></w:sdt>"#
                ));
            }
            16 => body.push_str(&p(
                next(),
                "",
                &format!(
                    r#"{}<w:fldSimple w:instr=" PAGE "><w:r><w:t>7</w:t></w:r></w:fldSimple>"#,
                    t("Page ")
                ),
            )),
            17 => {
                // a deleted paragraph mark: the paragraph joins the next in the final view
                let mark = r#"<w:rPr><w:del w:id="9" w:author="A" w:date="2026-01-01T00:00:00Z"/></w:rPr>"#;
                body.push_str(&p(next(), mark, &t("joined start")));
                body.push_str(&p(
                    next(),
                    "",
                    &format!(
                        r#"<w:ins w:id="10" w:author="A" w:date="2026-01-01T00:00:00Z">{}</w:ins><w:del w:id="11" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:delText>gone</w:delText></w:r></w:del>"#,
                        t(" inserted")
                    ),
                ));
            }
            18 => {
                // a deleted mark before a table: joined into its first cell
                let mark = r#"<w:rPr><w:del w:id="12" w:author="A" w:date="2026-01-01T00:00:00Z"/></w:rPr>"#;
                body.push_str(&p(next(), mark, &t("into the table")));
                let cell = p(next(), "", &t("first cell"));
                body.push_str(&format!(
                    r#"<w:tbl><w:tblGrid><w:gridCol/></w:tblGrid><w:tr><w:tc>{cell}</w:tc></w:tr></w:tbl>"#
                ));
            }
            19 => body.push_str(&p(next(), &numbered(1, 1), &t(&words))),
            20 => body.push_str(&p(next(), r#"<w:pStyle w:val="Odd"/>"#, &t(&words))),
            _ => body.push_str(&p(next(), "", &t(&words))),
        }
    }
    (body, notes)
}

/// Every page of the whole read paged as word_read paged it: (text, next cursor, length on
/// the last page).
fn pages_of(markdown: &str, limit: usize) -> Vec<(String, Option<usize>, Option<usize>)> {
    let chars: Vec<char> = markdown.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    loop {
        let end = start + limit;
        if end >= chars.len() {
            out.push((chars[start..].iter().collect(), None, Some(chars.len())));
            return out;
        }
        let from = start + limit / 2;
        let end = chars[from..end]
            .iter()
            .rposition(|c| *c == '\n')
            .map_or(end, |k| from + k + 1);
        out.push((chars[start..end].iter().collect(), Some(end), None));
        start = end;
    }
}

/// The page from `start` as word_read cuts it from a page read.
fn page(
    docx: &Docx,
    range: Option<&Address>,
    view: View,
    start: usize,
    limit: usize,
) -> (String, Option<usize>, Option<usize>) {
    let piece = from(docx, range, view, Stories::Body, start, limit + 1)
        .unwrap()
        .unwrap();
    let rest: Vec<char> = piece.text.chars().collect();
    if piece.ends && limit >= rest.len() {
        let total = start + rest.len();
        return (rest.into_iter().collect(), None, Some(total));
    }
    let end = limit.min(rest.len());
    let cut = rest[limit / 2..end]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(end, |k| limit / 2 + k + 1);
    (rest[..cut].iter().collect(), Some(start + cut), None)
}

/// Every page of `range` in `view`, read in order on `docx`, again in order, and cold (each
/// from a version that read nothing), equals paging the whole read of `fresh`.
fn same_pages(bytes: &[u8], range: Option<&str>, view: View, limit: usize) {
    let range = range.map(Address::from);
    let docx = open(bytes);
    let whole = to_markdown(&open(bytes), range.as_ref(), view, Stories::Body).unwrap();
    let expected = pages_of(&whole, limit);
    for round in 0..2 {
        let mut start = 0;
        for (k, want) in expected.iter().enumerate() {
            let got = page(&docx, range.as_ref(), view, start, limit);
            assert_eq!(&got, want, "page {k} of {range:?} in {view:?}, round {round}");
            start = want.1.unwrap_or(start);
        }
    }
    for (k, want) in expected.iter().enumerate().rev().step_by(5) {
        let begin = if k == 0 { 0 } else { expected[k - 1].1.unwrap() };
        let cold = open(bytes);
        assert_eq!(&page(&cold, range.as_ref(), view, begin, limit), want, "cold page {k}");
    }
    let total = whole.chars().count();
    assert_eq!(
        from(&docx, range.as_ref(), view, Stories::Body, total + 1, limit + 1).unwrap(),
        None
    );
}

#[test]
fn every_page_is_the_whole_reads_in_every_view() {
    let (body, notes) = document(300);
    let bytes = package(&body, notes);
    WHOLE.with(|c| c.set(0));
    for view in [View::Final, View::Markup, View::Original] {
        for limit in [2_000, 611] {
            same_pages(&bytes, None, view, limit);
        }
    }
    assert_eq!(WHOLE.with(std::cell::Cell::get), 0, "the body is read a page at a time");
}

#[test]
fn a_ranges_pages_are_the_whole_reads() {
    let (body, notes) = document(200);
    let bytes = package(&body, notes);
    // a span from a paragraph, to the end, to a table's cell paragraph, a heading's range,
    // the body by name
    for range in [
        "p:10000010..p:100000A0",
        "p:10000033..",
        "p:10000003..p:1000001A",
        "h:p:10000001",
        "body",
    ] {
        WHOLE.with(|c| c.set(0));
        for view in [View::Final, View::Markup] {
            same_pages(&bytes, Some(range), view, 900);
        }
        assert_eq!(WHOLE.with(std::cell::Cell::get), 0, "{range} is read a page at a time");
    }
}

#[test]
fn the_whole_read_answers_what_has_no_window() {
    let (body, notes) = document(60);
    let docx = open(&package(&body, notes));
    WHOLE.with(|c| c.set(0));
    let all = from(&docx, None, View::Final, Stories::All, 0, 100).unwrap().unwrap();
    let whole = to_markdown(&docx, None, View::Final, Stories::All).unwrap();
    assert_eq!(all.text, whole.chars().take(100).collect::<String>());
    let missing = from(
        &docx,
        Some(&Address::from("p:0BADF00D")),
        View::Final,
        Stories::Body,
        0,
        100,
    );
    assert!(missing.is_err());
    assert_eq!(WHOLE.with(std::cell::Cell::get), 2);
}

#[test]
fn a_first_page_reads_no_group_past_the_page_and_a_chunk() {
    let (body, notes) = document(5_000);
    let docx = open(&package(&body, notes));
    PROJECTED.with(|c| c.set(0));
    WHOLE.with(|c| c.set(0));
    let limit = 22_500;
    let first = page(&docx, None, View::Final, 0, limit);
    let projected = PROJECTED.with(std::cell::Cell::get);
    assert!(first.1.is_some());
    // the group of the last block the page names
    let at = first.0.rfind("p:1").unwrap();
    let id = &first.0[at..at + 10];
    let mut reader = crate::markdown::read::Reader::new(&docx, View::Final);
    let span = Address::from(format!("{id}..{id}").as_str());
    let last = crate::markdown::select::window(&mut reader, Some(&span)).unwrap().first;
    // a run of list, quote or code paragraphs at a chunk's end waits for the next: a few
    // more in this document
    assert!(
        projected <= last + 1 + super::CHUNK + 8,
        "{projected} groups read for a page ending in group {last}"
    );
    assert!(projected < 5_000 / 4);
    assert_eq!(WHOLE.with(std::cell::Cell::get), 0);
    // the next page goes on from where the first stopped: about a page's groups more
    PROJECTED.with(|c| c.set(0));
    let _ = page(&docx, None, View::Final, first.1.unwrap(), limit);
    assert!(PROJECTED.with(std::cell::Cell::get) <= last + 1 + 2 * super::CHUNK + 8);
}

#[test]
fn a_floating_table_nested_in_a_cell_reads_as_one_in_the_flow() {
    let read = |position: &str| {
        let p = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
        let table = |tblpr: &str, inside: &str| {
            format!(
                r#"<w:tbl><w:tblPr>{tblpr}</w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>{inside}</w:tc></w:tr></w:tbl>"#
            )
        };
        let cell = format!("{}{}{}", p("Before"), table(position, &p("Nested")), p("After"));
        let docx = open(&package(&format!("{}{}", table("", &cell), p("Last")), 0));
        to_markdown(&docx, None, View::Final, Stories::Body).unwrap()
    };
    let floating = read(r#"<w:tblpPr w:vertAnchor="text" w:tblpX="100" w:tblpY="-900"/>"#);
    assert!(floating.contains("Nested"), "{floating}");
    assert_eq!(floating, read(""));
}
