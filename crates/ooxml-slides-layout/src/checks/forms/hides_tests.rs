//! What hides the text of a shape, on made-up slides: a text at 40, 100 in 12 points, its letters about 2 to
//! 11 points down.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::template_tests::{card, edge, graphic, made, picture, shape, table, text, tint, words};
use crate::checks::tests::report;
use crate::checks::Overlap::{self, Edge, Hidden, Text};
use crate::checks::Problem;
use ooxml_slides::Deck;
use std::sync::Arc;

type Told = Vec<(Overlap, Vec<usize>, Vec<usize>)>;

fn under() -> String {
    text([40, 100, 200, 16], 12, "A text below")
}

/// A card that says `said`, 20 points in and 30 down.
fn says(at: [i64; 4], said: &str) -> String {
    let look = "<a:solidFill><a:srgbClr val=\"DDEEFF\"/></a:solidFill>";
    shape("rect", at, look, &words(12, "", said))
}

fn found(deck: &Deck) -> Told {
    let problems = report(deck, 0).0.problems.into_iter();
    let pairs = problems.filter_map(|problem| match problem {
        Problem::Overlap {
            detail, shape, other, ..
        } => Some((detail, shape, other)),
        Problem::OverCells(_) => panic!("{problem:?}"),
        _ => None,
    });
    pairs.collect()
}

fn told(slide: &str) -> Told {
    found(&made(slide, "", "").deck())
}

fn group(inner: &str) -> String {
    format!(
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"8\" name=\"g\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{inner}</p:grpSp>"
    )
}

/// The shape in front at the path `over`, the text at `text`.
fn hidden(over: &[usize], text: &[usize]) -> Told {
    vec![(Hidden, over.to_vec(), text.to_vec())]
}

#[test]
fn what_hides_a_texts_letters_is_told_once() {
    let over = [
        ("a card", card([30, 90, 220, 40])),
        ("one just half opaque", tint([30, 90, 220, 40], 50)),
        ("a picture", picture([30, 90, 220, 40])),
        ("a table without text", graphic_table([30, 90, 220])),
    ];
    for (what, over) in over {
        assert_eq!(told(&(under() + &over)), hidden(&[1], &[0]), "{what}");
    }
    // of two over the same letters, the one further back
    let both = under() + &card([30, 90, 220, 40]) + &card([30, 90, 220, 40]);
    assert_eq!(told(&both), hidden(&[1], &[0]));
    // each where it hides letters the other leaves
    let beside = under() + &card([30, 90, 30, 40]) + &card([60, 90, 200, 40]);
    assert!(told(&beside).iter().any(|(_, shape, _)| *shape == [2]), "{beside}");
}

/// An empty table of one row.
fn graphic_table([x, y, w]: [i64; 3]) -> String {
    let grid = format!("<a:tblGrid><a:gridCol w=\"{}\"/></a:tblGrid>", w * 12_700);
    let cell = "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p/></a:txBody><a:tcPr/></a:tc>";
    let row = format!("<a:tr h=\"{}\">{cell}</a:tr>", 40 * 12_700);
    graphic([x, y, w, 40], "table", &format!("<a:tbl><a:tblPr/>{grid}{row}</a:tbl>"))
}

/// Half on the card and half off it, the pair keeps its entry: the edge's.
#[test]
fn a_pair_told_otherwise_is_not_told_again() {
    assert_eq!(told(&(under() + &card([30, 90, 220, 17]))), [(Edge, vec![1], vec![0])]);
    let over = text([40, 100, 200, 16], 12, "Another over it");
    assert_eq!(told(&(under() + &over)), [(Text, vec![1], vec![0])]);
}

#[test]
fn a_text_on_a_card_over_the_cards_own_letters_is_told() {
    let below = says([20, 90, 300, 60], "The card's own words here");
    let on = |over: String| told(&(below.clone() + &over));
    assert_eq!(
        on(says([20, 90, 300, 60], "A copy")),
        hidden(&[1], &[0]),
        "stacked copies"
    );
    assert_eq!(
        on(text([20, 90, 100, 16], 12, "Words")),
        hidden(&[1], &[0]),
        "letters on letters"
    );
    assert_eq!(on(says([250, 94, 60, 20], "New")), [], "a badge beside them");
    assert_eq!(on(text([20, 120, 100, 16], 12, "Words")), [], "a text below them");
}

