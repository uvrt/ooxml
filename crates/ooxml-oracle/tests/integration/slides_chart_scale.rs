//! A chart coloured by value and finished in one call (round 80): a scale's targets are
//! charts, point by point or one series, named by `$ref` too; `add` takes a colour per point
//! and other category labels; `format_point` several categories, by name or number; and a fill
//! goes where the series shows its points. Read from the replies and the saved chart part
//! (how a single marker is drawn is the layout's).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use ooxml_host::HostSession;
use ooxml_opc::Package;
use ooxml_session::DocId;
use serde_json::{json, Value};

const DECK: &[u8] = include_bytes!("../data/scales-values.pptx");
const RED: &str = "C62828";
const GREEN: &str = "2E7D32";

struct Deck {
    s: HostSession,
    slide: String,
}

impl Deck {
    fn new() -> Deck {
        let s = session(DECK);
        let slide = call(&s, "describe", json!({"doc": "d1"}))["data"]["slides"][0]["id"].clone();
        let slide = slide.as_str().map_or_else(|| slide.to_string(), str::to_owned);
        Deck { s, slide }
    }

    /// An `add` of a chart of `data` over `categories`, with `more` arguments.
    fn adding(&self, kind: &str, categories: &Value, data: &Value, more: &Value) -> Value {
        let mut arguments = json!({
            "doc": "d1", "target": self.slide, "action": "add", "chart_type": kind,
            "box": {"x": 40, "y": 40, "w": 300, "h": 200}, "categories": categories, "data": data
        });
        for (key, value) in more.as_object().unwrap() {
            arguments[key] = value.clone();
        }
        arguments
    }

    fn call(&self, tool: &str, arguments: Value) -> Value {
        call(&self.s, tool, arguments)
    }

    fn ok(&self, tool: &str, arguments: Value) -> Value {
        let reply = self.call(tool, arguments.clone());
        assert_eq!(reply["ok"], json!(true), "{tool} {arguments}: {reply:#}");
        reply
    }

    /// A chart added; its address.
    fn chart(&self, kind: &str, categories: Value, data: Value, more: Value) -> String {
        let reply = self.ok("edit_chart", self.adding(kind, &categories, &data, &more));
        reply["created"][0].as_str().unwrap().to_owned()
    }

    /// One series `Score` of 1.5, 4.5, 3 over Alpha, Beta, Gamma.
    fn scores(&self, kind: &str) -> String {
        self.chart(
            kind,
            json!(["Alpha", "Beta", "Gamma"]),
            json!([{"name": "Score", "values": [1.5, 4.5, 3]}]),
            json!({}),
        )
    }

    fn edit(&self, id: &str, action: &str, more: Value) -> Value {
        let mut arguments = json!({"doc": "d1", "target": id, "action": action});
        for (key, value) in more.as_object().unwrap() {
            arguments[key] = value.clone();
        }
        self.call("edit_chart", arguments)
    }

    /// The newest chart part, as saved.
    fn xml(&self) -> String {
        let saved = self.s.save(&DocId::parse("d1").unwrap()).unwrap().data;
        let package = Package::open(saved.into(), &ooxml_base::Limits::default()).unwrap();
        let mut charts: Vec<(usize, String)> = package
            .part_names()
            .into_iter()
            .filter_map(|n| {
                let number = n.strip_prefix("ppt/charts/chart")?.strip_suffix(".xml")?;
                Some((number.parse().unwrap_or(0), n.to_owned()))
            })
            .collect();
        charts.sort();
        let name = charts.pop().unwrap().1;
        String::from_utf8(package.read(&name).unwrap().unwrap().to_vec()).unwrap()
    }
}

/// Red from 1, green from 4, on `targets`.
fn scale(targets: Value) -> Value {
    json!({"steps": [{"min": 1, "fill": RED}, {"min": 4, "fill": GREEN}], "targets": targets})
}

