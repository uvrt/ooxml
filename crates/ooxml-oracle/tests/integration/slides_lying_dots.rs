//! A dot chart that lies down (round 80): made, read, edited part by part, coloured by value,
//! copied, saved, opened again and drawn through the deck tools, which see a dot chart and
//! never the bars and scatter PowerPoint is given (`ooxml_chart::dots`); and one a person took
//! apart. Every answer of every test is searched for the names of the parts nobody sees.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_session::DocId;
use ooxml_sheets::{Cell, Value as Held, Workbook};
use serde_json::{json, Value};

mod by_hand;
mod workbook;

const DECK: &[u8] = include_bytes!("../data/scales-values.pptx");
const CHART: &str = "ppt/charts/chart";
/// What no answer names.
const UNSEEN: [&str; 3] = ["Dot position", "Line from", "Line length"];

struct Deck {
    s: HostSession,
    slide: String,
}

impl Deck {
    fn of(bytes: &[u8]) -> Deck {
        let s = session(bytes);
        let slide = call(&s, "describe", json!({"doc": "d1"}))["data"]["slides"][0]["id"].clone();
        let slide = slide.as_str().map_or_else(|| slide.to_string(), str::to_owned);
        Deck { s, slide }
    }

    fn call(&self, tool: &str, mut arguments: Value) -> Value {
        arguments["doc"] = json!("d1");
        let reply = call(&self.s, tool, arguments);
        for name in UNSEEN {
            assert!(!reply.to_string().contains(name), "{tool} names {name}: {reply:#}");
        }
        reply
    }

    fn ok(&self, tool: &str, arguments: Value) -> Value {
        let reply = self.call(tool, arguments.clone());
        assert_eq!(reply["ok"], json!(true), "{tool} {arguments}: {reply:#}");
        reply
    }

    fn add(&self, more: Value) -> Value {
        let mut arguments = json!({
            "target": self.slide, "action": "add", "chart_type": "dot", "orientation": "horizontal",
            "box": {"x": 40, "y": 40, "w": 400, "h": 240}, "categories": ["North", "South", "West"],
            "data": [{"name": "2025", "values": [12.5, 9, 4]}, {"name": "2026", "values": [8, 11, 6.5]}]
        });
        for (key, value) in more.as_object().unwrap() {
            arguments[key] = value.clone();
        }
        self.call("edit_chart", arguments)
    }

    fn chart(&self, more: Value) -> String {
        let reply = self.add(more);
        assert_eq!(reply["ok"], json!(true), "{reply:#}");
        reply["created"][0].as_str().unwrap().to_owned()
    }

    fn edit(&self, id: &str, action: &str, more: Value) -> Value {
        let mut arguments = json!({"target": id, "action": action});
        for (key, value) in more.as_object().unwrap() {
            arguments[key] = value.clone();
        }
        self.call("edit_chart", arguments)
    }

    fn edited(&self, id: &str, action: &str, more: Value) -> Value {
        let reply = self.edit(id, action, more.clone());
        assert_eq!(reply["ok"], json!(true), "{action} {more}: {reply:#}");
        reply
    }

    fn read(&self, id: &str) -> Value {
        self.edited(id, "read", json!({}))["data"].clone()
    }

    fn saved(&self) -> Package {
        let saved = self.s.save(&DocId::parse("d1").unwrap()).unwrap().data;
        Package::open(saved.into(), &Limits::default()).unwrap()
    }

    /// The newest chart part as saved, and its workbook.
    fn parts(&self) -> (String, Workbook) {
        let package = self.saved();
        let name = newest(&package);
        let xml = String::from_utf8(package.read(&name).unwrap().unwrap().to_vec()).unwrap();
        let rels = package.relationships(&name).unwrap();
        let book = rels.iter().find_map(|r| r.target_part.clone()).unwrap();
        let book = Workbook::open(package.read(&book).unwrap().unwrap(), &Limits::default()).unwrap();
        (xml, book)
    }

    fn drawn(&self) -> String {
        crate::slides_add_svg::slides(&self.s).remove(0)
    }
}

fn newest(package: &Package) -> String {
    let number = |n: &str| n.strip_prefix(CHART)?.strip_suffix(".xml")?.parse::<usize>().ok();
    let names = package.part_names();
    names.into_iter().max_by_key(|n| number(n)).unwrap().to_owned()
}

