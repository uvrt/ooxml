//! `ppt_edit_table`'s `fit_rows` to an `end`, through a host, on made-up tables: where the rows end, what
//! becomes of the text, two tables side by side, what does not fit and what then helps, and the refusals
//! (decision table-end-2026-12-29).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_cell_icons::{self, run, said};
use crate::slides_host::{call, session, session_with};
use crate::slides_table_places::grid;
use crate::slides_tiles::{ok, part, DECK};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::HostSession;
use ooxml_session_slides::SlidesFormat;
use ooxml_tools_slides::text_minimums;
use serde_json::{json, Value};

const KEYS: &str = "Two of the nine keys were not in the box when the depot opened, and no one had written down who \
                    took them home the evening before";
/// On the blank slide `$s` the table `$t`, a header and four rows of 12 pt from 100 down, 640 pt wide. (KEYS
/// stands for the text above.)
const TABLE: &str = r#"
    ppt_add_slide {"layout": "Blank", "ref": "s"}
    ppt_add_table {"slide": "$s", "box": {"x": 40, "y": 100, "w": 640, "h": 0}, "size": 12, "ref": "t",
     "data": [["Point", "What we saw", "What we do"], ["Keys", "KEYS", "Write each key down when it leaves"],
      ["Lamps", "All lamps work", "None"],
      ["Doors", "The north door closes slowly in cold weather and stays open for about a minute",
       "Oil the hinge before winter, then look again in March"],
      ["Bins", "Emptied late on Mondays", "Ask for an earlier round"]]}"#;

/// `s` after the calls `calls`.
fn after(s: HostSession, calls: &str) -> HostSession {
    run(&s, &calls.replace("KEYS", KEYS));
    s
}

fn one() -> HostSession {
    after(session(DECK), TABLE)
}

/// `ppt_edit_table` with `given`: `fit_rows`, on `$t`, where that says no other action or table.
fn edit(s: &HostSession, given: &str) -> Value {
    let mut arguments = json!({"doc": "d1", "action": "fit_rows", "target": "$t"});
    let given: Value = serde_json::from_str(given).unwrap();
    arguments
        .as_object_mut()
        .unwrap()
        .extend(given.as_object().unwrap().clone());
    call(s, "ppt_edit_table", arguments)
}

fn numbers(value: &Value) -> Vec<f64> {
    value.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect()
}

/// Where the rows of the `nth` table begin and the last ends: to a tenth of a point what `told`, a reply's data,
/// says of their heights and their end.
fn drawn(s: &HostSession, nth: usize, told: &Value) -> Vec<f64> {
    let rows = numbers(&grid(s, nth)["row_y"]);
    let heights: Vec<f64> = rows.windows(2).map(|pair| pair[1] - pair[0]).collect();
    if let Some(end) = told["end"].as_f64() {
        assert!((end - rows.last().unwrap()).abs() < 0.06, "{end} {rows:?}");
    }
    let told = numbers(&told["heights"]);
    let alike = told
        .iter()
        .zip(&heights)
        .all(|(told, drawn)| (told - drawn).abs() < 0.06);
    assert!(told.len() == heights.len() && alike, "{told:?} {heights:?}");
    rows
}

