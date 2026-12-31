//! `ppt_tiles` through a host (made-up data): a dataset's rows made into a grid of shapes,
//! each value kept with where it came from, coloured by `style_by_value` and checked by
//! `check`; its text's columns, formats and braces, its groups, its pattern shape, its fit,
//! its limits, its preview, its retry key and its undo.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_session::datasets::DatasetEntry;
use ooxml_session::DocId;
use ooxml_tools::datasets::Dataset;
use ooxml_tools::sources::Cell;
use serde_json::{json, Value};
use std::sync::Arc;

pub const DECK: &[u8] = include_bytes!("../data/scales-values.pptx");
pub const TWO_MASTERS: &[u8] =
    include_bytes!("../../../ooxml-tools-slides/src/shapes/set_shape/background-two-masters.pptx");

/// A deck with the dataset `d:areas` of `count` rows: a name, its region (three North, one
/// South, repeated), a score 1-5 (row 5's blank), a share of a percent column, and columns and
/// values with braces, bars, colons and new lines.
pub fn host(deck: &[u8], count: usize) -> HostSession {
    let s = session(deck);
    let text = |t: &str| Cell::Text(t.to_owned());
    let rows = (0..count).map(|n| {
        let score = Cell::Int((n % 5 + 1).to_string());
        vec![
            text(&format!("Area {}", n + 1)),
            text(if n % 4 == 3 { "South" } else { "North" }),
            if n == 4 { Cell::Blank } else { score },
            Cell::Float(0.5),
            text("a {score} | }b\nc"),
            Cell::Float(2.25),
        ]
    });
    let columns = ["name", "region", "score", "share", "note {x}", "In: out"].map(str::to_owned);
    let types = [None, None, None, Some("percent".to_owned()), None, None];
    let areas = Dataset::new(columns.to_vec(), rows.collect()).unwrap();
    let areas = areas.with_types(types.to_vec()).unwrap();
    s.keep_datasets(vec![DatasetEntry::new("areas", Arc::new(areas), None)])
        .unwrap();
    s
}

pub fn ok(s: &HostSession, name: &str, arguments: Value) -> Value {
    let reply = call(s, name, arguments);
    assert_eq!(reply["ok"], json!(true), "{name}: {reply:#}");
    reply
}

/// `ppt_tiles` on slide 258 over nine columns, `more` over those arguments.
pub fn tiles(s: &HostSession, text: &str, more: Value) -> Value {
    let mut arguments = json!({"doc": "d1", "slide": "s:258", "from": "d:areas", "text": text,
        "grid": {"columns": 9, "gap": 4, "box": {"x": 40, "y": 100, "w": 640, "h": 380}}});
    for (key, value) in more.as_object().unwrap() {
        arguments[key] = value.clone();
    }
    call(s, "ppt_tiles", arguments)
}

/// The deck's parts whose names hold `name`, as text, one after another.
pub fn part(s: &HostSession, name: &str) -> String {
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap();
    let package = Package::open(Arc::from(saved.data.as_slice()), &Limits::default()).unwrap();
    let names = package.part_names();
    let names = names
        .iter()
        .filter(|n| n.contains(name) && !n.contains("_rels") && (name.contains("docProps") || !n.contains("docProps")));
    names
        .map(|n| String::from_utf8_lossy(&package.read(n).unwrap().unwrap()).into_owned())
        .collect()
}

/// The shape `address` (its value in a reply) of slide 258 as XML.
fn shape(s: &HostSession, address: &Value) -> String {
    let id = format!("id=\"{}\"", address.as_str().unwrap().split('.').nth(1).unwrap());
    let xml = part(s, "slides/slide3.xml");
    let from = xml.split("<p:sp>").find(|x| x.contains(&id)).unwrap();
    from.split("</p:sp>").next().unwrap().to_owned()
}

/// A shape's paragraphs, `|` for a line break.
pub fn said(xml: &str) -> Vec<String> {
    let xml = xml
        .replace("</a:br>", "<a:t>|</a:t>")
        .replace("<a:br/>", "<a:t>|</a:t>");
    let text = |p: &str| {
        p.split("<a:t>")
            .skip(1)
            .filter_map(|t| t.split("</a:t>").next())
            .collect()
    };
    xml.split("<a:p>").skip(1).map(text).collect()
}

pub fn scale(targets: Value) -> Value {
    let step = |value: i64, fill: &str| json!({"value": value, "fill": fill, "label": format!("L{value}")});
    json!({"targets": targets, "steps": [step(1, "F8696B"), step(2, "FFEB84"), step(3, "63BE7B"),
        step(4, "3366CC"), step(5, "112233")]})
}

