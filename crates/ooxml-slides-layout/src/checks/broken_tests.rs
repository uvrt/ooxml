//! Words cut in two ([`crate::fit::Broken`]), on made-up slides of one shape or table: which are
//! told, and that a box or a column wider by `over` keeps the word whole.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::tests::{report, SAMPLE};
use super::SlideReport;
use crate::fit::Broken;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use std::sync::Arc;

const POINT: i64 = 12_700;

/// The report of slide 1 with `content` its only content.
fn of(content: &str) -> SlideReport {
    let slide = format!(
        "<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:cSld><p:spTree><p:nvGrpSpPr>\
         <p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{content}</p:spTree></p:cSld></p:sld>"
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let package = package.with_bytes("ppt/slides/slide1.xml", Arc::from(slide.into_bytes()));
    report(&Deck::read(package).unwrap(), 0).0
}

fn run(text: &str) -> String {
    format!("<a:r><a:rPr lang=\"en-US\" sz=\"2000\"><a:latin typeface=\"Calibri\"/></a:rPr><a:t>{text}</a:t></a:r>")
}

/// A box of `preset`, `(width, height)` EMU, its body's properties `body`, holding `paragraphs`.
fn shape(preset: &str, (width, height): (i64, i64), body: &str, paragraphs: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"box\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm>\
         <a:off x=\"0\" y=\"0\"/><a:ext cx=\"{width}\" cy=\"{height}\"/></a:xfrm><a:prstGeom prst=\"{preset}\"><a:avLst/>\
         </a:prstGeom></p:spPr><p:txBody><a:bodyPr {body}</a:bodyPr><a:lstStyle/>{paragraphs}</p:txBody></p:sp>"
    )
}

/// The words told of the one shape of the slide.
fn told(shape: &str) -> Vec<Broken> {
    of(shape).fits[0].1.broken.clone()
}

/// The words told of `text` in a rectangle `width` points wide without insets.
fn told_in(width: i64, text: &str) -> Vec<Broken> {
    let paragraph = format!("<a:p>{}</a:p>", run(text));
    let size = (width * POINT, 300 * POINT);
    told(&shape("rect", size, "lIns=\"0\" rIns=\"0\">", &paragraph))
}

fn words(broken: &[Broken]) -> Vec<&str> {
    broken.iter().map(|b| b.word.as_str()).collect()
}

/// `made` of 0 EMU more tells one word, `word`; of `over` more none; of half a point less than `over`
/// it still.
fn healed_by_over(word: &str, made: impl Fn(i64) -> Vec<Broken>) {
    let broken = made(0);
    assert_eq!(words(&broken), [word]);
    let over = broken[0].over;
    assert!(over > 0 && over % 127 == 0, "{over}");
    assert_eq!(made(over), []);
    assert_eq!(words(&made(over - POINT / 2)), [word]);
}

#[test]
fn a_box_wider_by_over_keeps_the_word_whole() {
    let paragraph = format!("<a:p>{}</a:p>", run("Our stakeholder map"));
    // as a text box, a preset whose text rectangle is a part of it, one whose rectangle also depends
    // on the shorter side, in two columns, and turned (the box taller)
    for (preset, side, body) in [
        ("rect", 80, ">"),
        ("ellipse", 120, ">"),
        ("roundRect", 90, ">"),
        ("rect", 160, "numCol=\"2\">"),
    ] {
        let made = |more| told(&shape(preset, (side * POINT + more, 300 * POINT), body, &paragraph));
        healed_by_over("stakeholder", made);
    }
    let turned = |more| {
        told(&shape(
            "rect",
            (200 * POINT, 80 * POINT + more),
            "vert=\"vert\">",
            &paragraph,
        ))
    };
    healed_by_over("stakeholder", turned);
}

