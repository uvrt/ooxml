#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::provenance::tags::without_prefixed;
use crate::redline::copy::TOOLS_TAGS;
use crate::Deck;
use ooxml_opc::Limits;
use std::sync::Arc;

/// pptx2svg's frozen sample.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";
const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

fn sample() -> Sample {
    Sample {
        id: 300,
        creation: Some("7".to_owned()),
        elsewhere: false,
    }
}

/// A slide whose shapes are `shapes`.
fn slide(shapes: &str) -> Package {
    let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let xml = format!(
        r#"<p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    package.with_bytes(SLIDE, Arc::from(xml.into_bytes()))
}

fn shape(id: usize, properties: &str, runs: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="S"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{properties}</p:spPr><p:txBody><a:bodyPr/><a:p>{runs}</a:p></p:txBody></p:sp>"#
    )
}

/// The records the deck's first slide keeps, and its id.
fn read(package: &Package) -> Vec<Record> {
    let deck = Deck::read(package.clone()).unwrap();
    let entry = deck.slides().iter().find(|s| s.part == SLIDE).unwrap();
    records(&deck, entry).0
}

fn id() -> u32 {
    let deck = Deck::read(slide("")).unwrap();
    deck.slides().iter().find(|s| s.part == SLIDE).unwrap().id
}

fn look(package: &Package) -> Look {
    Look::of(package.tree(SLIDE).unwrap().unwrap().root(), package, SLIDE)
}

fn solid(colour: &str) -> String {
    format!("<a:solidFill>{colour}</a:solidFill>")
}