#[test]
fn a_heatmap_is_made_styled_checked_and_undone() {
    let s = host(DECK, 45);
    let before = part(&s, "");
    let more = json!({"key": "k1"});
    let reply = tiles(&s, "{name}\n{score}", more.clone());
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let created = reply["created"].as_array().unwrap();
    assert_eq!(created.len(), 45);
    let data = &reply["data"];
    assert_eq!(data["tile"], json!({"w": 67.56, "h": 72.8}), "{data:#}");
    assert_eq!(
        (&data["not_fitting"], &data["blank"]),
        (&Value::Null, &Value::Null),
        "{data:#}"
    );
    assert_eq!(said(&shape(&s, &created[1])), ["Area 2", "2"]);
    // the same key again: the first call's answer, nothing made
    assert_eq!(tiles(&s, "{name}\n{score}", more)["created"], reply["created"]);
    // each tile's score is its value, though it says its name too
    let score = json!(["{{d:areas/*/score}}"]);
    let styled = ok(
        &s,
        "style_by_value",
        json!({"doc": "d1", "scale": scale(score.clone())}),
    );
    let summary = styled["summary"].as_str().unwrap();
    assert!(
        summary.contains("styled 44 value(s), 0 already in their step, 0 skipped"),
        "{summary}"
    );
    assert!(shape(&s, &created[1]).contains("FFEB84"));
    let checked = ok(&s, "check", json!({"doc": "d1", "scale": scale(score)}));
    let found = &checked["data"]["scale"];
    assert_eq!(
        (&found["right"], &found["checked"]),
        (&json!(44), &json!(44)),
        "{found:#}"
    );
    // one step made the tiles, one coloured them
    for _ in 0..2 {
        ok(&s, "undo", json!({"doc": "d1"}));
    }
    assert_eq!(part(&s, ""), before);
}

#[test]
fn a_tile_writes_values_as_references_do_and_names_its_row_in_the_whole_dataset() {
    let s = host(DECK, 12);
    let grid = json!({"columns": 1, "gap": 2, "box": {"x": 40, "y": 100, "w": 640, "h": 380}});
    let text = "{NAME} \\{x} {{y}} {{d:areas/#1/name}}\n{share} {share:0.0} {In: out} {In: out:0.0}\n{note {x}}";
    let reply = tiles(&s, text, json!({"from": "d:areas/#5:#6", "grid": grid}));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    // braces a value holds are its own, and its new line starts no paragraph
    assert_eq!(
        said(&shape(&s, &reply["created"][0])),
        ["Area 5 {x} {{y}} Area 1", "50% 0.5 2.25 2.3", "a {score} | }b|c"]
    );
    let kept = part(&s, "tags/").replace("&quot;", "\"");
    for source in ["#5/name", "#1/name", "#6/share", "#5/'In: out'", "#6/note {x}"] {
        assert!(kept.contains(&format!("d:areas/{source}\"")), "{source}: {kept}");
    }
    // a column with a colon of its own is found, and read again, as its own value
    let mut wide = scale(json!(["{{d:areas/*/'In: out'}}"]));
    wide["steps"] = json!([{"fill": "F8696B", "min": 0}]);
    let styled = ok(
        &s,
        "style_by_value",
        json!({"doc": "d1", "scale": wide, "preview": true}),
    );
    assert_eq!(styled["data"]["targets"][0]["value"], json!("2.25"), "{styled:#}");
    // a table shows the same column by another rule, General
    let table = json!({"doc": "d1", "slide": "s:256", "from": "d:areas/#1", "from_columns": ["share"],
        "header": [], "box": {"x": 40, "y": 400, "w": 100, "h": 0}});
    assert_eq!(ok(&s, "ppt_add_table", table)["data"]["cells"], json!([["0.5"]]));
}

#[test]
fn a_text_of_no_column_or_the_wrong_format_is_refused_without_a_value() {
    let s = host(DECK, 6);
    let refused = |text: &str, more: Value| {
        let reply = tiles(&s, text, more);
        assert_eq!(reply["ok"], json!(false), "{text}: {reply:#}");
        assert!(!reply.to_string().contains("Area 1"), "{reply:#}");
        reply["error"].clone()
    };
    let columns = json!(["name", "region", "score", "share", "note {x}", "In: out"]);
    assert_eq!(refused("{colour}", json!({}))["valid_options"], columns);
    assert_eq!(refused("{name}", json!({"group_by": "area"}))["field"], "group_by");
    for (text, more, why) in [
        ("{name", json!({}), "no } closes"),
        ("plain", json!({}), "names no column of d:areas"),
        ("{name:0.0}", json!({}), "a number format (:0.0) is for numbers"),
        ("{name}", json!({"slide": "L2"}), "L2 is a layout, not a slide"),
    ] {
        let error = refused(text, more);
        assert!(error["message"].as_str().unwrap().contains(why), "{error:#}");
    }
    let doubled = tiles(&s, "{{score}} {name}", json!({"preview": true}));
    let warning = doubled["warnings"][0].as_str().unwrap();
    assert!(warning.contains("single braces, {score}"), "{warning}");
}

