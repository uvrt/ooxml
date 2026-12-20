//! The deck stream on made-up decks, made here: chunks and whole reading agree; each slide
//! is the outline's but for the conversion's listed differences; redline copies left out,
//! hidden slides labelled; records and their offsets; descriptions answered in order and out
//! of order; the package's refusals.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::expect_used)]

use super::*;
use crate::read::outline::outline;
use ooxml_base::supply::Request;
use ooxml_opc::Limits;
use ooxml_slides::new_deck::{blank, NewDeck};
use ooxml_slides::redline::{Kind, Marker};
use ooxml_zip::InMemory;

const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
/// A 1×1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8,
    6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x60, 0, 0, 0, 2, 0,
    1, 0xE5, 0x27, 0xDE, 0xFC, 0, 0, 0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];
const CHART: &str = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Sales</c:v></c:tx><c:cat><c:strRef><c:f>Sheet1!$A$2:$A$3</c:f><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt></c:strCache></c:strRef></c:cat></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;

fn sp(id: usize, name: &str, ph: &str, paragraphs: &[&str]) -> String {
    let body: String = paragraphs
        .iter()
        .map(|t| format!(r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>{t}</a:t></a:r></a:p>"#))
        .collect();
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody></p:sp>"#
    )
}

fn pic(id: usize, name: &str, rid: &str) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="{name}" descr="A made-up chart of [sales]"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{rid}"/></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1905000" cy="952500"/></a:xfrm></p:spPr></p:pic>"#
    )
}

fn frame(id: usize, data: &str) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Frame {id}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></p:xfrm><a:graphic><a:graphicData uri="x">{data}</a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