#[test]
fn a_colour_is_what_is_written_and_a_gradient_is_whole() {
    let run = |fill: &str, text: &str| format!("<a:r><a:rPr>{fill}</a:rPr><a:t>{text}</a:t></a:r>");
    let red = solid(r#"<a:srgbClr val="ff0000"/>"#);
    let theme = solid(r#"<a:schemeClr val="accent1"/>"#);
    let stops = |second: &str| {
        format!(
            r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="{second}"/></a:gs></a:gsLst></a:gradFill>"#
        )
    };
    let shapes = [
        shape(
            2,
            &format!("{red}<a:ln w=\"5\">{theme}</a:ln>"),
            &(run(&theme, "a") + &run("", "b") + &run(&theme, "c") + &run(&red, " ")),
        ),
        shape(3, "<a:noFill/>", ""),
        shape(4, "<a:grpFill/>", ""),
        shape(5, &stops("00FF00"), ""),
        shape(6, &stops("0000FF"), ""),
        shape(
            7,
            &solid(r#"<a:schemeClr val="accent1"><a:lumMod val="75000"/></a:schemeClr>"#),
            "",
        ),
        shape(8, "", ""),
        shape(9, "", ""),
        shape(9, "", ""),
    ];
    let look = look(&slide(&shapes.concat()));
    let fill = |id: &str| match look.get(id).unwrap() {
        Painted::Shape(c) => c.fill.clone(),
        Painted::Table(_) => unreachable!(),
    };
    let first = Colours {
        fill: "FF0000".to_owned(),
        line: "accent1".to_owned(),
        text: vec!["accent1".to_owned(), String::new()],
    };
    assert_eq!(look.get("2"), Some(&Painted::Shape(first)));
    assert_eq!([fill("3"), fill("4"), fill("8")], ["none", "group", ""]);
    let whole = [fill("5"), fill("6"), fill("7")];
    assert!(whole.iter().all(|w| w.starts_with('~') && w.len() == 13), "{whole:?}");
    assert!(whole[0] != whole[1] && whole[0] != whole[2]);
    // an id two shapes have names neither
    assert!(look.get("9").is_none());
}

#[test]
fn a_record_is_read_as_it_was_kept_and_holds_no_text() {
    let cell = |fill: &str| {
        format!(
            r#"<a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Secret</a:t></a:r></a:p></a:txBody><a:tcPr>{fill}</a:tcPr></a:tc>"#
        )
    };
    let red = solid(r#"<a:srgbClr val="FF0000"/>"#);
    let row = format!("<a:tr h=\"1\">{}{}</a:tr>", cell(&red), cell(""));
    let table = format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="3" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm/><a:graphic><a:graphicData uri="t"><a:tbl><a:tblGrid/>{row}{row}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    );
    let text = "<a:r><a:t>Secret</a:t></a:r>";
    let package = slide(&(shape(2, &red, text) + &table));
    let look = look(&package);
    let pairs = [("2", "12"), ("3", "3"), ("8", "8")].map(|(a, b)| (a.to_owned(), b.to_owned()));
    let record = Record::new(sample(), &look, &pairs);
    // a sample of the same id told apart by its creation id, also by having none, and a third
    let other = |id: u32, creation: Option<&str>| {
        Record::new(
            Sample {
                id,
                creation: creation.map(str::to_owned),
                elsewhere: false,
            },
            &look,
            &pairs,
        )
    };
    let others = [
        other(300, None),
        other(300, Some("8")),
        other(301, None),
        other(302, None),
    ];
    let kept = recorded(&package, (id(), SLIDE), &record, &others)
        .unwrap()
        .package
        .unwrap();
    let found = read(&kept);
    assert_eq!(found, [record, others[0].clone(), others[1].clone()]);
    assert_eq!(
        (
            found[0].base("2", "12"),
            found[0].base("2", "2"),
            found[0].base("8", "8")
        ),
        (look.get("2"), None, None)
    );
    let tag = slide_value(&kept, SLIDE, SAMPLE_TAG).unwrap().unwrap();
    assert!(!tag.contains("Secret"), "{tag}");
    assert_eq!(other_tags(&kept, SLIDE), []);
    // a redline copy drops it with the tools' other tags
    let off = without_prefixed(&kept, SLIDE, TOOLS_TAGS).unwrap();
    assert!(read(&off).is_empty() && !off.part_names().iter().any(|n| n.starts_with("ppt/tags/")));
}

#[test]
fn a_record_past_its_limit_drops_the_oldest_then_is_not_kept() {
    let many = |count: usize| {
        let shapes: String = (2..count + 2)
            .map(|n| shape(n, &solid(&format!(r#"<a:srgbClr val="{n:06X}"/>"#)), ""))
            .collect();
        let package = slide(&shapes);
        let look = look(&package);
        let pairs: Vec<(String, String)> = (2..count + 2).map(|n| (n.to_string(), n.to_string())).collect();
        (package, move |id: u32| {
            Record::new(Sample { id, ..sample() }, &look, &pairs)
        })
    };
    let (package, record) = many(1000);
    let kept = recorded(&package, (id(), SLIDE), &record(300), &[record(301)])
        .unwrap()
        .package
        .unwrap();
    assert_eq!(read(&kept).len(), 1);
    assert!(slide_value(&kept, SLIDE, SAMPLE_TAG).unwrap().unwrap().len() <= LIMIT);
    let (package, record) = many(3000);
    assert!(recorded(&package, (id(), SLIDE), &record(300), &[])
        .unwrap()
        .package
        .is_none());
    let tagged = slide_stored(&package, SLIDE, SAMPLE_TAG, Some("old"))
        .unwrap()
        .package
        .unwrap();
    let off = recorded(&tagged, (id(), SLIDE), &record(300), &[])
        .unwrap()
        .package
        .unwrap();
    assert_eq!(slide_value(&off, SLIDE, SAMPLE_TAG).unwrap(), None);
}

#[test]
fn a_slide_of_placeholders_that_states_no_colour_keeps_none() {
    let placeholder = |fill: &str| shape(2, fill, "").replace("<p:nvPr/>", r#"<p:nvPr><p:ph type="title"/></p:nvPr>"#);
    assert!(
        copied(&slide(&placeholder("")), (id(), SLIDE), sample(), Default::default())
            .unwrap()
            .is_none()
    );
    assert!(copied(
        &slide(&placeholder("<a:noFill/>")),
        (id(), SLIDE),
        sample(),
        Default::default()
    )
    .unwrap()
    .is_some());
    // a shape of its own without a colour is recorded as stating none
    let kept = copied(&slide(&shape(2, "", "")), (id(), SLIDE), sample(), Default::default())
        .unwrap()
        .unwrap();
    let read = read(&kept.package.unwrap());
    assert!(matches!(read[0].base("2", "2"), Some(Painted::Shape(c)) if c.fill.is_empty()));
}

#[test]
fn a_record_too_long_for_its_numbers_keeps_the_colours() {
    let red = solid(r#"<a:srgbClr val="FF0000"/>"#);
    let boxed =
        |n: usize| format!(r#"<a:xfrm><a:off x="{n}" y="12345678"/><a:ext cx="1234567" cy="1234567"/></a:xfrm>{red}"#);
    for (count, numbers) in [(200, true), (700, false)] {
        let shapes: String = (2..count + 2).map(|n| shape(n, &boxed(n), "")).collect();
        let package = slide(&shapes);
        let kept = copied(&package, (id(), SLIDE), sample(), Default::default())
            .unwrap()
            .unwrap();
        let found = read(&kept.package.unwrap());
        assert_eq!((found.len(), found[0].shapes().count()), (1, count));
        assert_eq!(found[0].placed("2", "2").is_some(), numbers, "{count}");
    }
}

#[test]
fn a_creation_id_is_where_powerpoint_has_it_and_an_old_one_moves_there() {
    use crate::slide_list::{creation_id_of, with_creation_id_from};
    let ext = |id: u32| {
        format!(
            r#"<p:extLst><p:ext uri="{{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}}"><p14:creationId xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" val="{id}"/></p:ext></p:extLst>"#
        )
    };
    let made = |inside: &str, outside: &str| {
        let package = slide("");
        let xml = String::from_utf8(package.read(SLIDE).unwrap().unwrap().to_vec()).unwrap();
        let xml = xml.replace("</p:cSld>", &format!("{inside}</p:cSld>{outside}"));
        package.with_bytes(SLIDE, Arc::from(xml.into_bytes()))
    };
    let of = |p: &Package| creation_id_of(p.tree(SLIDE).unwrap().unwrap().root());
    let (seven, eight) = (ext(7), ext(8));
    for (inside, outside, read) in [
        ("", "", None),
        (&*seven, "", Some("7")),
        ("", &*eight, Some("8")),
        (&*seven, &*eight, Some("7")),
    ] {
        let package = made(inside, outside);
        assert_eq!(of(&package).as_deref(), read);
        let renewed = with_creation_id_from(&package, SLIDE, b"seed", true).unwrap();
        let xml = String::from_utf8(renewed.read(SLIDE).unwrap().unwrap().to_vec()).unwrap();
        // one, inside p:cSld
        assert_eq!(xml.matches("creationId ").count(), 1, "{xml}");
        assert!(xml.find("creationId ") < xml.find("</p:cSld>"), "{xml}");
        assert!(of(&renewed).is_some() && of(&renewed).as_deref() != read);
    }
}