#[test]
fn groups_start_a_line_each_and_their_boxes_are_said() {
    let s = host(DECK, 9);
    let grid = json!({"columns": 2, "gap": 10, "group_gap": 30, "box": {"x": 0, "y": 100, "w": 210, "h": 280}});
    let reply = tiles(&s, "{score}", json!({"group_by": "region", "grid": grid}));
    // 7 North in 4 lines, 2 South in 1: 280 less 3 gaps of 10 and one of 30, over 5 lines
    assert_eq!(reply["data"]["tile"], json!({"w": 100.0, "h": 44.0}), "{reply:#}");
    assert_eq!(
        reply["data"]["groups"],
        json!([
            {"group": "North", "shapes": 7, "box": {"x": 0.0, "y": 100.0, "w": 210.0, "h": 206.0}},
            {"group": "South", "shapes": 2, "box": {"x": 0.0, "y": 336.0, "w": 210.0, "h": 44.0}}
        ])
    );
    // row 4 is made fourth, in its group's line; row 5, its score blank, is made too
    let fourth = shape(&s, &reply["created"][3]);
    let off = format!("<a:off x=\"0\" y=\"{}\"/>", 336 * 12_700);
    assert!(fourth.contains(&off), "{fourth}");
    assert_eq!(
        reply["data"]["blank"],
        json!([{"row": 5, "shape": reply["created"][4]}])
    );
}

#[test]
fn a_tile_takes_a_shapes_format_line_by_line_under_another_theme() {
    // slide 258's own master, with another accent 2
    let package = Package::open(Arc::from(TWO_MASTERS), &Limits::default()).unwrap();
    let theme = "ppt/theme/theme2.xml";
    let other = String::from_utf8(package.read(theme).unwrap().unwrap().to_vec()).unwrap();
    let other = other.replace("E97132", "00AA44").into_bytes();
    let s = host(&package.with_bytes(theme, Arc::from(other)).save().unwrap(), 3);
    let run = |text: &str, size: i64, bold: bool| json!({"text": text, "size": size, "bold": bold});
    let item = json!({"preset": "roundRect", "box": {"x": 10, "y": 10, "w": 90, "h": 60}, "fill": "accent2",
        "paragraphs": [{"runs": [run("Name", 11, true), run(" more", 30, false)]}, {"runs": [run("9", 20, false)]}]});
    let made = ok(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:256", "items": [item]}),
    );
    let like = &made["created"][0];
    let before = part(&s, "slides/slide1.xml");
    let grid = json!({"columns": 3, "gap": 4});
    let reply = tiles(&s, "{name}\n{score}\n{share}", json!({"like": like, "grid": grid}));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let warning = reply["warnings"][0].as_str().unwrap();
    assert!(
        warning.contains("2 paragraph(s) and text 3: line 3 takes its last one's format"),
        "{warning}"
    );
    // its geometry and its colour and fonts by the theme's names, so the slide's own theme's
    let first = shape(&s, &reply["created"][0]);
    assert!(
        first.contains("prst=\"roundRect\"") && first.contains("<a:schemeClr val=\"accent2\""),
        "{first}"
    );
    assert!(!first.contains("E97132") && !first.contains("typeface="), "{first}");
    let sizes: Vec<&str> = first
        .split(" sz=\"")
        .skip(1)
        .filter_map(|r| r.split('"').next())
        .collect();
    assert_eq!(sizes, ["1100", "2000", "2000"], "{first}");
    assert_eq!(first.matches(" b=\"1\"").count(), 1, "{first}");
    assert_eq!(
        part(&s, "slides/slide1.xml"),
        before,
        "the pattern shape stays as it is"
    );
    for (target, kind) in [
        ("258.2", "placeholder"),
        ("256.22", "graphic_frame"),
        ("256.15", "group"),
    ] {
        let refused = tiles(&s, "{name}", json!({"like": target}));
        assert!(
            refused["error"]["message"].as_str().unwrap().contains(kind),
            "{refused:#}"
        );
    }
}

