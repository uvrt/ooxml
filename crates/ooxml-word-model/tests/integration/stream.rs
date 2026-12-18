//! A document read as Markdown where the package lies (`markdown::stream`), against the
//! whole reading's plain Markdown of every story in the final view (compared by
//! `stream_diff`, its known differences normalised), on made-up documents; and its memory,
//! by its counters, on made-up documents of 2 and 20 MB.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::stream_diff::{agrees, stream, streamed, whole};
use super::stream_doc::{
    embedded_object, headers_and_notes, item, long_code, p, picture, pictures, run, story, tbl, tc, Doc, Lcg,
    NUMBERING, REL,
};
use ooxml_word_model::markdown::stream::{Pass, WordStreamError};

#[test]
fn paragraphs_headings_and_marks_read_as_the_whole_reading_reads_them() {
    let body = [
        p(r#"<w:pStyle w:val="Heading1"/>"#, "Title *with* stars"),
        p("", "A plain paragraph with _underscores_, [brackets] and #hash."),
        p(r#"<w:outlineLvl w:val="2"/>"#, "Outline level three"),
        p(r#"<w:pStyle w:val="Heading2"/><w:outlineLvl w:val="9"/>"#, "Not a heading"),
        r#"<w:p><w:r><w:t xml:space="preserve">Mixed </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>bold</w:t></w:r><w:r><w:t xml:space="preserve"> and </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>italic</w:t></w:r><w:r><w:br/><w:t>after a break</w:t></w:r></w:p>"#.into(),
        p("", ""),
        "<!-- a comment between blocks -->\n  ".into(),
        p("", "1. Not a list"),
        r#"<w:sectPr/>"#.into(),
    ]
    .concat();
    let (text, _) = agrees(&Doc::body(body));
    assert!(text.starts_with("# Title \\*with\\* stars\n"), "{text}");
    assert!(text.contains("\n## Not a heading\n"), "{text}");
    assert!(text.contains("**bold**"), "{text}");
}

#[test]
fn nested_lists_restarts_and_list_styles_read_alike() {
    let body = [
        item(1, 0, "one"),
        item(1, 1, "one a"),
        item(1, 2, "deep bullet"),
        item(1, 1, "one b"),
        item(1, 0, "two"),
        p("", "between"),
        item(3, 0, "from five"),
        item(2, 0, "a bullet after numbers"),
        item(2, 0, "another"),
        p(r#"<w:pStyle w:val="ListBullet"/>"#, "by style"),
        p(r#"<w:pStyle w:val="Numbered"/>"#, "numbered by its style"),
        item(1, 3, "starts deep"),
        item(1, 0, "back out"),
        r#"<w:sdt><w:sdtPr><w:tag w:val="t"/></w:sdtPr><w:sdtContent>"#.into(),
        item(1, 0, "in a control"),
        "</w:sdtContent></w:sdt>".into(),
        item(1, 0, "after the control"),
    ]
    .concat();
    let doc = Doc {
        numbering: Some(NUMBERING.into()),
        ..Doc::body(body)
    };
    let (text, _) = agrees(&doc);
    assert!(
        text.contains("5. from five") && text.contains("8) in a control"),
        "{text}"
    );
}

#[test]
fn generated_runs_of_lists_quotes_and_code_read_alike() {
    for seed in 1..=12 {
        let mut rng = Lcg(seed);
        let mut body = String::new();
        for k in 0..160 {
            let text = format!("item {k}");
            body.push_str(&match rng.next(10) {
                0..=4 => item(1 + rng.next(3) as u32, rng.next(4) as u32, &text),
                5 => p(r#"<w:pStyle w:val="ListBullet"/>"#, &text),
                6 => p(r#"<w:pStyle w:val="Quote"/>"#, &format!("{text}\n> quoted")),
                7 => p(r#"<w:pStyle w:val="Code"/>"#, "let `x` = ``y``;"),
                8 => p("", if rng.next(2) == 0 { "" } else { "plain" }),
                _ => format!(
                    "<w:sdt><w:sdtContent>{}</w:sdtContent></w:sdt>",
                    item(1 + rng.next(3) as u32, rng.next(2) as u32, "controlled")
                ),
            });
        }
        let doc = Doc {
            numbering: Some(NUMBERING.into()),
            ..Doc::body(body)
        };
        agrees(&doc);
    }
}

#[test]
fn a_code_block_past_its_hold_reads_alike_while_its_fence_holds() {
    // Past 1 MiB the fence comes from the text held; later lines without a longer run of
    // backticks leave the Markdown as the whole reading writes it.
    let (doc, lines) = long_code(&["tail `x` line", "", "  ``  "]);
    let (text, pass) = agrees(&doc);
    assert_eq!(text, format!("```\n{lines}tail `x` line\n\n  ``  \n```\n\nafter\n"));
    assert!(pass.counters.code_held <= (1 << 20) + 4096, "{:?}", pass.counters);
}

#[test]
fn a_longer_run_of_backticks_past_the_hold_is_the_known_difference() {
    // In the middle of a line: the fence held stays valid, shorter than the whole reading's.
    let (doc, lines) = long_code(&["x ```` y"]);
    let bytes = doc.bytes();
    let (text, _) = streamed(&bytes);
    assert_eq!(text, format!("```\n{lines}x ```` y\n```\n\nafter\n"));
    assert_eq!(whole(&bytes), format!("`````\n{lines}x ```` y\n`````\n\nafter\n"));
    // A line that would close the fence: the block ends before it, and a block with a
    // longer fence goes on from it; the code's text is the same.
    let (doc, lines) = long_code(&["   ```  ", "tail line"]);
    let bytes = doc.bytes();
    let (text, _) = streamed(&bytes);
    assert_eq!(
        text,
        format!("```\n{lines}```\n\n````\n   ```  \ntail line\n````\n\nafter\n")
    );
    assert_eq!(
        whole(&bytes),
        format!("````\n{lines}   ```  \ntail line\n````\n\nafter\n")
    );
}

#[test]
fn tracked_changes_read_as_accept_all() {
    let author = r#"w:author="Ann Example" w:date="2026-01-02T00:00:00Z""#;
    let body = [
        format!(r#"<w:p><w:r><w:t xml:space="preserve">Kept </w:t></w:r><w:ins w:id="1" {author}><w:r><w:t>inserted </w:t></w:r></w:ins><w:del w:id="2" {author}><w:r><w:delText>deleted </w:delText></w:r></w:del><w:r><w:t>end.</w:t></w:r></w:p>"#),
        format!(r#"<w:p><w:pPr><w:rPr><w:del w:id="3" {author}/></w:rPr></w:pPr><w:r><w:t xml:space="preserve">Joined </w:t></w:r></w:p>"#),
        p("", "to the next."),
        format!(r#"<w:p><w:moveFrom w:id="4" {author}><w:r><w:t>moved away</w:t></w:r></w:moveFrom></w:p>"#),
        format!(r#"<w:p><w:moveTo w:id="5" {author}><w:r><w:t>moved here</w:t></w:r></w:moveTo></w:p>"#),
        format!(r#"<w:p><w:pPr><w:rPr><w:del w:id="6" {author}/></w:rPr></w:pPr><w:r><w:t>last mark deleted</w:t></w:r></w:p>"#),
    ]
    .concat();
    let (text, _) = agrees(&Doc::body(body));
    assert!(text.contains("Kept inserted end."), "{text}");
    assert!(text.contains("Joined to the next."), "{text}");
    assert!(!text.contains("deleted end") && !text.contains("moved away"), "{text}");
}

#[test]
fn fields_hyperlinks_and_controls_read_alike() {
    let body = [
        r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>7</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:fldSimple w:instr=" NUMPAGES "><w:r><w:t>/9</w:t></w:r></w:fldSimple></w:p>"#.to_owned(),
        r#"<w:p><w:hyperlink r:id="rIdL"><w:r><w:t>external link</w:t></w:r></w:hyperlink><w:r><w:t xml:space="preserve"> and </w:t></w:r><w:hyperlink w:anchor="_Toc1"><w:r><w:t>internal link</w:t></w:r></w:hyperlink></w:p>"#.into(),
        r#"<w:p><w:bookmarkStart w:id="0" w:name="_Toc1"/><w:r><w:t>Target</w:t></w:r><w:bookmarkEnd w:id="0"/><w:bookmarkStart w:id="1" w:name="named"/><w:bookmarkEnd w:id="1"/></w:p>"#.into(),
        r#"<w:customXml w:element="x"><w:sdt><w:sdtPr><w:alias w:val="A"/></w:sdtPr><w:sdtEndPr/><w:sdtContent><w:p><w:r><w:t>block control</w:t></w:r></w:p><w:p><w:sdt><w:sdtContent><w:r><w:t>inline control</w:t></w:r></w:sdtContent></w:sdt></w:p></w:sdtContent></w:sdt></w:customXml>"#.into(),
    ]
    .concat();
    let doc = Doc {
        rels: vec![("rIdL", "hyperlink", "https://example.com/a b", true)],
        ..Doc::body(body)
    };
    let (text, _) = agrees(&doc);
    assert!(text.contains("Page 7/9"), "{text}");
    assert!(text.contains("[internal link](#_Toc1)"), "{text}");
    assert!(
        text.contains("block control") && text.contains("inline control"),
        "{text}"
    );
}
#[test]
fn text_boxes_follow_their_anchor_and_pictures_link_their_media() {
    let doc = pictures();
    let (text, pass) = agrees(&doc);
    assert!(text.starts_with("Anchor\n\nboxed words\n"), "{text}");
    assert!(
        text.contains(r#"![A \[made-up\] chart](word/media/image1.png "Picture 3")"#),
        "{text}"
    );
    assert!(text.contains(r#"![](https://example.com/x.png "Picture 4")"#), "{text}");
    assert_eq!(pass.pictures.len(), 3);
    let first = &pass.pictures[0];
    assert_eq!(
        (first.ordinal, first.target.as_str(), first.rel_id.as_deref()),
        (1, "word/media/image1.png", Some("rIdP"))
    );
    assert_eq!(
        (first.size_emu, first.size_px, first.external),
        (Some((952_500, 476_250)), Some((100, 50)), false)
    );
    assert_eq!(
        (first.alt.as_str(), first.title.as_deref(), first.source_part.as_str()),
        ("A [made-up] chart", Some("Picture 3"), "word/document.xml")
    );
    assert!(pass.pictures[1].external);
    for picture in &pass.pictures {
        let at = picture.offset.unwrap();
        let marker: String = text.chars().skip(at).take(2).collect();
        assert_eq!(marker, "![", "{picture:?}");
    }
    assert!(pass.pictures[0].offset < pass.pictures[1].offset && pass.pictures[1].offset < pass.pictures[2].offset);
}

#[test]
fn an_embedded_object_is_a_link_to_its_part() {
    let doc = embedded_object();
    let (text, pass) = streamed(&doc.bytes());
    assert_eq!(
        text,
        "Numbers: [Embedded object: Excel.Sheet.12](word/embeddings/Sheet1.xlsx)\n"
    );
    let object = &pass.embedded[0];
    assert_eq!(
        (
            object.prog_id.as_str(),
            object.target.as_str(),
            object.rel_id.as_deref()
        ),
        ("Excel.Sheet.12", "word/embeddings/Sheet1.xlsx", Some("rIdO"))
    );
    assert_eq!(object.offset, Some(9));
    // the whole reading shows no link
    assert_eq!(whole(&doc.bytes()), "Numbers: \n");
}

const TABLE_STYLE: &str = r#"<w:style w:type="table" w:styleId="Grid"><w:name w:val="Made-up Grid"/><w:tblStylePr w:type="firstRow"><w:rPr><w:b/></w:rPr></w:tblStylePr><w:tblStylePr w:type="lastCol"><w:pPr><w:jc w:val="right"/></w:pPr></w:tblStylePr></w:style>"#;

/// Made-up tables: plain GFM with a right-aligned column, styled, merged, nested, with a
/// tracked row deletion.
fn sample_tables() -> [String; 5] {
    let plain = tbl(
        "",
        2,
        &[
            format!("<w:tr>{}{}</w:tr>", tc("", &run("Name")), tc("", &run("Score"))),
            format!(
                "<w:tr>{}{}</w:tr>",
                tc("", &run("Ann | Bo")),
                tc("", &format!(r#"<w:pPr><w:jc w:val="right"/></w:pPr>{}"#, run("7")))
            ),
        ],
    );
    let styled = tbl(
        r#"<w:tblStyle w:val="Grid"/><w:tblLook w:firstRow="1" w:lastColumn="1"/>"#,
        2,
        &[
            format!("<w:tr>{}{}</w:tr>", tc("", &run("Head")), tc("", &run("Total"))),
            format!("<w:tr>{}{}</w:tr>", tc("", &run("x")), tc("", &run("12"))),
        ],
    );
    let merged = tbl(
        "",
        3,
        &[
            format!(
                "<w:tr>{}{}</w:tr>",
                tc(r#"<w:gridSpan w:val="2"/>"#, &run("wide")),
                tc(r#"<w:vMerge w:val="restart"/>"#, &run("tall"))
            ),
            format!(
                "<w:tr>{}{}{}</w:tr>",
                tc("", &run("a")),
                tc("", &run("b")),
                tc("<w:vMerge/>", "")
            ),
        ],
    );
    let nested = tbl(
        "",
        1,
        &[format!(
            "<w:tr><w:tc><w:p>{}</w:p>{}</w:tc></w:tr>",
            run("outer"),
            tbl("", 1, &[format!("<w:tr>{}</w:tr>", tc("", &run("inner")))])
        )],
    );
    let tracked = tbl(
        "",
        1,
        &[
            format!("<w:tr>{}</w:tr>", tc("", &run("kept"))),
            format!(
                r#"<w:tr><w:trPr><w:del w:id="5" w:author="A" w:date="2026-01-01T00:00:00Z"/></w:trPr>{}</w:tr>"#,
                tc("", &run("gone"))
            ),
        ],
    );
    [plain, styled, merged, nested, tracked]
}

#[test]
fn tables_read_as_the_whole_reading_reads_them() {
    let [plain, styled, merged, nested, tracked] = sample_tables();
    let joined = r#"<w:p><w:pPr><w:rPr><w:del w:id="6" w:author="A" w:date="2026-01-01T00:00:00Z"/></w:rPr></w:pPr><w:r><w:t>joins </w:t></w:r></w:p>"#;
    let body = [
        p("", "before"),
        plain,
        styled,
        p("", "between"),
        merged,
        nested,
        joined.to_owned(),
        tracked,
        p("", "after"),
    ]
    .concat();
    let doc = Doc {
        styles: TABLE_STYLE.into(),
        ..Doc::body(body)
    };
    let (text, _) = agrees(&doc);
    assert!(
        text.contains("| Name | Score |\n| --- | ---: |\n| Ann \\| Bo | 7 |"),
        "{text}"
    );
    // the last column right-aligned by the table style's region
    assert!(text.contains("| Head | Total |\n| --- | ---: |"), "{text}");
    assert!(
        text.contains(r#"<td colspan="2">"#) && text.contains(r#"rowspan="2""#),
        "{text}"
    );
    assert!(text.contains("joins kept") && !text.contains("gone"), "{text}");
}

/// A made-up table of about `bytes` bytes of XML: a header row, then rows of two cells
/// (the second right-aligned where `right` says so for the row), each `merged`-th pair of
/// rows' first cells one vertical merge. (Tables past their hold are compared with a whole
/// reading in `markdown::stream`'s unit tests, with a hold of a few KiB: a whole reading of
/// a table of megabytes is slow.)
fn big_table(bytes: usize, right: impl Fn(usize) -> bool, merged: Option<usize>) -> String {
    let mut rows = vec![format!(
        "<w:tr>{}{}</w:tr>",
        tc("", &run("Item")),
        tc("", &run("Amount"))
    )];
    let mut size = 0;
    let mut k = 0;
    while size < bytes {
        let jc = if right(k) {
            r#"<w:pPr><w:jc w:val="right"/></w:pPr>"#
        } else {
            ""
        };
        let merge = match merged {
            Some(m) if k % m == 0 => r#"<w:vMerge w:val="restart"/>"#,
            Some(m) if k % m == 1 => "<w:vMerge/>",
            _ => "",
        };
        let first = if merge == "<w:vMerge/>" {
            String::new()
        } else {
            run(&format!("row {k} of a made-up ledger"))
        };
        let row = format!(
            "<w:tr>{}{}</w:tr>",
            tc(merge, &first),
            tc("", &format!("{jc}{}", run(&format!("{}", k * 7))))
        );
        size += row.len();
        rows.push(row);
        k += 1;
    }
    tbl("", 2, &rows)
}

#[test]
fn headers_footers_and_notes_follow_the_body() {
    let doc = headers_and_notes();
    let (text, pass) = agrees(&doc);
    assert_eq!(
        text,
        "Claim[^1][^2]\n\nEnd of one\n\nAgain[^3]\n\n\
         Header (section 1)\n\nMade-up Ltd\n\n\
         Header (first page, section 2)\n\nCover![logo](word/media/logo.png \"Picture 7\")\n\n\
         Footer (section 1)\n\nPage footer\n\n\
         [^1]: Second note.\n\n[^2]: An endnote.\n\n[^3]: First note.\n\n[^4]: Never cited.\n"
    );
    let logo = &pass.pictures[0];
    assert_eq!(
        (logo.source_part.as_str(), logo.target.as_str()),
        ("word/header2.xml", "word/media/logo.png")
    );
    let at = logo.offset.unwrap();
    assert_eq!(text.chars().skip(at).take(2).collect::<String>(), "![");
}

#[test]
fn comments_are_listed_with_their_anchors_when_asked_for() {
    let body = format!(
        r#"<w:p>{}<w:commentRangeStart w:id="0"/>{}</w:p><w:p>{}<w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r>{}</w:p>"#,
        run("Revenue "),
        run("grew"),
        run("by half"),
        run(" this year.")
    );
    let comments = r#"<w:comment w:id="0" w:author="Ann"><w:p><w:r><w:t>Source?</w:t></w:r></w:p></w:comment>"#;
    let doc = Doc {
        rels: vec![("rIdC", "comments", "comments.xml", false)],
        files: vec![("word/comments.xml", story("comments", comments))],
        ..Doc::body(body)
    };
    let bytes = doc.bytes();
    // off by default: the whole reading's final view shows none either
    let (text, _) = agrees(&doc);
    assert_eq!(text, "Revenue grew\n\nby half this year.\n");
    let reading = stream(&bytes).unwrap().with_comments(true);
    let mut sink = Vec::new();
    reading.write_markdown(&mut sink).unwrap();
    let listed = String::from_utf8(sink).unwrap();
    assert_eq!(
        listed,
        "Revenue grew\n\nby half this year.\n\n> Comment (Ann): Source?\\\n> On: \"grew by half\"\n"
    );
}

#[test]
fn another_kind_of_package_is_refused() {
    let doc = Doc {
        main_type: Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"),
        ..Doc::body(p("", "x"))
    };
    assert!(matches!(stream(&doc.bytes()), Err(WordStreamError::NotWord(_))));
    assert!(matches!(stream(b"not a zip"), Err(WordStreamError::Package(_))));
    let empty = Doc::body("");
    assert_eq!(streamed(&empty.bytes()).0, "\n");
}

/// What a made-up big body is made of.
#[derive(Debug, Clone, Copy)]
enum Big {
    Paragraphs,
    List,
    Code,
    Table,
}

/// A made-up body of about `bytes` bytes of XML: paragraphs, one list or one code block.
fn big(bytes: usize, kind: Big) -> Doc {
    if let Big::Table = kind {
        return Doc::body(big_table(bytes, |k| k % 2 == 0, Some(5)));
    }
    let mut body = String::with_capacity(bytes + 1024);
    let mut k = 0;
    while body.len() < bytes {
        let text = format!("Paragraph {k} of a made-up report, with words enough to fill a line or two of text.");
        body.push_str(&match kind {
            Big::Paragraphs => p("", &text),
            Big::List => item(1 + (k / 500 % 2) as u32, (k % 3) as u32, &text),
            Big::Code => p(r#"<w:pStyle w:val="Code"/>"#, &format!("let line_{k} = `{text}`;")),
            Big::Table => String::new(),
        });
        k += 1;
    }
    Doc {
        numbering: Some(NUMBERING.into()),
        ..Doc::body(body)
    }
}

/// What the reading of a made-up body held at most, with the Markdown's length.
fn held(doc: &Doc) -> (Pass, usize) {
    let reading = stream(&doc.bytes()).unwrap();
    let mut length = 0;
    struct Count<'a>(&'a mut usize);
    impl std::io::Write for Count<'_> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            *self.0 += buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let pass = reading.write_markdown(&mut Count(&mut length)).unwrap();
    (pass, length)
}

#[test]
fn memory_does_not_grow_with_the_main_part_by_its_counters() {
    const MB: usize = 1 << 20;
    // Debug builds read 2 MB; release builds 2 and 20 MB: paragraphs, one list, one code
    // block.
    let sizes: &[usize] = if cfg!(debug_assertions) {
        &[2 * MB]
    } else {
        &[2 * MB, 20 * MB]
    };
    let mut peaks = Vec::new();
    for &size in sizes {
        for kind in [Big::Paragraphs, Big::List, Big::Code, Big::Table] {
            let (pass, length) = held(&big(size, kind));
            eprintln!("{size} {kind:?}: {length} chars, {:?}", pass.counters);
            assert!(length > size / 4, "{length}");
            assert!(
                pass.counters.window_peak <= 4 * MB,
                "{size} {kind:?}: {:?}",
                pass.counters
            );
            assert!(
                pass.counters.largest_block <= 4096,
                "{size} {kind:?}: {:?}",
                pass.counters
            );
            assert!(
                pass.counters.code_held <= MB + 4096,
                "{size} {kind:?}: {:?}",
                pass.counters
            );
            assert!(
                pass.counters.table_held <= MB + 4096,
                "{size} {kind:?}: {:?}",
                pass.counters
            );
            peaks.push(pass.counters.window_peak);
        }
    }
    let (low, high) = (peaks.iter().min().unwrap(), peaks.iter().max().unwrap());
    assert!(*high <= low + MB, "{peaks:?}");
}

/// Caption styles: the built-in one, and one whose id is localised (its name is `caption`).
const CAPTION_STYLES: &str = r#"<w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/></w:style><w:style w:type="paragraph" w:styleId="Beschriftung"><w:name w:val="Caption"/></w:style>"#;

fn caption(style: &str, text: &str) -> String {
    p(&format!(r#"<w:pStyle w:val="{style}"/>"#), text)
}

/// A floating picture, and beside it a text box holding `boxed` (a paragraph's XML).
fn floating(id: u32, boxed: &str) -> String {
    format!(
        r#"<w:r><w:drawing><wp:anchor><wp:extent cx="952500" cy="476250"/><wp:docPr id="{id}" name="Picture {id}" descr="floating"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:blipFill><a:blip r:embed="rIdP"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r><w:r><w:drawing><wp:anchor><wp:extent cx="100" cy="100"/><wp:docPr id="{}" name="Text Box"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:txbx><w:txbxContent>{boxed}</w:txbxContent></wps:txbx></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#,
        id + 1
    )
}

fn alone(id: u32) -> String {
    format!("<w:p>{}</w:p>", picture(id, "rIdP", &format!("picture {id}")))
}

/// Pictures with captions after, before, by field, by a localised style, in a text box, in
/// cells, cut off by tables, under headings, in a list, a code block and a header.
pub(super) fn captioned() -> Doc {
    let seq = r#"<w:p><w:r><w:t xml:space="preserve">Figure </w:t></w:r><w:fldSimple w:instr=" SEQ Figure \* ARABIC "><w:r><w:t>3</w:t></w:r></w:fldSimple><w:r><w:t>: by its field</w:t></w:r></w:p>"#;
    let complex = r#"<w:p><w:r><w:t xml:space="preserve">Figure </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> seq Figure </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>9</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t>: complex</w:t></w:r></w:p>"#;
    let gfm = tbl(
        "",
        2,
        &[format!(
            "<w:tr><w:tc><w:p>{}</w:p>{}</w:tc>{}</w:tr>",
            picture(20, "rIdP", "in a cell"),
            caption("Caption", "Figure 6: in its cell"),
            tc("", &run("beside"))
        )],
    );
    let html = tbl(
        "",
        2,
        &[
            format!(
                "<w:tr>{}{}</w:tr>",
                tc(r#"<w:vMerge w:val="restart"/>"#, &run("tall")),
                tc("", &picture(21, "rIdP", "merged"))
            ),
            format!("<w:tr>{}{}</w:tr>", tc("<w:vMerge/>", ""), tc("", &run("b"))),
        ],
    );
    let body = [
        alone(1),
        p(r#"<w:pStyle w:val="Heading1"/>"#, "Results"),
        alone(2),
        caption("Caption", "Figure 1: The three stages"),
        caption("Caption", "Figure 2: Before"),
        alone(3),
        p("", "plain after"),
        alone(4),
        seq.to_owned(),
        alone(5),
        caption("Beschriftung", "Figure 4: localised"),
        format!("<w:p>{}</w:p>", floating(6, &caption("Caption", "Figure 5: boxed"))),
        caption("Caption", "Figure 7: not the boxed one's"),
        gfm,
        caption("Caption", "Figure 8: after a table"),
        alone(7),
        html.clone(),
        alone(8),
        complex.to_owned(),
        caption("Caption", "Figure 10: cut off by a table"),
        tbl("", 1, &[format!("<w:tr>{}</w:tr>", tc("", &run("between")))]),
        alone(12),
        p("", "plain"),
        p(r#"<w:pStyle w:val="Heading2"/>"#, "Appendix"),
        format!(
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr></w:pPr>{}</w:p>"#,
            picture(9, "rIdP", "listed")
        ),
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr>{}{}</w:p>"#,
            run("Own heading"),
            picture(10, "rIdP", "headed")
        ),
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="Code"/></w:pPr>{}</w:p>"#,
            picture(11, "rIdP", "coded")
        ),
        r#"<w:sectPr><w:headerReference w:type="default" r:id="rIdH"/></w:sectPr>"#.to_owned(),
    ]
    .concat();
    let header = [alone(30), caption("Caption", "Logo: in a header")].concat();
    Doc {
        styles: CAPTION_STYLES.into(),
        numbering: Some(NUMBERING.into()),
        rels: vec![
            ("rIdP", "image", "media/image1.png", false),
            ("rIdH", "header", "header1.xml", false),
        ],
        files: vec![
            ("word/media/image1.png", b"\x89PNG\r\n\x1a\n".to_vec()),
            ("word/header1.xml", story("hdr", &header)),
            ("word/_rels/header1.xml.rels", format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdP" Type="{REL}image" Target="media/image1.png"/></Relationships>"#).into_bytes()),
        ],
        ..Doc::body(body)
    }
}

#[test]
fn pictures_carry_their_caption_and_the_heading_they_come_under() {
    let (text, pass) = agrees(&captioned());
    let found: Vec<(&str, Option<&str>, Option<&str>)> = pass
        .pictures
        .iter()
        .map(|p| (p.alt.as_str(), p.caption.as_deref(), p.heading.as_deref()))
        .collect();
    assert_eq!(
        found,
        [
            ("picture 1", None, None),
            ("picture 2", Some("Figure 1: The three stages"), Some("Results")),
            ("picture 3", Some("Figure 2: Before"), Some("Results")),
            ("picture 4", Some("Figure 3: by its field"), Some("Results")),
            ("picture 5", Some("Figure 4: localised"), Some("Results")),
            // the text box anchored beside it wins over the paragraph after
            ("floating", Some("Figure 5: boxed"), Some("Results")),
            ("in a cell", Some("Figure 6: in its cell"), Some("Results")),
            // a table after it: the caption before
            ("picture 7", Some("Figure 8: after a table"), Some("Results")),
            ("merged", None, Some("Results")),
            ("picture 8", Some("Figure 9: complex"), Some("Results")),
            // a table between: that caption is not directly before it
            ("picture 12", None, Some("Results")),
            ("listed", None, Some("Appendix")),
            ("headed", None, Some("Own heading")),
            ("coded", None, Some("Own heading")),
            // another story: its own captions, no heading
            ("picture 30", Some("Logo: in a header"), None),
        ]
    );
    // every marker the Markdown shows has its offset: `![`, or `<img` in an HTML table
    for picture in &pass.pictures {
        let Some(at) = picture.offset else {
            assert_eq!(picture.alt, "coded", "{picture:?}");
            continue;
        };
        let marker: String = text.chars().skip(at).take(4).collect();
        // a cell of two paragraphs, or merged: the table is written as HTML
        let expected = if ["merged", "in a cell"].contains(&picture.alt.as_str()) {
            "<img"
        } else {
            "!["
        };
        assert!(marker.starts_with(expected), "{picture:?} at {marker:?}");
    }
    assert!(
        text.contains(r#"<img src="word/media/image1.png" alt="merged""#),
        "{text}"
    );
}

#[test]
fn embedded_objects_carry_their_heading() {
    let mut doc = embedded_object();
    doc.body = [p(r#"<w:pStyle w:val="Heading1"/>"#, "Numbers"), doc.body.clone()].concat();
    let (_, pass) = streamed(&doc.bytes());
    assert_eq!(pass.embedded[0].heading.as_deref(), Some("Numbers"));
}
