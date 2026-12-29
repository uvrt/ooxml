//! Symbols as graphics, and the words an entry quotes, on made-up slides.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::call::DeckCall;
use crate::check::contrast::contrast_json;
use ooxml_base::Cancel;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use serde_json::json;
use std::sync::Arc;

const SAMPLE: &[u8] = include_bytes!("../../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const XMLNS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
/// 2.53:1 on white, and 1.67:1.
const ORANGE: &str = "ED8B00";
const PALE: &str = "C8C8C8";
/// 3.45:1 on white: too pale for text, not for a graphic.
const GREY: &str = "8A8A8A";
const SQUARE: &str = "\u{F06E}";
const TICK: &str = "\u{F0FC}";

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// A run of 12 pt in `colour`, its symbol face `symbol` (none: no `a:sym`).
fn run(text: &str, colour: &str, symbol: &str) -> String {
    let symbol = match symbol {
        "" => String::new(),
        face => format!(r#"<a:sym typeface="{face}" charset="2"/>"#),
    };
    format!(
        r#"<a:r><a:rPr lang="en-US" sz="1200"><a:solidFill><a:srgbClr val="{colour}"/></a:solidFill><a:latin typeface="Calibri"/>{symbol}</a:rPr><a:t>{text}</a:t></a:r>"#
    )
}

fn mark(code: &str, colour: &str) -> String {
    run(code, colour, "Wingdings")
}

fn words(text: &str, colour: &str) -> String {
    run(text, colour, "")
}

/// Text boxes 2, 3, ... of these paragraphs' runs, one below another.
fn boxes(texts: &[String]) -> String {
    let one = |(i, runs): (usize, &String)| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{}" name="T"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="600000" y="{}"/><a:ext cx="6000000" cy="300000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p>{runs}</a:p></p:txBody></p:sp>"#,
            i + 2,
            300_000 * i
        )
    };
    texts.iter().enumerate().map(one).collect()
}

