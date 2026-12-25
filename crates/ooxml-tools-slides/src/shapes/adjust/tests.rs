//! Adjustments through `ppt_add_shape`, `ppt_set_shape` and `ppt_read_slides`.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::args::{AddShape, ReadSlides, SetShape};
use crate::call::DeckCall;
use crate::recorder::Recorder;
use ooxml_drawingml::adjustments::is_angle;
use ooxml_drawingml::presets::presets;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_tools::{Outcome, ToolArgs, ToolError};
use serde_json::{json, Value};
use std::sync::Arc;

const SLIDE: &str = "ppt/slides/slide1.xml";

struct Never;
impl ooxml_base::Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn deck() -> Package {
    let bytes: &[u8] = include_bytes!("../set_shape/set_shape.pptx");
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

/// `items` through `tool`: the reply's warnings and the shapes made or changed, and the deck
/// after.
fn call(package: &Package, tool: &str, items: Value) -> Result<(Vec<String>, Vec<String>, Package), ToolError> {
    let deck = Deck::read(package.clone()).unwrap();
    let recorder = Recorder::new(package.clone());
    let mut arguments = json!({"doc": "d1", "items": items});
    if tool == "ppt_add_shape" {
        arguments["slide"] = json!("s:256");
    }
    let given = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        editor: Some(&recorder),
        ..DeckCall::bare(&deck, tool, &given)
    };
    let result = if tool == "ppt_add_shape" {
        super::super::add_shape(&AddShape::accept(arguments, Some("pptx"))?.0, &call)
    } else {
        super::super::set_shape(&SetShape::accept(arguments, Some("pptx"))?.0, &call)
    };
    let mut after = package.clone();
    for (name, bytes) in recorder.parts() {
        if let Some(bytes) = bytes {
            after = after.with_bytes(&name, Arc::from(bytes));
        }
    }
    match result.outcome {
        Outcome::Done(done) => Ok((
            done.warnings.iter().chain(&result.warnings).cloned().collect(),
            done.created.iter().chain(&done.changed).cloned().collect(),
            after,
        )),
        Outcome::Failed(error) => Err(error),
    }
}

/// A call's warnings, and the adjustments its shape states after it.
type Added = (Vec<String>, Vec<(String, i64)>);

/// One preset with `adjustments` added in a 200 x 100 box: the warnings, and its `a:avLst` as
/// name and value.
fn add(preset: &str, adjustments: Value) -> Result<Added, ToolError> {
    let item = json!({"preset": "other", "preset_name": preset, "adjustments": adjustments,
                      "box": {"x": 10, "y": 10, "w": 200, "h": 100}});
    let (warnings, _, after) = call(&deck(), "ppt_add_shape", json!([item]))?;
    Ok((warnings, written(&after, preset)))
}

/// The adjustments of the last shape of `preset` on the slide.
fn written(package: &Package, preset: &str) -> Vec<(String, i64)> {
    let slide = String::from_utf8(package.read(SLIDE).unwrap().unwrap().to_vec()).unwrap();
    let from = slide.rfind(&format!("prst=\"{preset}\"")).unwrap();
    let own = &slide[from..from + slide[from..].find("</p:spPr>").unwrap()];
    own.split("<a:gd name=\"")
        .skip(1)
        .map(|gd| {
            let (name, rest) = gd.split_once('"').unwrap();
            let value = rest.split_once("val ").unwrap().1.split_once('"').unwrap().0;
            (name.to_owned(), value.parse().unwrap())
        })
        .collect()
}

fn read(package: &Package, id: &str) -> Value {
    let deck = Deck::read(package.clone()).unwrap();
    let arguments = json!({"doc": "d1", "detail": "geometry", "slides": [1]});
    let given = arguments.as_object().unwrap().clone();
    let (args, _) = ReadSlides::accept(arguments, Some("pptx")).unwrap();
    let call = DeckCall::bare(&deck, "ppt_read_slides", &given);
    let done = crate::read::read_slides::read_slides(&args, &call, &Never).unwrap();
    let data = serde_json::to_value(&done.data).unwrap();
    let entries = data.as_array().or_else(|| data["shapes"].as_array()).unwrap();
    entries.iter().find(|e| e["id"] == id).unwrap()["adjustments"].clone()
}

fn pairs(given: &[(&str, i64)]) -> Vec<(String, i64)> {
    given.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect()
}

#[test]
fn a_quarter_circle_is_taken_in_degrees_and_raw() {
    let quarter = pairs(&[("adj1", 0), ("adj2", 5_400_000)]);
    let degrees =
        json!([{"name": "adj1", "value": 0, "unit": "degrees"}, {"name": "adj2", "value": 90, "unit": "degrees"}]);
    assert_eq!(add("arc", degrees).unwrap(), (vec![], quarter.clone()));
    let raw = json!([{"name": "adj1", "value": 0}, {"name": "adj2", "value": 5_400_000}]);
    assert_eq!(add("arc", raw).unwrap(), (vec![], quarter));
    // a call as before `unit`: the same value, the angle left out named
    let (warnings, values) = add("arc", json!([{"name": "adj2", "value": 900_000}])).unwrap();
    assert_eq!(values, pairs(&[("adj1", 16_200_000), ("adj2", 900_000)]));
    assert_eq!(
        warnings,
        ["items[0].adjustments: left out, so arc's default: adj1 16200000"]
    );
    let (warnings, _) = add("arc", json!([{"name": "adj2", "value": 90, "unit": "degrees"}])).unwrap();
    assert_eq!(
        warnings,
        ["items[0].adjustments: left out, so arc's default: adj1 270 degrees"]
    );
}

