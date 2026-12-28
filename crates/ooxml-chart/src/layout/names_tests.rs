//! The names along an axis against every chart measured in PowerPoint
//! (`powerpoint/observations/chart-crowded-names.json`, chart-crowded-names-2026-12-27): which are
//! shown, their turn, lines and cut, where each stands, and the plot's box. Word draws them so
//! too (`word/observations/chart-crowded-names-word.json`).

use super::point_look_tests::laid_sized;
use super::text::text_width;
use super::Laid;
use crate::rules::{ChartRules, POWERPOINT, WORD};
use ooxml_drawingml::drawable::Element;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const EMU: f64 = 12_700.0;
/// How far a text or an edge of the plot may stand off: a title's and a side legend's bands, which
/// other observations fitted, are up to 1.3 pt off here.
const NEAR: f64 = 1.4;
const OBSERVED_IN_WORD: &str = include_str!("../../../ooxml-oracle/word/observations/chart-crowded-names-word.json");
const OBSERVED: &str = include_str!("../../../ooxml-oracle/powerpoint/observations/chart-crowded-names.json");

/// What a case's spec says of `key`, or the observation's default.
pub(super) struct Spec<'v> {
    pub case: &'v Value,
    pub default: &'v Value,
}

impl<'v> Spec<'v> {
    fn get(&self, key: &str) -> &'v Value {
        self.case.get(key).unwrap_or_else(|| &self.default[key])
    }

    fn text(&self, key: &str) -> &'v str {
        self.get(key).as_str().unwrap_or("")
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key).as_f64()
    }

    fn is(&self, key: &str) -> bool {
        self.get(key).as_bool().unwrap_or(false)
    }
}

