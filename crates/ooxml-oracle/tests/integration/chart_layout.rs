//! The chart layout's differential, as a test: every case in `data/chart-layout.json.gz`
//! (ooxml-common's layout of the repository's charts -- the golden fixtures under their
//! rules, the committed packages' chart parts under PowerPoint's and Word's; pptx2svg's decks read
//! from their frozen copies, `frozen/pptx2svg/decks/vrt/`, the same bytes -- with its
//! elements, chart data and notes; the retired `chart_diff.py --freeze` wrote it) is laid out
//! in Rust and must equal Python's, field by field, numbers as numbers.
//!
//! The answers were frozen on macOS. Pies and radars go through `sin` and `cos`, which the C
//! library computes: Python and Rust on one machine call the same one and agree to the bit
//! (the live differential, retired in Phase 4), but glibc's and Apple's differ
//! in the last place for some arguments. So the comparison is exact where the answers were
//! frozen and within a few units in the last place elsewhere.

//!
//! Where PowerPoint or Word was measured to draw a chart otherwise ([`MEASURED`]), the case must differ
//! from ooxml-common's; what it is drawn as instead is its SVG in `chart-known.json`
//! (`chart_goldens.rs`).

use flate2::read::GzDecoder;
use serde_json::Value;
use std::io::Read;

/// The cases laid out as PowerPoint and Word were measured to: the file's name, the chart's part in a deck, its rules and
/// the decision.
const MEASURED: [(&str, Option<&str>, &str, &str); 18] = [
    (
        "case-01-a-wrapped-side-legend-sits-where.xml",
        None,
        "powerpoint",
        NAME_SPACES,
    ),
    (
        "case-16-malformed-charts-lay-out-rather-than.xml",
        None,
        "word",
        FAR_AXIS,
    ),
    (
        "case-17-malformed-charts-lay-out-rather-than.xml",
        None,
        "word",
        FAR_AXIS,
    ),
    ("case-18-a-hostile-major-unit-cannot-generate.xml", None, "word", TICKS),
    (
        "case-26-a-file-controlled-number-does-not.xml",
        None,
        "powerpoint",
        TICKS,
    ),
    (
        "case-21-a-radar-ticks-to-the-left.xml",
        None,
        "powerpoint",
        "chart-point-markers-2026-12-26",
    ),
    (
        "case-13-a-deleted-secondary-axis-reserves-nothing.xml",
        None,
        "powerpoint",
        COMBINED,
    ),
    ("case-20-the-region-a-bubble-is-sized.xml", None, "powerpoint", COMBINED),
    ("case-27-two-value-axes-on-one-side.xml", None, "powerpoint", COMBINED),
    ("gallery-06-bubbleChart.xml", None, "powerpoint", COMBINED),
    ("gallery-06-bubbleChart.xml", None, "word", COMBINED),
    (
        "chart-gallery.pptx",
        Some("ppt/charts/chart6.xml"),
        "powerpoint",
        COMBINED,
    ),
    ("chart-gallery.pptx", Some("ppt/charts/chart6.xml"), "word", COMBINED),
    (
        "case-06-a-file-controlled-number-does-not.xml",
        None,
        "powerpoint",
        NAMES,
    ),
    ("gallery-01-barChart.xml", None, "powerpoint", NAMES),
    ("gallery-01-barChart.xml", None, "word", NAMES),
    (
        "real-financial-report.pptx",
        Some("ppt/charts/chart3.xml"),
        "powerpoint",
        NAMES,
    ),
    (
        "real-financial-report.pptx",
        Some("ppt/charts/chart3.xml"),
        "word",
        NAMES,
    ),
];
/// The other cases of a chart with a title under PowerPoint's rules, laid out as chart-titles-2026-12-30 says: the
/// file's name and, in a deck or document, the numbers of its charts.
const TITLED: [(&str, &[u32]); 12] = [
    ("gallery-04-areaChart.xml", &[]),
    ("gallery-07-pieChart.xml", &[]),
    ("gallery-09-ofPieChart.xml", &[]),
    ("gallery-11-stockChart.xml", &[]),
    ("gallery-12-surfaceChart.xml", &[]),
    ("gallery-13-bar3DChart.xml", &[]),
    ("gallery-15-pie3DChart.xml", &[]),
    ("gallery-17-combo.xml", &[]),
    ("authoring-integration.pptx", &[1]),
    ("chart-gallery.pptx", &[1, 4, 7, 9, 11, 12, 13, 15, 17]),
    ("regional-sales-update.docx", &[1]),
    ("charts.docx", &[1, 3]),
];

