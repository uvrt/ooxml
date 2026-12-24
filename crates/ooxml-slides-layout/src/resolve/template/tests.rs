#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! pptx2svg 0.3.10's template-view cases (`tests/test_templates.py`) on its frozen sample, with
//! made-up edits: a decoration on the master, a layout that hides the master's shapes, a
//! layout background, an empty placeholder.

use super::*;
use crate::faces::{deck_measure, FaceMemo};
use crate::fields::Clock;
use crate::fit::Fitting;
use crate::resolve::{Element, Kind, Paint};
use ooxml_drawingml::resolve::Resolved;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Sheet;
use std::sync::Arc;

/// pptx2svg's frozen sample: layout L2 "Title and Content", L7 "Blank", master M0 unnamed
/// (its theme "Office Theme").
const SAMPLE: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
const CONTENT: &str = "ppt/slideLayouts/slideLayout2.xml";

/// A made-up decoration: a full-width band in a colour nothing else in the deck uses.
const BAND: &str = concat!(
    r#"<p:sp><p:nvSpPr><p:cNvPr id="90" name="Band"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>"#,
    r#"<p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="9144000" cy="228600"/></a:xfrm>"#,
    r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#,
    r#"<a:solidFill><a:srgbClr val="12AB34"/></a:solidFill></p:spPr></p:sp>"#,
);

fn deck(edits: &[(&str, &str, &str)]) -> Deck {
    let mut package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    for &(part, old, new) in edits {
        let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
        assert!(text.contains(old), "{old}");
        package = package.with_bytes(part, Arc::from(text.replacen(old, new, 1).into_bytes()));
    }
    Deck::read(package).unwrap()
}

fn band_on_master() -> (&'static str, &'static str, String) {
    (MASTER, "</p:spTree>", format!("{BAND}</p:spTree>"))
}

fn view(deck: &Deck, key: Sheet) -> ResolvedTemplate {
    let template = deck.template(&key).unwrap().unwrap();
    resolve_template(deck, ooxml_fonts::testing::repo_office(), &template)
        .unwrap()
        .unwrap()
}

fn named<'v>(view: &'v ResolvedTemplate, name: &str) -> Option<&'v Element> {
    view.view.elements.iter().find(|e| e.info.name.as_deref() == Some(name))
}

fn text(element: &Element) -> String {
    let Kind::Shape(look) = &element.kind else {
        panic!("not a shape: {element:?}");
    };
    look.text
        .iter()
        .flat_map(|b| &b.paragraphs)
        .flat_map(|p| &p.runs)
        .map(|r| r.text.as_str())
        .collect()
}

fn hex(paint: Option<&Paint>) -> String {
    match paint.map(|p| &p.fill) {
        Some(Resolved::Solid(c)) => c.hex().to_uppercase(),
        other => panic!("not solid: {other:?}"),
    }
}

#[test]
fn a_layout_view_lists_every_placeholder_last_with_its_prompt() {
    let deck = deck(&[]);
    let view = view(&deck, Sheet::Layout(2));
    assert_eq!(view.kind, TemplateKind::Layout);
    assert_eq!(view.template.name, "Title and Content");
    assert_eq!(view.template.part, CONTENT);
    assert_eq!(view.view.id, 0);
    let elements = &view.view.elements;
    // the placeholders are the last members, in the layout's order
    let first = elements.len() - view.placeholders.len();
    assert_eq!(view.placeholders, (first..elements.len()).collect::<Vec<_>>());
    let kinds: Vec<_> = view
        .placeholders
        .iter()
        .map(|&i| elements[i].placeholder.clone().unwrap())
        .collect();
    let expected = [
        ("title", None),
        ("obj", Some(1)),
        ("dt", Some(10)),
        ("ftr", Some(11)),
        ("sldNum", Some(12)),
    ];
    assert_eq!(
        kinds,
        expected.map(|(t, i)| (t.to_owned(), i)).to_vec(),
        "a content placeholder is obj"
    );
    assert!(elements.iter().all(|e| e.layer != Layer::Slide));
    assert!(view.placeholders.iter().all(|&i| elements[i].layer == Layer::Layout));
    // the prompts, in the text a slide's placeholder there inherits from
    assert_eq!(
        text(&elements[view.placeholders[0]]),
        "Click to edit Master title style"
    );
    assert!(text(&elements[view.placeholders[1]]).contains("Second level"));
}

