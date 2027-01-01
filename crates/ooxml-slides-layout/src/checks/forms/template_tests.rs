//! The slide's shapes over the texts of its layout and master, on made-up templates.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::template::OnTemplate;
use super::Forms;
use crate::checks::tests::{report_of, SAMPLE};
use crate::checks::Overlap::{Line, Text};
use crate::items::items_of;
use crate::resolve::Layer;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use std::sync::Arc;

const NAMES: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
const MAP: &str = "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" \
     accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>";
const SIZE: (f64, f64) = (12_192_000.0, 6_858_000.0);
const WORDS: &str = "Copyright 2026 Example";
const DATE: &str = "type=\"dt\" idx=\"10\"";
/// A paragraph without text.
const NONE: &str = "<a:p/>";
/// Left, top, width and height, points.
pub(super) type At = [i64; 4];

fn colour(hex: &str) -> String {
    format!("<a:solidFill><a:srgbClr val=\"{hex}\"/></a:solidFill>")
}

/// An outline without a fill.
pub(super) fn edge() -> String {
    format!("<a:noFill/><a:ln w=\"12700\">{}</a:ln>", colour("C00000"))
}

fn frame(at: At) -> String {
    let [x, y, w, h] = at.map(|v| v * 12_700);
    format!("<a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm>")
}

/// A shape of the geometry `form`, drawn with `look`, holding `text` (no insets).
pub(super) fn shape(form: &str, at: At, look: &str, text: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"9\" name=\"s\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}\
         <a:prstGeom prst=\"{form}\"><a:avLst/></a:prstGeom>{look}</p:spPr><p:txBody>\
         <a:bodyPr wrap=\"none\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"/><a:lstStyle/>{text}</p:txBody></p:sp>",
        frame(at)
    )
}

/// A paragraph of `size` points, in `look`.
pub(super) fn words(size: i64, look: &str, text: &str) -> String {
    let look = format!("{look}<a:latin typeface=\"Calibri\"/>");
    format!("<a:p><a:r><a:rPr lang=\"en-US\" sz=\"{size}00\">{look}</a:rPr><a:t>{text}</a:t></a:r></a:p>")
}

pub(super) fn text(at: At, size: i64, text: &str) -> String {
    shape("rect", at, "<a:noFill/>", &words(size, "", text))
}

fn filled(at: At, hex: &str) -> String {
    shape("rect", at, &colour(hex), NONE)
}

pub(super) fn card(at: At) -> String {
    filled(at, "156082")
}

/// The card `part` percent opaque.
pub(super) fn tint(at: At, part: i64) -> String {
    let alpha = format!("><a:alpha val=\"{part}000\"/></a:srgbClr></a:solidFill>");
    card(at).replacen("/></a:solidFill>", &alpha, 1)
}

pub(super) fn picture(at: At) -> String {
    format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"9\" name=\"p\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill/><p:spPr>{}\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
        frame(at)
    )
}

/// `shape` as the placeholder `ph` says.
fn placeholder(shape: &str, ph: &str) -> String {
    shape.replace("<p:nvPr/>", &format!("<p:nvPr><p:ph {ph}/></p:nvPr>"))
}

pub(super) fn graphic(at: At, uri: &str, data: &str) -> String {
    let frame = frame(at).replace("a:xfrm", "p:xfrm");
    format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"9\" name=\"g\"/><p:cNvGraphicFramePr/><p:nvPr/>\
         </p:nvGraphicFramePr>{frame}<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/{uri}\">\
         {data}</a:graphicData></a:graphic></p:graphicFrame>"
    )
}

/// A table of one column and `rows` rows of 30 points, its cells drawn with `look`.
pub(super) fn table([x, y, w]: [i64; 3], rows: i64, look: &str) -> String {
    let body = format!("<a:txBody><a:bodyPr/><a:lstStyle/>{}</a:txBody>", words(12, "", "Row"));
    let row = format!("<a:tr h=\"381000\"><a:tc>{body}<a:tcPr>{look}</a:tcPr></a:tc></a:tr>");
    let grid = format!("<a:tblGrid><a:gridCol w=\"{}\"/></a:tblGrid>", w * 12_700);
    let rows_of = row.repeat(usize::try_from(rows).unwrap());
    let data = format!("<a:tbl><a:tblPr/>{grid}{rows_of}</a:tbl>");
    graphic([x, y, w, 30 * rows], "table", &data)
}

