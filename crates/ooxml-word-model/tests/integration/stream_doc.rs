//! Made-up Word packages for the streamed reading's tests (`stream`, `stream_diff`,
//! `big_doc`): a package around a body, and the XML of its paragraphs, list items, tables,
//! pictures, notes and story parts.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::support::W;
use ooxml_zip::{Method, NewEntry, Writer};

pub(super) const NS: &str = r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office""#;
pub(super) const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
pub(super) const MAIN: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";

/// A made-up document.
#[derive(Default)]
pub(super) struct Doc {
    pub(super) body: String,
    pub(super) styles: String,
    pub(super) numbering: Option<String>,
    /// The main part's other relationships: id, type, target, external.
    pub(super) rels: Vec<(&'static str, &'static str, &'static str, bool)>,
    /// Other parts.
    pub(super) files: Vec<(&'static str, Vec<u8>)>,
    /// The main part's content type.
    pub(super) main_type: Option<&'static str>,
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
    pub(super) fn body(body: impl Into<String>) -> Doc {
        Doc {
            body: body.into(),
            ..Doc::default()
        }
    }

    pub(super) fn bytes(&self) -> Vec<u8> {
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

pub(super) const STYLES: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:pPr><w:outlineLvl w:val="1"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/></w:style><w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Source Code"/></w:style><w:style w:type="paragraph" w:styleId="ListBullet"><w:name w:val="List Bullet"/></w:style><w:style w:type="paragraph" w:styleId="Numbered"><w:name w:val="Numbered"/><w:pPr><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:style>"#;

pub(super) const NUMBERING: &str = r#"<w:abstractNum w:abstractNumId="0"><w:nsid w:val="0000AAAA"/><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/></w:lvl><w:lvl w:ilvl="2"><w:numFmt w:val="bullet"/><w:lvlText w:val="-"/></w:lvl><w:lvl w:ilvl="3"><w:numFmt w:val="decimal"/><w:lvlText w:val="%4."/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId="1"><w:nsid w:val="0000BBBB"/><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/></w:lvl><w:lvl w:ilvl="2"><w:numFmt w:val="decimal"/><w:lvlText w:val="%3."/></w:lvl><w:lvl w:ilvl="3"><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="3"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num>"#;

/// A paragraph: `ppr` its properties, one run of `text`.
pub(super) fn p(ppr: &str, text: &str) -> String {
    format!(r#"<w:p><w:pPr>{ppr}</w:pPr><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

pub(super) fn item(num: u32, level: u32, text: &str) -> String {
    p(
        &format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr>"#),
        text,
    )
}

/// A simple generator (made-up data, the same every run).
pub(super) struct Lcg(pub(super) u64);

impl Lcg {
    pub(super) fn next(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

pub(super) fn picture(id: u32, rid: &str, alt: &str) -> String {
    format!(
        r#"<w:r><w:drawing><wp:inline><wp:extent cx="952500" cy="476250"/><wp:docPr id="{id}" name="Picture {id}" descr="{alt}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:blipFill><a:blip r:embed="{rid}"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
    )
}

/// A table cell holding `inner` (a paragraph's runs), with `tcpr` its properties.
pub(super) fn tc(tcpr: &str, inner: &str) -> String {
    format!(r#"<w:tc><w:tcPr>{tcpr}</w:tcPr><w:p>{inner}</w:p></w:tc>"#)
}

pub(super) fn run(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

/// A table of `rows` (each its cells), with `tblpr` its properties and `columns` grid
/// columns.
pub(super) fn tbl(tblpr: &str, columns: usize, rows: &[String]) -> String {
    let grid = r#"<w:gridCol w:w="2000"/>"#.repeat(columns);
    format!(
        r#"<w:tbl><w:tblPr>{tblpr}</w:tblPr><w:tblGrid>{grid}</w:tblGrid>{}</w:tbl>"#,
        rows.concat()
    )
}

/// A made-up story part (a header, footer, notes or comments part) of `root` holding `inner`.
pub(super) fn story(root: &str, inner: &str) -> Vec<u8> {
    format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{root} {W} {NS}>{inner}</w:{root}>"#)
        .into_bytes()
}

pub(super) fn note(kind: &str, id: u32, text: &str) -> String {
    format!(
        r#"<w:{kind} w:id="{id}"><w:p><w:r><w:{kind}Ref/></w:r><w:r><w:t xml:space="preserve"> {text}</w:t></w:r></w:p></w:{kind}>"#
    )
}

pub(super) fn reference(kind: &str, id: u32) -> String {
    format!(r#"<w:r><w:{kind}Reference w:id="{id}"/></w:r>"#)
}

/// A body of code-block paragraphs holding more than 1 MiB of text (each line with a run of
/// one backtick), then `later` lines, then a plain paragraph; and the code lines before
/// `later`, joined.
pub(super) fn long_code(later: &[&str]) -> (Doc, String) {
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

/// A body with a text box after its anchor and pictures (one external), a list between them.
pub(super) fn pictures() -> Doc {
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
    Doc {
        numbering: Some(NUMBERING.into()),
        rels: vec![
            ("rIdP", "image", "media/image1.png", false),
            ("rIdX", "image", "https://example.com/x.png", true),
        ],
        files: vec![("word/media/image1.png", b"\x89PNG\r\n\x1a\n".to_vec())],
        ..Doc::body(body)
    }
}

/// A paragraph with an embedded workbook.
pub(super) fn embedded_object() -> Doc {
    let object = r#"<w:r><w:object><v:shape id="s1"><v:imagedata r:id="rIdE"/></v:shape><o:OLEObject Type="Embed" ProgID="Excel.Sheet.12" ShapeID="s1" r:id="rIdO"/></w:object></w:r>"#;
    let body = format!(r#"<w:p><w:r><w:t xml:space="preserve">Numbers: </w:t></w:r>{object}</w:p>"#);
    Doc {
        rels: vec![("rIdO", "package", "embeddings/Sheet1.xlsx", false)],
        files: vec![("word/embeddings/Sheet1.xlsx", b"made-up".to_vec())],
        ..Doc::body(body)
    }
}

/// Two sections with headers and footers, footnotes and an endnote (one never cited), a picture in a header.
pub(super) fn headers_and_notes() -> Doc {
    let section = r#"<w:p><w:pPr><w:sectPr><w:headerReference w:type="default" r:id="rIdH1"/><w:footerReference w:type="default" r:id="rIdF1"/></w:sectPr></w:pPr><w:r><w:t>End of one</w:t></w:r></w:p>"#;
    let body = [
        format!("<w:p>{}{}{}</w:p>", run("Claim"), reference("footnote", 2), reference("endnote", 1)),
        section.to_owned(),
        format!("<w:p>{}{}</w:p>", run("Again"), reference("footnote", 1)),
        r#"<w:sectPr><w:headerReference w:type="first" r:id="rIdH2"/><w:headerReference w:type="default" r:id="rIdH1"/></w:sectPr>"#.to_owned(),
    ]
    .concat();
    let notes = [
        r#"<w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>"#.to_owned(),
        note("footnote", 1, "First note."),
        note("footnote", 2, "Second note."),
        note("footnote", 3, "Never cited."),
    ]
    .concat();
    Doc {
        rels: vec![
            ("rIdH1", "header", "header1.xml", false),
            ("rIdH2", "header", "header2.xml", false),
            ("rIdF1", "footer", "footer1.xml", false),
            ("rIdFN", "footnotes", "footnotes.xml", false),
            ("rIdEN", "endnotes", "endnotes.xml", false),
        ],
        files: vec![
            ("word/header1.xml", story("hdr", &format!("<w:p>{}</w:p>", run("Made-up Ltd")))),
            (
                "word/header2.xml",
                story("hdr", &format!("<w:p>{}{}</w:p>", run("Cover"), picture(7, "rIdP", "logo"))),
            ),
            ("word/_rels/header2.xml.rels", format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdP" Type="{REL}image" Target="media/logo.png"/></Relationships>"#).into_bytes()),
            ("word/media/logo.png", b"\x89PNG\r\n\x1a\n".to_vec()),
            ("word/footer1.xml", story("ftr", &format!("<w:p>{}</w:p>", run("Page footer")))),
            ("word/footnotes.xml", story("footnotes", &notes)),
            ("word/endnotes.xml", story("endnotes", &note("endnote", 1, "An endnote."))),
        ],
        ..Doc::body(body)
    }
}