/// The `c:dPt` of point `at` in `xml`.
fn point(xml: &str, at: usize) -> String {
    let start = format!("<c:dPt><c:idx val=\"{at}\"/>");
    let from = xml.find(&start).unwrap_or_else(|| panic!("no point {at}: {xml}"));
    let end = xml[from..].find("</c:dPt>").unwrap() + from;
    xml[from..end].to_owned()
}

fn warnings(reply: &Value) -> String {
    reply["warnings"].to_string()
}

#[test]
fn a_chart_made_in_the_batch_is_coloured_by_value_where_its_points_show() {
    for (kind, marked) in [("column", false), ("bar", false), ("pie", false), ("dot", true)] {
        let deck = Deck::new();
        let add = deck.adding(
            kind,
            &json!(["Alpha", "Beta", "Gamma"]),
            &json!([{"name": "Score", "values": [1.5, 4.5, 3]}]),
            &json!({"ref": "chart"}),
        );
        let ops = json!({"ops": [
            {"tool": "edit_chart", "arguments": add},
            {"tool": "style_by_value", "arguments": {"doc": "d1", "scale": scale(json!(["$chart"]))}}
        ]});
        let reply = deck.ok("batch", ops);
        let said = reply.to_string();
        assert!(!said.contains("malformed"), "{kind}: {said}");
        let xml = deck.xml();
        for (at, hex) in [(0, RED), (1, GREEN), (2, RED)] {
            let point = point(&xml, at);
            assert!(point.contains(hex), "{kind} {at}: {point}");
            assert_eq!(point.contains("<c:marker>"), marked, "{kind} {at}: {point}");
            if marked {
                // fill and outline both stated: a part left out is automatic in Office
                let marker = &point[point.find("<c:marker>").unwrap()..];
                assert_eq!(marker.matches(hex).count(), 2, "{kind} {at}: {marker}");
                assert!(marker.contains("<c:symbol") && marker.contains("<c:size"), "{marker}");
            }
        }
    }
}

#[test]
fn a_second_run_changes_nothing_and_check_finds_what_new_data_left_wrong() {
    let deck = Deck::new();
    let id = deck.scores("column");
    let plain = deck.xml();
    deck.ok(
        "style_by_value",
        json!({"doc": "d1", "scale": scale(json!([id])), "preview": true}),
    );
    assert_eq!(deck.xml(), plain, "a preview changes nothing");
    deck.ok("style_by_value", json!({"doc": "d1", "scale": scale(json!([id]))}));
    deck.ok("undo", json!({"doc": "d1"}));
    assert_eq!(deck.xml(), plain, "one undo step");
    let styled = deck.ok("style_by_value", json!({"doc": "d1", "scale": scale(json!([id]))}));
    let entries = styled["data"]["targets"].as_array().unwrap().clone();
    assert_eq!(entries.len(), 3, "{styled:#}");
    assert_eq!(entries[0]["series"], json!("Score"));
    assert_eq!(entries[0]["category"], json!("Alpha"));
    assert_eq!(styled["changed"], json!([id]));
    let once = deck.xml();
    let again = deck.ok("style_by_value", json!({"doc": "d1", "scale": scale(json!([id]))}));
    assert_eq!(deck.xml(), once, "{again:#}");
    let clean = deck.ok("check", json!({"doc": "d1", "scale": scale(json!([id]))}));
    assert!(!clean.to_string().contains("Alpha"), "{clean:#}");

    let set = deck.edit(&id, "set_values", json!({"series": "Score", "values": [5, 4.5, 3]}));
    assert_eq!(set["ok"], json!(true), "{set:#}");
    let wrong = deck.ok("check", json!({"doc": "d1", "scale": scale(json!([id]))}));
    let said = wrong["data"]["scale"].to_string();
    assert!(said.contains("Alpha") && !said.contains("Beta"), "{wrong:#}");
    deck.ok("style_by_value", json!({"doc": "d1", "scale": scale(json!([id]))}));
    assert!(point(&deck.xml(), 0).contains(GREEN));
}