#[test]
fn over_leaves_out_a_bullet_and_an_indent_and_is_in_the_size_drawn() {
    let bullet = format!(
        "<a:p><a:pPr marL=\"342900\" indent=\"-342900\"><a:buChar char=\"-\"/></a:pPr>{}</a:p>",
        run("Our stakeholder map")
    );
    let made = |fit: &'static str, wide: i64| {
        let bullet = &bullet;
        move |more| told(&shape("rect", (wide * POINT + more, 300 * POINT), fit, bullet))
    };
    healed_by_over("stakeholder", made(">", 100));
    healed_by_over("stakeholder", made("><a:normAutofit fontScale=\"80000\"/>", 80));
    let plain = made(">", 80)(0)[0].over;
    let scaled = made("><a:normAutofit fontScale=\"80000\"/>", 80)(0)[0].over;
    assert!(scaled < plain, "{scaled} {plain}");
    // no room at all: the word and what the insets lack
    let alone = format!("<a:p>{}</a:p>", run("stakeholder"));
    let made = |more| told(&shape("rect", (10 * POINT + more, 300 * POINT), ">", &alone));
    healed_by_over("stakeholder", made);
}

#[test]
fn a_word_is_told_once_a_place_however_many_lines_it_takes() {
    assert_eq!(words(&told_in(30, "incomprehensibilities")), ["incomprehensibilities"]);
    assert_eq!(
        words(&told_in(60, "Stakeholder stakeholder")),
        ["Stakeholder", "stakeholder"]
    );
    let again = told_in(60, "stakeholder stakeholder");
    assert_eq!(words(&again), ["stakeholder", "stakeholder"]);
    // in two paragraphs the place starts anew
    let paragraphs = format!("<a:p>{0}</a:p><a:p>{0}</a:p>", run("stakeholder"));
    let two = told(&shape("rect", (60 * POINT, 300 * POINT), ">", &paragraphs));
    assert_eq!(words(&two), ["stakeholder", "stakeholder"]);
}

#[test]
fn a_word_of_two_runs_and_one_a_letter_to_a_line_are_told() {
    let runs = format!("<a:p>{}{}</a:p>", run("Our stake"), run("holder map"));
    let broken = told(&shape("rect", (80 * POINT, 300 * POINT), ">", &runs));
    assert_eq!(words(&broken), ["stakeholder"]);
    assert_eq!(words(&told_in(14, "HR")), ["HR"]);
}

#[test]
fn what_powerpoint_may_break_or_a_reader_expects_broken_is_not_told() {
    for text in [
        "stake-holder",
        "https://example.com/a/long/path",
        "first.last@example.com",
        "................................",
        "\u{8cc7}\u{6599}\u{5206}\u{6790}\u{5831}\u{544a}\u{8cc7}\u{6599}",
        "\u{d55c}\u{ad6d}\u{c5b4}\u{d55c}\u{ad6d}\u{c5b4}\u{d55c}\u{ad6d}",
    ] {
        assert_eq!(told_in(60, text), [], "{text}");
    }
    // a number is
    assert_eq!(words(&told_in(60, "12,000,000,000")), ["12,000,000,000"]);
    // nor is text that does not wrap
    let paragraph = format!("<a:p>{}</a:p>", run("stakeholder"));
    let unwrapped = shape("rect", (60 * POINT, 300 * POINT), "wrap=\"none\">", &paragraph);
    assert_eq!(told(&unwrapped), []);
}

#[test]
fn a_line_that_ends_inside_a_word_is_not_near_its_wrap() {
    let near = (560..700).filter(|tenth| {
        let paragraph = format!("<a:p>{}</a:p>", run("stakeholder"));
        let box_ = shape(
            "rect",
            (tenth * POINT / 10, 300 * POINT),
            "lIns=\"0\" rIns=\"0\">",
            &paragraph,
        );
        let fit = of(&box_).fits.remove(0).1;
        assert!(!fit.near_wrap(), "{tenth}");
        fit.margin_to_wrap.is_some_and(|m| m < super::WRAP_MARGIN)
    });
    assert!(near.count() > 0);
}