#[test]
fn text_that_does_not_fit_is_listed_or_refused_with_what_would() {
    let s = host(DECK, 12);
    let grid = |h: i64| json!({"columns": 4, "gap": 4, "box": {"x": 40, "y": 100, "w": 300, "h": h}});
    let before = part(&s, "");
    let refused = tiles(&s, "{name}\n{score:0}", json!({"grid": grid(60)}));
    let error = &refused["error"];
    assert_eq!(
        (&error["code"], &error["field"]),
        (&json!("refused"), &json!("grid")),
        "{refused:#}"
    );
    assert_eq!(part(&s, ""), before);
    // the box it offers does
    let mut offered = grid(60);
    offered["box"] = error["valid_options"][0]["box"].clone();
    let fits = tiles(&s, "{name}\n{score:0}", json!({"grid": offered, "preview": true}));
    assert_eq!(
        (&fits["ok"], &fits["data"]["not_fitting"]),
        (&json!(true), &Value::Null),
        "{fits:#}"
    );
    // some fit (row 5's, its score blank): all made, the others listed
    let some = tiles(
        &s,
        "{region} {score:0.00}{score:0.00}{score:0.00}",
        json!({"grid": grid(120)}),
    );
    assert_eq!(some["created"].as_array().map(Vec::len), Some(12), "{some:#}");
    let unfit = some["data"]["not_fitting"].as_array().unwrap();
    assert_eq!(unfit.len(), 11, "{some:#}");
    assert_eq!((&unfit[0]["row"], &unfit[0]["shape"]), (&json!(1), &some["created"][0]));
    assert!(unfit[0]["needs"].as_f64() > unfit[0]["has"].as_f64(), "{some:#}");
}

#[test]
fn a_preview_adds_nothing_and_at_most_200_rows_are_made() {
    let s = host(DECK, 201);
    let grid = json!({"columns": 20, "gap": 1, "box": {"x": 0, "y": 0, "w": 900, "h": 500}});
    let over = tiles(&s, "{score}", json!({"grid": grid}));
    assert_eq!(over["error"]["code"], "limit", "{over:#}");
    assert!(
        over["error"]["message"].as_str().unwrap().contains("d:areas/#1:#200"),
        "{over:#}"
    );
    let before = part(&s, "");
    let most = |preview: bool| json!({"grid": grid, "from": "d:areas/#1:#200", "preview": preview});
    let seen = tiles(&s, "{score}", most(true));
    assert_eq!((&seen["ok"], &seen["created"]), (&json!(true), &json!([])), "{seen:#}");
    assert!(seen["summary"].as_str().unwrap().starts_with("Would add 200 shape(s)"));
    assert_eq!(part(&s, ""), before);
    let made = tiles(&s, "{score}", most(false));
    assert_eq!(made["created"].as_array().map(Vec::len), Some(200), "{made:#}");
    assert_eq!(made["data"]["tile"], seen["data"]["tile"]);
}

#[test]
fn a_face_not_known_here_is_said_beside_the_fit() {
    let s = host(DECK, 3);
    let run = json!({"text": "x", "font": "Nonesuch Sans"});
    let item = json!({"preset": "rect", "box": {"x": 10, "y": 10, "w": 90, "h": 60}, "paragraphs": [{"runs": [run]}]});
    let made = ok(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:256", "items": [item]}),
    );
    let reply = tiles(&s, "{name}", json!({"like": made["created"][0], "preview": true}));
    let warnings = reply["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{reply:#}");
    assert!(
        warnings[0]
            .as_str()
            .unwrap()
            .contains("'Nonesuch Sans' is not on this server"),
        "{reply:#}"
    );
    assert_eq!(tiles(&s, "{name}", json!({"preview": true}))["warnings"], json!([]));
}

/// A plain tile's text takes the deck's default size and font (decision
/// default-text-2026-12-27); a tile made `like` a shape has that shape's.
#[test]
fn plain_tiles_take_the_decks_default_text_and_like_wins() {
    let s = host(DECK, 2);
    let sized = json!({"doc": "d1", "slide": "s:258", "items": [{"preset": "rect", "box": {"x": 0, "y": 0, "w": 90, "h": 40},
        "paragraphs": [{"runs": [{"text": "Like", "size": 20, "font": "Arial"}]}]}]});
    let like = ok(&s, "ppt_add_shape", sized)["created"][0].clone();
    let default = json!({"doc": "d1", "default_text": {"font": "Georgia", "size": 11}});
    ok(&s, "ppt_set_theme", default);
    let georgia = r#"sz="1100"><a:latin typeface="Georgia"/></a:rPr>"#;
    let arial = r#"sz="2000"><a:latin typeface="Arial"/></a:rPr>"#;
    for (more, own, other) in [(json!({}), georgia, arial), (json!({"like": like}), arial, georgia)] {
        let reply = tiles(&s, "{name}\n{region}", more);
        assert_eq!(reply["ok"], json!(true), "{reply:#}");
        for made in reply["created"].as_array().unwrap() {
            let xml = shape(&s, made);
            assert_eq!((xml.matches(own).count(), xml.matches(other).count()), (2, 0), "{xml}");
        }
    }
}