#[test]
fn a_table_ends_where_it_is_asked_to() {
    let s = one();
    let told = edit(&s, r#"{"end": 354}"#);
    // the heights, the end and the text, and nothing more of the table
    let data = json!({"heights": [21.6, 64.8, 55.9, 55.9, 55.9], "end": 354.0, "text": "12 pt, unchanged"});
    assert_eq!((&told["data"], &told["warnings"]), (&data, &json!([])));
    let rows = drawn(&s, 0, &data);
    assert_eq!((rows[0], rows[5]), (100.0, 354.0));
    // equal rows are a design, not rows that lost their text: here, and in a check
    assert_eq!(said(&told, "/checks/row_slack"), &Value::Null);
    let check = run(&s, r#"check {"slides": ["$s"]}"#);
    assert_eq!(said(&check, "/data/row_slack"), &Value::Null);
    // asked again, in the words an agent may choose too, it has nothing to do
    for (words, note) in [
        (r#"{"end": 354}"#, ""),
        (r#"{"bottom": 354}"#, "bottom read as end"),
        (r#"{"end": 354, "action": "set_heights"}"#, "read as fit_rows"),
    ] {
        let again = edit(&s, words);
        assert_eq!((&again["data"], &again["changed"]), (&data, &json!([])), "{words}");
        assert_eq!(again["version"], told["version"], "{words}");
        let said = said(&again, "/warnings/0").as_str().unwrap_or_default();
        assert!(said.contains(note) && said.is_empty() == note.is_empty(), "{said}");
    }
}

#[test]
fn text_gets_smaller_as_little_as_it_must_and_one_undo_takes_all_of_it_back() {
    let s = one();
    let before = (grid(&s, 0), part(&s, "slides/slide"));
    let told = edit(&s, r#"{"end": 262}"#);
    let data = json!({"heights": [19.8, 57.6, 26.1, 32.4, 26.1], "end": 262.0, "text": "10.5 pt, 1.5 smaller"});
    assert_eq!(told["data"], data);
    drawn(&s, 0, &data);
    assert!(part(&s, "slides/slide").contains(r#"sz="1050""#));
    run(&s, "undo {}");
    assert!(
        (grid(&s, 0), part(&s, "slides/slide")) == before,
        "heights and sizes in one step"
    );
    // a larger end later gives the rows room; the text does not grow
    edit(&s, r#"{"end": 262}"#);
    assert_eq!(said(&edit(&s, r#"{"end": 354}"#), "/data/text"), "10.5 pt, unchanged");
}

#[test]
fn several_sizes_go_down_together_with_the_space_around_them() {
    let s = one();
    let sizes = r#"
    ppt_format_text {"items": [{"target": "$t/row0", "size": 14}, {"target": "$t/cell2,1", "size": 7},
     {"target": "$t/col2", "size": 11, "space_after": 6}]}"#;
    run(&s, sizes);
    let told = edit(&s, r#"{"end": 260}"#);
    let text = said(&told, "/data/text").as_str().unwrap();
    assert_eq!(text, "12.5, 10.5, 9.5 and 7 pt, up to 1.5 smaller");
    drawn(&s, 0, &told["data"]);
    assert!(part(&s, "slides/slide4").contains(r#"<a:spcAft><a:spcPts val="518"/>"#));
}

/// An application's least size of 10 pt for tables.
fn least_ten() -> SlidesFormat {
    SlidesFormat {
        min_text_size: text_minimums(&json!({"table": 10})).unwrap(),
        ..SlidesFormat::new(repo_office_tables())
    }
}

#[test]
fn a_decks_default_size_below_the_applications_least_is_told_on_a_new_table() {
    let add = json!({"doc": "d1", "slide": "s:256", "box": {"x": 40, "y": 300, "w": 300, "h": 60},
        "data": [["Pier", "Boats"], ["North", "4"]]});
    for (size, told) in [(9, true), (11, false)] {
        let s = session_with(DECK, least_ten());
        ok(
            &s,
            "ppt_set_theme",
            json!({"doc": "d1", "default_text": {"size": size}}),
        );
        let made = ok(&s, "ppt_add_table", add.clone());
        let small = said(&made, "/checks/small_text");
        assert_eq!(small.is_array(), told, "{made:#}");
        if told {
            assert_eq!(small[0]["size"], json!(9.0), "{made:#}");
        }
    }
}

#[test]
fn what_does_not_fit_says_by_how_much_and_what_to_shorten() {
    let s = after(session_with(DECK, least_ten()), TABLE);
    let told = edit(&s, r#"{"end": 225}"#);
    let mut data = told["data"].clone();
    let note = data.as_object_mut().unwrap().remove("note").unwrap();
    assert_eq!(
        data,
        json!({"heights": [19.2, 43.2, 19.2, 31.2, 19.2], "end": 232.0, "past": 7.0,
            "text": "10 pt, 2 smaller, the smallest allowed"})
    );
    assert_eq!(said(&told, "/checks/small_text"), &Value::Null);
    // what the note says to do does it
    let cut = note.as_str().unwrap().strip_prefix("shorten cell1,1 by ").unwrap();
    let cut: usize = cut
        .strip_suffix(" characters, or give end 232")
        .unwrap()
        .parse()
        .unwrap();
    let kept: String = KEYS.chars().take(KEYS.chars().count() - cut).collect();
    ok(
        &s,
        "ppt_set_text",
        json!({"doc": "d1", "items": [{"target": "$t/cell1,1", "text": kept}]}),
    );
    let shorter = edit(&s, r#"{"end": 225}"#);
    assert_eq!(
        (said(&shorter, "/data/end"), said(&shorter, "/data/past")),
        (&json!(225.0), &Value::Null)
    );
}

/// The smallest text stops the others, so that the differences stay: the note says so.
#[test]
fn the_size_that_stops_the_others_is_told() {
    let s = after(session_with(DECK, least_ten()), TABLE);
    let sizes = r#"
    ppt_format_text {"items": [{"target": "$t", "size": 13}, {"target": "$t/cell4,0", "size": 10.5}]}"#;
    run(&s, sizes);
    let data = edit(&s, r#"{"end": 280}"#)["data"].clone();
    assert_eq!(
        data["text"],
        json!("12.5 and 10 pt, each 0.5 smaller, the smallest allowed")
    );
    let note = data["note"].as_str().unwrap();
    let stops = "the 10 pt text can get no smaller: make the larger text smaller first (ppt_format_text), shorten cell";
    let end = format!(" characters, or give end {}", data["end"]);
    assert!(
        note.starts_with(stops) && note.ends_with(end.trim_end_matches(".0")),
        "{note}"
    );
    // what it says to do first is enough here
    run(&s, r#"ppt_format_text {"items": [{"target": "$t", "size": 10}]}"#);
    drawn(&s, 0, &edit(&s, r#"{"end": 280}"#)["data"]);
}

/// One row that needs more than all the room there is: nothing the others do can help.
#[test]
fn a_row_taller_than_the_whole_room_is_told() {
    let table = r#"
    ppt_add_slide {"layout": "Blank", "ref": "s"}
    ppt_add_table {"slide": "$s", "box": {"x": 40, "y": 100, "w": 200, "h": 0}, "size": 12, "ref": "t",
     "data": [["Point", "What we saw"], ["Keys", "KEYS KEYS KEYS KEYS KEYS KEYS"], ["Lamps", "All lamps work"]]}"#;
    let s = after(session(DECK), table);
    let told = edit(&s, r#"{"end": 180}"#);
    let data = &told["data"];
    assert!(
        numbers(&data["heights"])[1] > 80.0 && data["past"].as_f64().unwrap() > 0.0,
        "{data}"
    );
    assert_eq!(data["text"], json!("8 pt, 4 smaller, the smallest allowed"));
    assert!(
        data["note"].as_str().unwrap().starts_with("shorten cell1,1 by"),
        "{data}"
    );
    drawn(&s, 0, data);
}

/// A cell merged over two rows needs no more than they have together.
#[test]
fn a_cell_merged_over_rows_has_the_room_of_both() {
    let s = one();
    edit(&s, r#"{"action": "merge", "span": {"row": 1, "col": 1, "to_row": 2}}"#);
    let told = edit(&s, r#"{"end": 354}"#);
    // its text (four lines, and one of the other cell) needs less than its two rows have
    assert_eq!(told["data"]["heights"], json!([21.6, 58.1, 58.1, 58.1, 58.1]));
    drawn(&s, 0, &told["data"]);
    let tight = edit(&s, r#"{"end": 230}"#);
    assert_eq!(said(&tight, "/data/past"), &Value::Null, "{tight:#}");
    assert_eq!(drawn(&s, 0, &tight["data"])[5], 230.0);
}

#[test]
fn tables_side_by_side_get_the_same_rows_and_one_text_size() {
    let other = r#"
    ppt_edit_table {"target": "$t", "action": "set_widths", "sizes": [70, 210, 140]}
    ppt_add_table {"slide": "$s", "box": {"x": 480, "y": 100, "w": 200, "h": 0}, "size": 11, "ref": "u",
     "data": [["Point", "Cost"], ["Keys", "12"], ["Lamps", "0"], ["Doors", "KEYS"], ["Bins", "4"]]}"#;
    let s = after(one(), other);
    let told = edit(&s, r#"{"targets": ["$t", "$u"], "action": "fit_rows", "end": 460}"#);
    let data = &told["data"];
    assert_eq!(
        (&data["tables"], &data["end"]),
        (&told["changed"], &json!(460.0)),
        "{data}"
    );
    assert_eq!(data["tables"].as_array().map(Vec::len), Some(2));
    // the larger text is made the smaller one's size
    assert_eq!(data["text"], json!("11 pt, up to 1 smaller"));
    assert_eq!(drawn(&s, 0, data), drawn(&s, 1, data));
    // without an end: each row as tall as the taller of the two texts, which stay as they are
    let same = edit(&s, r#"{"targets": ["$u"]}"#);
    assert_eq!(
        (said(&same, "/data/end"), said(&same, "/data/text")),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(drawn(&s, 0, &same["data"]), drawn(&s, 1, &same["data"]));
    // of another number of rows: refused, with a call for one of them
    edit(&s, r#"{"target": "$u", "action": "delete_row", "index": 4}"#);
    let refused = edit(&s, r#"{"targets": ["$u"], "end": 460}"#)["error"].clone();
    assert!(
        refused["message"].as_str().unwrap().contains("have 5 and 4 rows"),
        "{refused}"
    );
    ok(&s, "ppt_edit_table", refused["try_call"]["arguments"].clone());
}

#[test]
fn only_the_rows_named_share_the_room() {
    let s = one();
    let told = edit(&s, r#"{"end": 354, "rows": [2, 4]}"#);
    assert_eq!(told["data"]["heights"], json!([21.6, 64.8, 58.6, 50.4, 58.6]));
    drawn(&s, 0, &told["data"]);
    // they cannot make the room the others keep: refused, with the call that can
    edit(&s, r#"{"action": "set_heights", "rows": [1], "sizes": [240]}"#);
    let refused = edit(&s, r#"{"end": 354, "rows": [2, 4]}"#);
    assert_eq!(said(&refused, "/error/field"), "rows", "{refused:#}");
    let done = ok(&s, "ppt_edit_table", refused["error"]["try_call"]["arguments"].clone());
    assert_eq!(done["data"]["end"], json!(354.0));
}

#[test]
fn a_call_that_cannot_be_is_refused_with_one_that_can() {
    let s = one();
    for (given, field) in [
        (r#"{"end": 90}"#, "end"),
        (r#"{"end": 354, "rows": [9]}"#, "rows"),
        (r#"{"end": 354, "target": ""}"#, "target"),
        (
            r#"{"targets": ["256.2"], "action": "set_flags", "flags": {"last_row": true}}"#,
            "targets",
        ),
    ] {
        let refused = edit(&s, given);
        assert_eq!(said(&refused, "/error/field"), field, "{refused:#}");
    }
    // an end another action has no use for is told
    let told = edit(
        &s,
        r#"{"action": "set_flags", "flags": {"last_row": true}, "end": 354}"#,
    );
    let warning = said(&told, "/warnings/0").as_str().unwrap();
    assert!(
        warning.starts_with("end is for fit_rows; set_flags ignored it"),
        "{warning}"
    );
    // turned, no y is its last row's end; the call it is told turns it back
    run(&s, r#"ppt_set_shape {"items": [{"targets": ["$t"], "rotation": 30}]}"#);
    let turned = edit(&s, r#"{"end": 354}"#)["error"].clone();
    ok(&s, "ppt_set_shape", turned["try_call"]["arguments"].clone());
    assert_eq!(edit(&s, r#"{"end": 354}"#)["ok"], json!(true));
}

/// Icons tied to cells stand in the middle of their rows after the table is made to end somewhere, and one
/// undo takes rows and icons back.
#[test]
fn icons_stay_in_the_middle_of_the_rows_that_share_the_room() {
    let s = slides_cell_icons::after(DECK, &[slides_cell_icons::TABLE, slides_cell_icons::MARKS]);
    // each icon's middle against its row's, points: the entries of a geometry read with a box, by their order
    let off = |s: &HostSession| -> Vec<f64> {
        let read = run(s, r#"ppt_read_slides {"slides": ["$s"], "detail": "geometry"}"#);
        let shapes = read["data"].as_array().unwrap();
        let rows = numbers(&grid(s, 0)["row_y"]);
        let groups = shapes.iter().filter(|shape| shape["kind"] == "group");
        let middles = groups.map(|g| g["box"]["y"].as_f64().unwrap() + g["box"]["h"].as_f64().unwrap() / 2.0);
        middles
            .zip(rows.windows(2).skip(1))
            .map(|(y, row)| (y - (row[0] + row[1]) / 2.0).abs())
            .collect()
    };
    let before = part(&s, "slides/slide4");
    let told = edit(&s, r#"{"end": 300}"#);
    assert_eq!(told["data"]["heights"], json!([21.6, 66.1, 66.1, 66.1]));
    assert!(
        off(&s).len() == 3 && off(&s).iter().all(|off| *off < 0.02),
        "{:?}",
        off(&s)
    );
    assert_eq!(
        said(&told, "/checks/icons/0/moved_along").as_array().map(Vec::len),
        Some(3),
        "{told:#}"
    );
    run(&s, "undo {}");
    assert!(part(&s, "slides/slide4") == before, "rows and icons in one step");
}

/// A table a little too tall for the slide is told with the call that makes it end above its bottom; one far
/// too tall, or turned, without.
#[test]
fn a_table_past_the_slide_is_told_with_the_call_that_fits_it() {
    let s = one();
    let tall = |sizes: &str| edit(&s, &format!(r#"{{"action": "set_heights", "sizes": {sizes}}}"#));
    let told = tall("[40, 105, 105, 105, 105]");
    let entry = said(&told, "/checks/off_slide/0");
    assert_eq!(
        (&entry["past"], &entry["rows_fit"]),
        (&json!(20.0), &json!(4)),
        "{told:#}"
    );
    let mut fix = entry["fix"].clone();
    let given = fix.as_object_mut().unwrap();
    assert_eq!(given.remove("tool"), Some(json!("ppt_edit_table")));
    given.insert("doc".into(), json!("d1"));
    let end = fix["end"].clone();
    let done = ok(&s, "ppt_edit_table", fix);
    assert_eq!(done["data"]["end"], end);
    assert_eq!(said(&done, "/checks/off_slide"), &json!([]));
    let far = tall("[40, 200, 200, 200, 200]");
    let entry = said(&far, "/checks/off_slide/0");
    assert_eq!(
        (entry["rows_fit"].is_null(), entry.get("fix")),
        (false, None),
        "{far:#}"
    );
}

/// PowerPoint draws the rows of the tables our tools fitted as tall as the reply told: its object model's
/// heights, to a tenth of a point, and the table ends where it was asked to.
#[test]
fn powerpoint_ends_the_tables_where_they_are_told_to() {
    let observed = include_str!("../../powerpoint/observations/table-end.json");
    let observed: Value = serde_json::from_str(observed).unwrap();
    let mut asked = 0;
    for (name, case) in observed["cases"].as_object().unwrap() {
        let Some(calls) = case["calls"].as_array() else {
            continue;
        };
        let s = session(DECK);
        ok(&s, "new_document", json!({"kind": "pptx", "name": "table-end.pptx"}));
        let made = |call: &Value| {
            let mut arguments = call[1].clone();
            arguments["doc"] = json!("d2");
            ok(&s, call[0].as_str().unwrap(), arguments)
        };
        made(&json!(["ppt_add_slide", {"layout": "Blank", "ref": "s"}]));
        let told = calls.iter().map(made).last().unwrap();
        assert_eq!(told["data"], case["told"], "{name}: what it told then");
        for heights in case["model"].as_array().unwrap() {
            let (ours, theirs) = (numbers(&told["data"]["heights"]), numbers(heights));
            let alike = ours
                .iter()
                .zip(&theirs)
                .all(|(ours, theirs)| (ours - theirs).abs() < 0.11);
            assert!(
                ours.len() == theirs.len() && alike,
                "{name}: {ours:?} is not {theirs:?}"
            );
        }
        asked += 1;
    }
    assert_eq!(asked, 8);
}