#[test]
fn a_share_is_read_as_it_is_shown() {
    let steps = |low: f64, high: f64| json!([{"min": 0, "fill": RED}, {"min": low, "fill": GREEN}, {"min": high, "fill": "F9A825"}]);
    let shares = json!([{"name": "Share", "values": [0.85, 0.07]}]);
    for (format, low, high) in [("0%", 50.0, 90.0), ("General", 0.5, 0.9)] {
        let deck = Deck::new();
        let id = deck.chart(
            "column",
            json!(["A", "B"]),
            shares.clone(),
            json!({"number_format": format}),
        );
        let scale = json!({"steps": steps(low, high), "targets": [id]});
        let reply = deck.ok("style_by_value", json!({"doc": "d1", "scale": scale}));
        let xml = deck.xml();
        assert!(point(&xml, 0).contains(GREEN), "{format}: {reply:#}");
        assert!(point(&xml, 1).contains(RED), "{format}: {reply:#}");
        assert_eq!(
            reply["data"]["targets"].to_string().contains("85%"),
            format == "0%",
            "{reply:#}"
        );
    }
}

#[test]
fn several_series_are_named_and_one_can_be_coloured_alone() {
    let deck = Deck::new();
    let data = json!([{"name": "North", "values": [1.5, 4.5]}, {"name": "South", "values": [4.2, null]}]);
    let add = || deck.chart("column", json!(["A", "B"]), data.clone(), json!({"position": "bottom"}));
    let both = deck.ok("style_by_value", json!({"doc": "d1", "scale": scale(json!([add()]))}));
    let said = warnings(&both);
    assert!(
        said.contains("series coloured: North, South") && said.contains("legend"),
        "{said}"
    );

    let id = add();
    let one = format!("{id}/series1");
    let reply = deck.ok("style_by_value", json!({"doc": "d1", "scale": scale(json!([one]))}));
    let said = warnings(&reply);
    assert!(said.contains("series coloured: South"), "{said}");
    assert!(said.contains("not coloured: South, B (no value)"), "{said}");
    assert!(!said.contains("legend"), "{said}");
    assert_eq!(deck.xml().matches("<c:dPt>").count(), 1);

    let all = deck.ok("style_by_value", json!({"doc": "d1", "scale": scale(json!([id]))}));
    let said = warnings(&all);
    assert!(
        said.contains("series coloured: North\"") && said.contains("legend"),
        "{said}"
    );
    let none = deck.call(
        "style_by_value",
        json!({"doc": "d1", "scale": scale(json!([format!("{id}/series7")]))}),
    );
    assert!(none.to_string().contains("no series7"), "{none:#}");
}

/// The legend of a chart's only series lists its categories once a point has its own look, in
/// PowerPoint and in the picture: nothing is said of it.
#[test]
fn an_only_series_legend_needs_no_word() {
    let deck = Deck::new();
    let data = json!([{"name": "Score", "values": [1.5, 4.5]}]);
    let id = deck.chart("column", json!(["A", "B"]), data, json!({"position": "bottom"}));
    let reply = deck.ok("style_by_value", json!({"doc": "d1", "scale": scale(json!([id]))}));
    assert!(!warnings(&reply).contains("legend"), "{reply:#}");
}

#[test]
fn a_line_alone_has_no_point_to_colour() {
    let deck = Deck::new();
    let id = deck.scores("line");
    let reply = deck.call("style_by_value", json!({"doc": "d1", "scale": scale(json!([id]))}));
    let said = reply.to_string();
    assert!(said.contains("all of Score (a line without markers"), "{reply:#}");
}

