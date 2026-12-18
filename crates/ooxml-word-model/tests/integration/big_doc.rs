//! A made-up big Word document for the streamed reading (`markdown::stream`): sections of
//! headings, paragraphs citing notes, tracked insertions and deletions, a paragraph whose
//! deleted mark joins the next, long nested lists, code blocks, quotes and small tables, a
//! picture every tenth section, the first sections' text under comments; where asked, one
//! huge table (vertical merges, tracked row deletions) halfway; headers, footers, footnotes, endnotes
//! and comments of a fixed number. Its main part grows to the size asked for; the other
//! parts do not. Made-up text only, the same every run. Read alike by the differential
//! harness (`stream_diff`) here, and at 20 and 200 MB by the nightly memory benchmark
//! (`stream_bench`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::stream_diff::{agrees, stream};
use super::stream_doc::{item, note, p, picture, reference, run, story, tbl, tc, Doc, Lcg, NUMBERING};

/// The footnotes, endnotes, comments and media parts every generated document has.
pub(super) const FOOTNOTES: u32 = 20;
pub(super) const ENDNOTES: u32 = 5;
pub(super) const COMMENTS: usize = 30;
const MEDIA: usize = 3;

/// The share of the main part the huge table takes, in percent.
const HUGE_TABLE_PERCENT: usize = 15;

const WORDS: [&str; 16] = [
    "orchard", "lantern", "copper", "meadow", "signal", "harbor", "ledger", "quarry", "willow", "beacon", "thistle",
    "granite", "ferry", "cobalt", "saffron", "tundra",
];

const AUTHOR: &str = r#"w:author="Made-up Reviewer" w:date="2026-01-02T00:00:00Z""#;

fn words(rng: &mut Lcg, n: usize) -> String {
    (0..n)
        .map(|_| WORDS[rng.next(WORDS.len() as u64) as usize])
        .collect::<Vec<_>>()
        .join(" ")
}

/// A PNG's signature and header chunk, `width` by `height` pixels (nothing to decode: a
/// reading takes a picture's size from its header).
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend([8, 2, 0, 0, 0, 0, 0, 0, 0]);
    bytes
}