/// Slide `n`'s shapes and relationships (beyond its layout): what a slide of a made-up deck
/// holds, by its number.
fn slide_content(n: usize) -> (String, Vec<(String, String, String)>, bool) {
    let mut shapes = sp(2, "Title", r#"<p:ph type="title"/>"#, &[&format!("Quarter {n} review")]);
    let mut rels = Vec::new();
    shapes.push_str(&sp(3, "Body", r#"<p:ph idx="1"/>"#, &["Revenue up", "Costs flat"]));
    if n % 3 == 1 {
        let media = format!("../media/image{n}.png");
        rels.push(("rIdP".into(), format!("{REL}image"), media));
        shapes.push_str(&pic(4, &format!("Picture {n}"), "rIdP"));
    }
    if n % 4 == 2 {
        shapes.push_str(&frame(
            5,
            r#"<a:tbl><a:tr><a:tc><a:txBody><a:p><a:r><a:t>Region</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>Total</a:t></a:r></a:p></a:txBody></a:tc></a:tr><a:tr><a:tc><a:txBody><a:p><a:r><a:t>North</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>12</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl>"#,
        ));
    }
    if n.is_multiple_of(5) {
        let inner = format!(
            "{}{}",
            sp(7, "Caption", "", &["Grouped note"]),
            pic(8, &format!("Grouped {n}"), "rIdG")
        );
        rels.push(("rIdG".into(), format!("{REL}image"), "../media/shared.png".into()));
        shapes.push_str(&format!(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="6" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{inner}</p:grpSp>"#
        ));
    }
    if n == 6 {
        shapes.push_str(&sp(9, "Empty", r#"<p:ph type="body" idx="2"/>"#, &[]));
    }
    if n == 2 {
        rels.push(("rIdC".into(), format!("{REL}chart"), "../charts/chart1.xml".into()));
        shapes.push_str(&frame(
            10,
            r#"<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rIdC"/>"#,
        ));
    }
    if n == 3 {
        rels.push((
            "rIdO".into(),
            format!("{REL}oleObject"),
            "../embeddings/oleObject1.bin".into(),
        ));
        shapes.push_str(&frame(
            11,
            r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="v"><p:oleObj progId="Excel.Sheet.12" r:id="rIdO"/></mc:Choice></mc:AlternateContent>"#,
        ));
    }
    let notes = n % 6 == 4;
    (shapes, rels, notes)
}

/// `package` with slide `n` of a made-up deck (its notes and media), hidden where `hidden`.
fn with_slide(mut package: Package, n: usize, hidden: bool) -> Package {
    let (shapes, rels, notes) = slide_content(n);
    let show = if hidden { r#" show="0""# } else { "" };
    let slide = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="{A}" xmlns:r="{R}" xmlns:p="{P}"{show}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let mut own =
        format!(r#"<Relationship Id="rIdL" Type="{REL}slideLayout" Target="../slideLayouts/slideLayout2.xml"/>"#);
    for (id, kind, target) in &rels {
        own.push_str(&format!(r#"<Relationship Id="{id}" Type="{kind}" Target="{target}"/>"#));
        if target.contains(&format!("image{n}.png")) {
            package = package.with_bytes(&format!("ppt/media/image{n}.png"), Arc::from(PNG));
        }
    }
    if notes {
        own.push_str(&format!(
            r#"<Relationship Id="rIdN" Type="{REL}notesSlide" Target="../notesSlides/notesSlide{n}.xml"/>"#
        ));
        let body = sp(
            2,
            "Notes",
            r#"<p:ph type="body" idx="1"/>"#,
            &[&format!("Say slide {n} slowly")],
        );
        let xml = format!(
            r#"<p:notes xmlns:a="{A}" xmlns:r="{R}" xmlns:p="{P}"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{body}</p:spTree></p:cSld></p:notes>"#
        );
        package = package.with_bytes(
            &format!("ppt/notesSlides/notesSlide{n}.xml"),
            Arc::from(xml.into_bytes()),
        );
    }
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{own}</Relationships>"#
    );
    package = package
        .with_bytes(&format!("ppt/slides/slide{n}.xml"), Arc::from(slide.into_bytes()))
        .with_bytes(
            &format!("ppt/slides/_rels/slide{n}.xml.rels"),
            Arc::from(rels.into_bytes()),
        );
    package
}

/// A made-up deck of `count` slides; slide `hidden` hidden, the last one a redline copy
/// where `copy`.
fn deck(count: usize, hidden: Option<usize>, copy: bool) -> Vec<u8> {
    let new = NewDeck {
        size: None,
        title: Some("Made-up review"),
        author: None,
        created: "2026-01-05T09:00:00Z",
    };
    let limits = Limits::default();
    let mut package = Package::open(Arc::from(blank(&new, "en-US", &limits).unwrap()), &limits).unwrap();
    let text = |p: &Package, name: &str| String::from_utf8(p.read(name).unwrap().unwrap().to_vec()).unwrap();
    let (mut ids, mut prels, mut types) = (String::new(), String::new(), String::new());
    for n in 1..=count {
        package = with_slide(package, n, hidden == Some(n) || (copy && n == count));
        ids.push_str(&format!(r#"<p:sldId id="{}" r:id="rIdS{n}"/>"#, 255 + n));
        prels.push_str(&format!(
            r#"<Relationship Id="rIdS{n}" Type="{REL}slide" Target="slides/slide{n}.xml"/>"#
        ));
        types.push_str(&format!(
            r#"<Override PartName="/ppt/slides/slide{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#
        ));
    }
    package = package
        .with_bytes("ppt/media/shared.png", Arc::from(PNG))
        .with_bytes("ppt/charts/chart1.xml", Arc::from(CHART.as_bytes()))
        .with_bytes("ppt/embeddings/oleObject1.bin", Arc::from(&b"made-up"[..]));
    let presentation = text(&package, "ppt/presentation.xml").replace(
        "</p:sldMasterIdLst>",
        &format!("</p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst>"),
    );
    let rels = text(&package, "ppt/_rels/presentation.xml.rels")
        .replace("</Relationships>", &format!("{prels}</Relationships>"));
    let content = text(&package, CONTENT_TYPES_PART).replace(
        "</Types>",
        &format!(r#"<Default Extension="png" ContentType="image/png"/><Default Extension="bin" ContentType="application/vnd.openxmlformats-officedocument.oleObject"/>{types}</Types>"#),
    );
    package = package
        .with_bytes("ppt/presentation.xml", Arc::from(presentation.into_bytes()))
        .with_bytes("ppt/_rels/presentation.xml.rels", Arc::from(rels.into_bytes()))
        .with_bytes(CONTENT_TYPES_PART, Arc::from(content.into_bytes()));
    if copy {
        let mark = Marker {
            kind: Kind::Changed,
            of: 256,
            save: "made-up-1".into(),
            base: "0123".into(),
        };
        package = ooxml_slides::redline::marker::stored(&package, &format!("ppt/slides/slide{count}.xml"), Some(&mark))
            .unwrap();
    }
    package.save().unwrap()
}

fn stream(bytes: Vec<u8>) -> PptxStream {
    let package = StreamedPackage::open(InMemory(bytes), &Limits::default()).unwrap();
    PptxStream::open(package, ooxml_fonts::testing::repo_office_tables()).unwrap()
}

fn whole(stream: &PptxStream) -> (String, Pass) {
    let mut out = Vec::new();
    let pass = stream.write_markdown(&mut out).unwrap();
    (String::from_utf8(out).unwrap(), pass)
}

#[test]
fn chunks_are_the_whole_reading() {
    let stream = stream(deck(12, Some(7), true));
    let (text, pass) = whole(&stream);
    for size in [1, 7, 100, 1 << 20] {
        let mut chunks = stream.markdown(size);
        let joined: Vec<String> = chunks.by_ref().map(Result::unwrap).collect();
        assert!(joined.iter().all(|c| c.chars().count() <= size));
        assert_eq!(joined.concat(), text);
        assert_eq!(chunks.pass().pictures, pass.pictures);
    }
}

/// The outline's lines of a slide as the conversion writes them, by the listed differences:
/// no id comments (the slide's becomes the label line, the title's goes from the heading);
/// no heading without a title; an empty placeholder's block left out; blank lines as the
/// blocks between leave them.
fn as_converted(outline: &str, label: &str) -> String {
    let mut lines: Vec<String> = vec![label.to_owned(), String::new()];
    for line in outline.lines().skip(1) {
        if line.starts_with("<!--") && line.ends_with("-->") {
            continue;
        }
        if line == "#" {
            continue;
        }
        let line = match line.find(" <!-- ") {
            Some(at) if line.starts_with("# ") => &line[..at],
            _ => line,
        };
        if line.is_empty() && lines.last().is_some_and(String::is_empty) {
            continue;
        }
        lines.push(line.to_owned());
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n") + "\n"
}

#[test]
fn each_slide_is_the_outline_but_for_the_listed_differences() {
    let bytes = deck(12, Some(7), true);
    let stream = stream(bytes.clone());
    let (text, pass) = whole(&stream);
    let deck = Deck::read(Package::open(Arc::from(bytes), &Limits::default()).unwrap()).unwrap();
    let office = ooxml_fonts::testing::repo_office_tables();
    let slides: Vec<&str> = text.split("\n\nSlide ").collect();
    assert_eq!(slides.len(), 11, "the copy left out");
    for (k, entry) in deck.slides().iter().take(11).enumerate() {
        let number = k + 1;
        let mut converted = slides[k].to_owned();
        if k > 0 {
            converted.insert_str(0, "Slide ");
        }
        if !converted.ends_with('\n') {
            converted.push('\n');
        }
        // pictures' titles and embedded objects are the conversion's own
        let converted = converted
            .lines()
            .filter(|l| !l.starts_with("[Embedded object: "))
            .map(|l| match l.strip_prefix("![") {
                Some(_) if l.ends_with("\")") => l[..l.rfind(" \"").unwrap()].to_owned() + ")",
                _ => l.to_owned(),
            })
            .collect::<Vec<_>>();
        let mut dedup: Vec<String> = Vec::new();
        for line in converted {
            if !(line.is_empty() && dedup.last().is_some_and(String::is_empty)) {
                dedup.push(line);
            }
        }
        while dedup.last().is_some_and(String::is_empty) {
            dedup.pop();
        }
        let converted = dedup.join("\n") + "\n";
        let label = if number == 7 {
            "Slide 7 (hidden)".to_owned()
        } else {
            format!("Slide {number}")
        };
        let outline = outline(&deck, &office, &[entry]).unwrap();
        assert_eq!(converted, as_converted(&outline, &label), "slide {number}");
    }
    assert!(
        text.contains("![A made-up chart of \\[sales\\]](ppt/media/image1.png \"Picture 1\")"),
        "{text}"
    );
    assert!(text.contains("[Embedded object: Excel.Sheet.12](ppt/embeddings/oleObject1.bin)"));
    assert!(text.contains("[chart: column; series: Sales; categories: Q1, Q2]"));
    assert!(text.contains("Notes:\n\nSay slide 4 slowly"));
    assert!(!text.contains("<!--"));
    assert_eq!((pass.counters.slides, pass.counters.copies), (11, 1));
}

#[test]
fn copies_are_left_out_and_hidden_slides_labelled() {
    let (text, pass) = whole(&stream(deck(9, Some(2), true)));
    assert!(text.starts_with("Slide 1\n\n# Quarter 1 review\n"));
    assert!(text.contains("\nSlide 2 (hidden)\n\n# Quarter 2 review\n"));
    assert!(!text.contains("Slide 9") && !text.contains("Quarter 9"), "{text}");
    assert_eq!(pass.counters.copies, 1);
    // a marked slide shown again is the deck's like any other: without the copy, slide 9 is
    let (text, _) = whole(&stream(deck(9, None, false)));
    assert!(text.contains("\nSlide 9\n\n# Quarter 9 review\n"));
}

#[test]
fn records_point_at_their_markers() {
    let (text, pass) = whole(&stream(deck(12, None, false)));
    let chars: Vec<char> = text.chars().collect();
    let at = |offset: Option<usize>| chars[offset.unwrap()..].iter().collect::<String>();
    let ordinals: Vec<usize> = pass.pictures.iter().map(|p| p.ordinal).collect();
    assert_eq!(ordinals, (1..=pass.pictures.len()).collect::<Vec<_>>());
    for picture in &pass.pictures {
        let rest = at(picture.offset);
        assert!(rest.starts_with("![") && rest.contains(&picture.target), "{picture:?}");
        assert_eq!(
            picture.heading.as_deref(),
            Some(format!("Quarter {} review", picture.slide).as_str())
        );
    }
    let first = &pass.pictures[0];
    assert_eq!(
        (
            first.slide,
            first.target.as_str(),
            first.rel_id.as_deref(),
            first.title.as_deref()
        ),
        (1, "ppt/media/image1.png", Some("rIdP"), Some("Picture 1"))
    );
    assert_eq!(
        (first.size_emu, first.size_px),
        (Some((1_905_000, 952_500)), Some((200, 100)))
    );
    assert_eq!(
        (first.alt.as_str(), first.source_part.as_str(), first.external),
        ("A made-up chart of [sales]", "ppt/slides/slide1.xml", false)
    );
    let grouped = pass
        .pictures
        .iter()
        .find(|p| p.slide == 5 && p.title.as_deref() == Some("Grouped 5"));
    assert_eq!(grouped.map(|p| p.target.as_str()), Some("ppt/media/shared.png"));
    let [object] = &pass.embedded[..] else {
        panic!("{:?}", pass.embedded)
    };
    assert!(at(object.offset).starts_with("[Embedded object: Excel.Sheet.12]"));
    assert_eq!(
        (
            object.slide,
            object.prog_id.as_str(),
            object.target.as_str(),
            object.heading.as_deref()
        ),
        (
            3,
            "Excel.Sheet.12",
            "ppt/embeddings/oleObject1.bin",
            Some("Quarter 3 review")
        )
    );
}

/// The pieces of `chunks`, each request answered by `answer` as it comes, or held and
/// answered newest first when the reading waits; the text, and the requests in the order
/// they came.
fn read_described(mut chunks: Chunks, in_order: bool) -> (String, Vec<Request>, Pass) {
    let describe = |r: &Request| format!("Description of {} {}", r.kind.name(), r.ordinal);
    let (mut text, mut asked, mut held) = (String::new(), Vec::new(), Vec::new());
    while let Some(piece) = chunks.next_piece() {
        match piece.unwrap() {
            Piece::Text(t) => text.push_str(&t),
            Piece::Request(r, _) => {
                asked.push(r);
                if in_order {
                    chunks.supply(r.kind, r.ordinal, Some(&describe(&r))).unwrap();
                } else {
                    held.push(r);
                }
            }
            Piece::Wait(_) => {
                for r in held.drain(..).rev() {
                    chunks.supply(r.kind, r.ordinal, Some(&describe(&r))).unwrap();
                }
            }
        }
    }
    let pass = chunks.pass();
    (text, asked, pass)
}

#[test]
fn descriptions_come_after_their_markers_in_any_order() {
    let stream = stream(deck(12, None, false));
    let asks = Asks {
        pictures: true,
        embedded: true,
    };
    let ahead = Ahead {
        requests: 3,
        held_bytes: 1 << 20,
    };
    let (text, asked, pass) = read_described(stream.described(64, asks, ahead), true);
    let (other, _, out_of_order) = read_described(stream.described(5, asks, ahead), false);
    assert_eq!(text, other);
    assert_eq!(pass.pictures, out_of_order.pictures);
    assert_eq!(asked.len(), pass.pictures.len() + pass.embedded.len());
    assert!(out_of_order.counters.outstanding_peak <= 3);
    assert!(text.contains(
        "![A made-up chart of \\[sales\\]](ppt/media/image1.png \"Picture 1\")\n\nDescription of picture 1\n\n"
    ));
    assert!(text.contains("(ppt/embeddings/oleObject1.bin)\n\nDescription of embedded 1\n\n"));
    let chars: Vec<char> = text.chars().collect();
    for picture in &pass.pictures {
        let rest: String = chars[picture.offset.unwrap()..].iter().collect();
        assert!(rest.starts_with("![") && rest.contains(&format!("Description of picture {}", picture.ordinal)));
    }
    // nothing asked: the plain reading, no request
    let (plain, asked, _) = read_described(stream.described(64, Asks::default(), ahead), true);
    assert_eq!((plain, asked.len()), (whole(&stream).0, 0));
    let mut chunks = stream.described(64, asks, ahead);
    let first = loop {
        if let Piece::Request(r, _) = chunks.next_piece().unwrap().unwrap() {
            break r;
        }
    };
    assert!(chunks.supply(Described::Picture, 99, None).is_err());
    chunks.supply(first.kind, first.ordinal, None).unwrap();
    assert!(chunks.supply(first.kind, first.ordinal, None).is_err(), "answered once");
}

#[test]
fn the_package_refusals_and_limits_are_the_streamed_package_s() {
    let office = ooxml_fonts::testing::repo_office_tables;
    let compound = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1].repeat(64);
    assert!(StreamedPackage::open(InMemory(compound), &Limits::default()).is_err());
    let mut limits = Limits::default();
    limits.zip.max_entries = 10;
    let refused = StreamedPackage::open(InMemory(deck(3, None, false)), &limits).unwrap_err();
    assert!(matches!(refused, StreamError::Limit { .. }), "{refused:?}");
    // a part over the XML limits is refused when its slide is read
    let mut limits = Limits::default();
    limits.xml.max_text_len = 8;
    let package = StreamedPackage::open(InMemory(deck(3, None, false)), &limits).unwrap();
    let error = PptxStream::open(package, office()).map(|s| s.write_markdown(&mut Vec::new()));
    assert!(matches!(
        error,
        Err(PptxStreamError::Package(_)) | Ok(Err(PptxStreamError::Package(_)))
    ));
    // a package whose main part is a workbook's
    let bytes = deck(2, None, false);
    let package = Package::open(Arc::from(bytes), &Limits::default()).unwrap();
    let types = String::from_utf8(package.read(CONTENT_TYPES_PART).unwrap().unwrap().to_vec())
        .unwrap()
        .replace("presentationml.presentation.main+xml", "spreadsheetml.sheet.main+xml");
    let other = package
        .with_bytes(CONTENT_TYPES_PART, Arc::from(types.into_bytes()))
        .save()
        .unwrap();
    let package = StreamedPackage::open(InMemory(other), &Limits::default()).unwrap();
    let refused = PptxStream::open(package, office()).unwrap_err();
    assert!(matches!(refused, PptxStreamError::NotDeck(_)), "{refused}");
}

/// The numbers: with `PPTX_STREAM_MAKE=<path>:<slides>`, writes a made-up deck; with
/// `PPTX_STREAM_READ=<path>`, streams it from the file to nothing (`PPTX_STREAM_OPEN=1`:
/// opens it only). Run in release under `/usr/bin/time -l`, one process per reading.
#[test]
#[ignore = "a measurement: run by hand"]
fn measure() {
    if let Ok(make) = std::env::var("PPTX_STREAM_MAKE") {
        let (path, count) = make.rsplit_once(':').unwrap();
        std::fs::write(path, deck(count.parse().unwrap(), Some(2), true)).unwrap();
    }
    if let Ok(path) = std::env::var("PPTX_STREAM_READ") {
        let file = std::fs::File::open(path).unwrap();
        let package = StreamedPackage::open(file, &Limits::default()).unwrap();
        let stream = PptxStream::open(package, ooxml_fonts::testing::repo_office_tables()).unwrap();
        if std::env::var("PPTX_STREAM_OPEN").is_err() {
            let pass = stream.write_markdown(&mut std::io::sink()).unwrap();
            eprintln!("{:?} pictures {}", pass.counters, pass.pictures.len());
        }
    }
}
