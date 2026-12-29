//! `ppt_read_slides`' `write`, through a host: a finished page read once fills a copy of itself, its
//! items sent back write nothing, and every text of the repository's decks sent back looks as it did.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_follow::save;
use crate::slides_host::{call, session};
use ooxml_host::HostSession;
use serde_json::{json, Map, Value};
use std::path::Path;

const DECK: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/1de2f0dba5bf8e0c8e82e4b03c7f46c06e0714f48ec6e6112a95f15f24ccfcb9.pptx"
);

fn read(s: &HostSession, more: Value) -> Value {
    let mut arguments = json!({"doc": "d1", "detail": "write"});
    let own = arguments.as_object_mut().unwrap();
    own.extend(more.as_object().unwrap().clone());
    let reply = call(s, "ppt_read_slides", arguments);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

/// `data`'s styles and items as a call sends them.
fn sent(data: &Value) -> Value {
    let mut out = json!({"doc": "d1", "items": data["items"]});
    if let Some(styles) = data.get("styles") {
        out["styles"] = styles.clone();
    }
    out
}

fn set(s: &HostSession, arguments: Value) -> Value {
    let reply = call(s, "ppt_set_text", arguments);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

/// How the slide looks, as the reads tell it: its shapes' geometry, its texts' formats.
fn looks(s: &HostSession, slide: &str) -> Value {
    let geometry = call(
        s,
        "ppt_read_slides",
        json!({"doc": "d1", "detail": "geometry", "slides": [slide]}),
    );
    json!([geometry["data"], read(s, json!({"slides": [slide]}))["data"]])
}

/// The paragraphs of `data`'s item `at`, each format in the place of its name.
fn spelled(data: &Value, at: usize) -> Value {
    let whole = |value: &mut Value| {
        let own = value.as_object_mut().unwrap();
        if let Some(name) = own.remove("style") {
            let style = data["styles"][name.as_str().unwrap()].as_object().unwrap();
            own.extend(style.clone());
        }
    };
    let mut paragraphs = data["items"][at]["paragraphs"].clone();
    for paragraph in paragraphs.as_array_mut().unwrap() {
        whole(paragraph);
        if let Some(runs) = paragraph.get_mut("runs") {
            runs.as_array_mut().unwrap().iter_mut().for_each(whole);
        }
    }
    paragraphs
}

/// A page with a table of eight cells, each a bold line, a plain one, and squares with a grey note.
fn page(s: &HostSession) -> String {
    let added = call(
        s,
        "ppt_add_table",
        json!({"doc": "d1", "slide": "s:257", "box": {"x": 40, "y": 160, "w": 640, "h": 240}, "rows": 3, "columns": 4}),
    );
    let id = added["created"][0].as_str().unwrap().to_owned();
    let (heads, notes) = (
        ["Late vans", "No keys", "Gate stuck", "Depot full"],
        ["north", "south", "yard", "night"],
    );
    let cell = |n: usize| {
        json!({"target": format!("{id}/cell{},{}", 1 + n / 4, n % 4), "paragraphs": [
            {"style": "head", "text": format!("{} {n}", heads[n % 4])},
            {"runs": [{"text": "Two came back after six.", "size": 12}]},
            {"runs": [{"text": "Risk: ", "bold": true, "size": 10.5},
                {"symbol": "Wingdings F06E", "repeat": 1 + n % 3, "size": 10, "color": "accent2"},
                {"style": "note", "text": format!(" {} depot", notes[n % 4])}]},
        ]})
    };
    let styles = json!({"head": {"bold": true, "size": 13, "space_after": 3}, "note": {"size": 10.5, "color": "tx1 lumMod=65%"}});
    set(
        s,
        json!({"doc": "d1", "styles": styles, "items": (0..8).map(cell).collect::<Vec<_>>()}),
    );
    id
}

#[test]
fn a_finished_page_read_once_fills_its_copy_in_one_batch() {
    let s = session(DECK);
    let table = page(&s);
    let reply = read(&s, json!({"targets": [table]}));
    let data = &reply["data"];
    assert_eq!(data["items"].as_array().unwrap().len(), 8, "{reply}");
    assert_eq!(data["empty"], json!([0, 1, 2, 3].map(|c| format!("{table}/cell0,{c}"))));
    assert_eq!(data["styles"]["a"], json!({"bold": true, "size": 13, "space_after": 3}));
    let last = &data["items"][2]["paragraphs"][2]["runs"];
    assert_eq!((last[1].get("text"), &last[1]["repeat"]), (None, &json!(3)), "{last}");
    let named = |style: &Value| data["styles"][style.as_str().unwrap()].clone();
    assert_eq!(
        named(&last[2]["style"]),
        json!({"size": 10.5, "color": "tx1 lumMod=65%"})
    );

    let mut fill = sent(data);
    for item in fill["items"].as_array_mut().unwrap() {
        let target = item["target"].as_str().unwrap().replacen("257.", "$copy.", 1);
        item["target"] = json!(target);
        item["paragraphs"][0]["text"] = json!("Three new lamps came");
    }
    let duplicate = json!({"doc": "d1", "action": "duplicate", "slide": "s:257", "ref": "copy"});
    let ops =
        json!([{"tool": "ppt_manage_slides", "arguments": duplicate}, {"tool": "ppt_set_text", "arguments": fill}]);
    let done = call(&s, "batch", json!({"ops": ops}));
    assert_eq!(done["ok"], json!(true), "{done}");
    let copy = done["refs"]["copy"].as_str().unwrap();
    let own = table.replacen("257.", &format!("{}.", copy.trim_start_matches("s:")), 1);
    let copied = read(&s, json!({"targets": [own]}));
    assert_eq!(copied["data"]["styles"], data["styles"]);
    let words = |data: &Value| data["items"].to_string().replace("Three new lamps came", "");
    let expected = words(data).replace(&table, &own);
    let expected = (0..8).fold(expected, |text, n| {
        ["Late vans", "No keys", "Gate stuck", "Depot full"]
            .iter()
            .fold(text, |t, head| t.replace(&format!("{head} {n}"), ""))
    });
    assert_eq!(words(&copied["data"]), expected);
}

/// As agents will use it: a text and a paragraph left out, the grey notes too, a size and an alignment
/// changed by hand. Nothing is refused; the style nothing names any more is told.
#[test]
fn a_reply_changed_by_hand_is_taken_as_it_stands() {
    let s = session(DECK);
    let table = page(&s);
    let data = read(&s, json!({"targets": [table]}))["data"].clone();
    assert!(data["styles"].as_object().unwrap().len() >= 3, "{data}");
    let duplicate = json!({"doc": "d1", "action": "duplicate", "slide": "s:257"});
    let copy = call(&s, "ppt_manage_slides", duplicate)["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let own = table.replacen("257", copy.trim_start_matches("s:"), 1);
    let note = data["items"][0]["paragraphs"][2]["runs"][2]["style"].clone();

    let mut fill = sent(&data);
    let items = fill["items"].as_array_mut().unwrap();
    items.pop();
    for item in items.iter_mut() {
        item["target"] = json!(item["target"].as_str().unwrap().replacen(&table, &own, 1));
        item["paragraphs"][2]["runs"].as_array_mut().unwrap().truncate(2);
    }
    items[0]["paragraphs"].as_array_mut().unwrap().remove(1);
    items[1]["paragraphs"][1]["runs"][0]["size"] = json!(11);
    items[2]["paragraphs"][0]["align"] = json!("center");
    let reply = set(&s, fill);
    let unused = format!("styles not used: {}", note.as_str().unwrap());
    assert_eq!(reply["warnings"], json!([unused]), "{reply}");

    let copied = read(&s, json!({"targets": [own]}))["data"].clone();
    let items = &copied["items"];
    let count = |item: usize| items[item]["paragraphs"].as_array().unwrap().len();
    assert_eq!((count(0), count(1), count(7)), (2, 3, 3), "{copied}");
    assert_eq!(items[1]["paragraphs"][1]["runs"][0]["size"], json!(11), "{copied}");
    assert!(items[2]["paragraphs"][0].to_string().contains("center"), "{copied}");
    // (a format used once now is not named, so with the names put in place)
    assert_eq!(spelled(&copied, 7), spelled(&data, 7), "what was left out is as it was");
}

/// What an item cannot say is named beside it and stays while the item says what is there.
#[test]
fn an_item_sent_back_writes_nothing() {
    let s = session(DECK);
    let made = call(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:257", "items": [{"preset": "textbox", "box": {"x": 40, "y": 40, "w": 300, "h": 60},
            "paragraphs": [{"runs": [{"text": "The yard is 40 m"}, {"text": "2", "size": 12}]}]}]}),
    );
    let id = made["created"][0].as_str().unwrap();
    let raised = json!({"doc": "d1", "items": [{"target": format!("{id}/p0/r0"), "strike": true}]});
    assert_eq!(call(&s, "ppt_format_text", raised)["ok"], json!(true));
    let before = read(&s, json!({"targets": [id]}))["data"].clone();
    assert_eq!(
        before["kept"],
        json!({id: ["'The yard is 40 m' struck through"]}),
        "{before}"
    );
    let saved = save(&s);
    set(&s, sent(&before));
    assert!(saved == save(&s), "the deck is as it was");
}