/// A slide on a layout and its master, by the shapes on each and what else the slide and the layout say.
#[derive(Clone)]
pub(super) struct Made([String; 3], [&'static str; 2]);

pub(super) fn made(slide: &str, layout: &str, master: &str) -> Made {
    Made([slide, layout, master].map(str::to_owned), [""; 2])
}

/// `slide` over the copyright line at the foot of its layout: 94 points wide, its letters 508 to 513.
fn on_line(slide: &str) -> Made {
    made(slide, &text([40, 505, 300, 11], 9, WORDS), "")
}

impl Made {
    /// With `showMasterSp="0"` on the slide (0) or the layout (1).
    fn hiding(mut self, on: usize) -> Made {
        self.1[on] = "showMasterSp=\"0\"";
        self
    }

    pub(super) fn deck(&self) -> Deck {
        let Made([slide, layout, master], [on_slide, on_layout]) = self;
        let mut package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
        for (part, tag, hides, shapes, last) in [
            ("slides/slide1", "sld", *on_slide, slide, ""),
            ("slideLayouts/slideLayout1", "sldLayout", *on_layout, layout, ""),
            ("slideMasters/slideMaster1", "sldMaster", "", master, MAP),
        ] {
            let xml = format!(
                "<p:{tag} {NAMES} {hides}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/>\
                 <p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld>{last}</p:{tag}>"
            );
            package = package.with_bytes(&format!("ppt/{part}.xml"), Arc::from(xml.into_bytes()));
        }
        Deck::read(package).unwrap()
    }

    fn told(&self) -> Vec<OnTemplate> {
        report_of(&self.deck(), |fitting, slide, sheet, texts, tables| {
            let items = items_of(slide, sheet, texts, tables);
            Forms::new(fitting, slide, sheet, &items, texts).over_template(SIZE)
        })
    }
}

/// A table of thirteen rows, from 130 to 520 points, over the line.
#[test]
fn a_table_over_the_copyright_line_is_told_with_where_the_line_is() {
    for look in [String::new(), colour("E8F0F4")] {
        let found = on_line(&table([40, 130, 880], 13, &look)).told();
        assert_eq!(found.len(), 1, "{found:?}");
        let one = &found[0];
        assert_eq!((one.detail, one.layer), (Text, Layer::Layout));
        assert_eq!((&one.shape, &one.text), (&vec![0], &vec![0]));
        let (left, top, right, foot) = one.at;
        let [left, top, width, foot] = [left, top, right - left, foot].map(|v| v / 12_700.0);
        assert!((left - 40.0).abs() < 0.1 && (85.0..100.0).contains(&width), "{one:?}");
        assert!((top - 505.0).abs() < 0.1 && (513.0..515.0).contains(&foot), "{one:?}");
        // a row less ends at 490, above it
        assert_eq!(on_line(&table([40, 130, 880], 12, &look)).told(), []);
    }
}

/// How each is told, and how much of the letters it covers (square points) or crosses (points).
#[test]
fn what_covers_the_letters_or_runs_through_them_is_told() {
    let own = text([60, 503, 300, 14], 11, "Source: a survey of ours");
    let long = shape(
        "rect",
        [40, 470, 300, 10],
        "",
        &words(9, "", "One of its four lines").repeat(4),
    );
    let circle = shape("ellipse", [30, 480, 60, 60], &colour("156082"), NONE);
    let cases = [
        ("a picture", picture([20, 400, 300, 130]), Text, 480.0..600.0),
        ("a panel that hides it", card([30, 500, 120, 20]), Text, 480.0..600.0),
        ("a white one", filled([30, 500, 120, 20], "FFFFFF"), Text, 480.0..600.0),
        ("half of it", card([0, 480, 86, 40]), Text, 240.0..300.0),
        ("a circle", circle, Text, 250.0..330.0),
        ("a chart", graphic([20, 300, 400, 230], "chart", ""), Text, 480.0..600.0),
        ("its own text", own, Text, 330.0..520.0),
        ("a text that runs out of its box", long, Text, 200.0..500.0),
        (
            "a line",
            shape("line", [0, 510, 960, 0], &edge(), NONE),
            Line,
            85.0..100.0,
        ),
        (
            "a frame",
            shape("rect", [80, 400, 400, 200], &edge(), NONE),
            Line,
            5.0..8.0,
        ),
    ];
    for (what, slide, detail, amount) in cases {
        let found = on_line(&slide).told();
        assert_eq!(found.len(), 1, "{what}: {found:?}");
        let unit = if detail == Text { 12_700.0 * 12_700.0 } else { 12_700.0 };
        let much = found[0].amount as f64 / unit;
        assert!(found[0].detail == detail && amount.contains(&much), "{what}: {found:?}");
    }
    // a card, not the label on it too
    let label = text([40, 503, 100, 14], 11, "A label");
    let found = on_line(&(card([30, 480, 200, 50]) + &label)).told();
    assert_eq!((found.len(), &found[0].shape), (1, &vec![0]), "{found:?}");
}

#[test]
fn the_text_is_where_the_template_draws_it() {
    let line = text([40, 505, 300, 11], 9, WORDS);
    let found = made(&card([30, 500, 120, 20]), "", &line).told();
    assert_eq!(found[0].layer, Layer::Master);
    // along the right side, turned with its shape or in it: it reads up from 420 or down from 120, over
    // 94 points
    let turned = text([780, 264, 300, 12], 9, WORDS).replace("<a:xfrm>", "<a:xfrm rot=\"16200000\">");
    let upright = text([924, 120, 12, 300], 9, WORDS);
    let side = |vert: &str| upright.replace("<a:bodyPr", &format!("<a:bodyPr vert=\"{vert}\""));
    // in a group drawn at half its members' size, from 420 on
    let space = "<a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"5080000\" cy=\"508000\"/></a:xfrm>";
    let place = frame([400, 500, 200, 20]).replace("</a:xfrm>", space);
    let members = card([0, 0, 10, 10]) + &text([40, 10, 300, 20], 9, WORDS);
    let group = format!(
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"8\" name=\"g\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
         <p:grpSpPr>{place}</p:grpSpPr>{members}</p:grpSp>"
    );
    for (layout, on, off, path) in [
        (turned, [900, 330, 50, 30], [900, 200, 50, 30], vec![0]),
        (side("vert270"), [900, 330, 50, 30], [900, 200, 50, 30], vec![0]),
        (side("vert"), [900, 130, 50, 30], [900, 300, 50, 30], vec![0]),
        (group, [430, 495, 30, 30], [540, 495, 60, 30], vec![0, 1]),
    ] {
        let found = made(&card(on), &layout, "").told();
        assert_eq!((found.len(), &found[0].text), (1, &path), "{layout}: {found:?}");
        let much = found[0].amount as f64 / 12_700.0 / 12_700.0;
        assert!((150.0..200.0).contains(&much), "{layout}: {much}");
        assert_eq!(made(&card(off), &layout, "").told(), [], "{layout}");
    }
}

/// What is not told, and after it the same but for what makes it meant.
#[test]
fn what_nobody_sees_and_what_is_meant_is_not_told() {
    let small = card([30, 500, 120, 20]);
    let line = text([40, 505, 300, 11], 9, WORDS);
    let hue = |hex: &str| shape("rect", [40, 505, 300, 11], "", &words(9, &colour(hex), WORDS));
    let hidden = |shape: &str| shape.replace("id=\"9\"", "id=\"9\" hidden=\"1\"");
    let band = |y: i64, hex: &str| filled([0, y, 960, 60], hex);
    let whole = picture([0, 0, 960, 540]);
    let photo = placeholder(&picture([600, 100, 300, 300]), "type=\"pic\" idx=\"13\"");
    let prompt = photo.clone() + &text([700, 240, 200, 20], 14, "Insert a photo here");
    let content = |text: &str| placeholder(&shape("rect", [60, 120, 800, 360], "", text), "idx=\"1\"");
    let quote = text([60, 130, 100, 120], 96, "\u{201c}") + &content(NONE);
    let said = words(28, "", "Our customers say it best of all, in words of their own");
    let mark = |words: &str| text([250, 200, 500, 150], 120, words);
    let middle = card([300, 200, 300, 200]);
    let around = shape("rect", [30, 495, 140, 30], &edge(), NONE);
    let not_told = [
        ("hidden on the slide", on_line(&small).hiding(0)),
        ("the master's, hidden on the slide", made(&small, "", &line).hiding(0)),
        ("the master's, hidden on the layout", made(&small, "", &line).hiding(1)),
        ("a hidden shape over it", on_line(&hidden(&small))),
        ("a hidden picture over it", on_line(&hidden(&whole))),
        ("the layout's panel over it", made(&small, &band(480, "FFFFFF"), &line)),
        ("the layout's picture over it", made(&small, &whole, &line)),
        ("white on white", made(&small, &hue("FFFFFF"), "")),
        ("hardly seen on white", made(&small, &hue("E0E0E0"), "")),
        ("off the slide", made(&small, &text([-300, 505, 300, 11], 9, WORDS), "")),
        ("a picture as large as the slide", on_line(&whole)),
        ("a picture on half of it", on_line(&picture([0, 0, 480, 540]))),
        ("a panel along its side", on_line(&card([0, 0, 288, 540]))),
        ("what stands on such a picture", on_line(&(whole.clone() + &small))),
        ("a tint it is read through", on_line(&tint([30, 500, 120, 20], 20))),
        ("a picture where the layout has its prompt", made(&photo, &prompt, "")),
        ("a text on its quotation mark", made(&content(&said), &quote, "")),
        (
            "a card over a watermark",
            made(&middle, "", &(content(NONE) + &mark("DRAFT"))),
        ),
        (
            "a title right under it",
            on_line(&text([40, 516, 300, 20], 18, "Goals")),
        ),
        ("a frame around it", on_line(&around)),
        ("beside it", on_line(&card([140, 500, 120, 20]))),
    ];
    for (what, made) in not_told {
        assert_eq!(made.told(), [], "{what}");
    }
    let date = placeholder(&text([60, 500, 200, 20], 12, "1/4/27"), DATE);
    let told = [
        ("the master's", made(&small, "", &line)),
        ("the layout's panel elsewhere", made(&small, &band(0, "FFFFFF"), &line)),
        ("grey on white", made(&small, &hue("A6A6A6"), "")),
        ("a panel hardly see-through", on_line(&tint([30, 500, 120, 20], 80))),
        (
            "white on a dark band",
            made(&small, &(band(480, "156082") + &hue("FFFFFF")), ""),
        ),
        ("a picture that cuts it", on_line(&picture([80, 0, 880, 540]))),
        ("a table as large as the slide", on_line(&table([0, 0, 960], 18, ""))),
        ("a band along the foot", on_line(&band(480, "156082"))),
        (
            "a picture put over the prompt",
            made(&picture([600, 100, 300, 300]), &prompt, ""),
        ),
        (
            "a date the template puts over it",
            made(&date, &(line.clone() + &placeholder(&small, DATE)), ""),
        ),
        (
            "a card over large text, no place for content",
            made(&middle, &mark("Thanks"), ""),
        ),
    ];
    for (what, made) in told {
        assert_eq!(made.told().len(), 1, "{what}: {:?}", made.told());
    }
}

/// A line with gaps in it is held against the shapes piece by piece, up to its first tab.
#[test]
fn a_shape_in_the_gap_of_a_line_is_not_over_it() {
    let told = |gap: &str, x: i64| {
        let line = text([40, 505, 600, 11], 9, &format!("{WORDS}{gap}Confidential"));
        made(&card([x, 500, 20, 20]), &line, "").told().len()
    };
    // (its first piece ends at 134 points; forty spaces of 2 points, or the tab stop at 184, follow)
    let gap = " ".repeat(40);
    assert_eq!([told(&gap, 100), told(&gap, 145), told(&gap, 230)], [1, 0, 1]);
    assert_eq!([told("\t", 100), told("\t", 145), told("\t", 190)], [1, 0, 0]);
}

/// A template that draws no text: no form is made and nothing is looked up.
#[test]
fn without_a_text_on_the_template_nothing_is_done() {
    let made = made(&card([30, 500, 120, 20]), &card([0, 0, 960, 540]), "");
    report_of(&made.deck(), |fitting, slide, sheet, texts, tables| {
        let items = items_of(slide, sheet, texts, tables);
        let forms = Forms::new(fitting, slide, sheet, &items, texts);
        assert_eq!(forms.over_template(SIZE), []);
        assert!(forms.made.iter().all(|form| form.get().is_none()));
    });
}
