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
        ("word/_rels/document.xml.rels", rels(format!(r#"<Relationship Id="rIdS" Type="{REL}styles" Target="styles.xml"/>"#))),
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
fn memos_reading(bytes: &[u8]) -> WordStream<InMemory<Vec<u8>>> {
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
    reading.write_markdown(&mut sink).unwrap();
    (String::from_utf8(sink).unwrap(), reading.side.formatting().memo_len())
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

/// The made-up document the memory test reads: a table of about `mb` MiB of XML (rows of
/// two cells, in a banded style; `merged`: every fifth pair of rows' first cells one
/// vertical merge, so it is written as HTML).
fn big_table(mb: usize, merged: bool) -> Vec<u8> {
    let rows = (mb << 20) / 150;
    let xml = table(rows, |k| k % 2 == 0, merged.then_some((5, 2))).replacen(
        "<w:tblPr/>",
        r#"<w:tblPr><w:tblStyle w:val="Ledger"/><w:tblLook w:val="04A0"/></w:tblPr>"#,
        1,
    );
    package_with(BANDED, &xml)
}

/// The peak resident memory of this process, in MiB, where /proc tells it (Linux).
fn peak_mib() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    let kib: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib / 1024.0)
}

/// Run by [`a_huge_table_s_memory_does_not_grow_with_it`] in a process of its own: reads
/// the document on its standard input as Markdown (the default hold), and prints its time
/// and peak memory.
#[test]
#[ignore = "a child of a_huge_table_s_memory_does_not_grow_with_it"]
fn huge_table_child() {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::io::stdin().read_to_end(&mut bytes).unwrap();
    let start = std::time::Instant::now();
    let package = StreamedPackage::open(InMemory(bytes), &Limits::default()).unwrap();
    let reading = WordStream::open(package).unwrap();
    let mut length = 0usize;
    for chunk in reading.markdown(1 << 16).unwrap() {
        length += chunk.unwrap().len();
    }
    println!("SECONDS {}", start.elapsed().as_secs_f64());
    println!("BYTES {length}");
    if let Some(peak) = peak_mib() {
        println!("PEAK_MIB {peak}");
    }
}

/// A table of 20 MiB of XML and one of 200 MiB, GFM and HTML, each read in a process of
/// its own: the peak resident memory grows by at most 16 MiB (where /proc tells it), and
/// the time is about linear. Released, as the nightly benchmark runs it:
///
/// ```text
/// cargo test --release -p ooxml-word-model --lib -- --ignored --nocapture --exact markdown::stream::tests::a_huge_table_s_memory_does_not_grow_with_it
/// ```
#[test]
#[ignore = "minutes, released: the nightly stream benchmark"]
fn a_huge_table_s_memory_does_not_grow_with_it() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let run = |bytes: Vec<u8>| -> (f64, Option<f64>) {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "markdown::stream::tests::huge_table_child",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&bytes).unwrap();
        drop(bytes);
        let out = child.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.success(), "{text}");
        let value = |key: &str| {
            text.lines()
                .find_map(|l| l.split_once(key).and_then(|(_, v)| v.trim().parse::<f64>().ok()))
        };
        println!("{}", text.trim());
        (value("SECONDS ").unwrap(), value("PEAK_MIB "))
    };
    for merged in [false, true] {
        let (small, large) = (run(big_table(20, merged)), run(big_table(200, merged)));
        println!("merged {merged}: 20 MiB {small:?}, 200 MiB {large:?}");
        if let (Some(a), Some(b)) = (small.1, large.1) {
            assert!(b - a <= 16.0, "merged {merged}: {a:.1} MiB -> {b:.1} MiB");
        }
        assert!(
            large.0 <= 13.0 * small.0.max(0.5),
            "merged {merged}: {small:?} -> {large:?}"
        );
    }
}
