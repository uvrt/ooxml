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
use ooxml_base::supply::{Ahead, Asks, CellDescriptions, Piece};
use ooxml_base::Limits;
use ooxml_opc::{Package, StreamedPackage};
use ooxml_zip::{InMemory, Method, NewEntry, Writer};
use std::sync::Arc;

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
/// The hold the tests read with.
const HOLD: usize = 4096;

fn package(body: &str) -> Vec<u8> {
    package_with("", body)
}

/// [`package`], with `styles` among its styles.
fn package_with(styles: &str, body: &str) -> Vec<u8> {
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
        ("word/_rels/document.xml.rels", rels(format!(r#"<Relationship Id="rIdS" Type="{REL}styles" Target="styles.xml"/><Relationship Id="rIdP" Type="{REL}image" Target="media/image1.png"/>"#))),
        ("word/styles.xml", format!(r#"<w:styles {W}><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>{styles}</w:styles>"#)),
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

/// A table style whose rows are banded one by one: the first band bold, the second italic.
const BANDED: &str = r#"<w:style w:type="table" w:styleId="Ledger"><w:name w:val="Ledger"/><w:tblPr><w:tblStyleRowBandSize w:val="1"/></w:tblPr><w:tblStylePr w:type="band1Horz"><w:rPr><w:b/></w:rPr></w:tblStylePr><w:tblStylePr w:type="band2Horz"><w:rPr><w:i/></w:rPr></w:tblStylePr></w:style>"#;

/// [`table`] in the style [`BANDED`] (its header row, first column and horizontal bands).
fn banded(rows: usize) -> String {
    table(rows, |_| false, None).replacen(
        "<w:tblPr/>",
        r#"<w:tblPr><w:tblStyle w:val="Ledger"/><w:tblLook w:val="04A0"/></w:tblPr>"#,
        1,
    )
}

/// A stream of `bytes`, tables held up to [`HOLD`].
fn memos_reading(bytes: &[u8]) -> WordStream {
    let package = StreamedPackage::open(InMemory(bytes.to_vec()), &Limits::default()).unwrap();
    let mut reading = WordStream::open(package).unwrap();
    reading.table_hold = HOLD;
    reading
}

/// The stream's Markdown (tables held up to [`HOLD`]) and the formatting memos' entries
/// (runs, paragraphs) once it has read it.
fn memos(bytes: &[u8]) -> (String, (usize, usize)) {
    let reading = memos_reading(bytes);
    let mut sink = Vec::new();
    let pass = reading.write_markdown(&mut sink).unwrap();
    // a paragraph in each of every row's two cells (the header row's too; the delimiter
    // line not a row)
    let text = String::from_utf8(sink).unwrap();
    let lines = text.lines().filter(|l| l.starts_with("| ")).count();
    assert_eq!(pass.counters.paragraphs, 2 * (lines - 1), "{:?}", pass.counters);
    (text, reading.side.formatting().memo_len())
}

#[test]
fn a_banded_table_s_rows_share_the_formatting_memos() {
    // a cell's regions name its row's place in the table (`hBand:<n>`): keyed by it, the
    // memos took entries for every row, and a table of millions of rows held them all
    let small = package_with(BANDED, &banded(40));
    let large = package_with(BANDED, &banded(400));
    let (text, few) = memos(&small);
    let (long, many) = memos(&large);
    assert_eq!(few, many);
    assert!(many.0 <= 16 && many.1 <= 16, "{many:?}");
    // the bands still resolve: by band, whatever the row's place
    let formatting = memos_reading(&large);
    let xml = format!("<w:p {W}><w:r><w:t>x</w:t></w:r></w:p>");
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let paragraph = tree.root();
    let run = |row: i64| {
        let cell = crate::docx::formatting::Cell {
            style: "Ledger".into(),
            conditions: vec![crate::value::Text::from(format!("hBand:{row}"))].into(),
        };
        let found = formatting.side.formatting().run(paragraph, None, 'x', Some(&cell));
        (found.bold, found.italic)
    };
    assert_eq!(
        [run(0), run(1), run(2), run(1001)],
        [(true, false), (false, true), (true, false), (false, true)]
    );
    assert_eq!(text, whole(&small));
    assert_eq!(long, whole(&large));
}

/// A GFM table of `rows` rows, a picture in every tenth row's first cell, then a paragraph.
fn pictured(rows: usize) -> String {
    let cell = |inner: String| format!("<w:tc><w:tcPr/><w:p>{inner}</w:p></w:tc>");
    let picture = |id: usize| {
        format!(
            r#"<w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent cx="952500" cy="476250"/><wp:docPr id="{id}" name="Picture {id}" descr="shot"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:blipFill><a:blip r:embed="rIdP"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
        )
    };
    let mut out =
        String::from(r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="2000"/></w:tblGrid>"#);
    for k in 0..rows {
        let first = if k % 10 == 5 {
            picture(k)
        } else {
            format!("<w:r><w:t>row {k}</w:t></w:r>")
        };
        out.push_str(&format!(
            "<w:tr>{}{}</w:tr>",
            cell(first),
            cell(format!("<w:r><w:t>{k}</w:t></w:r>"))
        ));
    }
    out + "</w:tbl>" + &paragraph("After the table.")
}

/// The stream's Markdown of `bytes` (tables held up to [`HOLD`]) with each picture's
/// description after its table, answered in order one at a time or last first; the text
/// and the pictures' offsets.
fn noted(bytes: &[u8], last_first: bool) -> (String, Vec<Option<usize>>) {
    let package = StreamedPackage::open(InMemory(bytes.to_vec()), &Limits::default()).unwrap();
    let mut reading = WordStream::open(package).unwrap();
    reading.table_hold = HOLD;
    let asks = Asks {
        pictures: true,
        embedded: false,
    };
    let ahead = Ahead {
        requests: if last_first { 64 } else { 1 },
        held_bytes: 1 << 20,
    };
    let mut chunks = reading
        .described(100, asks, ahead)
        .unwrap()
        .with_cells(CellDescriptions::AfterTable);
    let answer = |ordinal: usize| format!("Shot {ordinal}:\n\n- first\n- second");
    let (mut text, mut open) = (String::new(), Vec::new());
    while let Some(piece) = chunks.next_piece() {
        match piece.unwrap() {
            Piece::Text(t) => text.push_str(&t),
            Piece::Request(r, _) => {
                open.push(r);
                if !last_first {
                    let r = open.remove(0);
                    chunks.supply(r.kind, r.ordinal, Some(&answer(r.ordinal))).unwrap();
                }
            }
            Piece::Wait(_) => {
                while let Some(r) = open.pop() {
                    chunks.supply(r.kind, r.ordinal, Some(&answer(r.ordinal))).unwrap();
                }
            }
        }
    }
    let offsets = chunks.pass().pictures.iter().map(|p| p.offset).collect();
    (text, offsets)
}

#[test]
fn a_table_read_in_windows_has_its_cells_notes_after_its_end() {
    let table = pictured(120);
    // read in several windows
    assert!(table.len() > 8 * HOLD, "{}", table.len());
    let bytes = package(&table);
    let (plain, held) = streamed(&bytes);
    assert!(held <= HOLD, "{held}");
    let (text, offsets) = noted(&bytes, false);
    assert_eq!(noted(&bytes, true), (text.clone(), offsets.clone()));
    // one table; its rows the plain reading's, each picture's cell pointing to its note
    assert_eq!(text.matches("| --- | --- |").count(), 1);
    assert_eq!(offsets.len(), 12);
    let notes: String = (1..=12)
        .map(|k| format!("\n[^picture-{k}]: Shot {k}:\n\n    - first\n    - second\n"))
        .collect();
    let end = text.find("\n\n[^picture-1]: ").unwrap() + 1;
    assert_eq!(&text[end..], format!("{notes}\nAfter the table.\n"));
    let mut rows = text[..end].to_owned();
    for k in 1..=12 {
        assert_eq!(rows.matches(&format!(")[^picture-{k}] |")).count(), 1, "{k}");
        rows = rows.replace(&format!("[^picture-{k}]"), "");
    }
    assert_eq!(format!("{rows}\nAfter the table.\n"), plain);
    // every offset on its marker
    for offset in offsets {
        let at: String = text.chars().skip(offset.unwrap()).take(6).collect();
        assert_eq!(at, "![shot");
    }
}