/// One section of the body (a few KiB of XML), the `k`-th.
fn section(body: &mut String, rng: &mut Lcg, k: usize) {
    let style = |id: &str, text: &str| p(&format!(r#"<w:pStyle w:val="{id}"/>"#), text);
    body.push_str(&style("Heading1", &format!("Section {k}: {}", words(rng, 3))));
    let footnote = reference("footnote", (k as u32 % FOOTNOTES) + 1);
    let endnote = if k.is_multiple_of(5) {
        reference("endnote", (k as u32 / 5 % ENDNOTES) + 1)
    } else {
        String::new()
    };
    body.push_str(&format!("<w:p>{}{footnote}{endnote}</w:p>", run(&words(rng, 40))));
    body.push_str(&format!(
        r#"<w:p>{}<w:ins w:id="{}" {AUTHOR}>{}</w:ins><w:del w:id="{}" {AUTHOR}><w:r><w:delText>{}</w:delText></w:r></w:del>{}</w:p>"#,
        run("Kept "),
        2 * k + 1,
        run(&format!("inserted {} ", words(rng, 4))),
        2 * k + 2,
        words(rng, 3),
        run("end.")
    ));
    // a paragraph whose deleted mark joins it to the next
    body.push_str(&format!(
        r#"<w:p><w:pPr><w:rPr><w:del w:id="{}" {AUTHOR}/></w:rPr></w:pPr>{}</w:p>"#,
        1_000_000 + k,
        run(&format!("{} ", words(rng, 6)))
    ));
    body.push_str(&p("", &words(rng, 20)));
    if k < COMMENTS {
        body.push_str(&format!(
            r#"<w:p>{}<w:commentRangeStart w:id="{k}"/>{}<w:commentRangeEnd w:id="{k}"/><w:r><w:commentReference w:id="{k}"/></w:r></w:p>"#,
            run("Noted: "),
            run(&words(rng, 5))
        ));
    }
    // a list: long every tenth section
    let items = if k.is_multiple_of(10) { 120 } else { 12 };
    let num = 1 + (k % 2) as u32;
    for i in 0..items {
        body.push_str(&item(num, rng.next(3) as u32, &format!("{i}: {}", words(rng, 6))));
    }
    for (i, word) in WORDS.iter().take(6).enumerate() {
        body.push_str(&style("Code", &format!("let {}_{k}_{i} = `{}`;", word, words(rng, 4))));
    }
    // a picture every tenth section (each picture met is a record the reading keeps)
    if k.is_multiple_of(10) {
        body.push_str(&format!(
            "<w:p>{}{}</w:p>",
            run("Figure: "),
            picture(1000 + k as u32, &format!("rIdM{}", k / 10 % MEDIA), &words(rng, 2))
        ));
    }
    body.push_str(&style("Quote", &words(rng, 15)));
    let rows: Vec<String> = (0..3)
        .map(|_| {
            let cells: String = (0..3).map(|_| tc("", &run(&words(rng, 2)))).collect();
            format!("<w:tr>{cells}</w:tr>")
        })
        .collect();
    body.push_str(&tbl("", 3, &rows));
}

/// The huge table, of about `bytes` bytes of XML: a header row, then rows of three cells, the
/// first cells of each run of three rows one vertical merge, every 28th row (between merges)
/// a tracked deletion.
fn huge_table(bytes: usize, rng: &mut Lcg) -> String {
    let header: String = ["Account", "Entry", "Amount"].map(|h| tc("", &run(h))).concat();
    let mut rows = vec![format!("<w:tr>{header}</w:tr>")];
    let (mut size, mut k) = (0, 0usize);
    while size < bytes {
        let first = match k % 4 {
            0 => tc(r#"<w:vMerge w:val="restart"/>"#, &run(&format!("account {k}"))),
            1 | 2 => tc("<w:vMerge/>", ""),
            _ => tc("", &run(&format!("loose {k}"))),
        };
        let deleted = if k % 28 == 3 {
            format!(r#"<w:trPr><w:del w:id="{}" {AUTHOR}/></w:trPr>"#, 2_000_000 + k)
        } else {
            String::new()
        };
        let row = format!(
            "<w:tr>{deleted}{first}{}{}</w:tr>",
            tc("", &run(&words(rng, 3))),
            tc("", &run(&(k * 13 % 9973).to_string()))
        );
        size += row.len();
        rows.push(row);
        k += 1;
    }
    tbl("", 3, &rows)
}

/// A made-up document whose main part holds about `bytes` bytes of XML; the huge table
/// halfway when `with_huge_table`.
pub(super) fn big_doc(bytes: usize, with_huge_table: bool) -> Doc {
    let mut rng = Lcg(7);
    let mut body = String::with_capacity(bytes + (1 << 16));
    let mut huge = with_huge_table.then_some(bytes * HUGE_TABLE_PERCENT / 100);
    let mut k = 0;
    while body.len() < bytes {
        section(&mut body, &mut rng, k);
        if body.len() >= bytes / 2 {
            if let Some(size) = huge.take() {
                body.push_str(&huge_table(size, &mut rng));
            }
        }
        k += 1;
    }
    body.push_str(r#"<w:sectPr><w:headerReference w:type="default" r:id="rIdH1"/><w:headerReference w:type="first" r:id="rIdH2"/><w:footerReference w:type="default" r:id="rIdF1"/><w:titlePg/></w:sectPr>"#);
    let footnotes: String = std::iter::once(
        r#"<w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>"#.to_owned(),
    )
    .chain((1..=FOOTNOTES).map(|n| note("footnote", n, &format!("Made-up source {n}."))))
    .collect();
    let endnotes: String = (1..=ENDNOTES)
        .map(|n| note("endnote", n, &format!("Made-up remark {n}.")))
        .collect();
    let comments: String = (0..COMMENTS)
        .map(|n| {
            format!(
                r#"<w:comment w:id="{n}" w:author="Reviewer {}"><w:p>{}</w:p></w:comment>"#,
                n % 3,
                run(&format!("Check this, point {n}."))
            )
        })
        .collect();
    let mut files: Vec<(&'static str, Vec<u8>)> = vec![
        (
            "word/header1.xml",
            story("hdr", &format!("<w:p>{}</w:p>", run("Made-up Ltd, annual report"))),
        ),
        (
            "word/header2.xml",
            story("hdr", &format!("<w:p>{}</w:p>", run("Cover"))),
        ),
        (
            "word/footer1.xml",
            story("ftr", &format!("<w:p>{}</w:p>", run("Confidential, made up"))),
        ),
        ("word/footnotes.xml", story("footnotes", &footnotes)),
        ("word/endnotes.xml", story("endnotes", &endnotes)),
        ("word/comments.xml", story("comments", &comments)),
    ];
    let media: [&'static str; MEDIA] = [
        "word/media/image1.png",
        "word/media/image2.png",
        "word/media/image3.png",
    ];
    for (n, name) in media.iter().enumerate() {
        files.push((name, png(64 * (n as u32 + 1), 48)));
    }
    let mut rels = vec![
        ("rIdH1", "header", "header1.xml", false),
        ("rIdH2", "header", "header2.xml", false),
        ("rIdF1", "footer", "footer1.xml", false),
        ("rIdFN", "footnotes", "footnotes.xml", false),
        ("rIdEN", "endnotes", "endnotes.xml", false),
        ("rIdC", "comments", "comments.xml", false),
    ];
    let media_rels: [(&'static str, &'static str); MEDIA] = [
        ("rIdM0", "media/image1.png"),
        ("rIdM1", "media/image2.png"),
        ("rIdM2", "media/image3.png"),
    ];
    rels.extend(media_rels.map(|(id, target)| (id, "image", target, false)));
    Doc {
        numbering: Some(NUMBERING.into()),
        rels,
        files,
        ..Doc::body(body)
    }
}

#[test]
fn a_generated_document_reads_alike() {
    // a debug build reads 256 KiB (a whole reading is slow there), a release build 2 MiB
    let size = if cfg!(debug_assertions) { 256 << 10 } else { 2 << 20 };
    let doc = big_doc(size, true);
    let (text, pass) = agrees(&doc);
    let sections = text.matches("\n# Section ").count() + usize::from(text.starts_with("# Section "));
    assert!(sections > 10, "{sections}");
    assert_eq!(pass.pictures.len(), sections.div_ceil(10));
    assert!(
        text.contains("<table>") && text.contains("rowspan=\"3\""),
        "the huge table"
    );
    assert!(
        text.contains("Header (first page, section 1)\n\nCover"),
        "{}",
        &text[text.len() - 4000..]
    );
    assert!(text.contains(&format!("[^{}]: ", FOOTNOTES + ENDNOTES)));
    assert!(pass.counters.paragraphs > sections * 20, "{:?}", pass.counters);
    // the comments listed when asked for: each with its anchor
    let reading = stream(&doc.bytes()).unwrap().with_comments(true);
    let mut sink = Vec::new();
    reading.write_markdown(&mut sink).unwrap();
    let listed = String::from_utf8(sink).unwrap();
    assert_eq!(listed.matches("\n> Comment (Reviewer ").count(), COMMENTS);
    // the first sections anchor one each; the comments of sections a small document lacks
    // are listed without an anchor
    assert_eq!(listed.matches("\\\n> On: \"").count(), COMMENTS.min(sections));
    assert!(listed.starts_with(&text));
}