/// The reply says what was written: nothing, or which items were so already; those have changed no row.
#[test]
fn items_that_are_so_already_are_said_to_be() {
    let s = session(DECK);
    let table = page(&s);
    let data = read(&s, json!({"targets": [table]}))["data"].clone();
    let again = set(&s, sent(&data));
    let said = "Nothing changed: 8 target(s) already have what was given; no undo step was made";
    assert_eq!(
        (&again["summary"], &again["changed"]),
        (&json!(said), &json!([])),
        "{again}"
    );
    assert_eq!(
        (again.get("unchanged"), &again["data"]),
        (None, &json!({"fits": {}})),
        "{again}"
    );
    // (its slide is checked: a text sent again may still run out of its box)
    assert_eq!(again["checks"]["slides"], json!(["s:257"]), "{again}");
    let version = again["version"].clone();

    // two of eight, and a text alone as one of them
    let mut two = sent(&data);
    two["items"][1] = json!({"target": two["items"][1]["target"], "text": "Four lamps"});
    two["items"][4]["paragraphs"][0]["text"] = json!("New keys");
    let reply = set(&s, two.clone());
    assert_eq!(
        reply["summary"],
        json!("Set the text of 2 target(s); 6 already had what was given")
    );
    assert_eq!(
        reply["changed"],
        json!([two["items"][1]["target"], two["items"][4]["target"]])
    );
    let kept: Vec<&Value> = [0, 2, 3, 5, 6, 7].iter().map(|n| &two["items"][*n]["target"]).collect();
    assert_eq!(
        reply["unchanged"],
        json!([{"set": ["text"], "targets": kept}]),
        "{reply}"
    );
    assert_ne!(reply["version"], version);

    // the same plain text; then its frame alone
    let target = &two["items"][1]["target"];
    let plain = json!({"doc": "d1", "items": [{"target": target, "text": "Four lamps"}]});
    assert_eq!(set(&s, plain.clone())["version"], reply["version"]);
    let mut framed = plain.clone();
    framed["items"][0]["frame"] = json!({"anchor": "bottom"});
    let reply = set(&s, framed.clone());
    assert_eq!(
        reply["unchanged"],
        json!([{"set": ["text"], "targets": [target]}]),
        "{reply}"
    );
    assert_eq!(reply["changed"], json!([target]));
    assert_eq!(set(&s, framed)["changed"], json!([]));

    let batch = json!({"ops": [{"tool": "ppt_set_text", "arguments": plain}]});
    assert_eq!(call(&s, "batch", batch)["data"]["unchanged"], json!([0]));
}