#[test]
fn degrees_wrap_round_a_full_circle_and_no_further() {
    let one = |value: f64| {
        let given = json!([{"name": "adj1", "value": value, "unit": "degrees"}, {"name": "adj2", "value": 0}]);
        add("pie", given).unwrap()
    };
    assert_eq!(one(-90.0), (vec![], pairs(&[("adj1", 16_200_000), ("adj2", 0)])));
    assert_eq!(one(450.0).1[0].1, 5_400_000);
    assert_eq!(one(360.0), (vec![], pairs(&[("adj1", 21_600_000), ("adj2", 0)])));
}

#[test]
fn a_value_the_preset_pins_is_written_and_said_in_its_unit() {
    let (warnings, values) = add("roundRect", json!([{"name": "adj", "value": 80000, "unit": "raw"}])).unwrap();
    assert_eq!(values, pairs(&[("adj", 80_000)]));
    assert_eq!(
        warnings,
        ["items[0].adjustments: roundRect adj takes 0 to 50000 at this size; PowerPoint draws 80000 as 50000"]
    );
    let given = json!([{"name": "adj2", "value": 45, "unit": "degrees"}]);
    let (warnings, values) = add("mathNotEqual", given).unwrap();
    assert_eq!(values[1].1, 2_700_000);
    assert_eq!(
        warnings,
        [
            "items[0].adjustments: mathNotEqual adj2 takes 70 degrees to 110 degrees at this size; PowerPoint draws \
          45 degrees as 70 degrees"
        ]
    );
}

#[test]
fn what_an_adjustment_cannot_be_is_refused_with_the_way_out() {
    let error = add("roundRect", json!([{"name": "adj", "value": 45, "unit": "degrees"}])).unwrap_err();
    assert_eq!(
        error.message(),
        "roundRect adj is not an angle: unit raw, 1/100000 of a side, 0 to 50000 at this size"
    );
    assert_eq!(error.field(), Some("items[0].adjustments[0]"));
    let error = add("arc", json!([{"name": "adj1", "value": 90_000_000}])).unwrap_err();
    assert!(
        error.message().ends_with("give an angle with unit degrees"),
        "{}",
        error.message()
    );
    let error = add("arc", json!([{"name": "adj9", "value": 90, "unit": "degrees"}])).unwrap_err();
    assert_eq!(
        error.message(),
        "arc has no adjustment ['adj9']; it has ['adj1', 'adj2']"
    );
}

/// Every angle of every preset, and a length beside it: added, read, and sent back to a shape
/// at its defaults gives the same file values.
#[test]
fn a_read_is_sent_back_as_the_same_file_values() {
    let mut angles = 0;
    for preset in presets() {
        let of: Vec<&str> = preset
            .adjustments
            .iter()
            .filter(|(n, _)| is_angle(preset, n))
            .map(|(n, _)| n.as_str())
            .collect();
        if of.is_empty() {
            continue;
        }
        angles += of.len();
        // 77.77785 degrees, each angle a little more: not a round number of either unit
        let given: Vec<Value> = of
            .iter()
            .enumerate()
            .map(|(i, n)| json!({"name": n, "value": 4_666_671 + i}))
            .collect();
        let item = |adjustments: Value| {
            json!({"preset": "other", "preset_name": preset.name, "adjustments": adjustments,
                   "box": {"x": 10, "y": 10, "w": 200, "h": 100}})
        };
        let (_, made, after) = call(&deck(), "ppt_add_shape", json!([item(json!(given))])).unwrap();
        let shown = read(&after, &made[0]);
        for one in shown.as_array().unwrap() {
            let angle = of.contains(&one["name"].as_str().unwrap());
            assert_eq!(one.get("unit").is_some(), angle, "{} {one}", preset.name);
        }
        let plain =
            json!([{"preset": "other", "preset_name": preset.name, "box": {"x": 0, "y": 0, "w": 200, "h": 100}}]);
        let (_, made, bare) = call(&deck(), "ppt_add_shape", plain).unwrap();
        assert_eq!(read(&bare, &made[0]), Value::Null);
        let back = json!([{"targets": [made[0]], "adjustments": shown}]);
        let (_, _, sent) = call(&bare, "ppt_set_shape", back).unwrap();
        assert_eq!(
            written(&sent, &preset.name),
            written(&after, &preset.name),
            "{}",
            preset.name
        );
    }
    assert_eq!(angles, 18);
}