/// A table of one row without a style, 9, of cells of these runs.
fn table(cells: &[String]) -> String {
    let columns = r#"<a:gridCol w="2540000"/>"#.repeat(cells.len());
    let cells: String = cells
        .iter()
        .map(|runs| format!("<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p>{runs}</a:p></a:txBody><a:tcPr/></a:tc>"))
        .collect();
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="9" name="Table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="7620000" cy="508000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr><a:tableStyleId>{{2D5ABB26-0587-4C30-8999-92F81FD0307C}}</a:tableStyleId></a:tblPr><a:tblGrid>{columns}</a:tblGrid><a:tr h="508000">{cells}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

/// What a check of the sample's first slide, its shapes `shapes`, tells at `ratio`:1.
fn told(shapes: &str, ratio: f64) -> Map<String, Value> {
    let xml = format!(
        r#"<p:sld {XMLNS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let package = package.with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    let deck = Deck::read(package).unwrap();
    let given = Map::new();
    let call = DeckCall::bare(&deck, "check", &given);
    contrast_json(&call, &[deck.slides()[0].id], MinContrast::of(ratio), false, &Never).unwrap()
}

/// `what` of each entry, `null` where it has none.
fn each(told: &Map<String, Value>, what: &str) -> Vec<Value> {
    let entries = told["contrast"].as_array().unwrap().iter();
    entries.map(|e| e.get(what).cloned().unwrap_or_default()).collect()
}

#[test]
fn an_entry_quotes_the_words_drawn_in_its_colour_and_no_others() {
    let three = [
        words("Quay ", "000000"),
        words("north ", ORANGE),
        words("opens late", PALE),
    ]
    .concat();
    let found = told(&boxes(std::slice::from_ref(&three)), 4.5);
    assert_eq!(each(&found, "text"), [json!("opens late")], "{found:?}");
    assert_eq!(each(&found, "color"), [json!("#C8C8C8")]);
    let found = told(&table(&[three]), 4.5);
    assert_eq!(each(&found, "text"), [json!("opens late")], "{found:?}");
    // two places in one colour, and a text all in it as its shape gives it
    let apart = [words("One", PALE), words(" and ", "000000"), words("two", PALE)].concat();
    let whole = [words("Both ", PALE), words("halves", PALE)].concat();
    let found = told(&boxes(&[apart, whole]), 4.5);
    assert_eq!(each(&found, "text"), [json!("One … two"), json!("Both halves")]);
}

#[test]
fn alike_symbols_of_a_slide_are_one_entry_that_names_the_symbol() {
    let line = |colour: &str| mark(SQUARE, colour) + &words(" North depot opens", "000000");
    let found = told(&boxes(&[line(ORANGE), line(ORANGE), line(ORANGE), line(GREY)]), 4.5);
    assert_eq!(
        found["contrast"],
        json!([{"shape": "256.2", "symbol": "Wingdings F06E", "as": "■", "beside": "North depot opens",
                "color": "#ED8B00", "behind": "#FFFFFF", "ratio": 2.53, "source": "run", "over": "background",
                "more": 2}])
    );
    let note = found["contrast_note"].as_str().unwrap();
    assert!(note.contains("held to 3:1") && note.contains("may stay"), "{note}");
    // a threshold below a graphic's holds symbols too
    assert_eq!(told(&boxes(&[line(ORANGE)]), 2.5)["contrast"], json!([]));
}

#[test]
fn a_symbol_alone_in_its_cell_is_the_message() {
    let found = told(
        &table(&[mark(TICK, PALE), mark(TICK, PALE), words("Open", "000000")]),
        4.5,
    );
    assert_eq!(each(&found, "symbol"), [json!("Wingdings F0FC")], "{found:?}");
    assert_eq!(
        (each(&found, "more"), each(&found, "beside")),
        (vec![json!(1)], vec![Value::Null])
    );
    let note = found["contrast_note"].as_str().unwrap();
    assert!(!note.contains("may stay"), "{note}");
}

#[test]
fn a_shapes_words_and_each_of_its_symbols_are_told() {
    let legend = [
        mark(SQUARE, ORANGE),
        words(" Open ", PALE),
        mark(SQUARE, PALE),
        words(" Shut", "000000"),
    ];
    let found = told(&boxes(&[legend.concat()]), 4.5);
    assert_eq!(
        each(&found, "text"),
        [json!("Open"), Value::Null, Value::Null],
        "{found:?}"
    );
    assert_eq!(each(&found, "beside"), [Value::Null, json!("Shut"), json!("Open")]);
}

#[test]
fn what_stands_for_a_letter_or_in_a_word_s_run_is_text() {
    let kind = |text: &str, latin: &str, symbol: Option<&str>| {
        reads(&Drawn {
            text,
            paragraph: 0,
            latin: Some(latin),
            symbol,
            weight: text.trim().chars().count(),
            has_text: true,
            size: None,
            bold: false,
            italic: false,
            colour: None,
            written: None,
        })
    };
    for symbols in ["✓", "■ ■", "→", "•", "▲"] {
        assert_eq!(kind(symbols, "Calibri", None), Reads::Symbols, "{symbols}");
    }
    for text in ["■ Van", "①", "%", "–", "≤", "12", " "] {
        assert_eq!(kind(text, "Calibri", None), Reads::Words, "{text}");
    }
    // typed or inserted from a symbol face; Symbol's a is a Greek letter
    assert_eq!(kind("n", "Wingdings", None), Reads::Symbols);
    assert_eq!(kind(SQUARE, "Calibri", Some("Wingdings")), Reads::Symbols);
    assert_eq!(kind("a", "Symbol", None), Reads::Words);
    assert_eq!(kind("\u{F061}", "Calibri", Some("Symbol")), Reads::Words);
    assert_eq!(kind("😀 🇳🇱", "Calibri", None), Reads::Emoji);
}

/// The worst colour of a text is told, and how many more there are: mended one at a time, each
/// would be met only in the next answer.
#[test]
fn a_text_tells_how_many_more_of_its_colours_are_too_low() {
    let three = [
        words("Quay ", "000000"),
        words("north ", ORANGE),
        words("opens ", PALE),
        words("late ", ORANGE),
        words("again", PALE),
    ];
    let found = told(&boxes(&[three.concat(), words("One pale line", PALE)]), 4.5);
    assert_eq!(each(&found, "color"), [json!("#C8C8C8"), json!("#C8C8C8")], "{found:?}");
    assert_eq!(each(&found, "other_colors"), [json!(1), Value::Null]);
    assert!(found["contrast_note"].as_str().unwrap().contains("; other_colors: "));
    // a symbol has an entry of its own, and black reads
    let marked = [mark(SQUARE, ORANGE), words(" Quay", PALE), words(" north", "000000")].concat();
    let found = told(&boxes(&[marked]), 4.5);
    assert_eq!(each(&found, "other_colors"), [Value::Null, Value::Null], "{found:?}");
    assert!(!found["contrast_note"].as_str().unwrap().contains("other_colors"));
}
