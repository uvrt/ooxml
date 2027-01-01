#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, SeenIds};
use ooxml_tools::ToolArgs;

/// test_touched's plan.pptx (three slides, no notes).
const PLAN: &[u8] = include_bytes!(
    "../../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
);
/// 0.1.27's `ppt_add_shape` on plan.pptx: each case's arguments, the shapes it added to
/// slide 256 as written and its warnings (recorded by ph4-t2/t3/ref/ref_add_shape.py).
const REFERENCE: &str = include_str!("reference-0.1.json");
const SLIDE: &str = "ppt/slides/slide1.xml";

fn package() -> Package {
    Package::open(Arc::from(PLAN), &Limits::default()).unwrap()
}

/// `arguments` run on plan.pptx: what the edit returned and slide 256's part as written, or
/// the refusal.
fn run(arguments: Value) -> Result<(Value, String), ToolError> {
    run_on(arguments, SLIDE)
}

/// `arguments` run on plan.pptx: what the edit returned and `part` as written, or the refusal.
fn run_on(arguments: Value, part: &str) -> Result<(Value, String), ToolError> {
    let package = package();
    let deck = Deck::read(package.clone()).unwrap();
    let (args, _) = AddShape::accept(arguments, Some("pptx")).unwrap();
    let mut working = Working::new(deck, SeenIds::opened(package), repo_office_tables());
    let edit = AddShapeEdit {
        slide: &args.slide,
        items: &args.items,
        styles: args.styles.as_ref(),
        written: &[],
        language: "en-US",
        measuring: crate::checks::Measuring::at(crate::call::clock_at("2026-01-05T09:00:00Z"), repo_office()),
        readable: None,
    };
    let out = edit.prepare(&mut working)?;
    let trees = working.finish(crate::recorder::still()).unwrap().trees();
    let tree = &trees.iter().find(|(name, _)| name == part).unwrap().1;
    Ok((out, String::from_utf8(tree.write()).unwrap()))
}

/// The shapes added to slide 256's part: what the part has past its shapes before.
fn added(written: &str) -> String {
    let before = String::from_utf8(package().tree(SLIDE).unwrap().unwrap().write()).unwrap();
    let from = before.find("</p:spTree>").unwrap();
    assert_eq!(written[..from], before[..from]);
    written[from..written.find("</p:spTree>").unwrap()].to_owned()
}

#[test]
fn shapes_are_added_as_0_1_adds_them() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let (out, written) = run(case["arguments"].clone()).unwrap();
        assert_eq!(added(&written), case["shape"].as_str().unwrap(), "{name}");
        assert_eq!(out["warnings"], case["warnings"], "{name}");
    }
}

