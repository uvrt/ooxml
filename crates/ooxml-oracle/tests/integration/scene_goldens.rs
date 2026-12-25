//! The scene and preset goldens, as a test: every scene ooxml-common's golden harness draws
//! -- the resolved slides frozen under `python/ooxml-common/tests/fixtures/scenes`, and the
//! hand-built scenes (`tests/data/handmade-scenes.json`, frozen from 0.3.10's harness) -- and
//! the sheet of every preset geometry, painted by `ooxml-render` under PowerPoint's rules and
//! Word's, must equal its golden (`tests/golden/scenes`, `tests/golden/presets`) byte for
//! byte. Where PowerPoint was measured to differ from 0.3.10 a case is drawn as the SVG
//! `frozen/pptx2svg/scene-known.json` names for it instead (0.3.10's golden kept frozen): a
//! registered decision and its observation, and only while the case still differs from
//! 0.3.10's. With `SCENE_KNOWN_BLESS=1` each such SVG is written.

#[cfg(test)]
mod goldens {
    use ooxml_drawingml::drawable::{
        BodyProperties, Colour, Element, Fill, Geometry, Outline, Paragraph, ParagraphProperties, RunProperties, Shape,
        TextBody, TextRun, Transform,
    };
    use serde_json::Value;

    const COMMON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../python/ooxml-common/tests");

    /// [`compare`] of `case` with the SVG `known` names for it, or with its `frozen` golden.
    fn compare_case(
        case: &str,
        produced: &str,
        frozen: &str,
        known: &std::collections::BTreeMap<String, String>,
        failures: &mut Vec<String>,
    ) {
        let Some(golden) = known.get(case) else {
            return compare(case, produced, frozen, failures);
        };
        assert_ne!(
            produced,
            std::fs::read_to_string(frozen).unwrap(),
            "{case} is drawn as 0.3.10 drew it again: its scene-known entry is stale"
        );
        let path = format!("{}/../../{golden}", env!("CARGO_MANIFEST_DIR"));
        if std::env::var_os("SCENE_KNOWN_BLESS").is_some() {
            std::fs::write(&path, produced).unwrap();
        }
        compare(case, produced, &path, failures);
    }