fn literal(kind: &str, values: &[String]) -> String {
    let points: String = values
        .iter()
        .enumerate()
        .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
        .collect();
    let count = values.len();
    format!(r#"<c:{kind}><c:ptCount val="{count}"/>{points}</c:{kind}>"#)
}

fn one_or(when: bool, text: String) -> String {
    if when {
        text
    } else {
        String::new()
    }
}

/// An axis: its kind and ids, then its way, labels, crossing, size, rotation and what follows.
fn axis(kind: &str, ids: (u8, u8), face: &str, own: (&str, &str, &str, f64, Option<f64>), more: &str) -> String {
    let (way, labels, crosses, size, turn) = own;
    let rotation = turn.map_or(String::new(), |t| format!(r#" rot="{}" vert="horz""#, t * 60_000.0));
    format!(
        r#"<c:{kind}><c:axId val="{}"/><c:scaling><c:orientation val="{way}"/></c:scaling><c:delete val="0"/><c:numFmt formatCode="General" sourceLinked="0"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="{labels}"/><c:spPr><a:ln w="9525"><a:solidFill><a:srgbClr val="888888"/></a:solidFill></a:ln></c:spPr><c:txPr><a:bodyPr{rotation}/><a:p><a:pPr><a:defRPr sz="{}"><a:latin typeface="{face}"/></a:defRPr></a:pPr></a:p></c:txPr><c:crossAx val="{}"/><c:crosses val="{crosses}"/>{more}</c:{kind}>"#,
        ids.0,
        size * 100.0,
        ids.1
    )
}

/// The chart part of a case, as `chart_crowded_names_probe.py` makes it.
pub(super) fn part(spec: &Spec<'_>) -> String {
    let names: Vec<String> = spec
        .get("names")
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap().to_owned())
        .collect();
    let values: Vec<String> = match spec.get("values").as_array() {
        Some(values) => values.iter().map(Value::to_string).collect(),
        None => (0..names.len()).map(|i| (3 + (i * 7) % 5).to_string()).collect(),
    };
    let kind = spec.text("kind");
    let (lying, bars) = (kind == "bar", matches!(kind, "bar" | "col"));
    let series = format!(
        r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>S</c:v></c:tx>{}<c:cat>{}</c:cat><c:val>{}</c:val></c:ser><c:gapWidth val="60"/><c:axId val="1"/><c:axId val="2"/>"#,
        one_or(
            kind == "line",
            r#"<c:marker><c:symbol val="none"/></c:marker>"#.to_owned()
        ),
        literal("strLit", &names),
        literal("numLit", &values)
    );
    let (plot, grouping) = if bars { ("bar", "clustered") } else { (kind, "standard") };
    let way = one_or(bars, format!(r#"<c:barDir val="{kind}"/>"#));
    let plot =
        format!(r#"<c:{plot}Chart>{way}<c:grouping val="{grouping}"/><c:varyColors val="0"/>{series}</c:{plot}Chart>"#);
    let down = lying && !spec.is("reversed");
    let asked = |key: &str, tag: &str| {
        let value = spec.number(key);
        value.map_or(String::new(), |v| format!(r#"<c:{tag} val="{v}"/>"#))
    };
    let face = spec.text("face");
    let own = (
        if down { "maxMin" } else { "minMax" },
        spec.text("labels"),
        spec.text("crosses"),
        spec.number("size").unwrap(),
        spec.number("rot"),
    );
    let names_axis = axis("catAx", (1, 2), face, own, &asked("skip", "tickLblSkip"));
    let between = if spec.is("on_ticks") { "midCat" } else { "between" };
    let more = format!(r#"<c:crossBetween val="{between}"/>{}"#, asked("unit", "majorUnit"));
    let crosses = if down { "max" } else { "autoZero" };
    let own = ("minMax", "nextTo", crosses, 10.0, spec.number("value_rot"));
    let values_axis = axis("valAx", (2, 1), face, own, &more);
    let legend = spec.get("legend").as_str().map_or(String::new(), |at| {
        format!(r#"<c:legend><c:legendPos val="{at}"/><c:overlay val="0"/></c:legend>"#)
    });
    let title = one_or(
        spec.is("title"),
        r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr><a:defRPr sz="1400"/></a:pPr><a:r><a:rPr lang="en-US" sz="1400"/><a:t>Title</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#.to_owned(),
    );
    let none = u8::from(!spec.is("title"));
    format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart>{title}<c:autoTitleDeleted val="{none}"/><c:plotArea><c:layout/>{plot}{names_axis}{values_axis}</c:plotArea>{legend}</c:chart></c:chartSpace>"#
    )
}

/// A text: what it says, its degrees read upwards, and where its baseline starts, points.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Drawn {
    pub text: String,
    pub turn: f64,
    pub at: (f64, f64),
}

/// The plot's box by its axis lines: left, top, right, bottom.
pub(super) fn plot_of(laid: &Laid) -> [f64; 4] {
    let mut plot = [0.0; 4];
    for element in &laid.elements {
        let Element::Connector(c) = element else { continue };
        let t = &c.transform;
        let (left, top) = (t.offset_x / EMU, t.offset_y / EMU);
        if t.extent_height == 0.0 {
            (plot[0], plot[2]) = (left, left + t.extent_width / EMU);
        } else if t.extent_width == 0.0 {
            (plot[1], plot[3]) = (top, top + t.extent_height / EMU);
        }
    }
    plot
}

pub(super) fn texts_of(laid: &Laid, spec: &Spec<'_>, plot: [f64; 4], rules: &ChartRules) -> Vec<Drawn> {
    let office = ooxml_fonts::testing::repo_office_tables();
    let mut out = Vec::new();
    for element in &laid.elements {
        let Element::Shape(shape) = element else { continue };
        let Some(paragraph) = shape.text.as_ref().and_then(|t| t.paragraphs.first()) else {
            continue;
        };
        let Some(run) = paragraph.runs.first() else { continue };
        let (Some(size), family) = (run.properties.font_size, run.properties.font_family.as_deref()) else {
            continue;
        };
        let box_ = super::text::font_box(&office, family, size);
        let t = &shape.transform;
        let (width, height) = (t.extent_width / EMU, t.extent_height / EMU);
        let long = text_width(&office, &run.text, family, size, None);
        let along = match paragraph.properties.alignment.as_deref().unwrap_or("l") {
            "r" => width / 2.0 - long,
            "ctr" => -long / 2.0,
            _ => -width / 2.0,
        };
        let first = match rules.first_baseline {
            crate::rules::FirstBaseline::Descent => box_.ascent,
            crate::rules::FirstBaseline::Box => box_.first_baseline(),
        };
        let down = first - height / 2.0;
        let (sin, cos) = t.rotation.to_radians().sin_cos();
        let (x, y) = (t.offset_x / EMU + width / 2.0, t.offset_y / EMU + height / 2.0);
        let at = (x + along * cos - down * sin, y + along * sin + down * cos);
        let number = run.text.parse::<i64>().is_ok()
            && if spec.text("kind") == "bar" {
                spec.number("value_rot").is_none() && at.1 > plot[3] + 3.0
            } else {
                t.rotation == 0.0 && at.0 < plot[0] - 2.0 && at.1 < plot[3] + 9.0
            };
        if !number && run.text != "S" && run.text != "Title" {
            out.push(Drawn {
                text: run.text.clone(),
                turn: -t.rotation,
                at,
            });
        }
    }
    out
}

fn observed_texts(case: &Value) -> Vec<Drawn> {
    let texts = case["texts"].as_array().unwrap().iter();
    texts
        .map(|t| Drawn {
            text: t[0].as_str().unwrap().to_owned(),
            turn: t[1].as_f64().unwrap(),
            at: (t[2].as_f64().unwrap(), t[3].as_f64().unwrap()),
        })
        .collect()
}

fn sorted(mut texts: Vec<Drawn>) -> Vec<Drawn> {
    texts.sort_by(|a, b| {
        let key = |d: &Drawn| (d.text.clone(), d.turn);
        key(a)
            .partial_cmp(&key(b))
            .unwrap()
            .then(a.at.partial_cmp(&b.at).unwrap())
    });
    texts
}

/// How a case is drawn otherwise than it was measured: `None` for the same names, else the first
/// text that differs; and the furthest a text and an edge of the plot stand off.
fn against(name: &str, case: &Value, default: &Value, rules: &ChartRules) -> (Option<String>, f64, f64) {
    let spec = Spec {
        case: &case["spec"],
        default,
    };
    let size = (spec.number("w").unwrap(), spec.number("h").unwrap());
    let laid = laid_sized(&part(&spec), rules, size);
    let plot = plot_of(&laid);
    let (ours, theirs) = (
        sorted(texts_of(&laid, &spec, plot, rules)),
        sorted(observed_texts(case)),
    );
    let said = |d: &[Drawn]| d.iter().map(|d| (d.text.clone(), d.turn)).collect::<Vec<_>>();
    if said(&ours) != said(&theirs) {
        let (a, b) = (said(&ours), said(&theirs));
        let at = a
            .iter()
            .zip(&b)
            .position(|(a, b)| a != b)
            .unwrap_or(a.len().min(b.len()));
        return (
            Some(format!(
                "{name}: {} of ours, {} theirs, {:?} for {:?}",
                a.len(),
                b.len(),
                a.get(at),
                b.get(at)
            )),
            0.0,
            0.0,
        );
    }
    let off = |a: &Drawn, b: &Drawn| (a.at.0 - b.at.0).abs().max((a.at.1 - b.at.1).abs());
    let texts = ours.iter().zip(&theirs).map(|(a, b)| off(a, b)).fold(0.0, f64::max);
    let edges = case["plot"].as_array().unwrap().iter().zip(plot);
    let edges = edges.map(|(a, b)| (a.as_f64().unwrap() - b).abs()).fold(0.0, f64::max);
    (None, texts, edges)
}

fn named(observed: &Value, key: &str) -> BTreeSet<String> {
    let names = observed[key].as_object().map(|o| o.keys().cloned().collect());
    names.unwrap_or_default()
}

/// The cases of `observed` whose names differ (each said), and those that stand off.
fn compared(observed: &Value, rules: &ChartRules) -> (BTreeMap<String, String>, BTreeMap<String, (f64, f64)>) {
    let (mut other, mut off) = (BTreeMap::new(), BTreeMap::new());
    for (name, case) in observed["cases"].as_object().unwrap() {
        let (differs, text, edge) = against(name, case, &observed["spec"], rules);
        if let Some(said) = differs {
            other.insert(name.clone(), said);
        } else if text > NEAR || edge > NEAR {
            off.insert(name.clone(), (text, edge));
        }
    }
    (other, off)
}

#[test]
fn every_measured_chart_has_its_names_as_powerpoint_drew_them() {
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    assert!(observed["cases"].as_object().unwrap().len() >= 635);
    let (other, off) = compared(&observed, &POWERPOINT);
    let names: BTreeSet<String> = other.keys().cloned().collect();
    assert_eq!(names, named(&observed, "not_followed"), "{other:#?}");
    let names: BTreeSet<String> = off.keys().cloned().collect();
    assert_eq!(names, named(&observed, "stands_off"), "{off:#?}");
}

#[test]
fn word_draws_the_names_as_powerpoint_does() {
    let observed: Value = serde_json::from_str(OBSERVED_IN_WORD).unwrap();
    assert!(observed["cases"].as_object().unwrap().len() >= 24);
    let (other, off) = compared(&observed, &WORD);
    assert!(other.is_empty(), "{other:#?}");
    let names: BTreeSet<String> = off.keys().cloned().collect();
    assert_eq!(names, named(&observed, "stands_off"), "{off:#?}");
}

fn drawn(case: &str, size: (f64, f64)) -> Vec<Drawn> {
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    let case: Value = serde_json::from_str(case).unwrap();
    let spec = Spec {
        case: &case,
        default: &observed["spec"],
    };
    let laid = laid_sized(&part(&spec), &POWERPOINT, size);
    let plot = plot_of(&laid);
    texts_of(&laid, &spec, plot, &POWERPOINT)
}

#[test]
fn a_name_that_just_fits_does_not_turn_through_a_rounding() {
    // the width at which five of the word fit exactly, and that width as EMU round it
    let office = ooxml_fonts::testing::repo_office_tables();
    let word = text_width(&office, "Accountability", Some("Arial"), 10.0, None);
    let box_ = super::text::font_box(&office, Some("Arial"), 10.0);
    let side = 6.5 + text_width(&office, "8", Some("Arial"), 10.0, None) + box_.descent + 6.45 + 11.0;
    let exact = 5.0 * word + side;
    let case =
        r#"{"names": ["Accountability", "Accountability", "Accountability", "Accountability", "Accountability"]}"#;
    for width in [exact, (exact * EMU).floor() / EMU, (exact * 100.0).floor() / 100.0] {
        assert!(
            drawn(case, (width, 185.0)).iter().all(|d| d.turn == 0.0),
            "{width} of {exact}"
        );
    }
    assert!(drawn(case, (exact - 0.1, 185.0)).iter().all(|d| d.turn == 45.0));
}

#[test]
fn a_chart_with_no_room_or_a_great_many_names_is_laid_out() {
    let three = r#"{"names": ["Monday morning", "Tuesday", ""]}"#;
    let lying = r#"{"names": ["Monday morning", "Tuesday", ""], "kind": "bar"}"#;
    for case in [three, lying] {
        assert!(!drawn(case, (1.0, 1.0)).is_empty());
    }
    let names: Vec<String> = (0..5_000).map(|i| format!("Name {i}")).collect();
    for kind in ["col", "bar"] {
        let case = serde_json::json!({"names": names, "kind": kind}).to_string();
        let shown = drawn(&case, (300.0, 200.0)).len();
        assert!((5..=25).contains(&shown), "{kind}: {shown}");
    }
}

#[test]
fn a_word_without_spaces_breaks_down_the_side_and_the_last_line_is_cut() {
    let case = r#"{"names": ["売上高成長率前年同期比売上高成長率前年同期比売上高成長率", "Cost"], "kind": "bar"}"#;
    let lines: Vec<String> = drawn(case, (150.0, 90.0)).into_iter().map(|d| d.text).collect();
    assert_eq!(lines.last().map(String::as_str), Some("Cost"));
    assert!(lines.len() > 2 && lines[lines.len() - 2].ends_with('…'), "{lines:?}");
}

/// What the case `name` of the observation tells of its axes, laid out at `size` or its own.
fn crowded(observed: &Value, name: &str, size: Option<(f64, f64)>) -> (Vec<super::Crowded>, (f64, f64)) {
    let spec = Spec {
        case: &observed["cases"][name]["spec"],
        default: &observed["spec"],
    };
    let own = (spec.number("w").unwrap(), spec.number("h").unwrap());
    let size = size.unwrap_or(own);
    (laid_sized(&part(&spec), &POWERPOINT, size).crowded, size)
}

#[test]
fn an_axis_tells_what_its_names_came_to() {
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    let told = |name: &str| crowded(&observed, name, None).0;
    let [team] = &told("team-300-160")[..] else { panic!() };
    assert_eq!((team.rotated, team.cut, team.skipped, team.overlap), (45.0, 7, 0, 0));
    assert_eq!(told("teamb-420-300"), []);
    let [skipped] = &told("Arial-30")[..] else { panic!() };
    assert_eq!((skipped.rotated, skipped.cut, skipped.skipped), (90.0, 0, 15));
    let [over] = &told("tall-420-100")[..] else { panic!() };
    assert_eq!((over.rotated, over.cut, over.overlap), (0.0, 0, 4));
    let [side] = &told("skip-16-100")[..] else { panic!() };
    assert_eq!((side.skipped, side.needs_width), (12, None));
    let [numbers] = &told("value-250000")[..] else { panic!() };
    assert!(numbers.overlap > 10 && numbers.axis == Some(1), "{numbers:?}");
    // the file's own turn and skip are meant
    assert_eq!(told("asked2-12"), []);
    assert_eq!(told("rr-90"), []);
    for plain in ["Arial-6", "one-10", "side-600", "over-4", "break"] {
        assert_eq!(told(plain), [], "{plain}");
    }
}

#[test]
fn at_the_size_an_axis_needs_nothing_is_wrong_and_just_under_it_something_is() {
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    let (mut asked, mut wrong) = (0, Vec::new());
    for name in observed["cases"].as_object().unwrap().keys() {
        let (told, size) = crowded(&observed, name, None);
        let most = |of: fn(&super::Crowded) -> Option<f64>| told.iter().filter_map(of).reduce(f64::max);
        let (width, height) = (most(|c| c.needs_width), most(|c| c.needs_height));
        if width.is_none() && height.is_none() {
            continue;
        }
        asked += 1;
        let needed = (width.unwrap_or(size.0), height.unwrap_or(size.1));
        let (then, _) = crowded(&observed, name, Some(needed));
        if !then.is_empty() {
            wrong.push(format!("{name}: {size:?} needs {needed:?}, then {then:?}"));
        }
        // (labels may share half a point each before they are said to lie over each other)
        let count = observed["cases"][name]["spec"]["names"].as_array().unwrap().len();
        let less = 3.0 + 0.5 * f64::from(u32::try_from(count).unwrap());
        let under = (
            needed.0 - if width.is_some() { less } else { 0.0 },
            needed.1 - if height.is_some() { less } else { 0.0 },
        );
        if !name.starts_with("value") && crowded(&observed, name, Some(under)).0.is_empty() {
            wrong.push(format!("{name}: {size:?} needs {needed:?}, but {under:?} does"));
        }
    }
    assert!(asked > 300, "{asked}");
    assert!(
        wrong.is_empty(),
        "{} of {asked}: {:#?}",
        wrong.len(),
        wrong.iter().take(25).collect::<Vec<_>>()
    );
}

#[test]
fn names_are_measured_a_few_times_however_many_or_long() {
    use super::text::MEASURED;
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    let default = &observed["spec"];
    let many: Vec<String> = (0..5_000)
        .map(|i| format!("Branch {i} of district {}", i % 97))
        .collect();
    // (a slide wide enough for them, so that every room is tried)
    let some: Vec<String> = many.iter().take(60).cloned().collect();
    let long = vec!["many words of one name ".repeat(4_348), "Cost".to_owned()];
    for (names, kind, on_ticks) in [
        (&many, "col", false),
        (&many, "line", true),
        (&many, "bar", false),
        (&some, "col", false),
        (&some, "line", true),
        (&long, "col", false),
        (&long, "bar", false),
    ] {
        let case = serde_json::json!({"names": names, "kind": kind, "on_ticks": on_ticks});
        let xml = part(&Spec { case: &case, default });
        MEASURED.with(|count| count.set(0));
        let laid = laid_sized(&xml, &POWERPOINT, (600.0, 300.0));
        let measured = MEASURED.with(std::cell::Cell::get);
        let written: usize = names.iter().map(String::len).sum();
        assert_eq!(laid.crowded.len(), 1, "{kind}");
        let told = &laid.crowded[0];
        if names.len() == many.len() {
            assert!(told.too_wide != told.too_tall && told.needs_width.is_none(), "{told:?}");
        }
        assert!(
            measured < 8 * written + 4_000,
            "{kind} of {}: {measured} for {written}",
            names.len()
        );
    }
}
