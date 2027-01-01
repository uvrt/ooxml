//! `ppt_tiles`' new shapes in one of the deck's named looks (made-up data; production round 89, request 2,
//! part 3a): over the template's default, its text measured in it, each with the record a changed look finds it by.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_tiles::{host, ok, part, tiles, TWO_MASTERS};
use serde_json::{json, Value};

const CARD: &str = "fill accent2; line #DDE5DF 0.75; corner 6; shadow #000000 alpha=16% blur 10 distance 3 angle 90; \
                    text accent3 20";

#[track_caller]
fn refused(reply: &Value, field: &str, says: &str) {
    assert_eq!(reply["ok"], json!(false), "{reply:#}");
    assert_eq!(reply["error"]["field"], json!(field), "{reply:#}");
    assert!(reply["error"]["message"].as_str().unwrap().contains(says), "{reply:#}");
}

#[test]
fn tiles_have_a_look_and_follow_it() {
    let s = host(TWO_MASTERS, 6);
    let look = |words: &str| {
        let looks = json!([{"name": "card", "look": words}]);
        ok(&s, "ppt_set_theme", json!({"doc": "d1", "looks": looks}))
    };
    look(CARD);
    let grid = json!({"columns": 3, "gap": 12, "box": {"x": 40, "y": 100, "w": 640, "h": 380}});
    let more = |more: Value| {
        let mut all = json!({"grid": grid});
        for (key, value) in more.as_object().unwrap() {
            all[key] = value.clone();
        }
        tiles(&s, "{name}\n{score}", all)
    };
    let count = |what: &str| part(&s, "slides/slide3.xml").matches(what).count();
    let before = part(&s, "");
    let reply = more(json!({"look": "card"}));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert_eq!(reply["created"].as_array().unwrap().len(), 6);
    let record = "gave=\"fill accent2; line #DDE5DF 0.75; corner 6;";
    for what in [record, "prst=\"roundRect\"", "<a:outerShdw"] {
        assert_eq!(count(what), 6, "{what}");
    }
    // (on every level of the list style, on no run)
    assert_eq!(count("<a:defRPr sz=\"2000\""), 54);
    assert_eq!(count("<a:rPr lang=\"en-US\" sz="), 0);
    look("fill accent6; text 14");
    assert_eq!((count("gave=\"fill accent6;"), count("<a:defRPr sz=\"1400\"")), (6, 54));
    for tool in ["undo", "undo"] {
        ok(&s, tool, json!({"doc": "d1"}));
    }
    assert_eq!(part(&s, ""), before);
    // an empty one and none are none
    for none in ["", "none"] {
        let reply = more(json!({"look": none}));
        assert_eq!(reply["ok"], json!(true), "{reply:#}");
        assert_eq!(count("gave="), 0);
        ok(&s, "undo", json!({"doc": "d1"}));
    }
    refused(&more(json!({"look": "crad"})), "look", "no look 'crad' in this deck");
    // measured in it
    look("text 90");
    refused(&more(json!({"look": "card"})), "grid", "no tile's text fits");
}

#[test]
fn tiles_without_a_look_have_the_one_new_shapes_get() {
    let s = host(TWO_MASTERS, 4);
    let given = json!({"doc": "d1", "looks": {"card": CARD}, "default_shape": "card"});
    ok(&s, "ppt_set_theme", given);
    let grid = json!({"columns": 2, "gap": 12, "box": {"x": 40, "y": 100, "w": 640, "h": 380}});
    let count = || part(&s, "slides/slide3.xml").matches("look=\"card\"").count();
    let made = tiles(&s, "{name}", json!({"grid": grid}));
    assert_eq!(made["ok"], json!(true), "{made:#}");
    assert_eq!(count(), 4);
    ok(&s, "undo", json!({"doc": "d1"}));
    let none = tiles(&s, "{name}", json!({"grid": grid, "look": "none"}));
    assert_eq!((&none["ok"], count()), (&json!(true), 0), "{none:#}");
    // like another shape: that one's format, here none
    let like = tiles(&s, "{name}", json!({"grid": grid, "like": none["created"][0]}));
    assert_eq!((&like["ok"], count()), (&json!(true), 0), "{like:#}");
}

#[test]
fn a_look_beside_another_shapes_format_is_refused_with_the_call_that_works() {
    let s = host(TWO_MASTERS, 2);
    let looks = json!([{"name": "card", "look": CARD}]);
    ok(&s, "ppt_set_theme", json!({"doc": "d1", "looks": looks}));
    let grid = json!({"columns": 2, "gap": 12, "box": {"x": 40, "y": 100, "w": 640, "h": 200}});
    let made = tiles(&s, "{name}", json!({"grid": grid}))["created"].clone();
    let reply = tiles(&s, "{name}", json!({"grid": grid, "look": "card", "like": made[0]}));
    refused(&reply, "look", "give one of them");
    let retry = reply["error"]["try_call"]["arguments"].clone();
    assert!(retry.get("like").is_none(), "{retry}");
    ok(&s, "ppt_tiles", retry);
    let filled = json!({"doc": "d1", "from": "d:areas", "text": "{score}", "targets": made, "look": "card"});
    let reply = crate::slides_host::call(&s, "ppt_tiles", filled);
    refused(&reply, "targets", "leave out look");
    ok(&s, "ppt_tiles", reply["error"]["try_call"]["arguments"].clone());
}
