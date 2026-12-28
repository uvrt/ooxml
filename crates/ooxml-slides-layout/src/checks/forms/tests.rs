#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::checks::tests::{report_of, SAMPLE};
use crate::items::items_of;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use std::sync::Arc;

const PT: i64 = 12_700;

/// A shape of `geometry` at `x`, `y`, `w` by `h` points, its look and body as given.
fn shape(id: usize, geometry: &str, [x, y, w, h]: [i64; 4], look: &str, text: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"s{id}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm>\
         <a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"{geometry}\"><a:avLst/>\
         </a:prstGeom>{look}</p:spPr><p:txBody><a:bodyPr wrap=\"none\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"/>\
         <a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\" sz=\"1200\"><a:latin typeface=\"Calibri\"/></a:rPr>\
         <a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>",
        x * PT,
        y * PT,
        w * PT,
        h * PT
    )
}

/// The sample's first slide with `shapes` on it, over `background`.
fn deck(background: &str, shapes: &str) -> Deck {
    let slide = format!(
        "<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:cSld>{background}<p:spTree>\
         <p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}\
         </p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    Deck::read(package.with_bytes("ppt/slides/slide1.xml", Arc::from(slide.into_bytes()))).unwrap()
}

fn outlined(colour: &str) -> String {
    format!("<a:noFill/><a:ln w=\"25400\"><a:solidFill><a:srgbClr val=\"{colour}\"/></a:solidFill></a:ln>")
}

/// Fifty rings, each with a text across it: only the pairs that meet are looked at, and each once.
#[test]
fn many_forms_and_texts_are_held_against_each_other_only_where_they_meet() {
    let mut shapes = String::new();
    for n in 0..50 {
        let (x, y) = ((n % 10) * 65 + 5, (n / 10) * 90 + 10);
        let id = usize::try_from(n).unwrap();
        shapes += &shape(id + 2, "ellipse", [x, y, 50, 50], &outlined("C00000"), "");
        shapes += &shape(id + 102, "rect", [x + 5, y + 18, 40, 14], "<a:noFill/>", "Step names");
    }
    let deck = deck("", &shapes);
    let (told, looked) = report_of(&deck, |fitting, slide, sheet, texts, tables| {
        let items = items_of(fitting, slide, sheet, texts, tables);
        let forms = Forms::new(slide, sheet, &items, texts);
        let told: usize = (0..items.len()).map(|at| forms.through(at).len()).sum();
        (told, forms.looked.get())
    });
    assert_eq!(told, 50);
    // a ring is 65 points and more; every pair would be 160,000
    assert!(looked <= 50 * 80, "{looked}");
}

/// What a line has behind it: a light one is told on white, one that cannot be seen is not; over a
/// gradient it is told where it stands out from one of its colours, over a pattern (or a picture),
/// whose colour is not known, always.
#[test]
fn a_line_is_told_unless_it_cannot_be_seen_on_what_is_behind_it() {
    let told = |background: &str, colour: &str| {
        let shapes = shape(2, "ellipse", [100, 100, 200, 200], &outlined(colour), "")
            + &shape(3, "rect", [270, 190, 80, 14], "<a:noFill/>", "Collect the forms");
        let found = crate::checks::tests::report(&deck(background, &shapes), 0).0.problems;
        found
            .iter()
            .filter(|p| {
                matches!(
                    p,
                    crate::checks::Problem::Overlap {
                        detail: Overlap::Line,
                        ..
                    }
                )
            })
            .count()
    };
    let page = |fill: &str| format!("<p:bg><p:bgPr>{fill}<a:effectLst/></p:bgPr></p:bg>");
    let colour = |hex: &str| format!("<a:srgbClr val=\"{hex}\"/>");
    let white = page(&format!("<a:solidFill>{}</a:solidFill>", colour("FFFFFF")));
    assert_eq!([told(&white, "D9D9D9"), told(&white, "FAFAFA")], [1, 0]);
    let gradient = page(&format!(
        "<a:gradFill><a:gsLst><a:gs pos=\"0\">{}</a:gs><a:gs pos=\"100000\">{}</a:gs></a:gsLst><a:lin ang=\"0\"/></a:gradFill>",
        colour("FFFFFF"),
        colour("156082")
    ));
    assert_eq!(told(&gradient, "FAFAFA"), 1);
    let pattern = page(&format!(
        "<a:pattFill prst=\"pct5\"><a:fgClr>{0}</a:fgClr><a:bgClr>{0}</a:bgClr></a:pattFill>",
        colour("FFFFFF")
    ));
    assert_eq!(told(&pattern, "FAFAFA"), 1);
}

/// A turned shape over a placeholder is told where it reaches it as drawn, a picture's frame
/// included, and not where only its upright box does.
#[test]
fn a_turned_shape_is_over_a_placeholder_only_where_it_is_drawn() {
    let title = shape(
        2,
        "rect",
        [100, 100, 200, 60],
        "<a:noFill/>",
        "Collect the forms of the year",
    )
    .replace("<p:nvPr/>", "<p:nvPr><p:ph type=\"title\"/></p:nvPr>");
    let picture = "<p:pic><p:nvPicPr><p:cNvPr id=\"2\" name=\"p\"/><p:cNvPicPr/><p:nvPr><p:ph idx=\"1\"/></p:nvPr></p:nvPicPr>\
         <p:blipFill/><p:spPr><a:xfrm><a:off x=\"1270000\" y=\"1270000\"/><a:ext cx=\"2540000\" cy=\"762000\"/></a:xfrm>\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>";
    let fill = "<a:solidFill><a:srgbClr val=\"156082\"/></a:solidFill>";
    // a bar turned by 45 degrees, its upper left corner's box over the end of what it is held against
    let bar = |x: i64, y: i64, look: &str| {
        shape(3, "rect", [x, y, 200, 20], look, "").replace("<a:xfrm>", "<a:xfrm rot=\"2700000\">")
    };
    let told = |under: &str, bar: String| {
        let found = crate::checks::tests::report(&deck("", &(under.to_owned() + &bar)), 0)
            .0
            .problems;
        let placeholder = |p: &&crate::checks::Problem| {
            matches!(
                p,
                crate::checks::Problem::Overlap {
                    detail: Overlap::Placeholder,
                    ..
                }
            )
        };
        found.iter().filter(placeholder).count()
    };
    for under in [title.as_str(), picture] {
        assert_eq!(
            told(under, bar(10, 180, fill)),
            0,
            "under the left end, its box over it"
        );
        assert_eq!(told(under, bar(100, 120, fill)), 1, "through it");
    }
}

/// A turned arrow in the empty part of a content placeholder is not over its text; one at the letters is.
#[test]
fn a_turned_arrow_is_held_against_a_placeholders_letters() {
    let words = "Copy the forms of the year";
    let content = shape(2, "rect", [100, 100, 300, 80], "<a:noFill/>", words)
        .replace("<p:nvPr/>", "<p:nvPr><p:ph idx=\"1\"/></p:nvPr>")
        // (an empty paragraph after the text is part of its area)
        .replace("</a:p></p:txBody>", "</a:p><a:p/><a:p/></p:txBody>");
    let fill = "<a:solidFill><a:srgbClr val=\"156082\"/></a:solidFill>";
    let told = |y: i64, turn: &str| {
        let arrow = shape(3, "rightArrow", [230, y, 40, 24], fill, "").replace("<a:xfrm>", turn);
        let found = crate::checks::tests::report(&deck("", &(content.clone() + &arrow)), 0);
        found.0.problems.len()
    };
    let turned = "<a:xfrm rot=\"2700000\">";
    // (an upright one is judged by the text's whole area, as before)
    assert_eq!([told(128, turned), told(96, turned), told(128, "<a:xfrm>")], [0, 1, 1]);
}
