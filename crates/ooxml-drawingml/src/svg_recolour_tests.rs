#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use serde_json::Value;

/// ooxml-edit 0.130's `svg.recolor` and `stroke_units` on made-up SVGs (ph4-t2/t3e2/
/// ref_recolour.py): each SVG, each set of arguments, and each case's output or refusal.
const REFERENCE: &str = include_str!("svg_recolour-0.1.json");

/// A case's arguments as the recolour takes them (the reference's defaults: Text 1's black
/// and class for a stroke a weight alone adds).
fn recolour_of(args: &Value) -> Recolour {
    let text = |key: &str| args.get(key).and_then(Value::as_str).map(str::to_owned);
    let number = |key: &str, default: f64| args.get(key).and_then(Value::as_f64).unwrap_or(default);
    Recolour {
        fill: text("fill").map(|colour| Paint {
            colour,
            class: text("fill_class"),
            opacity: number("opacity", 1.0),
        }),
        stroke: text("stroke").map(|colour| Paint {
            colour,
            class: text("stroke_class"),
            opacity: number("stroke_opacity", 1.0),
        }),
        stroke_width: args.get("stroke_width").and_then(Value::as_f64),
        default_stroke: ("#000000".to_owned(), Some("MsftOfcThm_Text1_Stroke_v2".to_owned())),
    }
}

#[test]
fn an_svg_is_recoloured_as_0_1_recoloured_it() {
    let reference: Value = serde_json::from_str(REFERENCE).unwrap();
    let cases = reference["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 72);
    for case in cases {
        let (svg, args) = (case["svg"].as_str().unwrap(), case["args"].as_str().unwrap());
        let data = reference["svgs"][svg].as_str().unwrap().as_bytes();
        let got = recolour(data, &recolour_of(&reference["args"][args]));
        match case.get("out").and_then(Value::as_str) {
            Some(out) => assert_eq!(String::from_utf8(got.unwrap()).unwrap(), out, "{svg} {args}"),
            None => assert_eq!(got.unwrap_err().0, case["error"].as_str().unwrap(), "{svg} {args}"),
        }
    }
}

#[test]
fn an_outline_weight_is_scaled_to_the_svgs_units() {
    let reference: Value = serde_json::from_str(REFERENCE).unwrap();
    for case in reference["units"].as_array().unwrap() {
        let svg = case["svg"].as_str().unwrap();
        let data = reference["svgs"][svg].as_str().unwrap().as_bytes();
        let got = stroke_units(data, case["w"].as_i64().unwrap(), case["h"].as_i64().unwrap()).unwrap();
        assert!((got - case["units"].as_f64().unwrap()).abs() < 1e-18, "{svg}: {got}");
    }
    let no_size = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect/></svg>";
    assert!(stroke_units(no_size, 100, 100).is_err());
}

#[test]
fn a_theme_colour_has_powerpoints_class() {
    assert_eq!(theme_class("accent2", false).unwrap(), "MsftOfcThm_Accent2_Fill_v2");
    assert_eq!(theme_class("tx1", true).unwrap(), "MsftOfcThm_Text1_Stroke_v2");
    assert_eq!(theme_class("dk1", true).unwrap(), "MsftOfcThm_MainDark1_Stroke_v2");
    assert!(theme_class("phClr", false).is_none());
}