/// A slide gives its texts, names the empty places and who writes the others; a target gets what it
/// names. (The deck's own slides are empty: what is on the page is put there.)
#[test]
fn a_page_says_what_waits_and_what_other_tools_write() {
    let s = session(DECK);
    assert_eq!(read(&s, json!({}))["data"], json!({"items": []}));
    let table = page(&s);
    let chart = json!({"doc": "d1", "target": "s:257", "action": "add", "chart_type": "bar",
        "box": {"x": 40, "y": 420, "w": 300, "h": 100}, "categories": ["North", "South"],
        "data": [{"name": "Vans", "values": [3, 5]}]});
    let chart = call(&s, "edit_chart", chart)["created"][0].as_str().unwrap().to_owned();
    let slides = read(&s, json!({}));
    let data = &slides["data"];
    let count = |key: &str| data[key].as_array().map(Vec::len);
    assert_eq!(
        (slides["total"].as_u64(), count("items"), count("empty")),
        (Some(8), Some(8), Some(4))
    );
    assert_eq!(data["elsewhere"], json!({chart: "a chart: edit_chart"}));
    let first = data["items"][0]["target"].as_str().unwrap();
    assert_eq!(first, format!("{table}/cell1,0"));
    for (more, count) in [
        (json!({"targets": [first]}), 1),
        (json!({"targets": [first, first]}), 1),
        (json!({"targets": ["257/notes"]}), 0),
    ] {
        let named = read(&s, more.clone());
        let found = named["data"]["items"].as_array().unwrap().len();
        let empty = named["data"]["empty"].as_array().map_or(0, Vec::len);
        assert_eq!((found, empty), (count, 1 - count), "{more}: {named}");
    }
    for target in [
        format!("{first}/p0"),
        "257.99".to_owned(),
        "s:9".to_owned(),
        "shape".to_owned(),
    ] {
        let reply = call(
            &s,
            "ppt_read_slides",
            json!({"doc": "d1", "detail": "write", "targets": [target]}),
        );
        assert_eq!(
            (&reply["ok"], &reply["error"]["field"]),
            (&json!(false), &json!("targets[0]")),
            "{reply}"
        );
    }
}

