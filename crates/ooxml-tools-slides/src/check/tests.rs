#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::call::DeckChecking;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_tools::ToolArgs;
use serde_json::json;
use std::sync::Mutex;

/// pptx2svg's frozen sample: six slides on one master's layouts.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// The facts a check found, by what it asked.
type Found = Vec<(String, Arc<Map<String, Value>>)>;

/// A memo that keeps what it is handed.
#[derive(Default)]
struct Kept {
    facts: Mutex<Found>,
}

impl crate::CheckMemo for Kept {
    fn get(&self, key: &str) -> Option<Arc<Map<String, Value>>> {
        let facts = self.facts.lock().unwrap();
        facts.iter().find(|(k, _)| k == key).map(|(_, f)| Arc::clone(f))
    }
    fn put(&self, key: String, facts: Arc<Map<String, Value>>) {
        self.facts.lock().unwrap().push((key, facts));
    }
}

fn sample() -> Deck {
    Deck::read(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()).unwrap()
}

/// The sample with its first slide's shapes `shapes` (`p:sp`, `p:graphicFrame`...).
fn with_first_slide(shapes: &str) -> Deck {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    Deck::read(package).unwrap()
}

fn text_box(id: u32, paragraphs: &[&str]) -> String {
    let body: String = paragraphs
        .iter()
        .map(|p| {
            if p.is_empty() {
                "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>".to_owned()
            } else {
                format!("<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{p}</a:t></a:r></a:p>")
            }
        })
        .collect();
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="3657600" cy="2743200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody></p:sp>"#
    )
}

fn run(deck: &Deck, arguments: Value, memo: Option<&dyn crate::CheckMemo>, batch: bool) -> Value {
    let map = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        batch,
        checking: DeckChecking {
            memo,
            ..DeckChecking::NONE
        },
        ..DeckCall::bare(deck, "check", &map)
    };
    let (args, _) = Check::accept(arguments, Some("pptx")).unwrap();
    match check(&args, &call, &Never) {
        Ok(done) => json!({"summary": done.summary, "data": done.data}),
        Err(error) => error.to_json(),
    }
}

fn check_of(deck: &Deck, arguments: Value) -> Value {
    run(deck, arguments, None, false)
}

#[test]
fn a_default_check_measures_every_slide_for_fit_collisions_and_validation() {
    let reply = check_of(&sample(), json!({"doc": "d1"}));
    let data = reply["data"].as_object().unwrap();
    let mut keys: Vec<&str> = data.keys().map(String::as_str).collect();
    keys.sort_unstable();
    for key in ["collisions", "off_slide", "overflows", "slides", "validate"] {
        assert!(keys.contains(&key), "{key} in {keys:?}");
    }
    assert_eq!(data["slides"].as_array().unwrap().len(), sample().slides().len());
    let validate = data["validate"].as_object().unwrap();
    let mut parts: Vec<&str> = validate.keys().map(String::as_str).collect();
    parts.sort_unstable();
    assert_eq!(parts, ["baseline", "fixed", "new", "problems"]);
    let summary = reply["summary"].as_str().unwrap();
    assert!(
        summary.ends_with("fit/collision fact(s), 0 new validation problem(s)"),
        "{summary}"
    );
}

#[test]
fn include_says_what_is_measured_and_a_documents_part_is_noted() {
    let deck = sample();
    let reply = check_of(
        &deck,
        json!({"doc": "d1", "slides": [1], "include": ["collisions", "reflow", "app"]}),
    );
    let data = reply["data"].as_object().unwrap();
    let mut keys: Vec<&str> = data.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["collisions", "notes", "slides"]);
    assert_eq!(
        data["notes"],
        json!([
            "reflow: documents only",
            "app: no critique pass is registered for decks"
        ])
    );
}

#[test]
fn a_documents_arguments_are_refused_with_the_way_out() {
    let deck = sample();
    let refused = check_of(&deck, json!({"doc": "d1", "min_size": 9}));
    assert_eq!(refused["code"], "invalid_arguments");
    assert_eq!(refused["field"], "min_size");
    assert_eq!(
        refused["message"],
        "min_size measures a document's layout (docx, include layout); leave it out here"
    );
    let pages = check_of(&deck, json!({"doc": "d1", "pages": [1]}));
    assert_eq!(pages["message"], "pages is for documents; a deck takes slides");
    assert_eq!(pages["valid_options"], json!(["slides"]));
    let missing = check_of(&deck, json!({"doc": "d1", "slides": [9]}));
    assert_eq!(missing["code"], "not_found");
}