#[test]
fn a_chart_is_added_with_a_colour_per_point_and_its_own_labels() {
    for (kind, marked) in [("column", false), ("pie", false), ("dot", true)] {
        let deck = Deck::new();
        deck.chart(
            kind,
            json!(["A1", "B2", "C3"]),
            json!([{"name": "Score", "values": [1, 2, 3]}]),
            json!({"colors": ["#C62828", "#2E7D32", "#F9A825"], "renames": {"A1": "Alpha", "B2": "Beta"}}),
        );
        let xml = deck.xml();
        for (at, hex) in [(0, RED), (1, GREEN), (2, "F9A825")] {
            let point = point(&xml, at);
            assert!(point.contains(hex), "{kind} {at}: {point}");
            assert_eq!(point.contains("<c:marker>"), marked, "{kind} {at}: {point}");
        }
        assert!(xml.contains("<c:v>Alpha</c:v>") && xml.contains("<c:v>C3</c:v>") && !xml.contains("<c:v>A1</c:v>"));
    }
    let deck = Deck::new();
    let data = json!([{"name": "Score", "values": [1, 2, 3]}]);
    let categories = json!(["A", "B", "C"]);
    let two = json!({"colors": ["#C62828", "#2E7D32"]});
    let wrong = deck.call("edit_chart", deck.adding("column", &categories, &data, &two));
    assert!(
        wrong["error"]["message"].as_str().unwrap().contains("one per value"),
        "{wrong:#}"
    );
    let three = json!({"colors": ["#C62828", "#2E7D32", "#F9A825"]});
    let line = deck.call("edit_chart", deck.adding("line", &categories, &data, &three));
    assert!(
        line["error"]["message"]
            .as_str()
            .unwrap()
            .contains("column, bar or dot"),
        "{line:#}"
    );
}

#[test]
fn categories_are_renamed_together_on_a_chart_there() {
    let deck = Deck::new();
    let id = deck.scores("column");
    let reply = deck.edit(
        &id,
        "rename_category",
        json!({"renames": {"Alpha": "Beta", "Beta": "Alpha", "Zeta": "x"}}),
    );
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert!(warnings(&reply).contains("'Zeta' left out"), "{reply:#}");
    let xml = deck.xml();
    assert!(xml.find("<c:v>Beta</c:v>").unwrap() < xml.find("<c:v>Alpha</c:v>").unwrap());
    let wrong = deck.edit(&id, "set_title", json!({"text": "T", "renames": {"Alpha": "x"}}));
    assert_eq!(wrong["ok"], json!(false), "{wrong:#}");
}

#[test]
fn points_are_named_by_label_number_or_a_list() {
    let deck = Deck::new();
    let years = json!(["2023", "2024", "1"]);
    let id = deck.chart("column", years, json!([{"name": "S", "values": [1, 2, 3]}]), json!({}));
    let give = |category: Value, colour: &str| {
        let more = json!({"series": 0, "category": category, "style": {"fill": colour}});
        let reply = deck.edit(&id, "format_point", more);
        assert_eq!(reply["ok"], json!(true), "{reply:#}");
        warnings(&reply)
    };
    // a year is the category named so; no position fits, nothing to say
    assert!(!give(json!(2024), "#C62828").contains("2024"));
    assert!(point(&deck.xml(), 1).contains(RED));
    // a number that is a name and a position: the name, said
    assert!(give(json!(1), "#2E7D32").contains("position 1 is '2024'"));
    assert!(point(&deck.xml(), 2).contains(GREEN));
    assert!(!give(json!(0), "#F9A825").contains("position 0"));
    assert!(point(&deck.xml(), 0).contains("F9A825"));
    // several, one of them not there
    let said = give(json!(["2023", 2024, "2050"]), "#1565C0");
    assert!(said.contains("'2050' left out"), "{said}");
    let xml = deck.xml();
    assert!(point(&xml, 0).contains("1565C0") && point(&xml, 1).contains("1565C0") && point(&xml, 2).contains(GREEN));
    let none = deck.edit(
        &id,
        "format_point",
        json!({"series": 0, "category": ["x", "y"], "style": {"fill": "#1565C0"}}),
    );
    assert_eq!(none["ok"], json!(false), "{none:#}");
}

