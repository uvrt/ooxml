//! `ppt_add_shape` with a `path`, and the presets PowerPoint inserts as lines, through a host
//! (made-up data): what is written, said and refused; that the freeform is a shape like any
//! other for the tools that move, recolour, connect, copy and read one; that the path read is
//! the path drawn; and its picture against PowerPoint's
//! (`powerpoint/observations/{inserted-shapes,freeform-paths}.json`).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use crate::slides_host::{call, session};
use crate::slides_tiles::{part, DECK};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_session::DocId;
use serde_json::{json, Value};
use std::sync::Arc;

/// A band that narrows, its edges curves.
const RIBBON: &str = "M 100 100 C 200 100 300 160 400 160 L 400 200 C 300 200 200 220 100 220 Z";
/// A road that stays open.
const ROAD: &str = "M 60 300 C 200 180 420 440 600 260";

fn add(s: &HostSession, item: Value) -> Value {
    call(
        s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:258", "items": [item]}),
    )
}

fn ok(s: &HostSession, name: &str, mut arguments: Value) -> Value {
    arguments["doc"] = json!("d1");
    let reply = call(s, name, arguments);
    assert_eq!(reply["ok"], json!(true), "{name}: {reply:#}");
    reply
}

/// The address of the one shape `item` makes.
fn made(s: &HostSession, item: Value) -> String {
    let reply = add(s, item);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    reply["created"][0].as_str().unwrap().to_owned()
}

/// The shape at `address` as XML.
fn xml(s: &HostSession, address: &str) -> String {
    let (slide, local) = address.split_once('.').unwrap();
    let slide = part(s, &format!("slides/slide{}.xml", slide.parse::<u32>().unwrap() - 255));
    let from = slide.find(&format!("<p:cNvPr id=\"{local}\"")).unwrap();
    slide[from..].split("</p:sp>").next().unwrap().to_owned()
}

/// What `ppt_read_slides` says of the shape at `address`.
fn read(s: &HostSession, address: &str) -> Value {
    let slide = format!("s:{}", address.split('.').next().unwrap());
    let reply = ok(s, "ppt_read_slides", json!({"slides": [slide], "detail": "geometry"}));
    fn find(value: &Value, id: &str) -> Option<Value> {
        match value {
            Value::Object(map) if map.get("id").and_then(Value::as_str) == Some(id) => Some(value.clone()),
            Value::Object(map) => map.values().find_map(|v| find(v, id)),
            Value::Array(list) => list.iter().find_map(|v| find(v, id)),
            _ => None,
        }
    }
    let found = find(&reply["data"], address);
    assert!(found.is_some(), "{address} is not in {reply:#}");
    found.unwrap()
}

fn warnings(reply: &Value) -> String {
    reply["warnings"].to_string()
}

/// `text` between `from` and `to`.
fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    text.split_once(from).unwrap().1.split_once(to).unwrap().0
}