/// Whether `case` is one of [`TITLED`].
fn titled(case: &Value) -> bool {
    let (file, part) = (case["file"].as_str().unwrap_or_default(), case["part"].as_str());
    case["rules"] == "powerpoint"
        && TITLED.iter().any(|(name, charts)| {
            let of = |n: &u32| part.is_some_and(|p| p.ends_with(&format!("/chart{n}.xml")));
            file.ends_with(&format!("/{name}")) && (part.is_none() || charts.iter().any(of))
        })
}

const NAME_SPACES: &str = "chart-name-spaces-2026-12-28";
const TICKS: &str = "chart-ticks-2026-12-28";
const FAR_AXIS: &str = "chart-far-axis-2026-12-28";
const NAMES: &str = "chart-crowded-names-2026-12-27";
const COMBINED: &str = "chart-combined-plots-2026-12-26";

/// Whether two numbers agree: exactly on the platform the answers were frozen on, else
/// within 16 units in the last place (another C library's `sin` and `cos`).
fn same(a: f64, b: f64) -> bool {
    if a == b || cfg!(target_os = "macos") {
        return a == b;
    }
    (a - b).abs() <= 16.0 * f64::EPSILON * a.abs().max(b.abs())
}

/// Where `a` and `b` differ (the first few), as JSON paths; numbers compare by value.
fn diff(a: &Value, b: &Value, path: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            if !same(x.as_f64().unwrap_or(f64::NAN), y.as_f64().unwrap_or(f64::NAN)) {
                out.push(format!("{path}: python {x} rust {y}"));
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                match (x.get(key), y.get(key)) {
                    (Some(p), Some(r)) => diff(p, r, &format!("{path}.{key}"), out),
                    _ => out.push(format!("{path}.{key}: only on one side")),
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                out.push(format!("{path}: python {} item(s), rust {}", x.len(), y.len()));
            }
            for (i, (p, r)) in x.iter().zip(y).enumerate() {
                diff(p, r, &format!("{path}[{i}]"), out);
            }
        }
        _ if a != b => out.push(format!("{path}: python {a} rust {b}")),
        _ => {}
    }
}

#[test]
fn every_frozen_chart_lays_out_as_ooxml_common_lays_it_out() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/chart-layout.json.gz");
    let mut text = String::new();
    GzDecoder::new(std::fs::File::open(path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    let records: Vec<Value> = serde_json::from_str(&text).unwrap();
    let mut failures = Vec::new();
    for record in &records {
        let mut case = record["case"].clone();
        let file = format!("{root}/{}", case["file"].as_str().unwrap());
        case["file"] = Value::String(file);
        let rust = ooxml_oracle::chart::layout(&case).unwrap();
        let mut out = Vec::new();
        diff(&record["python"], &rust, "", &mut out);
        let file = record["case"]["file"].as_str().unwrap();
        let of = &record["case"];
        if let Some((name, _, _, decision)) = MEASURED.iter().find(|(name, part, rules, _)| {
            file.ends_with(name) && of["part"].as_str() == *part && of["rules"] == *rules
        }) {
            assert!(
                !out.is_empty(),
                "{name} is laid out as before again: {decision} is stale"
            );
            continue;
        }
        if titled(of) {
            assert!(
                !out.is_empty(),
                "{file} is laid out as before again: its title is stale"
            );
            continue;
        }
        if !out.is_empty() {
            out.truncate(5);
            failures.push(format!(
                "{} {}: {}",
                record["case"]["file"],
                record["case"]["rules"],
                out.join("; ")
            ));
        }
    }
    assert!(records.len() >= 144, "the bundle holds {} cases", records.len());
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        records.len(),
        failures.join("\n")
    );
}