#[test]
fn a_fill_is_the_markers_where_only_they_show() {
    let deck = Deck::new();
    let dot = deck.scores("dot");
    let fill = json!({"series": "Score", "category": "Beta", "style": {"fill": "#2E7D32"}});
    let reply = deck.edit(&dot, "format_point", fill.clone());
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert!(warnings(&reply).contains("fill read as marker_fill"), "{reply:#}");
    let marker = point(&deck.xml(), 1);
    assert!(marker.contains("<c:marker>") && marker.contains(GREEN), "{marker}");
    let whole = deck.edit(
        &dot,
        "format_series",
        json!({"series": "Score", "style": {"fill": "#C62828"}}),
    );
    assert!(warnings(&whole).contains("fill read as marker_fill"), "{whole:#}");

    // a drawn line: refused, with the call that colours it
    let line = deck.scores("line");
    let reply = deck.edit(
        &line,
        "format_series",
        json!({"series": "Score", "style": {"fill": "#2E7D32", "line_width": 2}}),
    );
    assert_eq!(reply["ok"], json!(false), "{reply:#}");
    let call = &reply["error"]["try_call"];
    assert_eq!(
        call["arguments"]["style"],
        json!({"line": "#2E7D32", "line_width": 2}),
        "{reply:#}"
    );
    let tool = call["tool"].as_str().unwrap().to_owned();
    deck.ok(&tool, call["arguments"].clone());
    // the line's own colour stays; one that is no colour is not offered back
    let style = json!({"fill": "#2E7D32", "line": "#C62828"});
    let both = deck.edit(&line, "format_series", json!({"series": "Score", "style": style}));
    let offered = &both["error"]["try_call"]["arguments"];
    assert_eq!(offered["style"]["line"], json!("#C62828"), "{both:#}");
    deck.ok("edit_chart", offered.clone());
    let wrong = deck.edit(
        &line,
        "format_series",
        json!({"series": "Score", "style": {"fill": "not a colour"}}),
    );
    assert_eq!(
        wrong["error"]["try_call"]["arguments"]["action"],
        json!("read"),
        "{wrong:#}"
    );
}

#[test]
fn a_points_marker_keeps_the_outline_and_size_its_series_shows() {
    let deck = Deck::new();
    let dot = deck.scores("dot");
    let look = json!({"series": "Score", "style": {"marker_size": 11, "marker_fill": "#1565C0"}});
    assert_eq!(deck.edit(&dot, "format_series", look)["ok"], json!(true));
    let give = json!({"series": "Score", "category": "Beta", "style": {"marker_fill": "#2E7D32"}});
    assert_eq!(deck.edit(&dot, "format_point", give)["ok"], json!(true));
    let marker = point(&deck.xml(), 1);
    assert!(marker.contains("<c:size val=\"11\"/>"), "{marker}");
    assert_eq!(marker.matches(GREEN).count(), 2, "{marker}");
    assert!(!marker.contains("1565C0"), "{marker}");
}

#[test]
fn the_points_not_coloured_are_said_past_the_forty_listed() {
    let deck = Deck::new();
    let names: Vec<String> = (0..60).map(|n| format!("P{n}")).collect();
    let values: Vec<Value> = (0..60).map(|n| if n < 50 { json!(2) } else { json!(null) }).collect();
    let id = deck.chart(
        "column",
        json!(names),
        json!([{"name": "S", "values": values}]),
        json!({}),
    );
    let reply = deck.ok("style_by_value", json!({"doc": "d1", "scale": scale(json!([id]))}));
    assert_eq!(reply["data"]["left_out"], json!(20), "{reply:#}");
    let said = warnings(&reply);
    assert!(
        said.contains("S, P50 (no value)") && said.contains("S, P59 (no value)"),
        "{said}"
    );
}