#[test]
fn a_path_is_a_freeform_in_its_own_place() {
    let s = session(DECK);
    let item = json!({"path": RIBBON, "fill": "accent2", "line": {"color": "none"}, "text": "Leads", "ref": "band"});
    let reply = add(&s, item);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let address = reply["created"][0].as_str().unwrap();
    assert_eq!(
        reply["data"]["boxes"][address],
        json!({"x": 100.0, "y": 100.0, "w": 300.0, "h": 120.0}),
        "{reply:#}"
    );
    assert!(reply.get("warnings").is_none_or(|w| w == &json!([])), "{reply:#}");
    let shape = xml(&s, address);
    assert!(shape.contains("name=\"Freeform "), "{shape}");
    assert!(
        shape.contains(r#"<a:off x="1270000" y="1270000"/><a:ext cx="3810000" cy="1524000"/>"#),
        "{shape}"
    );
    assert!(shape.contains(r#"<a:path w="3810000" h="1524000">"#), "{shape}");
    assert_eq!(shape.matches("<a:cubicBezTo>").count(), 2);
    // its corners and its straight sides' middles, facing outwards
    let sites = |angle: &str| shape.matches(&format!("<a:cxn ang=\"{angle}\">")).count();
    assert_eq!((sites("0"), sites("cd2")), (3, 3), "{shape}");
    assert!(shape.contains(">Leads<"));
    assert!(!shape.contains("prstGeom"));
}

#[test]
fn a_box_stretches_a_path_and_says_so_where_it_is_uneven() {
    let s = session(DECK);
    let placed = |more: Value, path: &str| {
        let mut item = json!({"path": path});
        item["box"] = more;
        let reply = add(&s, item);
        assert_eq!(reply["ok"], json!(true), "{reply:#}");
        let address = reply["created"][0].as_str().unwrap();
        (reply["data"]["boxes"][address].clone(), warnings(&reply))
    };
    let icon = "M 0 0 L 24 0 L 24 12 L 0 12 Z";
    let (place, said) = placed(json!({"x": 50, "y": 60, "w": 240, "h": 120}), icon);
    assert_eq!(place, json!({"x": 50.0, "y": 60.0, "w": 240.0, "h": 120.0}));
    assert!(!said.contains("stretched"), "{said}");
    let (_, said) = placed(json!({"x": 50, "y": 60, "w": 240, "h": 240}), icon);
    assert!(
        said.contains("stretched unevenly into box, 10.00 times across and 20.00 down"),
        "{said}"
    );
    // a side of 0 follows the other; no size at all is no box
    let (place, _) = placed(json!({"x": 50, "y": 60, "w": 240, "h": 0}), icon);
    assert_eq!(place, json!({"x": 50.0, "y": 60.0, "w": 240.0, "h": 120.0}));
    let (place, said) = placed(json!({"x": 50, "y": 60, "w": 0, "h": 0}), icon);
    assert_eq!(place, json!({"x": 0.0, "y": 0.0, "w": 24.0, "h": 12.0}));
    assert!(said.contains("box has no size and is not used"), "{said}");
}

#[test]
fn what_cannot_be_made_is_refused_with_what_to_give() {
    let s = session(DECK);
    let before = part(&s, "slides/slide3");
    let whole = json!({"x": 0, "y": 0, "w": 10, "h": 10});
    for (item, field, says) in [
        (json!({}), "items[0].preset", "give preset and box, or path"),
        (
            json!({"preset": "rect"}),
            "items[0].box",
            "give preset and box, or path",
        ),
        (json!({"path": "M 0 0 L 10 x"}), "items[0].path", "character 12"),
        (json!({"path": "M 0 0 L 1e9 5"}), "items[0].path", "10000"),
        (json!({"path": "M 5 5"}), "items[0].path", ""),
        (
            json!({"path": RIBBON, "fit_height": true, "text": "x"}),
            "items[0].fit_height",
            "stretch the path",
        ),
        (
            json!({"path": "nonsense", "box": whole}),
            "items[0].path",
            "character 1",
        ),
    ] {
        let reply = add(&s, item.clone());
        assert_eq!(reply["ok"], json!(false), "{item}: {reply:#}");
        assert_eq!(reply["error"]["field"], json!(field), "{item}: {reply:#}");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains(says), "{item}: {message}");
    }
    assert_eq!(part(&s, "slides/slide3"), before);
    let both = add(&s, json!({"path": RIBBON, "preset": "rect"}));
    assert!(
        warnings(&both).contains("preset not used: path is the shape"),
        "{both:#}"
    );
    let measure = json!({"slide": "s:258", "measure": true, "items": [{"path": RIBBON, "text": "Leads"}]});
    let measured = ok(&s, "ppt_add_shape", measure);
    assert!(measured.get("created").is_none_or(|c| c == &json!([])));
}

/// A path almost flat across, as wide as a box whose `h` follows: a hundred million points
/// tall, so neither added nor measured; the box the refusal gives works.
#[test]
fn a_box_that_stretches_a_path_past_the_limit_is_refused() {
    let s = session(DECK);
    let before = part(&s, "slides/slide3");
    let flat = |place: Value| json!({"path": "M 0 0 L 0.001 100", "box": place, "text": "x"});
    let huge = json!({"x": 0, "y": 0, "w": 1000, "h": 0});
    for measure in [false, true] {
        let call_with = |place: Value| {
            let items = json!([flat(place)]);
            call(
                &s,
                "ppt_add_shape",
                json!({"doc": "d1", "slide": "s:258", "measure": measure, "items": items}),
            )
        };
        let reply = call_with(huge.clone());
        assert_eq!(reply["ok"], json!(false), "{reply:#}");
        assert_eq!(reply["error"]["field"], json!("items[0].box"), "{reply:#}");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(
            message.contains("box w 1000 h 0 at 0, 0 makes the path 1000 x 100000000 points"),
            "{message}"
        );
        let own = &reply["error"]["valid_options"][0];
        assert_eq!(own, &json!({"x": 0.0, "y": 0.0, "w": 0.001, "h": 100.0}), "{reply:#}");
        assert_eq!(part(&s, "slides/slide3"), before);
        for works in [own.clone(), json!({"x": 0, "y": 0, "w": 1000, "h": 50})] {
            let reply = call_with(works);
            assert_eq!(reply["ok"], json!(true), "{reply:#}");
        }
        if !measure {
            ok(&s, "ppt_undo", json!({}));
            ok(&s, "ppt_undo", json!({}));
        }
    }
}

/// The style PowerPoint's own insertion writes for each preset it can insert
/// (`inserted-shapes.json`), in a theme with a default for lines and in one without.
#[test]
fn presets_are_styled_as_powerpoint_inserts_them() {
    let observed = include_str!("../../powerpoint/observations/inserted-shapes.json");
    let observed: Value = serde_json::from_str(observed).unwrap();
    for (theme, groups) in observed["styles"].as_object().unwrap() {
        let s = session(&themed(theme == "theme with lnDef"));
        let mut wanted = Vec::new();
        for group in groups.as_array().unwrap() {
            let presets = group["presets"].as_array().unwrap();
            wanted.extend(presets.iter().map(|name| (name.as_str().unwrap(), group)));
        }
        assert!(wanted.len() >= 170, "{theme}: {}", wanted.len());
        for some in wanted.chunks(25) {
            let place = json!({"x": 10, "y": 10, "w": 90, "h": 60});
            let items = some
                .iter()
                .map(|(name, _)| json!({"preset": "other", "preset_name": name, "box": place}));
            let items: Vec<Value> = items.collect();
            ok(&s, "ppt_add_shape", json!({"slide": "s:258", "items": items}));
        }
        let slide = part(&s, "slides/slide3.xml");
        for (name, group) in wanted {
            let from = slide.find(&format!("prst=\"{name}\"")).unwrap();
            let style = between(&slide[from..], "<p:style>", "</p:style>");
            for (tag, reference) in group.as_object().unwrap() {
                let Some(stated) = reference.as_array().filter(|_| tag.ends_with("Ref")) else {
                    continue;
                };
                let written = between(style, &format!("<a:{tag} "), &format!("</a:{tag}>"));
                let says = |v: &Value| written.contains(&format!("\"{}\"", v.as_str().unwrap()));
                assert!(
                    stated.iter().all(says),
                    "{theme}, {name}: {tag} {written}, not {reference}"
                );
            }
        }
    }
}

/// [`DECK`], its theme with its default for lines or without.
fn themed(line_default: bool) -> Vec<u8> {
    if line_default {
        return DECK.to_vec();
    }
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let theme = "ppt/theme/theme1.xml";
    let text = String::from_utf8(package.read(theme).unwrap().unwrap().to_vec()).unwrap();
    let stated = between(&text, "<a:objectDefaults>", "</a:objectDefaults>");
    let text = text.replace(stated, "");
    package.with_bytes(theme, Arc::from(text.into_bytes())).save().unwrap()
}

#[test]
fn a_line_without_a_fill_that_hides_its_line_is_said() {
    let s = session(DECK);
    let whole = json!({"x": 10, "y": 10, "w": 90, "h": 60});
    let arc = json!({"preset": "other", "preset_name": "arc", "box": whole, "line": {"color": "none"}});
    assert!(warnings(&add(&s, arc.clone())).contains("neither a line nor a fill"));
    let mut filled = arc;
    filled["fill"] = json!("accent1");
    let reply = add(&s, filled);
    assert!(!warnings(&reply).contains("neither a line nor a fill"), "{reply:#}");
    // a fill stated goes over the theme's look for lines (new-looks-2026-12-31)
    let shape = xml(&s, reply["created"][0].as_str().unwrap());
    assert!(
        shape.contains("<a:fillRef idx=\"0\">") && shape.contains("<a:solidFill><a:schemeClr val=\"accent1\"/>"),
        "{shape}"
    );
    assert!(warnings(&add(&s, json!({"path": ROAD, "line": {"color": "none"}}))).contains("neither a line nor a fill"));
    let road = xml(
        &s,
        &made(&s, json!({"path": ROAD, "line": {"color": "#808080", "width": 20}})),
    );
    assert!(
        road.contains("<a:fillRef idx=\"0\">") && road.contains("<a:ln w=\"254000\">"),
        "{road}"
    );
    let area = xml(&s, &made(&s, json!({"path": RIBBON})));
    assert!(area.contains("<a:fillRef idx=\"1\">"), "{area}");
}

/// Every tool that changes, connects or copies a shape takes a freeform, its geometry kept.
#[test]
fn a_freeform_works_like_any_other_shape() {
    let s = session(DECK);
    let band = made(&s, json!({"path": RIBBON, "text": "Leads", "name": "Band"}));
    let geometry = |address: &str| {
        let shape = xml(&s, address);
        between(&shape, "<a:custGeom>", "</a:custGeom>").to_owned()
    };
    let drawn = geometry(&band);
    let change = json!({"items": [{"target": band, "x": 120, "y": 90, "w": 600, "h": 240, "rotation": 30,
        "fill": "#112233", "line": {"color": "accent3", "width": 2}}]});
    ok(&s, "ppt_set_shape", change);
    let shape = xml(&s, &band);
    assert!(
        shape.contains(r#"rot="1800000""#) && shape.contains("112233"),
        "{shape}"
    );
    assert!(shape.contains(r#"<a:ext cx="7620000" cy="3048000"/>"#), "{shape}");
    assert_eq!(geometry(&band), drawn);
    // glued to its sites, by side
    let other = made(
        &s,
        json!({"preset": "rect", "box": {"x": 700, "y": 400, "w": 80, "h": 40}}),
    );
    let ends = json!({"items": [{"kind": "straight", "from": {"shape": band, "side": "right"},
        "to": {"shape": other, "side": "left"}}]});
    ok(&s, "ppt_add_connector", ends);
    let slide = part(&s, "slides/slide3");
    assert!(
        slide.contains(&format!("<a:stCxn id=\"{}\" idx=\"", band.split('.').nth(1).unwrap())),
        "{slide}"
    );
    // copied on the slide, with the slide, into another deck
    let copy = ok(
        &s,
        "ppt_arrange",
        json!({"targets": [band], "action": "duplicate", "dx": 20, "dy": 20}),
    );
    assert_eq!(geometry(copy["created"][0].as_str().unwrap()), drawn);
    ok(
        &s,
        "ppt_manage_slides",
        json!({"action": "duplicate", "slide": "s:258"}),
    );
    let on_copy = band.replace("258.", "259.");
    assert_eq!(geometry(&on_copy), drawn);
    // its outline changed on the sample: the copy takes the sample's
    ok(
        &s,
        "ppt_set_shape",
        json!({"items": [{"target": band, "preset": "ellipse"}]}),
    );
    assert!(xml(&s, &band).contains("prst=\"ellipse\""));
    let followed = ok(&s, "ppt_follow_sample", json!({"sample": "s:258"}));
    assert!(xml(&s, &on_copy).contains("prst=\"ellipse\""), "{followed:#}");
    ok(&s, "undo", json!({}));
    ok(&s, "undo", json!({}));
    assert_eq!(geometry(&band), drawn);
}

/// The path `ppt_read_slides` gives makes the same shape again, scaled or not, and says which
/// frame its points are in where the shape is turned.
#[test]
fn the_path_read_is_the_path_drawn() {
    let s = session(DECK);
    let compass = "M 300 200 A 80 50 20 1 1 299 199 Z M 280 220 q 10 -20 20 0 t 20 0 Z";
    for path in [RIBBON, ROAD, compass, "M 100 100 H 300", "M 10 10 V 90"] {
        let first = made(&s, json!({"path": path}));
        let entry = read(&s, &first);
        let again = made(&s, json!({"path": entry["path"]}));
        assert_eq!(read(&s, &again)["path"], entry["path"], "{path}");
        assert!(same(&xml(&s, &first), &xml(&s, &again), 200), "{path}: {entry:#}");
        assert!(entry.get("path_frame").is_none(), "{entry:#}");
    }
    let band = made(&s, json!({"path": RIBBON}));
    ok(
        &s,
        "ppt_set_shape",
        json!({"items": [{"target": band, "x": 30, "y": 40, "w": 600, "h": 60}]}),
    );
    let entry = read(&s, &band);
    let again = made(&s, json!({"path": entry["path"]}));
    assert_eq!(read(&s, &again)["path"], entry["path"]);
    assert_eq!(read(&s, &again)["box"], entry["box"], "{entry:#}");
    ok(
        &s,
        "ppt_set_shape",
        json!({"items": [{"target": band, "rotation": 45}]}),
    );
    let turned = read(&s, &band);
    assert_eq!(turned["path"], entry["path"]);
    assert_eq!(turned["path_frame"], json!("box, before rotation, flips and group"));
}

/// Whether the points of two shapes' geometries are each within `most` EMU.
fn same(one: &str, other: &str, most: i64) -> bool {
    let points = |xml: &str| -> Vec<i64> {
        let of = |name: &str| -> Vec<i64> {
            let parts = xml.split("<a:pt ").skip(1);
            parts
                .map(|p| between(p, &format!("{name}=\""), "\"").parse().unwrap())
                .collect()
        };
        let (mut x, y) = (of("x"), of("y"));
        x.extend(y);
        x
    };
    let (one, other) = (points(one), points(other));
    one.len() == other.len() && one.iter().zip(&other).all(|(a, b)| (a - b).abs() <= most)
}

/// Our picture of each measured path, at each place PowerPoint's was looked at.
#[test]
fn paths_are_drawn_as_powerpoint_draws_them() {
    let observed = include_str!("../../powerpoint/observations/freeform-paths.json");
    let observed: Value = serde_json::from_str(observed).unwrap();
    let s = session(DECK);
    let mut looked = Vec::new();
    for (n, case) in (0..).zip(observed["cases"].as_array().unwrap()) {
        let left = 15.0 + 104.0 * f64::from(n);
        let size = |i: usize| case["size"][i].as_f64().unwrap();
        // (drawn from 0, so moved by a box of its own size)
        let mut item = json!({"path": case["path"], "box": {"x": left, "y": 60, "w": size(0), "h": size(1)},
            "fill": "#4472C4", "line": {"color": "#000000", "width": 2}});
        let drawn = |i: usize| case["path_size"][i].as_f64().unwrap();
        item["box"]["w"] = json!(drawn(0));
        item["box"]["h"] = json!(drawn(1));
        let path = case["path"].as_str().unwrap();
        if !path.contains(' ') {
            item["path"] = json!("");
            item["preset"] = json!("other");
            item["preset_name"] = json!(path);
        }
        let address = made(&s, item);
        if case["path_size"] != case["size"] {
            // the shape stretched, its path as it was
            let change = json!({"target": address, "w": size(0), "h": size(1)});
            ok(&s, "ppt_set_shape", json!({"items": [change]}));
        }
        for spot in case["looked"].as_array().unwrap() {
            let at = |i: usize| spot["at"][i].as_f64().unwrap();
            looked.push((case["name"].clone(), left + at(0), 60.0 + at(1), spot["is"].clone()));
        }
    }
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap().data;
    let deck = ooxml_slides::Deck::read(Package::open(Arc::from(saved), &Limits::default()).unwrap()).unwrap();
    let svgs = ooxml_oracle::slides_svg::deck_svgs(&deck).unwrap();
    let raster = ooxml_slides_render::SlideRaster::folders(&[], false);
    let png = raster
        .png(svgs.last().unwrap(), ooxml_raster::Fit::Width(3840))
        .unwrap();
    let picture = tiny_skia::Pixmap::decode_png(&png).unwrap();
    for (name, x, y, is) in looked {
        let pixel = picture.pixel((x * 4.0) as u32, (y * 4.0) as u32).unwrap();
        let drawn = match (pixel.red(), pixel.green(), pixel.blue()) {
            (0x44, 0x72, 0xC4) => "fill",
            (0, 0, 0) => "line",
            _ => "nothing",
        };
        assert_eq!(json!(drawn), is, "{name} at {x}, {y}: {pixel:?}");
    }
}