/// Every text of the agent's recorded decks, sent back as it was read, looks as it did. An item is
/// sent with one more word and then without it, so that it is written.
#[test]
fn every_text_of_the_decks_sent_back_looks_as_it_did() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("frozen/pptx-agent/values/inputs");
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|file| file.unwrap().path())
        .collect();
    files.retain(|file| file.extension().is_some_and(|e| e == "pptx"));
    files.sort();
    let (mut texts, mut wrong) = (0, Vec::new());
    for file in files {
        let bytes = std::fs::read(&file).unwrap();
        let s = session(&bytes);
        let mut cursor = Value::Null;
        loop {
            let reply = read(&s, json!({"cursor": cursor}));
            let items = reply["data"]["items"].as_array().unwrap().clone();
            if items.is_empty() {
                break;
            }
            texts += items.len();
            let slides: Vec<String> = items.iter().map(|i| slide_of(i["target"].as_str().unwrap())).collect();
            let before: Map<String, Value> = slides.iter().map(|slide| (slide.clone(), looks(&s, slide))).collect();
            let mut longer = sent(&reply["data"]);
            for item in longer["items"].as_array_mut().unwrap() {
                match item.get_mut("paragraphs").and_then(Value::as_array_mut) {
                    Some(paragraphs) => paragraphs.push(json!({"text": "One more"})),
                    None => item["text"] = json!(format!("{} more", item["text"].as_str().unwrap())),
                }
            }
            set(&s, longer);
            set(&s, sent(&reply["data"]));
            for (slide, before) in before {
                if looks(&s, &slide) != before {
                    wrong.push((file.file_name().unwrap().to_owned(), slide));
                }
            }
            cursor = reply["next_cursor"].clone();
            if cursor.is_null() {
                break;
            }
        }
    }
    assert!(texts > 100, "{texts}");
    assert!(wrong.is_empty(), "{wrong:?}");
}

fn slide_of(target: &str) -> String {
    format!("s:{}", target.split('.').next().unwrap())
}
