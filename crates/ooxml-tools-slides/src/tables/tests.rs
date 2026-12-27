#![allow(clippy::unwrap_used)]

use super::add_table::{data_cell, number, taken};
use super::measure::paginate;
use ooxml_tools::sources::thousands;

#[test]
fn a_summary_says_the_height_taken_in_0_1s_words() {
    let row = 365_760; // 28.8 pt
    assert_eq!(
        taken(&[row, row], true, 80 * 12_700, false),
        ": it takes 57.6 pt of the 80 pt box, each row its text's height (header row 28.8 pt); fill_box: true \
         shares the rest among the body rows"
    );
    assert_eq!(
        taken(&[row], true, 0, false),
        ": it takes 28.8 pt, each row its text's height"
    );
    assert_eq!(
        taken(&[row * 5], false, 120 * 12_700, false),
        ": it takes 144 pt, 24 pt past the 120 pt box, each row its text's height; continue: true goes on over \
         the next slides"
    );
    assert_eq!(
        taken(&[243_840, 1_000_000], true, 1_243_840, true),
        ": its body rows share the 97.94 pt box (header row 19.2 pt)"
    );
    // a whole header row is still a float, as 0.1's pt() prints it
    assert_eq!(
        taken(&[254_000, 254_000], true, 0, false),
        ": it takes 40 pt, each row its text's height (header row 20.0 pt)"
    );
}

#[test]
fn numbers_and_counts_print_as_python_prints_them() {
    assert_eq!(number(57.6), "57.6");
    assert_eq!(number(144.0), "144");
    assert_eq!(thousands(5000), "5,000");
    assert_eq!(thousands(10_201), "10,201");
    assert_eq!(thousands(999), "999");
    assert_eq!(data_cell("data[12][3]"), Some((12, 3)));
    assert_eq!(data_cell("data[1]"), None);
    assert_eq!(data_cell("items[0].text"), None);
}

#[test]
fn pages_fill_in_order_under_the_repeated_header() {
    // 0.1's docstring: thirty rows of 365760 EMU on pages of 4351338
    let pages = paginate(&[365_760; 30], 4_351_338, 1);
    assert_eq!(pages.first(), Some(&(1..11)));
    assert_eq!(pages.last(), Some(&(21..30)));
    // a row too tall gets a page of its own; a table with no body has no pages
    assert_eq!(
        paginate(&[100_000, 50_000, 900_000, 50_000], 500_000, 1),
        vec![1..2, 2..3, 3..4]
    );
    assert!(paginate(&[100], 500, 1).is_empty());
}

mod reference {
    use crate::args::AddTable;
    use crate::call::DeckCall;
    use crate::recorder::Recorder;
    use crate::shapes::one_stamp_prefix;
    use crate::tables::{add_table, measure_table};
    use ooxml_opc::{Limits, Package};
    use ooxml_slides::Deck;
    use ooxml_tools::{Outcome, ToolArgs, ToolError};
    use serde_json::{json, Value};
    use std::sync::Arc;

    /// test_touched's plan.pptx (three slides).
    const PLAN: &[u8] = include_bytes!(
        "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
    );
    /// 0.1.27's `ppt_add_table` on plan.pptx (ph4-t2/t4/ref/ref_add_table.py): each case's
    /// arguments, its reply (summary, data, created, warnings) or refusal, and the frame it
    /// added to slide 256 as written.
    const REFERENCE: &str = include_str!("add_table-0.1.json");
    const SLIDE: &str = "ppt/slides/slide1.xml";

    struct Never;
    impl ooxml_base::Cancel for Never {
        fn is_cancelled(&self) -> bool {
            false
        }
    }

    /// The cases that wait for a later step: a table on a layout or master (T5 measures one
    /// on a slide built on it; 0.1 refuses the add by accident, measures with a slide).
    const WAITING: [&str; 3] = ["on_layout", "on_master", "measure_layout"];

    /// `arguments` run through the handler: the reply (or refusal) and slide 256's frame added.
    fn run(arguments: &Value) -> (Result<Value, ToolError>, Option<String>) {
        run_on(Package::open(Arc::from(PLAN), &Limits::default()).unwrap(), arguments)
    }