/// The number in cell `(row, column)` of the chart's sheet.
fn held(book: &Workbook, row: u32, column: u32) -> Option<f64> {
    match book
        .sheet("Sheet1")
        .unwrap()
        .unwrap()
        .value(Cell { row, column })
        .unwrap()?
    {
        Held::Number(n) | Held::Integer(n) => Some(n),
        other => panic!("{other:?}"),
    }
}

/// The attribute `name` of the first tag of `drawn`.
fn number(drawn: &str, name: &str) -> f64 {
    let from = drawn
        .find(&format!(" {name}=\""))
        .unwrap_or_else(|| panic!("no {name}: {drawn}"))
        + name.len()
        + 3;
    drawn[from..].split('"').next().unwrap().parse().unwrap()
}

/// Each element `tag` drawn in `colour` on its own, with where its group stands.
fn drawn_in<'s>(svg: &'s str, tag: &str, colour: &str) -> Vec<(f64, f64, &'s str)> {
    let groups = svg.split("<g transform=\"translate(").skip(1).filter_map(|group| {
        let (at, rest) = group.split_once(")\">")?;
        let (x, y) = at.split_once(", ")?;
        let own = rest.strip_prefix('<')?.split_once("/>")?.0;
        let ours = own.starts_with(tag) && own.to_uppercase().contains(colour);
        ours.then(|| Some((x.parse().ok()?, y.parse().ok()?, own))).flatten()
    });
    groups.collect()
}

/// `(x, y)` of the middle of each dot drawn in `colour`, in order.
fn dots(svg: &str, colour: &str) -> Vec<(f64, f64)> {
    let found = drawn_in(svg, "ellipse", colour).into_iter();
    found
        .map(|(x, y, own)| (x + number(own, "cx"), y + number(own, "cy")))
        .collect()
}

/// The ends of each lying line drawn in `colour`, left first.
fn lines(svg: &str, colour: &str) -> Vec<(f64, f64)> {
    let found = drawn_in(svg, "line", colour).into_iter();
    found
        .map(|(x, _, own)| (x + number(own, "x1"), x + number(own, "x2")))
        .collect()
}

/// The edits that take away, name, title, scale and style, each once.
fn every_other_edit(deck: &Deck, id: &str) {
    deck.edited(id, "remove_category", json!({"category": "South"}));
    deck.edited(id, "remove_series", json!({"series": "2026"}));
    deck.edited(id, "rename_category", json!({"category": "East", "text": "Far East"}));
    deck.edited(id, "rename_series", json!({"series": "2027", "text": "Plan"}));
    deck.edited(id, "set_title", json!({"text": "Two years"}));
    deck.edited(id, "set_axis_title", json!({"axis": "value", "text": "Points"}));
    deck.edited(id, "set_axis_title", json!({"axis": "category", "text": "Region"}));
    deck.edited(id, "set_legend", json!({"position": "right"}));
    deck.edited(id, "show_data_labels", json!({"number_format": "0.0"}));
    deck.edited(
        id,
        "set_axis_scale",
        json!({"scale": {"min": 0, "max": 20, "major_unit": 5, "number_format": "0"}}),
    );
    deck.edited(id, "set_gridlines", json!({"axis": "value", "gridlines": "none"}));
    deck.edited(
        id,
        "set_text_style",
        json!({"part": "axis_labels", "style": {"size": 11}}),
    );
    deck.edited(
        id,
        "format_series",
        json!({"series": "2025", "style": {"marker_size": 12}}),
    );
    deck.edited(
        id,
        "format_series",
        json!({"series": "2025", "style": {"line": "1565C0", "line_width": 3}}),
    );
    deck.edited(
        id,
        "format_point",
        json!({"series": "2025", "category": "North", "style": {"marker_fill": "F9A825"}}),
    );
}