#[test]
fn what_leaves_the_letters_to_be_read_is_not_told() {
    let card_under = card([30, 90, 220, 40]);
    assert_eq!(told(&(card_under.clone() + &under())), [], "a card under its text");
    for (what, over) in [
        ("a highlight", tint([30, 90, 220, 40], 30)),
        ("a frame", shape("rect", [30, 90, 220, 40], &edge(), "<a:p/>")),
        (
            "a line beside them",
            shape("line", [40, 122, 200, 0], &edge(), "<a:p/>"),
        ),
        ("a card over the box alone", card([160, 90, 80, 40])),
        ("a picture over the box alone", picture([160, 90, 80, 40])),
    ] {
        assert_eq!(told(&(under() + &over)), [], "{what}");
    }
    let empty = text([40, 100, 200, 16], 12, "  ");
    assert_eq!(told(&(empty + &card_under)), [], "white space");
    let bare = shape("rect", [40, 100, 200, 16], "<a:noFill/>", "<a:p/>");
    assert_eq!(told(&(bare + &card_under)), [], "no text");
}

#[test]
fn in_a_group_only_what_is_truly_over_a_text_is_told() {
    let over = |x: i64| told(&group(&(under() + &card([x, 90, 220, 40]))));
    assert_eq!(over(30), hidden(&[0, 1], &[0, 0]));
    assert_eq!(over(160), []);
}

/// `deck`'s first slide with effects of the `class` on the shapes `ids`.
fn timed(slide: &str, class: &str, ids: &[&str]) -> Deck {
    let deck = made(slide, "", "").deck();
    let part = "ppt/slides/slide1.xml";
    let xml = String::from_utf8(deck.package().read(part).unwrap().unwrap().to_vec()).unwrap();
    let effect = |target: &&str| {
        format!(
            "<p:par><p:cTn id=\"5\" presetID=\"1\" presetClass=\"{class}\"><p:childTnLst><p:set><p:cBhvr><p:cTn id=\"6\"/>\
             <p:tgtEl>{target}</p:tgtEl></p:cBhvr></p:set></p:childTnLst></p:cTn></p:par>"
        )
    };
    let effects: String = ids.iter().map(effect).collect();
    let timing = format!("<p:timing><p:tnLst>{effects}</p:tnLst></p:timing></p:sld>");
    let xml = xml.replace("</p:sld>", &timing);
    Deck::read(deck.package().with_bytes(part, Arc::from(xml.into_bytes()))).unwrap()
}

/// What comes in over a text, goes away from it, or is a text that goes, is meant.
#[test]
fn what_an_animation_brings_in_or_takes_away_is_not_told() {
    let id = |shape: String, id: &str| shape.replace("id=\"9\"", &format!("id=\"{id}\""));
    let slide = id(under(), "20") + &id(card([30, 90, 220, 40]), "21");
    let (text, over) = ("<p:spTgt spid=\"20\"/>", "<p:spTgt spid=\"21\"/>");
    for (class, target, quiet) in [
        ("entr", over, true),
        ("exit", over, true),
        ("exit", text, true),
        ("entr", text, false),
        ("emph", over, false),
        (
            "exit",
            "<p:spTgt spid=\"20\"><p:txEl><p:pRg st=\"0\" end=\"0\"/></p:txEl></p:spTgt>",
            true,
        ),
        ("entr", "<p:sldTgt/>", false),
    ] {
        let told = found(&timed(&slide, class, &[target]));
        assert_eq!(told.is_empty(), quiet, "{class} of {target}: {told:?}");
    }
    // by its group
    let grouped = id(under(), "20") + &group(&id(card([30, 90, 220, 40]), "21"));
    assert_eq!(found(&timed(&grouped, "entr", &["<p:spTgt spid=\"8\"/>"])), []);
    // what comes in hides nothing from being told of what stays behind it or in front
    let two = slide + &id(card([30, 90, 220, 40]), "22");
    assert_eq!(found(&timed(&two, "entr", &[over])), hidden(&[2], &[0]));
    // the same of a table's cells
    let cells = table([40, 100, 400], 3, "") + &id(card([40, 130, 400, 30]), "21");
    assert_eq!(found(&timed(&cells, "entr", &[over])), []);
}