    /// `arguments` run through the handler on `package`, as [`run`].
    fn run_on(package: Package, arguments: &Value) -> (Result<Value, ToolError>, Option<String>) {
        let (reply, recorder) = called(package, arguments);
        let frame = recorder
            .parts()
            .into_iter()
            .find(|(name, _)| name == SLIDE)
            .and_then(|(_, bytes)| {
                let text = String::from_utf8(bytes?).unwrap();
                let from = text.find("<p:graphicFrame>")?;
                Some(one_stamp_prefix(&text[from..text.find("</p:spTree>")?]))
            });
        (reply, frame)
    }

    /// `arguments` run through the handler on `package`: the reply and what was recorded.
    fn called(package: Package, arguments: &Value) -> (Result<Value, ToolError>, Recorder) {
        let deck = Deck::read(package.clone()).unwrap();
        let recorder = Recorder::new(package);
        let given = arguments.as_object().unwrap().clone();
        let call = DeckCall {
            editor: Some(&recorder),
            ..DeckCall::bare(&deck, "ppt_add_table", &given)
        };
        let reply = AddTable::accept(arguments.clone(), Some("pptx")).and_then(|(args, _)| {
            if args.measure == Some(true) {
                return measure_table(&args, &call, &Never).map(|done| {
                    json!({"summary": done.summary, "data": done.data, "created": done.created, "warnings": done.warnings})
                });
            }
            let result = add_table(&args, &call);
            match result.outcome {
                Outcome::Done(done) => Ok(json!({
                    "summary": done.summary,
                    "data": done.data,
                    "created": done.created,
                    "warnings": result.warnings,
                })),
                Outcome::Failed(error) => Err(error),
            }
        });
        (reply, recorder)
    }

    /// `case` of 0.1's as it is answered now: "words" and "here" are too wide for their column of
    /// 30 points and take the lines PowerPoint breaks them over, where 0.1 counted one each
    /// (decision text-word-too-wide-2026-12-26).
    fn by_decision(mut case: Value) -> Value {
        if case["case"] == json!("measure_widths") {
            let text = case.to_string().replace("230.4", "316.8").replace("201.6", "288.0");
            case = serde_json::from_str(&text).unwrap();
        }
        // the size is `data`'s where not given (decision arguments-as-meant-2026-12-26)
        for field in ["rows", "columns"] {
            if case["error"]["message"] == json!(format!("give {field}, or from")) {
                case["error"]["message"] = json!(format!("give {field}, or data or from to fit"));
            }
        }
        case
    }

    #[test]
    fn tables_are_added_and_measured_as_0_1_adds_and_measures_them() {
        let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
        for case in cases.into_iter().map(by_decision) {
            let name = case["case"].as_str().unwrap();
            let (reply, frame) = run(&case["arguments"]);
            if name == "data_longer" {
                // 0.1 dropped the rows past the size (decision arguments-as-meant-2026-12-26)
                let error = reply.unwrap_err();
                assert_eq!(error.field(), Some("rows"), "{}", error.message());
                continue;
            }
            if WAITING.contains(&name) {
                let error = reply.unwrap_err();
                assert!(
                    error.details().contains_key("not_supported"),
                    "{name}: {}",
                    error.message()
                );
                continue;
            }
            if case["ok"] == json!(false) {
                let error = reply.unwrap_err();
                assert_eq!(error.message(), case["error"]["message"].as_str().unwrap(), "{name}");
                assert_eq!(error.code().as_str(), case["error"]["code"].as_str().unwrap(), "{name}");
                assert_eq!(error.field(), case["error"]["field"].as_str(), "{name}");
                continue;
            }
            let reply = reply.unwrap_or_else(|e| panic!("{name}: {}", e.message()));
            assert_eq!(reply["summary"], case["summary"], "{name}");
            assert_eq!(reply["data"], case["data"], "{name}");
            if let Some(expected) = case["frame"].as_str() {
                assert_eq!(frame.as_deref(), Some(one_stamp_prefix(expected).as_str()), "{name}");
            }
        }
    }