    fn compare(name: &str, produced: &str, path: &str, failures: &mut Vec<String>) {
        let expected = std::fs::read_to_string(path).unwrap();
        if produced != expected {
            let at = produced
                .bytes()
                .zip(expected.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(produced.len().min(expected.len()));
            let from = at.saturating_sub(100);
            failures.push(format!(
                "{name} at byte {at}:\n  rust:   {}\n  python: {}",
                produced.get(from..(at + 150).min(produced.len())).unwrap_or("?"),
                expected.get(from..(at + 150).min(expected.len())).unwrap_or("?")
            ));
        }
    }

    /// The preset sheet's case under PowerPoint's rules.
    const SHEET: &str = "sheet-powerpoint";

    fn scenes() -> Vec<(String, Value)> {
        let manifest: Value =
            serde_json::from_str(&std::fs::read_to_string(format!("{COMMON}/fixtures/scenes.json")).unwrap()).unwrap();
        let mut out: Vec<(String, Value)> = manifest
            .as_object()
            .unwrap()
            .keys()
            .map(|name| {
                let data = std::fs::read_to_string(format!("{COMMON}/fixtures/scenes/{name}.json")).unwrap();
                (name.clone(), serde_json::from_str(&data).unwrap())
            })
            .collect();
        let handmade: Value = serde_json::from_str(include_str!("../data/handmade-scenes.json")).unwrap();
        for (name, scene) in handmade.as_object().unwrap() {
            out.push((name.clone(), scene.clone()));
        }
        out
    }

    /// The scene cases drawn as PowerPoint draws them, by case: the SVG, repository-relative.
    fn known_cases() -> std::collections::BTreeMap<String, String> {
        let oracle = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(oracle.join("frozen/pptx2svg/scene-known.json")).unwrap();
        let mut out = std::collections::BTreeMap::new();
        for k in ooxml_oracle::slides_model::Known::read(&text).unwrap() {
            assert!(
                oracle.join("../..").join(&k.observation).is_file(),
                "{} is missing",
                k.observation
            );
            let (case, golden) = k.case.expect("a scene entry names its case");
            out.insert(case, golden);
        }
        out
    }

    #[test]
    fn every_scene_golden_is_drawn_byte_for_byte() {
        let known = known_cases();
        let mut cases = vec![SHEET.to_owned()];
        let mut failures = Vec::new();
        let mut count = 0;
        for (name, scene) in scenes() {
            let elements: Vec<Element> = scene["elements"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| ooxml_oracle::scene_data::element(e).unwrap())
                .collect();
            let (w, h) = (
                scene["width_emu"].as_f64().unwrap(),
                scene["height_emu"].as_f64().unwrap(),
            );
            for rules in ["powerpoint", "word"] {
                let produced = ooxml_oracle::drawing::document(&elements, w, h, rules, &[]);
                let case = format!("{name}-{rules}");
                let frozen = format!("{COMMON}/golden/scenes/{case}.svg");
                compare_case(&case, &produced, &frozen, &known, &mut failures);
                cases.push(case);
                count += 1;
            }
        }
        assert_eq!(count, 38, "{count} scene cases");
        let stale: Vec<_> = known.keys().filter(|c| !cases.contains(c)).collect();
        assert!(stale.is_empty(), "scene-known entries no case matches: {stale:?}");
        assert!(
            failures.is_empty(),
            "{} of {count} differ:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }

    /// Each preset in a 1.2 x 0.75 inch box, eight to a row, its name as its text.
    fn preset_sheet() -> (Vec<Element>, f64, f64) {
        let (cell_w, cell_h, gap, per_row) = (1_097_280.0, 685_800.0, 182_880.0, 8usize);
        let mut names: Vec<String> = ooxml_drawingml::presets::presets()
            .iter()
            .map(|p| p.name.clone())
            .collect();
        names.push("bendUpArrow".into());
        names.sort();
        names.push("noSuchPreset".into());
        let elements = names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let (column, row) = ((index % per_row) as f64, (index / per_row) as f64);
                let body = TextBody {
                    paragraphs: vec![Paragraph {
                        runs: vec![TextRun {
                            text: name.clone(),
                            properties: RunProperties {
                                font_size: Some(7.0),
                                ..RunProperties::default()
                            },
                        }],
                        properties: ParagraphProperties::aligned("ctr"),
                        end_properties: None,
                    }],
                    properties: BodyProperties {
                        anchor: "ctr".into(),
                        ..BodyProperties::default()
                    },
                };
                Element::Shape(Box::new(Shape {
                    transform: Transform::of(
                        gap + column * (cell_w + gap),
                        gap + row * (cell_h + gap),
                        cell_w,
                        cell_h,
                    ),
                    geometry: Geometry::preset(name),
                    fill: Some(Fill::Solid(Colour::opaque("#DCE6F2"))),
                    outline: Some(Outline::solid(12700.0, Colour::opaque("#1F4E79"))),
                    text: Some(body),
                    ..Shape::default()
                }))
            })
            .collect();
        let rows = names.len().div_ceil(per_row) as f64;
        (
            elements,
            gap + per_row as f64 * (cell_w + gap),
            gap + rows * (cell_h + gap),
        )
    }

    #[test]
    fn every_preset_draws_as_its_golden() {
        let known = known_cases();
        let (elements, w, h) = preset_sheet();
        let mut failures = Vec::new();
        for rules in ["powerpoint", "word"] {
            let produced = ooxml_oracle::drawing::document(&elements, w, h, rules, &[]);
            let case = format!("sheet-{rules}");
            let frozen = format!("{COMMON}/golden/presets/{case}.svg");
            compare_case(&case, &produced, &frozen, &known, &mut failures);
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
