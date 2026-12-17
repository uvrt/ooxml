//! The body read as Markdown where the package lies (`markdown::stream`), against the whole
//! reading's plain Markdown of the body in the final view, on made-up documents; and its
//! memory, by its counters, on made-up documents of 2 and 20 MB.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::support::{Unlimited, W};
use ooxml_base::Limits;
use ooxml_opc::{Package, StreamedPackage};
use ooxml_word_model::docx::Docx;
use ooxml_word_model::markdown::stream::{Pass, WordStream, WordStreamError};
use ooxml_word_model::WordPackage;
use ooxml_zip::{InMemory, Method, NewEntry, Writer};
use std::sync::Arc;

const NS: &str = r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const MAIN: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";

/// A made-up document.
#[derive(Default)]
struct Doc {
    body: String,
    styles: String,
    numbering: Option<String>,
    /// The main part's other relationships: id, type, target, external.
    rels: Vec<(&'static str, &'static str, &'static str, bool)>,
    /// Other parts.
    files: Vec<(&'static str, Vec<u8>)>,
    /// The main part's content type.
    main_type: Option<&'static str>,
}

fn entry(name: &str) -> NewEntry {
    NewEntry {
        name: name.into(),
        method: Method::Deflated,
        dos_time: 0x6000,
        dos_date: 0x5a21,
        external_attr: 0,
        create_system: 0,
    }
}

impl Doc {
    fn body(body: impl Into<String>) -> Doc {
        Doc {
            body: body.into(),
            ..Doc::default()
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut w = Writer::new();
        let rel = |id: &str, kind: &str, target: &str, external: bool| {
            let mode = if external { r#" TargetMode="External""# } else { "" };
            format!(r#"<Relationship Id="{id}" Type="{REL}{kind}" Target="{target}"{mode}/>"#)
        };
        let mut rels = rel("rIdS", "styles", "styles.xml", false);
        if self.numbering.is_some() {
            rels.push_str(&rel("rIdN", "numbering", "numbering.xml", false));
        }
        for (id, kind, target, external) in &self.rels {
            rels.push_str(&rel(id, kind, target, *external));
        }
        let main_type = self.main_type.unwrap_or(MAIN);
        let mut files: Vec<(String, Vec<u8>)> = vec![
            (
                "[Content_Types].xml".into(),
                format!(r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="png" ContentType="image/png"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="{main_type}"/></Types>"#).into_bytes(),
            ),
            (
                "_rels/.rels".into(),
                format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#, rel("rId1", "officeDocument", "word/document.xml", false)).into_bytes(),
            ),
            (
                "word/document.xml".into(),
                format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document {W} {NS}><w:body>{}</w:body></w:document>"#, self.body).into_bytes(),
            ),
            (
                "word/_rels/document.xml.rels".into(),
                format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#).into_bytes(),
            ),
            ("word/styles.xml".into(), format!(r#"<w:styles {W}>{STYLES}{}</w:styles>"#, self.styles).into_bytes()),
        ];
        if let Some(numbering) = &self.numbering {
            files.push((
                "word/numbering.xml".into(),
                format!(r#"<w:numbering {W}>{numbering}</w:numbering>"#).into_bytes(),
            ));
        }
        for (name, data) in &self.files {
            files.push(((*name).into(), data.clone()));
        }
        for (name, data) in files {
            w.add(&entry(&name), &data).unwrap();
        }
        w.finish(b"").unwrap()
    }
}

const STYLES: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:pPr><w:outlineLvl w:val="1"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/></w:style><w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Source Code"/></w:style><w:style w:type="paragraph" w:styleId="ListBullet"><w:name w:val="List Bullet"/></w:style><w:style w:type="paragraph" w:styleId="Numbered"><w:name w:val="Numbered"/><w:pPr><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:style>"#;

const NUMBERING: &str = r#"<w:abstractNum w:abstractNumId="0"><w:nsid w:val="0000AAAA"/><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/></w:lvl><w:lvl w:ilvl="2"><w:numFmt w:val="bullet"/><w:lvlText w:val="-"/></w:lvl><w:lvl w:ilvl="3"><w:numFmt w:val="decimal"/><w:lvlText w:val="%4."/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId="1"><w:nsid w:val="0000BBBB"/><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/></w:lvl><w:lvl w:ilvl="2"><w:numFmt w:val="decimal"/><w:lvlText w:val="%3."/></w:lvl><w:lvl w:ilvl="3"><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="3"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num>"#;

/// A paragraph: `ppr` its properties, one run of `text`.
fn p(ppr: &str, text: &str) -> String {
    format!(r#"<w:p><w:pPr>{ppr}</w:pPr><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn item(num: u32, level: u32, text: &str) -> String {
    p(
        &format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr>"#),
        text,
    )
}

/// The whole reading's plain Markdown of the body, final view.
fn whole(bytes: &[u8]) -> String {
    let package = Package::open(Arc::from(bytes.to_vec()), &Limits::default()).unwrap();
    let docx = Docx::open(&WordPackage::open(package).0, Arc::new(Unlimited)).unwrap();
    ooxml_word_model::markdown::to_plain_markdown(&docx, None).unwrap()
}

fn stream(bytes: &[u8]) -> Result<WordStream<InMemory<Vec<u8>>>, WordStreamError> {
    let package = StreamedPackage::open(InMemory(bytes.to_vec()), &Limits::default())?;
    WordStream::open(package)
}

/// The streamed Markdown, written to a sink and in chunks of 7 characters (the two agree),
/// and what the reading met.
fn streamed(bytes: &[u8]) -> (String, Pass) {
    let reading = stream(bytes).unwrap();
    let mut sink = Vec::new();
    let pass = reading.write_markdown(&mut sink).unwrap();
    let text = String::from_utf8(sink).unwrap();
    let mut chunks = reading.markdown(7).unwrap();
    let mut joined = String::new();
    for chunk in chunks.by_ref() {
        let chunk = chunk.unwrap();
        assert!(chunk.chars().count() <= 7, "{chunk:?}");
        joined.push_str(&chunk);
    }
    assert_eq!(joined, text);
    assert_eq!(chunks.pass(), pass);
    (text, pass)
}

/// Every image destination as `IMG` (a whole reading names a picture by its id, the stream
/// by its media part).
fn images_named_alike(markdown: &str) -> String {
    let mut out = String::new();
    let mut rest = markdown;
    while let Some(at) = rest.find("![") {
        let (before, after) = rest.split_at(at);
        out.push_str(before);
        let Some(close) = after.find("](") else {
            out.push_str(after);
            return out;
        };
        out.push_str(after.get(..close + 2).unwrap());
        let tail = after.get(close + 2..).unwrap();
        let end = tail.find([' ', ')']).unwrap_or(tail.len());
        out.push_str("IMG");
        rest = tail.get(end..).unwrap();
    }
    out.push_str(rest);
    out
}

/// The stream writes what the whole reading writes of `doc`'s body.
fn agrees(doc: &Doc) -> (String, Pass) {
    let bytes = doc.bytes();
    let (text, pass) = streamed(&bytes);
    assert_eq!(images_named_alike(&text), images_named_alike(&whole(&bytes)));
    (text, pass)
}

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

/// A simple generator (made-up data, the same every run).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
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

/// A body of code-block paragraphs holding more than 1 MiB of text (each line with a run of
/// one backtick), then `later` lines, then a plain paragraph; and the code lines before
/// `later`, joined.
fn long_code(later: &[&str]) -> (Doc, String) {
    let code = |text: &str| p(r#"<w:pStyle w:val="Code"/>"#, text);
    let (mut body, mut lines) = (String::new(), String::new());
    let mut k = 0;
    while lines.len() <= (1 << 20) + 4096 {
        let line = format!("let `line_{k}` = made_up({k});");
        body.push_str(&code(&line));
        lines.push_str(&line);
        lines.push('\n');
        k += 1;
    }
    for line in later {
        body.push_str(&code(line));
    }
    body.push_str(&p("", "after"));
    (Doc::body(body), lines)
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

fn picture(id: u32, rid: &str, alt: &str) -> String {
    format!(
        r#"<w:r><w:drawing><wp:inline><wp:extent cx="952500" cy="476250"/><wp:docPr id="{id}" name="Picture {id}" descr="{alt}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:blipFill><a:blip r:embed="{rid}"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
    )
}

#[test]
fn text_boxes_follow_their_anchor_and_pictures_link_their_media() {
    let text_box = r#"<w:r><w:drawing><wp:anchor><wp:extent cx="100" cy="100"/><wp:docPr id="9" name="Text Box 9"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:txbx><w:txbxContent><w:p><w:r><w:t>boxed words</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#;
    let body = [
        format!(r#"<w:p><w:r><w:t>Anchor</w:t></w:r>{text_box}</w:p>"#),
        format!(
            r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r>{}{}</w:p>"#,
            picture(3, "rIdP", "A [made-up] chart"),
            picture(4, "rIdX", "")
        ),
        item(1, 0, "a list"),
        format!("<w:p>{}</w:p>", picture(3, "rIdP", "again")),
    ]
    .concat();
    let doc = Doc {
        numbering: Some(NUMBERING.into()),
        rels: vec![
            ("rIdP", "image", "media/image1.png", false),
            ("rIdX", "image", "https://example.com/x.png", true),
        ],
        files: vec![("word/media/image1.png", b"\x89PNG\r\n\x1a\n".to_vec())],
        ..Doc::body(body)
    };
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
    let object = r#"<w:r><w:object><v:shape id="s1"><v:imagedata r:id="rIdE"/></v:shape><o:OLEObject Type="Embed" ProgID="Excel.Sheet.12" ShapeID="s1" r:id="rIdO"/></w:object></w:r>"#;
    let body = format!(r#"<w:p><w:r><w:t xml:space="preserve">Numbers: </w:t></w:r>{object}</w:p>"#);
    let doc = Doc {
        rels: vec![("rIdO", "package", "embeddings/Sheet1.xlsx", false)],
        files: vec![("word/embeddings/Sheet1.xlsx", b"made-up".to_vec())],
        ..Doc::body(body)
    };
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

#[test]
fn a_table_stands_as_a_placeholder_until_tables_are_read() {
    let body = [
        p("", "before"),
        r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#.into(),
        p("", "after"),
    ]
    .concat();
    let (text, _) = streamed(&Doc::body(body).bytes());
    assert_eq!(text, "before\n\n<!-- table: not read yet -->\n\nafter\n");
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
}

/// A made-up body of about `bytes` bytes of XML: paragraphs, one list or one code block.
fn big(bytes: usize, kind: Big) -> Doc {
    let mut body = String::with_capacity(bytes + 1024);
    let mut k = 0;
    while body.len() < bytes {
        let text = format!("Paragraph {k} of a made-up report, with words enough to fill a line or two of text.");
        body.push_str(&match kind {
            Big::Paragraphs => p("", &text),
            Big::List => item(1 + (k / 500 % 2) as u32, (k % 3) as u32, &text),
            Big::Code => p(r#"<w:pStyle w:val="Code"/>"#, &format!("let line_{k} = `{text}`;")),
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
        for kind in [Big::Paragraphs, Big::List, Big::Code] {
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
            peaks.push(pass.counters.window_peak);
        }
    }
    let (low, high) = (peaks.iter().min().unwrap(), peaks.iter().max().unwrap());
    assert!(*high <= low + MB, "{peaks:?}");
}

/// The body of every oracle input without tables, notes or embedded objects reads as the
/// whole reading reads it (`limit`: the first so many, in name order).
fn fixtures(limit: usize) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ooxml-oracle");
    let mut paths: Vec<_> = ["cases/inputs", "host/inputs"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).into_iter().flatten().flatten())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "docx"))
        .collect();
    paths.sort();
    let mut compared = 0;
    for path in paths {
        if compared >= limit {
            break;
        }
        let bytes = std::fs::read(&path).unwrap();
        let Ok(package) = Package::open(Arc::from(bytes.clone()), &Limits::default()) else {
            continue;
        };
        let Ok(Some(main)) = package.read("word/document.xml") else {
            continue;
        };
        let main = String::from_utf8_lossy(&main);
        let skipped = ["<w:tbl", "footnoteReference", "endnoteReference", "<w:object"];
        if skipped.iter().any(|s| main.contains(s)) {
            continue;
        }
        let reading = stream(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut sink = Vec::new();
        reading.write_markdown(&mut sink).unwrap();
        let ours = images_named_alike(&String::from_utf8(sink).unwrap());
        assert_eq!(ours, images_named_alike(&whole(&bytes)), "{}", path.display());
        compared += 1;
    }
    eprintln!("compared {compared} oracle inputs");
    assert!(compared > 0);
}

#[test]
fn oracle_inputs_without_tables_read_alike() {
    fixtures(40);
}

#[test]
#[ignore = "every oracle input: run with --ignored"]
fn every_oracle_input_without_tables_reads_alike() {
    fixtures(usize::MAX);
}
