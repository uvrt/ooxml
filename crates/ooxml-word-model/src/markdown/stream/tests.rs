//! Tables read in row windows, with a hold of a few KiB so a whole reading of each made-up
//! table stays quick: the windows' rows join as one table where the whole reading writes one,
//! a merge is never cut, and a column whose alignment changes in a later window is the known
//! difference (the same rows, in two tables).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use super::WordStream;
use crate::docx::Docx;
use crate::markdown::read::project;
use crate::markdown::render::render;
use crate::markdown::Stories;
use crate::view::View;
use ooxml_base::Limits;
use ooxml_opc::{Package, StreamedPackage};
use ooxml_zip::{InMemory, Method, NewEntry, Writer};
use std::sync::Arc;

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
/// The hold the tests read with.
const HOLD: usize = 4096;

fn package(body: &str) -> Vec<u8> {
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
    let files = [
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_owned()),
        ("_rels/.rels", rels(format!(r#"<Relationship Id="rId1" Type="{REL}officeDocument" Target="word/document.xml"/>"#))),
        ("word/_rels/document.xml.rels", rels(format!(r#"<Relationship Id="rIdS" Type="{REL}styles" Target="styles.xml"/>"#))),
        ("word/styles.xml", format!(r#"<w:styles {W}><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style></w:styles>"#)),
        ("word/document.xml", format!(r#"<w:document {W}><w:body>{body}</w:body></w:document>"#)),
    ];
    let mut writer = Writer::new();
    for (name, data) in files {
        writer.add(&entry(name), data.as_bytes()).unwrap();
    }
    writer.finish(b"").unwrap()
}

/// The stream's Markdown (tables held up to [`HOLD`]) and the most of a table it held.
fn streamed(bytes: &[u8]) -> (String, usize) {
    let package = StreamedPackage::open(InMemory(bytes.to_vec()), &Limits::default()).unwrap();
    let mut reading = WordStream::open(package).unwrap();
    reading.table_hold = HOLD;
    let mut sink = Vec::new();
    let pass = reading.write_markdown(&mut sink).unwrap();
    (String::from_utf8(sink).unwrap(), pass.counters.table_held)
}

fn whole(bytes: &[u8]) -> String {
    let package = Package::open(Arc::from(bytes.to_vec()), &Limits::default()).unwrap();
    let docx = Docx::open(
        &crate::WordPackage::open(package).0,
        Arc::new(ooxml_derive::Limit::new(usize::MAX)),
    )
    .unwrap();
    render(&project(&docx, None, View::Final, Stories::All, false).unwrap())
}

/// A table of `rows` rows of two cells after a header row: the second right-aligned where
/// `right` says so; every `merged`-th pair of rows' first cells one vertical merge (the
/// second's first cell continuing it, `merged` rows long where `run` is set).
fn table(rows: usize, right: impl Fn(usize) -> bool, merged: Option<(usize, usize)>) -> String {
    let cell = |tcpr: &str, inner: String| format!("<w:tc><w:tcPr>{tcpr}</w:tcPr><w:p>{inner}</w:p></w:tc>");
    let run = |text: &str| format!("<w:r><w:t>{text}</w:t></w:r>");
    let mut out = format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr>{}{}</w:tr>"#,
        cell("", run("Item")),
        cell("", run("Amount"))
    );
    for k in 0..rows {
        let merge = match merged {
            Some((every, _)) if k % every == 0 => Some(true),
            Some((every, long)) if k % every < long => Some(false),
            _ => None,
        };
        let first = match merge {
            Some(true) => cell(r#"<w:vMerge w:val="restart"/>"#, run(&format!("row {k}"))),
            Some(false) => cell("<w:vMerge/>", String::new()),
            None => cell("", run(&format!("row {k}"))),
        };
        let jc = if right(k) {
            r#"<w:pPr><w:jc w:val="right"/></w:pPr>"#
        } else {
            ""
        };
        out.push_str(&format!(
            "<w:tr>{first}{}</w:tr>",
            cell("", format!("{jc}{}", run(&(k * 7).to_string())))
        ));
    }
    out.push_str("</w:tbl>");
    out
}

fn paragraph(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

#[test]
fn a_gfm_table_past_its_hold_reads_as_one_table() {
    let bytes = package(&[paragraph("Ledger"), table(120, |_| true, None), paragraph("End")].concat());
    let (text, held) = streamed(&bytes);
    assert_eq!(text, whole(&bytes));
    assert_eq!(text.matches("| --- | ---: |").count(), 1);
    assert!(held > HOLD / 2 && held <= HOLD, "{held}");
}

#[test]
fn an_html_table_past_its_hold_is_cut_between_its_merges() {
    let bytes = package(&table(120, |_| false, Some((3, 3))));
    let (text, held) = streamed(&bytes);
    assert_eq!(text, whole(&bytes));
    assert_eq!(text.matches("<table>").count(), 1);
    assert!(held <= HOLD, "{held}");
}

#[test]
fn a_merge_longer_than_the_hold_is_held_whole() {
    let bytes = package(&table(80, |_| false, Some((80, 80))));
    let (text, held) = streamed(&bytes);
    assert_eq!(text, whole(&bytes));
    assert!(held > HOLD, "{held}");
}

#[test]
fn a_column_whose_alignment_changes_past_the_hold_is_the_known_difference() {
    // right-aligned in the first window, mixed after: a whole reading aligns the column
    // nowhere; the stream ends the table and goes on with the later rows in another
    let bytes = package(&table(120, |k| k < 40 || k % 2 == 0, None));
    let (text, _) = streamed(&bytes);
    let theirs = whole(&bytes);
    assert_ne!(text, theirs);
    assert_eq!(theirs.matches("| --- | --- |").count(), 1);
    assert_eq!(text.matches("| --- | ---: |").count(), 1);
    assert_eq!(text.matches("| --- | --- |").count(), 1);
    let rows = |m: &str| -> Vec<String> {
        m.lines()
            .filter(|l| l.starts_with("| row"))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(rows(&text), rows(&theirs));
    assert_eq!(rows(&text).len(), 120);
}