#[test]
fn the_masters_shapes_show_on_a_layout_unless_it_hides_them() {
    let (part, old, new) = band_on_master();
    let shown = view(&deck(&[(part, old, &new)]), Sheet::Layout(2));
    let band = named(&shown, "Band").unwrap();
    assert_eq!(band.layer, Layer::Master);
    assert!(shown.view.show_master_shapes);
    // the master's placeholders never show on a layout: it has its own
    assert!(shown.view.elements.iter().filter(|e| e.layer == Layer::Master).count() == 1);

    let hidden = view(
        &deck(&[
            (part, old, &new),
            (CONTENT, "<p:sldLayout ", r#"<p:sldLayout showMasterSp="0" "#),
        ]),
        Sheet::Layout(2),
    );
    assert!(named(&hidden, "Band").is_none());
    assert!(!hidden.view.show_master_shapes);
}

#[test]
fn a_master_view_shows_its_own_shapes_and_placeholders() {
    let (part, old, new) = band_on_master();
    let view = view(&deck(&[(part, old, &new)]), Sheet::Master(0));
    assert_eq!(view.kind, TemplateKind::Master);
    // the sample's master has no cSld name: its theme's
    assert_eq!(view.template.name, "Office Theme");
    assert_eq!(named(&view, "Band").unwrap().layer, Layer::Master);
    let kinds: Vec<_> = view
        .placeholders
        .iter()
        .map(|&i| view.view.elements[i].placeholder.clone().unwrap().0)
        .collect();
    assert_eq!(kinds, ["title", "body", "dt", "ftr", "sldNum"]);
    assert_eq!(
        text(&view.view.elements[view.placeholders[0]]),
        "Click to edit Master title style"
    );
}

#[test]
fn a_layout_background_is_its_own_else_its_masters() {
    let plain = view(&deck(&[]), Sheet::Layout(2));
    let master = view(&deck(&[]), Sheet::Master(0));
    assert_eq!(
        plain.view.background.as_ref().map(|p| &p.fill),
        master.view.background.as_ref().map(|p| &p.fill)
    );

    let filled = view(
        &deck(&[(
            CONTENT,
            r#"<p:cSld name="Title and Content">"#,
            concat!(
                r#"<p:cSld name="Title and Content"><p:bg><p:bgPr><a:solidFill>"#,
                r#"<a:srgbClr val="FEDCBA"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#
            ),
        )]),
        Sheet::Layout(2),
    );
    assert_eq!(hex(filled.view.background.as_ref()), "#FEDCBA");
    assert_eq!(filled.view.background.unwrap().part, CONTENT);
}

#[test]
fn an_empty_placeholder_is_kept_and_a_hidden_shape_is_not() {
    let hidden_band = BAND.replace(r#"name="Band"/>"#, r#"name="Band" hidden="1"/>"#);
    let view = view(
        &deck(&[
            (CONTENT, "<a:t>Click to edit Master title style</a:t>", "<a:t></a:t>"),
            (CONTENT, "</p:spTree>", &format!("{hidden_band}</p:spTree>")),
        ]),
        Sheet::Layout(2),
    );
    assert_eq!(view.placeholders.len(), 5);
    assert_eq!(text(&view.view.elements[view.placeholders[0]]), "");
    assert!(named(&view, "Band").is_none());
}

#[test]
fn a_slide_number_field_shows_its_own_text_on_a_template() {
    let deck = deck(&[]);
    let view = view(&deck, Sheet::Layout(7));
    let measure = deck_measure(
        &FaceMemo::default().resolver(&deck, ooxml_fonts::testing::repo_office()),
        ooxml_fonts::testing::repo_office(),
    );
    let fitting = Fitting::template(
        &deck,
        &view,
        Clock::from_unix(0),
        &measure,
        ooxml_fonts::testing::repo_office(),
    );
    assert_eq!(fitting.parts.layout, Some("ppt/slideLayouts/slideLayout7.xml"));
    assert_eq!(fitting.parts.master, Some(MASTER));
    assert_eq!(fitting.parts.slide, None);
    let number = view
        .placeholders
        .iter()
        .map(|&i| &view.view.elements[i])
        .find(|e| e.placeholder.as_ref().is_some_and(|(t, _)| t == "sldNum"))
        .unwrap();
    let Kind::Shape(look) = &number.kind else {
        panic!("not a shape");
    };
    let body = fitting.drawable(look.text.as_ref().unwrap(), Layer::Layout);
    let shown: String = body
        .paragraphs
        .iter()
        .flat_map(|p| &p.runs)
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(shown, "\u{2039}#\u{203a}");

    // on a slide, its number
    let entry = &deck.slides()[0];
    let on_slide = Fitting::new(
        &deck,
        entry,
        Clock::from_unix(0),
        &measure,
        ooxml_fonts::testing::repo_office(),
    );
    assert_eq!(on_slide.slide_number, Some(1));
}

#[test]
fn a_part_that_is_no_layout_or_master_has_no_view() {
    let deck = deck(&[]);
    let mut template = deck.template(&Sheet::Layout(2)).unwrap().unwrap();
    template.part = deck.slides()[0].part.clone();
    assert!(resolve_template(&deck, ooxml_fonts::testing::repo_office(), &template)
        .unwrap()
        .is_none());
}