#[test]
fn new_ids_are_the_lowest_free_ones_and_name_their_host() {
    let b = json!({"x": 40, "y": 160, "w": 200, "h": 60});
    let (out, _) = run(
        json!({"doc": "d1", "slide": "s:256", "items": [{"preset": "rect", "box": b}, {"preset": "rect", "box": b}]}),
    )
    .unwrap();
    assert_eq!(out["created"], json!(["256.3", "256.4"]));
    let layout = json!({"doc": "d1", "slide": "L1", "items": [{"preset": "rect", "box": b}]});
    let (out, written) = run_on(layout, "ppt/slideLayouts/slideLayout1.xml").unwrap();
    assert_eq!(out["created"], json!(["L1.7"]));
    assert!(written.contains(r#"<p:cNvPr id="7" name="Rectangle 6">"#));
}

#[test]
fn refusals_are_0_1s() {
    let b = json!({"x": 40, "y": 160, "w": 200, "h": 60});
    let refused = |items: Value| run(json!({"doc": "d1", "slide": "s:256", "items": items})).unwrap_err();
    let error = refused(json!([{"preset": "rect", "box": b}, {"preset": "other", "preset_name": "blob", "box": b}]));
    assert_eq!(error.message(), "preset_name 'blob' is not a preset geometry");
    assert_eq!(error.field(), Some("preset_name"));
    let error = refused(json!([{"preset": "other", "box": b}]));
    assert_eq!(error.message(), "preset_name None is not a preset geometry");
    let error = refused(json!([{"preset": "roundRect", "box": b, "adjustments": [{"name": "adj9", "value": 1}]}]));
    assert_eq!(error.message(), "roundRect has no adjustment ['adj9']; it has ['adj']");
    assert_eq!(error.field(), None);
    let error = refused(json!([{"preset": "textbox", "box": b, "adjustments": [{"name": "adj", "value": 1}]}]));
    assert_eq!(error.message(), "a text box has no adjustments");
    assert_eq!(error.field(), Some("items[0].adjustments"));
    let error = refused(json!([{"preset": "rect", "box": b, "line": {"color": "nope"}}]));
    assert!(error
        .message()
        .starts_with("'nope' is neither a hex colour nor a theme colour"));
    let error = refused(json!([{"preset": "rect", "box": b, "text": "a", "paragraphs": [{"runs": [{"text": "b"}]}]}]));
    assert_eq!(error.field(), Some("items[0].paragraphs"));
}

#[test]
fn a_slide_is_named_as_0_1_reads_it() {
    let deck = Deck::read(package()).unwrap();
    assert_eq!(host_at(&deck, "256", "slide").unwrap().place(), "s:256");
    assert_eq!(host_at(&deck, "M0", "slide").unwrap().place(), "M0");
    let error = host_at(&deck, "2", "slide").unwrap_err();
    assert_eq!(
        error.message(),
        "no slide id 2 (a bare number here is an id, s:2); slide 2 is s:257: write 's:257'"
    );
    assert_eq!(
        host_at(&deck, "s:999", "slide").unwrap_err().message(),
        "no slide 's:999'"
    );
    assert_eq!(
        host_at(&deck, "L99", "slide").unwrap_err().message(),
        "no layout or master 'L99'"
    );
}

/// 0.1.27's measure form and `fit_height` on plan.pptx: each case's arguments, and its reply's
/// summary, data and warnings with the slide part it left, or its refusal (recorded by
/// ph4-t2/t3/ref/ref_measure.py).
const MEASURED: &str = include_str!("measure-0.1.json");
/// The widths among them that are others with letters of whole eighths of a point (decision
/// text-eighths-2026-12-29), by case and place in the reply: a fifth of a point at most.
const EIGHTHS: &str = include_str!("measure-eighths.json");

/// `case` of 0.1's as it is answered now: a word too wide for its box is broken over the lines
/// PowerPoint breaks it over, where 0.1 counted one and let it run past the edge (decision
/// text-word-too-wide-2026-12-26), and the word is told (broken-word-fact-2026-12-26).
fn by_decision(mut case: Value) -> Value {
    match case["case"].as_str().unwrap() {
        "measure_ellipse" => {
            case["data"]["measured"][0] = json!({
                "lines": ["Discover", "Interviews,", "data audit,", "stakeholde", "r map"], "paragraph_lines": [1, 4],
                "text_height": 112.8, "box_height": 159.52, "widest": 85.88, "insets": [7.2, 3.6, 7.2, 3.6],
                "margin_to_wrap": 4.5, "broken_word": [{"word": "stakeholder", "over": 2.15}]
            });
        }
        "measure_diamond" => {
            case["summary"] = json!("Measured 1 item(s), nothing added; box heights 355.2 pt");
            case["data"]["measured"][0] = json!({
                "lines": ["Discover", "Intervi", "ews,", "data", "audit,", "stakeh", "older", "map"],
                "paragraph_lines": [1, 7], "text_height": 177.6, "box_height": 355.2, "widest": 64.2,
                "insets": [7.2, 3.6, 7.2, 3.6], "margin_to_wrap": 1.41,
                "broken_word": [{"word": "Interviews,", "over": 62.85}, {"word": "stakeholder", "over": 77.6}]
            });
        }
        // the height at which a word no longer runs past the point
        "fit_chevron" => {
            case["data"]["heights"]["256.3"]["h"] = json!(200.29);
            let slide = case["slide"].as_str().unwrap();
            assert!(slide.contains("cy=\"2541031\""));
            case["slide"] = json!(slide.replace("cy=\"2541031\"", "cy=\"2543710\""));
        }
        _ => {}
    }
    let eighths: Value = serde_json::from_str(EIGHTHS).unwrap();
    for (place, width) in eighths[case["case"].as_str().unwrap()]
        .as_object()
        .into_iter()
        .flatten()
    {
        let was = case.pointer_mut(place).unwrap();
        assert!(
            (was.as_f64().unwrap() - width.as_f64().unwrap()).abs() < 0.205,
            "{place}"
        );
        *was = width.clone();
    }
    case
}

struct Never;
impl ooxml_base::Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// `arguments` measured on plan.pptx: the reply's summary, data and warnings, or the refusal.
fn measured(arguments: &Value) -> Result<Value, ToolError> {
    let deck = Deck::read(package()).unwrap();
    let map = arguments.as_object().unwrap().clone();
    let call = DeckCall::bare(&deck, "ppt_add_shape", &map);
    let (args, _) = AddShape::accept(arguments.clone(), Some("pptx")).unwrap();
    let done = measure(&args, &call, &Never)?;
    Ok(json!({"summary": done.summary, "data": done.data, "warnings": done.warnings}))
}

/// `arguments` added with `fit_height` on plan.pptx: the heights and slide 256's part as
/// written, or the refusal.
fn fitted(arguments: &Value) -> Result<(Value, String), ToolError> {
    let package = package();
    let deck = Deck::read(package.clone()).unwrap();
    let (args, _) = AddShape::accept(arguments.clone(), Some("pptx")).unwrap();
    let mut working = Working::new(deck, SeenIds::opened(package), repo_office_tables());
    let edit = AddShapeEdit {
        slide: &args.slide,
        items: &args.items,
        styles: args.styles.as_ref(),
        written: &[],
        language: "en-US",
        measuring: crate::checks::Measuring::at(crate::call::clock_at("2026-01-05T09:00:00Z"), repo_office()),
        readable: None,
    };
    let out = edit.prepare(&mut working)?;
    let trees = working.finish(crate::recorder::still()).unwrap().trees();
    let tree = &trees.iter().find(|(name, _)| name == SLIDE).unwrap().1;
    Ok((out["heights"].clone(), String::from_utf8(tree.write()).unwrap()))
}

#[test]
fn text_is_measured_and_fitted_as_0_1_measures_it() {
    let cases: Vec<Value> = serde_json::from_str(MEASURED).unwrap();
    let mut wrong = Vec::new();
    for case in cases.into_iter().map(by_decision) {
        let name = case["case"].as_str().unwrap();
        let arguments = &case["arguments"];
        if arguments["measure"] == json!(true) {
            match (measured(arguments), case.get("error")) {
                (Ok(reply), None) => {
                    let expected =
                        json!({"summary": case["summary"], "data": case["data"], "warnings": case["warnings"]});
                    if reply != expected {
                        wrong.push(format!("{name}: {reply}\n  0.1: {expected}"));
                    }
                }
                (Err(error), Some(refused)) => {
                    if error.message() != refused["message"].as_str().unwrap()
                        || error.field() != refused["field"].as_str()
                    {
                        wrong.push(format!(
                            "{name}: {} at {:?}\n  0.1: {refused}",
                            error.message(),
                            error.field()
                        ));
                    }
                }
                (got, _) => wrong.push(format!("{name}: {got:?}\n  0.1: {case}")),
            }
            continue;
        }
        match (fitted(arguments), case.get("error")) {
            (Ok((heights, written)), None) => {
                let expected = case["data"]["heights"].clone();
                if heights != expected {
                    wrong.push(format!("{name}: {heights}\n  0.1: {expected}"));
                }
                if name != "fit_no_text" && added(&written) != added(case["slide"].as_str().unwrap()) {
                    wrong.push(format!(
                        "{name}: shapes\n{}\n  0.1:\n{}",
                        added(&written),
                        added(case["slide"].as_str().unwrap())
                    ));
                }
            }
            (Err(error), Some(refused)) => {
                if error.message() != refused["message"].as_str().unwrap() {
                    wrong.push(format!("{name}: {}\n  0.1: {refused}", error.message()));
                }
            }
            (got, _) => wrong.push(format!("{name}: {got:?}\n  0.1: {case}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