#[test]
fn spacing_lists_a_repeated_gap_once_and_the_summary_counts_each() {
    // a row of 16 boxes 2 pt apart: 15 gaps, one entry
    let shapes: String = (0..16)
        .map(|i| {
            format!(
                r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="B{id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="1270000"/><a:ext cx="254000" cy="254000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:spPr></p:sp>"#,
                id = i + 2,
                x = 254_000 + i * (254_000 + 25_400)
            )
        })
        .collect();
    let deck = with_first_slide(&shapes);
    let found = check_of(&deck, json!({"doc": "d1", "slides": [1], "include": [], "spacing": 8}));
    let data = &found["data"];
    assert_eq!(data["spacing"].as_array().unwrap().len(), 1);
    assert_eq!(data["spacing"][0]["count"], 15);
    assert!(data.get("spacing_left_out").is_none());
    assert_eq!(data["spacing"][0]["gap"], 2.0);
    assert!(data["spacing_note"].as_str().unwrap().starts_with("spacing: measured"));
    assert!(found["summary"]
        .as_str()
        .unwrap()
        .ends_with(", 15 spacing(s) below 8 pt"));
}

#[test]
fn white_text_on_white_is_said_with_where_its_colour_comes_from() {
    // what a person sees wrong in the render, check says (tool rule 7)
    let shape = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="3657600" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1200"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:rPr><a:t>Pale words</a:t></a:r></a:p></p:txBody></p:sp>"#;
    let deck = with_first_slide(shape);
    let id = deck.slides()[0].id;
    let found = check_of(
        &deck,
        json!({"doc": "d1", "slides": [1], "include": [], "contrast": 4.5}),
    );
    assert_eq!(
        found["data"]["contrast"],
        json!([{"shape": format!("{id}.2"), "text": "Pale words", "color": "#FFFFFF", "behind": "#FFFFFF",
                "ratio": 1.0, "source": "run", "over": "background"}])
    );
    assert!(found["summary"]
        .as_str()
        .unwrap()
        .ends_with(", 1 text(s) below 4.5:1 contrast"));
    let none = check_of(&deck, json!({"doc": "d1", "slides": [1], "include": [], "contrast": 1}));
    assert_eq!(none["data"]["contrast"], json!([]));
    assert!(none["data"].get("contrast_note").is_none());
}

/// A table with no style of two rows of one cell, 40 pt each, at the slide's top left: `cells`
/// their fills and the colour of their text.
fn plain_table(cells: [(&str, &str); 2]) -> String {
    let rows: String = cells
        .iter()
        .map(|(fill, colour)| {
            format!(
                r#"<a:tr h="508000"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1200"><a:solidFill><a:srgbClr val="{colour}"/></a:solidFill></a:rPr><a:t>Berths</a:t></a:r></a:p></a:txBody><a:tcPr>{fill}</a:tcPr></a:tc></a:tr>"#
            )
        })
        .collect();
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="9" name="Table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="2540000" cy="1016000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr><a:tableStyleId>{{2D5ABB26-0587-4C30-8999-92F81FD0307C}}</a:tableStyleId></a:tblPr><a:tblGrid><a:gridCol w="2540000"/></a:tblGrid>{rows}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

#[test]
fn a_table_cell_is_held_to_its_fill_or_to_what_is_beneath_it_where_it_is_drawn() {
    let contrast = |shapes: &str| {
        let arguments = json!({"doc": "d1", "slides": [1], "include": [], "contrast": 4.5});
        check_of(&with_first_slide(shapes), arguments)["data"].clone()
    };
    let solid = |hex: &str| format!(r#"<a:solidFill><a:srgbClr val="{hex}"/></a:solidFill>"#);
    // a dark bar beneath the second row alone, black text through cells without a fill
    let bar = format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="5" name="Bar"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="508000"/><a:ext cx="2540000" cy="508000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{}</p:spPr></p:sp>"#,
        solid("202020")
    );
    let found = contrast(&(bar.clone() + &plain_table([("", "000000"), ("", "000000")])));
    let listed = found["contrast"].as_array().unwrap();
    assert_eq!(listed.len(), 1, "{found}");
    let shape = listed[0]["shape"].as_str().unwrap();
    assert!(shape.ends_with(".9/cell1,0"), "{found}");
    assert!(listed[0]["over"].as_str().unwrap().ends_with(".5"), "{found}");
    // a fill of its own hides the bar; a picture's cannot be told
    let filled = contrast(&(bar + &plain_table([("", "000000"), (&solid("FFFFFF"), "000000")])));
    assert_eq!(filled["contrast"], json!([]), "{filled}");
    let picture = r#"<a:blipFill><a:blip r:embed="rId99"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"#;
    let unknown = contrast(&plain_table([(picture, "000000"), ("", "000000")]));
    assert_eq!(unknown["contrast_unknown"][0]["over"], "fill", "{unknown}");
}

#[test]
fn empty_paragraphs_between_text_are_listed_with_their_fix() {
    let deck = with_first_slide(&text_box(4, &["", "Apples", "", "Pears", "", "", "Plums", ""]));
    let reply = check_of(&deck, json!({"doc": "d1", "slides": [1], "include": ["layout"]}));
    let id = deck.slides()[0].id;
    let at = format!("{id}.4");
    assert_eq!(
        reply["data"]["layout"]["empty_paragraphs"],
        json!([{
            "kind": "empty_paragraphs",
            "at": at,
            "paragraphs": [2, 4, 5],
            "fix": {"tool": "ppt_set_text", "items": [{"target": at, "text": "\nApples\nPears\nPlums\n"}]},
        }])
    );
    assert_eq!(
        reply["summary"],
        "0 fit/collision fact(s), 0 new validation problem(s), 1 text(s) with empty paragraphs"
    );
}

#[test]
fn a_table_cells_empty_paragraphs_are_its_own_and_a_merged_cell_is_passed_over() {
    let cell = |text: &str| {
        let body: String = text
            .split('|')
            .map(|p| {
                if p.is_empty() {
                    "<a:p/>".to_owned()
                } else {
                    format!("<a:p><a:r><a:t>{p}</a:t></a:r></a:p>")
                }
            })
            .collect();
        format!("<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{body}</a:txBody><a:tcPr/></a:tc>")
    };
    let merged = "<a:tc hMerge=\"1\"><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>x</a:t></a:r></a:p><a:p/><a:p><a:r><a:t>y</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>";
    let table = format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="5" name="Table 5"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="914400" y="914400"/><a:ext cx="3657600" cy="741680"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="1828800"/><a:gridCol w="1828800"/></a:tblGrid><a:tr h="370840">{}{}</a:tr><a:tr h="370840">{}{merged}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
        cell("Head"),
        cell("Head"),
        cell("Title||Body text").replacen("<a:tc>", "<a:tc gridSpan=\"2\">", 1),
    );
    let deck = with_first_slide(&table);
    let reply = check_of(&deck, json!({"doc": "d1", "slides": [1], "include": ["layout"]}));
    let at = format!("{}.5/cell1,0", deck.slides()[0].id);
    assert_eq!(
        reply["data"]["layout"]["empty_paragraphs"],
        json!([{
            "kind": "empty_paragraphs",
            "at": at,
            "paragraphs": [1],
            "fix": {"tool": "ppt_set_text", "items": [{"target": at, "text": "Title\nBody text"}]},
        }])
    );
}