#[test]
fn a_horizontal_dot_chart_is_made_edited_part_by_part_saved_opened_and_drawn() {
    let deck = Deck::of(DECK);
    let id = deck.chart(json!({"connector": "range", "text": "Scores", "colors": ["C62828", "2E7D32"]}));
    let read = deck.read(&id);
    assert_eq!(
        (&read["type"], &read["orientation"], &read["connector"]),
        (&json!("dot"), &json!("horizontal"), &json!("range"))
    );
    assert_eq!(read["categories"], json!(["North", "South", "West"]));
    assert_eq!(
        read["workbook"]["series"],
        json!([{"name": "2025", "values": [12.5, 9, 4]}, {"name": "2026", "values": [8, 11, 6.5]}])
    );
    assert_eq!(
        read["scales"]["category"]["reverse"],
        json!(true),
        "the first name on top"
    );

    deck.edited(
        &id,
        "set_value",
        json!({"series": "2025", "category": "West", "value": 1}),
    );
    deck.edited(&id, "set_values", json!({"series": "2026", "values": [8, 14, null]}));
    deck.edited(&id, "add_category", json!({"text": "East", "values": [3, 5]}));
    deck.edited(&id, "add_series", json!({"text": "2027", "values": [2, 9, 6, 7]}));
    let (xml, book) = deck.parts();
    // positions at 1/8 .. 7/8, the line from the lowest to the highest of each category
    let column = |c: u32| (2..6).map(|r| held(&book, r, c)).collect::<Vec<_>>();
    assert_eq!(column(6), [0.125, 0.375, 0.625, 0.875].map(Some), "{xml}");
    assert_eq!(column(7), [2.0, 9.0, 1.0, 3.0].map(Some));
    assert_eq!(column(8), [10.5, 5.0, 5.0, 4.0].map(Some));
    assert_eq!(column(5), [None; 4], "the column between is empty");

    every_other_edit(&deck, &id);

    let again = Deck::of(&deck.s.save(&DocId::parse("d1").unwrap()).unwrap().data);
    let read = again.read(&id);
    assert_eq!(
        (&read["type"], &read["orientation"], &read["connector"]),
        (&json!("dot"), &json!("horizontal"), &json!("range"))
    );
    assert_eq!(read["categories"], json!(["North", "West", "Far East"]));
    assert_eq!(
        read["series"],
        json!([{"name": "2025", "values": [12.5, 1, 3]}, {"name": "Plan", "values": [2, 6, 7]}])
    );
    assert_eq!(read["workbook"]["series"], read["series"]);
    assert_eq!(read["axes"], json!({"category": "Region", "value": "Points"}));
    assert_eq!(read["scales"]["value"]["maximum"], json!(20));
    assert_eq!(read["number_formats"]["data_labels"], json!("0.0"));
    let drawn = again.drawn();
    let fills = drawn.to_uppercase();
    assert!(
        fills.contains("#F9A825") && fills.contains("#1565C0"),
        "a point's colour, the line's: {drawn}"
    );
    for text in ["Far East", "12.5", "Points", "Plan", "Two years"] {
        assert!(drawn.contains(text), "{text}: {drawn}");
    }
    assert!(UNSEEN.iter().all(|name| !drawn.contains(name)), "{drawn}");
    // and the summaries say what it is
    for detail in ["outline", "compact"] {
        let said = again.ok("ppt_read_slides", json!({"detail": detail})).to_string();
        assert!(said.contains("horizontal dot"), "{detail}: {said}");
    }
    again.ok("check", json!({}));
}

#[test]
fn every_dot_stands_in_its_categorys_band_at_its_value() {
    let deck = Deck::of(DECK);
    let id = deck.chart(json!({"colors": ["C62828", "2E7D32"], "position": "none"}));
    let first = dots(&deck.drawn(), "C62828");
    assert_eq!(first.len(), 3, "{}", deck.drawn());
    let steps: Vec<f64> = first.windows(2).map(|w| w[1].1 - w[0].1).collect();
    assert!((steps[0] - steps[1]).abs() < 0.1 && steps[0] > 0.0, "{first:?}");
    assert!(first[0].0 > first[1].0 && first[1].0 > first[2].0, "{first:?}");
    // upside down: the first name at the bottom, its dot with it
    deck.edited(
        &id,
        "set_axis_scale",
        json!({"axis": "category", "scale": {"reverse": false}}),
    );
    let turned = dots(&deck.drawn(), "C62828");
    assert!(turned[0].1 > turned[2].1, "{turned:?}");
    assert!((turned[0].0 - first[0].0).abs() < 0.5, "{turned:?} {first:?}");
}

#[test]
fn a_minimum_above_zero_cuts_the_line_at_the_axis() {
    let deck = Deck::of(DECK);
    let one = json!([{"name": "Score", "values": [30, 25, 22]}]);
    let id = deck.chart(
        json!({"connector": "axis", "data": one, "colors": ["C62828"], "position": "none",
        "scale": {"min": 20, "max": 40}, "axis": "value"}),
    );
    deck.edited(&id, "format_series", json!({"series": 0, "style": {"line": "1565C0"}}));
    let drawn = deck.drawn();
    let (dots, lines) = (dots(&drawn, "C62828"), lines(&drawn, "1565C0"));
    assert_eq!((dots.len(), lines.len()), (3, 3), "{drawn}");
    let start = lines[0].0;
    for (dot, line) in dots.iter().zip(&lines) {
        assert!(
            (line.0 - start).abs() < 0.1 && (line.1 - dot.0).abs() < 0.5,
            "{dots:?} {lines:?}"
        );
    }
    // 20 stands at the axis: 30 is twice as far from it as 25
    let far = |at: usize| dots[at].0 - start;
    assert!((far(0) - 2.0 * far(1)).abs() < 0.5, "{dots:?} {start}");
}

