//! A lying dot chart someone changed in PowerPoint: taken apart it reads as the bars and scatter it
//! is and takes no edit of its parts; with a series less it can still be one.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{newest, Deck, DECK};
use crate::slides_host::{call, session};
use ooxml_session::DocId;
use serde_json::{json, Value};
use std::sync::Arc;

/// The deck with its chart part changed, as a person's edit in PowerPoint leaves it.
fn by_hand(deck: &Deck, change: impl Fn(String) -> String) -> Vec<u8> {
    let package = deck.saved();
    let name = newest(&package);
    let xml = String::from_utf8(package.read(&name).unwrap().unwrap().to_vec()).unwrap();
    let changed = change(xml.clone());
    assert_ne!(changed, xml);
    package
        .with_bytes(&name, Arc::from(changed.into_bytes()))
        .save()
        .unwrap()
}

/// A chart taken apart reads as the bars and scatter it is, keeps its parts, and says why it
/// takes no edit but its title's.
fn taken_apart(change: impl Fn(String) -> String, why: &str) {
    let deck = Deck::of(DECK);
    let id = deck.chart(json!({"connector": "range"}));
    let s = session(&by_hand(&deck, change));
    // (these answers may name the parts: they are what the chart is made of now)
    let edit = |action: &str, more: Value| {
        let mut arguments = json!({"doc": "d1", "target": id, "action": action});
        for (key, value) in more.as_object().unwrap() {
            arguments[key] = value.clone();
        }
        call(&s, "edit_chart", arguments)
    };
    let read = edit("read", json!({}))["data"].clone();
    assert_eq!(
        (&read["type"], &read["types"]),
        (&json!("bar"), &json!(["bar", "scatter"])),
        "{read:#}"
    );
    assert_eq!(read.get("orientation"), None);
    let before = s.save(&DocId::parse("d1").unwrap()).unwrap().data;
    let reply = edit("set_value", json!({"series": "2025", "category": 0, "value": 3}));
    assert_eq!(reply["ok"], json!(false), "{reply:#}");
    let said = reply["error"]["message"].as_str().unwrap();
    assert!(said.contains(why) && said.contains("orientation horizontal"), "{said}");
    let scale = json!({"steps": [{"min": 1, "fill": "C62828"}], "targets": [id]});
    let coloured = call(&s, "style_by_value", json!({"doc": "d1", "scale": scale})).to_string();
    assert!(coloured.contains(why), "{coloured}");
    assert_eq!(
        s.save(&DocId::parse("d1").unwrap()).unwrap().data,
        before,
        "nothing is lost"
    );
    assert_eq!(edit("set_title", json!({"text": "Mine"}))["ok"], json!(true));
}

#[test]
fn a_helper_renamed_by_hand() {
    taken_apart(|xml| xml.replace("Dot position", "Helper"), "has another name");
}

#[test]
fn a_hidden_axis_shown_by_hand() {
    let (hidden, shown) = ("<c:tickLblPos val=\"none\"/>", "<c:tickLblPos val=\"nextTo\"/>");
    taken_apart(|xml| xml.replacen(hidden, shown, 1), "hidden is shown");
}

/// The last series of dots deleted.
fn without_last(xml: String) -> String {
    let (from, to) = (xml.rfind("<c:ser>").unwrap(), xml.rfind("</c:ser>").unwrap() + 8);
    format!("{}{}", &xml[..from], &xml[to..])
}

#[test]
fn a_series_of_dots_deleted_by_hand() {
    taken_apart(without_last, "from the lowest to the highest dot");
    // lines from the axis lose nothing with a series: what is left is a dot chart
    let deck = Deck::of(DECK);
    let id = deck.chart(json!({"connector": "axis"}));
    let left = Deck::of(&by_hand(&deck, without_last));
    assert_eq!(
        left.read(&id)["series"],
        json!([{"name": "2025", "values": [12.5, 9, 4]}])
    );
    left.edited(&id, "set_value", json!({"series": 0, "category": 0, "value": 3}));
}