#[test]
fn a_shape_made_in_the_batch_is_a_target_of_a_scale() {
    let deck = Deck::new();
    let shape = json!({"doc": "d1", "slide": deck.slide, "items": [
        {"preset": "rect", "box": {"x": 40, "y": 40, "w": 80, "h": 40}, "text": "4.5", "ref": "tile"}]});
    let reply = deck.ok(
        "batch",
        json!({"ops": [
            {"tool": "ppt_add_shape", "arguments": shape},
            {"tool": "style_by_value", "arguments": {"doc": "d1", "scale": scale(json!(["$tile"]))}}
        ]}),
    );
    let said = reply.to_string();
    assert!(said.contains("\"step\":2") && !said.contains("malformed"), "{reply:#}");
    let check = json!({"doc": "d1", "scale": scale(json!(["$tile"]))});
    let checked = deck.ok("check", check).to_string();
    assert!(!checked.contains("malformed"), "{checked}");
}

/// The slide drawn: bars, a dot chart's markers and a line's, each in its own value's colour,
/// in the points' order; then the keys of the legend, which lists the points of an only series.
#[test]
fn each_point_is_drawn_in_its_values_colour() {
    let (low, middle, high) = ("A11D33", "B7791F", "1D7A5F");
    let steps = json!([{"min": 1, "fill": low}, {"min": 2, "fill": middle}, {"min": 3, "fill": high}]);
    let categories = json!(["Alpha", "Beta", "Gamma"]);
    for kind in ["column", "dot", "line"] {
        let deck = Deck::new();
        let data = json!([{"name": "Score", "values": [2.5, 3.5, 1.5]}]);
        let id = deck.chart(kind, categories.clone(), data, json!({}));
        if kind == "line" {
            let look = json!({"series": "Score", "style": {"marker": "circle", "marker_size": 9}});
            assert_eq!(deck.edit(&id, "format_series", look)["ok"], json!(true));
        }
        let scale = json!({"steps": steps, "targets": [id]});
        deck.ok("style_by_value", json!({"doc": "d1", "scale": scale}));
        let drawn = crate::slides_add_svg::slides(&deck.s).remove(0).to_uppercase();
        let mut fills: Vec<&str> = drawn
            .split("FILL=\"#")
            .skip(1)
            .filter_map(|rest| rest.get(..6))
            .filter(|hex| [low, middle, high].contains(hex))
            .collect();
        fills.dedup();
        assert_eq!(fills, [middle, high, low, middle, high, low], "{kind}");
    }
}

/// A negative bar of a chart of ours is never white by accident: in Office a series, and a point
/// by itself, that does not say `c:invertIfNegative` is (chart-negative-2026-12-28).
#[test]
fn negative_bars_of_our_charts_keep_their_colour() {
    let keeps = r#"<c:invertIfNegative val="0"/>"#;
    let made = |kind: &str| {
        let deck = Deck::new();
        let values = json!([{"name": "Change", "values": [3, -2, 1]}, {"name": "Base", "values": [1, 2, -1]}]);
        let id = deck.chart(kind, json!(["Alpha", "Beta", "Gamma"]), values, json!({}));
        (deck, id)
    };
    // how often it is said: once a series, and once for the point
    let said = |deck: &Deck| deck.xml().matches(keeps).count();
    // added
    for kind in ["column", "bar"] {
        assert_eq!(said(&made(kind).0), 2, "{kind}");
    }
    // a point formatted
    let (deck, id) = made("column");
    let reply = deck.edit(
        &id,
        "format_point",
        json!({"series": "Change", "category": "Beta", "style": {"fill": RED}}),
    );
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let beta = point(&deck.xml(), 1);
    assert!(beta.contains(keeps) && beta.contains(RED), "{beta}");
    // drawn as a line and back as columns, its point with it
    for kind in ["line", "column"] {
        let reply = deck.edit(&id, "set_series_type", json!({"series": "Change", "chart_type": kind}));
        assert_eq!(reply["ok"], json!(true), "{reply:#}");
        assert_eq!(
            point(&deck.xml(), 1).contains(keeps),
            kind == "column",
            "{kind}: {}",
            deck.xml()
        );
    }
    assert_eq!(said(&deck), 3, "{}", deck.xml());
}