#[test]
fn facts_carry_the_problem_facts_and_design_the_design_facts_in_brief() {
    let deck = sample();
    let facts = check_of(&deck, json!({"doc": "d1", "slides": [1], "include": ["facts"]}));
    let entry = &facts["data"]["facts"][0];
    let mut keys: Vec<&str> = entry.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["design", "non_theme_colors", "non_theme_fonts", "slide", "wrap_margins"]
    );
    let title = &entry["wrap_margins"][0];
    assert_eq!(title["title"], true, "{entry}");
    let mut design: Vec<&str> = entry["design"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    design.sort_unstable();
    assert_eq!(
        design,
        [
            "empty",
            "legends",
            "lines_over_text",
            "near_misses",
            "palette",
            "sets",
            "text_sizes"
        ]
    );
    let brief = check_of(&deck, json!({"doc": "d1", "slides": [1], "include": ["design"]}));
    let mut keys: Vec<&str> = brief["data"]["facts"][0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["design", "slide"]);
}

#[test]
fn a_colour_that_is_no_theme_colour_is_listed_once_per_use_with_its_shapes() {
    let filled = |id: u32| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Box {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="914400"/><a:ext cx="914400" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="1F4E79"/></a:solidFill></p:spPr></p:sp>"#,
            x = 914_400 * id
        )
    };
    let deck = with_first_slide(&format!("{}{}", filled(2), filled(3)));
    let reply = check_of(&deck, json!({"doc": "d1", "slides": [1], "include": ["facts"]}));
    let id = deck.slides()[0].id;
    assert_eq!(
        reply["data"]["facts"][0]["non_theme_colors"],
        json!([{"color": "#1F4E79", "hex": "#1F4E79", "use": "fill", "shapes": [format!("{id}.2"), format!("{id}.3")]}])
    );
}