    /// A new table takes the style the deck's `tableStyles.xml` names as its `def`, as
    /// PowerPoint's own new table does (decision table-style-def-2026-12-04,
    /// observations/table-insert.json); a deck with none gives PowerPoint's default, and no
    /// `tableStyles.xml` is added (0.1 adds none either). 0.1 gave every new table
    /// {5C22544A-...}.
    #[test]
    fn a_new_table_takes_the_decks_default_style() {
        let plan = Package::open(Arc::from(PLAN), &Limits::default()).unwrap();
        let styles = String::from_utf8(plan.read("ppt/tableStyles.xml").unwrap().unwrap().to_vec()).unwrap();
        let light = styles.replace(
            "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}",
            "{0E3FDE45-AF77-4B5C-9715-49D594BDF05E}",
        );
        let arguments = json!({"doc": "d1", "slide": "s:256", "box": {"x": 40, "y": 160, "w": 400, "h": 90},
                               "rows": 2, "columns": 2});
        let deck = plan.with_bytes("ppt/tableStyles.xml", Arc::from(light.into_bytes()));
        let (reply, frame) = run_on(deck, &arguments);
        assert_eq!(reply.unwrap()["data"]["style"], json!("Light Style 1 - Accent 2"));
        assert!(frame
            .unwrap()
            .contains("<a:tableStyleId>{0E3FDE45-AF77-4B5C-9715-49D594BDF05E}</a:tableStyleId>"));
        // named, the style named
        let mut named = arguments.clone();
        named["style"] = json!("Medium Style 2 - Accent 1");
        let deck = plan.with_bytes("ppt/tableStyles.xml", Arc::from(styles.clone().into_bytes()));
        let (_, frame) = run_on(deck, &named);
        assert!(frame.unwrap().contains("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"));
    }

    /// 0.1.27's `ppt_add_table` with `continue` on plan.pptx (ph4-t2/t5c/ref/ref_continue.py):
    /// each case's reply (or refusal) and every slide's shapes after it (id, name, placeholder
    /// type, text).
    const CONTINUED: &str = include_str!("continue-0.1.json");

    #[test]
    fn a_table_continues_over_new_slides_as_0_1_continues_it() {
        let cases: Vec<Value> = serde_json::from_str(CONTINUED).unwrap();
        for case in cases {
            let name = case["case"].as_str().unwrap();
            let plan = Package::open(Arc::from(PLAN), &Limits::default()).unwrap();
            let (reply, recorder) = called(plan.clone(), &case["arguments"]);
            let expected = &case["reply"];
            if expected["ok"] == json!(false) {
                let error = reply.unwrap_err();
                assert_eq!(
                    error.message(),
                    expected["error"]["message"].as_str().unwrap(),
                    "{name}"
                );
                assert_eq!(error.field(), expected["error"]["field"].as_str(), "{name}");
                continue;
            }
            let reply = reply.unwrap_or_else(|e| panic!("{name}: {}", e.message()));
            for field in ["summary", "created", "data"] {
                assert_eq!(reply[field], expected[field], "{name}: {field}");
            }
            let mut after = plan;
            for (part, bytes) in recorder.parts() {
                after = match bytes {
                    Some(bytes) => after.with_bytes(&part, Arc::from(bytes)),
                    None => after.without(&part).unwrap(),
                };
            }
            let deck = Deck::read(after).unwrap();
            let slides: Vec<Value> = deck.slides().iter().map(|entry| shapes_of(&deck, entry)).collect();
            assert_eq!(Value::from(slides), case["slides"], "{name}");
        }
    }

    /// A slide as the reference lists it: its address, its layout's name, and each shape's id,
    /// name, placeholder type and text.
    fn shapes_of(deck: &Deck, entry: &ooxml_slides::SlideEntry) -> Value {
        let sheet = crate::read::sheet::Sheet::of(deck, &entry.part).unwrap();
        let shapes: Vec<Value> = sheet
            .shapes()
            .iter()
            .filter(|s| s.top)
            .map(|s| {
                let local = s.local.clone().unwrap_or_default();
                let name = s
                    .element
                    .child_elements()
                    .find(|e| ooxml_xml::view::local(e).starts_with("nv"))
                    .and_then(|nv| ooxml_xml::view::child(nv, "cNvPr"))
                    .and_then(|e| ooxml_xml::view::attr(e, "name"))
                    .unwrap_or_default()
                    .to_owned();
                let ph = s
                    .placeholder
                    .and_then(|p| ooxml_xml::view::attr(p, "type"))
                    .map(str::to_owned);
                let text = crate::text::facts::body_text(ooxml_xml::view::child(s.element, "txBody"));
                json!([format!("{}.{local}", entry.id), name, ph, text])
            })
            .collect();
        let layout = deck
            .layouts()
            .unwrap_or_default()
            .into_iter()
            .find(|l| Some(&l.part) == entry.layout.as_ref())
            .map(|l| l.name);
        json!({"slide": format!("s:{}", entry.id), "layout": layout, "shapes": shapes})
    }
}