#[test]
fn it_is_coloured_by_value_and_copied_with_its_slide() {
    let deck = Deck::of(DECK);
    let one = json!([{"name": "Score", "values": [1.5, 4.5, null]}]);
    let id = deck.chart(json!({"connector": "axis", "data": one}));
    let scale = json!({"steps": [{"min": 1, "fill": "C62828"}, {"min": 4, "fill": "2E7D32"}], "targets": [id]});
    deck.ok("style_by_value", json!({"scale": scale}));
    let (xml, _) = deck.parts();
    assert!(xml.contains("C62828") && xml.contains("2E7D32"), "{xml}");
    deck.ok("check", json!({"scale": scale}));
    let made = deck.ok(
        "ppt_manage_slides",
        json!({"action": "duplicate", "slide": format!("s:{}", deck.slide.trim_start_matches("s:"))}),
    );
    let copy = made["created"][0].as_str().unwrap().trim_start_matches("s:").to_owned();
    let copied = format!("{copy}.{}", id.split('.').nth(1).unwrap());
    assert_eq!(deck.read(&copied)["orientation"], json!("horizontal"));
    deck.edited(&id, "set_value", json!({"series": 0, "category": 0, "value": 3}));
    deck.ok(
        "ppt_follow_sample",
        json!({"sample": format!("s:{}", deck.slide.trim_start_matches("s:")), "copies": [format!("s:{copy}")]}),
    );
    assert_eq!(deck.read(&copied)["type"], json!("dot"));
}

#[test]
fn an_edit_it_cannot_take_is_refused_with_what_works() {
    let deck = Deck::of(DECK);
    let id = deck.chart(json!({}));
    let refused = |reply: Value, words: &str| {
        assert_eq!(reply["ok"], json!(false), "{reply:#}");
        assert!(
            reply["error"]["message"].as_str().unwrap().contains(words),
            "{words}: {reply:#}"
        );
        assert!(
            reply["error"].to_string().contains("edit_chart"),
            "a call that works: {reply:#}"
        );
    };
    refused(
        deck.edit(&id, "set_series_type", json!({"series": 0, "chart_type": "line"})),
        "chart_type bar",
    );
    refused(deck.edit(&id, "set_gap_width", json!({"value": 50})), "gap width");
    refused(
        deck.edit(&id, "format_series", json!({"series": 0, "style": {"line": "red"}})),
        "connector axis or range",
    );
    refused(
        deck.edit(&id, "set_title", json!({"text": "x", "connector": "axis"})),
        "connector is for add",
    );
    refused(deck.add(json!({"chart_type": "column"})), "chart_type bar");
    refused(
        deck.add(json!({"connector": "range", "data": [{"name": "a", "values": [1, 2, 3]}]})),
        "two series",
    );
    refused(
        deck.add(json!({"chart_type": "line", "orientation": null, "connector": "axis"})),
        "dot chart's",
    );
    assert_eq!(
        deck.add(json!({"chart_type": "bar"}))["ok"],
        json!(true),
        "bars lie already"
    );
}

#[test]
fn an_upright_dot_chart_takes_a_connector_too() {
    for (connector, element) in [("axis", "<c:errBars>"), ("range", "<c:hiLowLines>")] {
        let deck = Deck::of(DECK);
        let id = deck.chart(json!({"orientation": "vertical", "connector": connector}));
        deck.edited(&id, "add_series", json!({"text": "2027", "values": [1, 2, 3]}));
        let read = deck.read(&id);
        assert_eq!((&read["type"], &read["connector"]), (&json!("dot"), &json!(connector)));
        assert_eq!(read.get("orientation"), None);
        let (xml, _) = deck.parts();
        assert_eq!(
            xml.matches(element).count(),
            if connector == "axis" { 3 } else { 1 },
            "{xml}"
        );
        deck.edited(&id, "format_series", json!({"series": 0, "style": {"line": "1565C0"}}));
        assert!(deck.drawn().to_uppercase().contains("1565C0"));
    }
}