#[test]
fn a_check_asked_again_of_the_version_is_answered_from_its_memo_but_not_in_a_batch() {
    let deck = sample();
    let memo = Kept::default();
    let asked = json!({"doc": "d1", "slides": [1]});
    let first = run(&deck, asked.clone(), Some(&memo), false);
    assert_eq!(memo.facts.lock().unwrap().len(), 1);
    // what the memo holds is what is answered
    {
        let mut kept = memo.facts.lock().unwrap();
        let mut doctored = Map::clone(&kept[0].1);
        doctored.insert("overflows".into(), json!([{"shape": "kept"}]));
        kept[0].1 = Arc::new(doctored);
    }
    let again = run(&deck, asked.clone(), Some(&memo), false);
    assert_eq!(again["data"]["overflows"], json!([{"shape": "kept"}]));
    // a batch's op measures the deck as its ops left it, and keeps nothing
    let in_batch = run(&deck, asked, Some(&memo), true);
    assert_eq!(in_batch["data"], first["data"]);
    assert_eq!(memo.facts.lock().unwrap().len(), 1);
    // another question is measured anew
    run(
        &deck,
        json!({"doc": "d1", "slides": [1], "boxes": true}),
        Some(&memo),
        false,
    );
    assert_eq!(memo.facts.lock().unwrap().len(), 2);
}

#[test]
fn a_deck_holding_slide_numbers_by_reference_is_measured() {
    let tags = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:tagLst {NS}><p:tag name="UVRT_TEXT_FACTS" val="{{&quot;v&quot;:1,&quot;facts&quot;:[{{&quot;source&quot;:&quot;slide:s:257&quot;,&quot;slide&quot;:257,&quot;text&quot;:&quot;2&quot;,&quot;p&quot;:0,&quot;at&quot;:0}}]}}"/></p:tagLst>"#
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/tags/tag1.xml", Arc::from(tags.into_bytes()));
    let deck = Deck::read(package).unwrap();
    let checked = check_of(&deck, json!({"doc": "d1"}));
    assert!(checked["data"]["overflows"].is_array(), "{checked}");
    // a tags part no shape relates to names no missing slide
    assert!(checked["data"].get("missing_slides").is_none(), "{checked}");
}

/// A filled card `id` at `x`, `y` points, 200 by 150 points.
fn card(id: u32, x: i64, y: f64) -> String {
    #[allow(clippy::cast_possible_truncation, reason = "a test's points")]
    let y = (y * 12700.0) as i64;
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Card {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="2540000" cy="1905000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="548235"/></a:solidFill></p:spPr></p:sp>"#,
        x = x * 12700
    )
}

#[test]
fn a_card_a_little_off_its_row_is_said_once_but_not_counted() {
    // the render-width study's case: three cards in a row, one 6 pt low
    let deck = with_first_slide(&(card(2, 40, 140.0) + &card(3, 260, 146.0) + &card(4, 480, 140.0)));
    let id = deck.slides()[0].id;
    let found = check_of(&deck, json!({"doc": "d1", "slides": [1]}));
    assert_eq!(
        found["data"]["misaligned"],
        json!([{"shape": format!("{id}.3"), "edge": "top", "line": format!("{id}.2"), "off": 6.0}])
    );
    assert!(found["data"]["misaligned_note"].as_str().unwrap().contains("8 pt"));
    let summary = found["summary"].as_str().unwrap();
    assert!(summary.starts_with("0 fit/collision fact(s)"), "{summary}");
    assert!(summary.ends_with(", 1 shape(s) nearly aligned"), "{summary}");
}

#[test]
fn aligned_cards_and_a_wide_offset_say_nothing() {
    for low in [140.0, 160.0] {
        let deck = with_first_slide(&(card(2, 40, 140.0) + &card(3, 260, low) + &card(4, 480, 140.0)));
        let found = check_of(&deck, json!({"doc": "d1", "slides": [1]}));
        assert!(found["data"].get("misaligned").is_none(), "{found}");
        assert!(!found["summary"].as_str().unwrap().contains("nearly aligned"));
    }
}

#[test]
fn a_chip_is_not_measured_against_the_card_that_holds_it() {
    // the chip sits 2 pt below the card's top and 6 pt right of its centre: padding, not a near miss
    let chip = r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="Chip"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1219200" y="1803400"/><a:ext cx="1270000" cy="254000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></p:spPr></p:sp>"#;
    let deck = with_first_slide(&(card(2, 40, 140.0) + chip));
    let found = check_of(&deck, json!({"doc": "d1", "slides": [1]}));
    assert!(found["data"].get("misaligned").is_none(), "{found}");
}

#[test]
fn what_departs_from_the_template_is_told_only_where_asked() {
    let deck = sample();
    assert_eq!(check_of(&deck, json!({"doc": "d1"}))["data"].get("template"), None);
    for name in ["template", "looks"] {
        let reply = check_of(&deck, json!({"doc": "d1", "include": [name]}));
        assert_eq!(reply["data"]["template"]["shapes"]["looks"], "none", "{reply}");
        assert!(reply["summary"].as_str().unwrap().contains("the deck has no looks"));
    }
}