/// A table of one row: a cell of each text, `width` EMU a column, the first cell spanning `span`
/// rows of the two.
fn table(width: i64, texts: [&str; 2], span: usize) -> String {
    let cell = |attributes: &str, text: &str| {
        format!(
            "<a:tc{attributes}><a:txBody><a:bodyPr/><a:lstStyle/><a:p>{}</a:p></a:txBody><a:tcPr/></a:tc>",
            run(text)
        )
    };
    let first = if span > 1 {
        format!(" rowSpan=\"{span}\"")
    } else {
        String::new()
    };
    let below = if span > 1 { " vMerge=\"1\"" } else { "" };
    format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"3\" name=\"table\"/><p:cNvGraphicFramePr/><p:nvPr/>\
         </p:nvGraphicFramePr><p:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{total}\" cy=\"800000\"/></p:xfrm><a:graphic>\
         <a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr/><a:tblGrid>\
         <a:gridCol w=\"{width}\"/><a:gridCol w=\"{width}\"/></a:tblGrid><a:tr h=\"400000\">{}{}</a:tr>\
         <a:tr h=\"400000\">{}{}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>",
        cell(&first, texts[0]),
        cell("", "a"),
        cell(below, "b"),
        cell("", texts[1]),
        total = 2 * width,
    )
}

#[test]
fn a_cell_tells_its_words_and_a_column_wider_by_over_keeps_them_whole() {
    let cells = |width: i64, texts, span| of(&table(width, texts, span)).broken_cells;
    let found = cells(80 * POINT, ["Costs", "Our stakeholder map"], 1);
    assert_eq!(found.len(), 1);
    assert_eq!((&found[0].0, found[0].1), (&vec![0], (1, 1)));
    healed_by_over("stakeholder", |more| {
        let mut found = cells(80 * POINT + more, ["Costs", "Our stakeholder map"], 1);
        found.pop().map(|(_, _, broken)| broken).unwrap_or_default()
    });
    // a cell over two rows, which no row grows to
    let spanning = cells(80 * POINT, ["stakeholder", "Costs"], 2);
    assert_eq!((spanning.len(), spanning[0].1), (1, (0, 0)));
}

/// `text` in 20 point Calibri whose run states `cap`.
fn capitals(text: &str, cap: &str) -> String {
    run(text).replace(" sz=", &format!(" cap=\"{cap}\" sz="))
}

/// A word that fits as typed and not in its capitals is told once, as typed: in small capitals too,
/// where it is drawn in two parts, and after a line break and letters drawn otherwise.
#[test]
fn a_word_cut_in_its_capitals_is_told_as_typed() {
    // "Controller" is 82 points wide, 88 in small capitals and 108 in capitals
    let wide = 84;
    for cap in ["all", "small"] {
        for text in ["Our Controller map", "Straße<br/>Controller map"] {
            let paragraph = |run: &dyn Fn(&str) -> String| {
                let runs: Vec<String> = text.split("<br/>").map(run).collect();
                format!("<a:p>{}</a:p>", runs.join("<a:br><a:rPr sz=\"2000\"/></a:br>"))
            };
            let shaped = |text: &str, more| {
                told(&shape(
                    "rect",
                    (wide * POINT + more, 300 * POINT),
                    "lIns=\"0\" rIns=\"0\">",
                    text,
                ))
            };
            assert_eq!(shaped(&paragraph(&run), 0), [], "{cap}");
            let shown = paragraph(&|text| capitals(text, cap));
            healed_by_over("Controller", |more| shaped(&shown, more));
        }
        // the same in a cell, with its insets of 7.2 points
        let celled = |cap: Option<&str>, more| {
            let made = table(
                (wide * 10 + 144) * POINT / 10 + more,
                ["Costs", "Our Controller map"],
                1,
            );
            let made = match cap {
                Some(cap) => made.replace(" sz=", &format!(" cap=\"{cap}\" sz=")),
                None => made,
            };
            let mut found = of(&made).broken_cells;
            assert!(found.len() < 2);
            found.pop().map(|(_, _, broken)| broken).unwrap_or_default()
        };
        assert_eq!(celled(None, 0), [], "{cap}");
        healed_by_over("Controller", |more| celled(Some(cap), more));
    }
}

/// Two words alike, broken in small capitals over more lines than two: one entry each.
#[test]
fn a_word_in_small_capitals_is_one_place() {
    let paragraph = format!("<a:p>{}</a:p>", capitals("McStakeholder McStakeholder", "small"));
    let size = (40 * POINT, 300 * POINT);
    let broken = told(&shape("rect", size, "lIns=\"0\" rIns=\"0\">", &paragraph));
    assert_eq!(words(&broken), ["McStakeholder", "McStakeholder"]);
}
