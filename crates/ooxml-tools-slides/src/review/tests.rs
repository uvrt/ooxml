#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

//! `ppt_comments` against pptx-agent 0.1.27 (ph4-t7/ref/ref_comments.py, made-up decks after
//! 0.1's tests/test_comments.py): each case's replies and the parts its steps left; and the
//! legacy comments PowerPoint shows, listed and refused (decision
//! ppt-legacy-comments-listed-2026-12-09).

use super::{comments, list};
use crate::args::Comments;
use crate::call::DeckCall;
use crate::recorder::Recorder;
use crate::slides::tests::parts_as_0_1_left_them;
use ooxml_base::Cancel;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_tools::{Outcome, ToolArgs, ToolError, ToolResult};
use serde_json::{json, Map, Value};
use std::sync::Arc;

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// 0.1's answers: each case's steps, replies and the parts it changed.
const REFERENCE: &str = include_str!("comments-0.1.json");

fn deck(name: &str) -> Package {
    let bytes: &[u8] = match name {
        "plain" => include_bytes!("comments-plain.pptx"),
        "kinds" => include_bytes!("comments-kinds.pptx"),
        "created" => include_bytes!("comments-created.pptx"),
        "reviewed" => include_bytes!("comments-reviewed.pptx"),
        "many" => include_bytes!("comments-many.pptx"),
        "read" => include_bytes!("comments-read.pptx"),
        "legacy" => include_bytes!("comments-legacy.pptx"),
        other => panic!("no deck {other}"),
    };
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

/// One call on `package`: its reply (as 0.1's `to_json` gives the compared fields), and the
/// package as it left it.
fn step(package: &Package, arguments: &Value) -> (Result<Value, ToolError>, Package) {
    let deck = Deck::read(package.clone()).unwrap();
    let recorder = Recorder::new(package.clone());
    let given = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        editor: Some(&recorder),
        ..DeckCall::bare(&deck, "ppt_comments", &given)
    };
    let result: Result<(ToolResult, Vec<String>), ToolError> =
        Comments::accept(arguments.clone(), Some("pptx")).map(|(args, warnings)| {
            let result = if args.action == crate::args::CommentsAction::List {
                match list(&args, &call, &Never) {
                    Ok(done) => ToolResult::done(done),
                    Err(error) => ToolResult::failed(error),
                }
            } else {
                comments(&args, &call)
            };
            (result, warnings)
        });
    let reply = result.and_then(|(result, mut warnings)| match result.outcome {
        Outcome::Done(done) => {
            warnings.extend(result.warnings);
            let refs: Map<String, Value> = done.refs.into_iter().map(|(k, v)| (k, Value::from(v))).collect();
            Ok(
                json!({"summary": done.summary, "data": done.data, "changed": done.changed,
                      "created": done.created, "removed": done.removed, "refs": refs,
                      "warnings": warnings, "total": done.total, "next_cursor": done.next_cursor}),
            )
        }
        Outcome::Failed(error) => Err(error),
    });
    let mut after = package.clone();
    if reply.is_ok() {
        for (name, bytes) in recorder.parts() {
            after = match bytes {
                Some(bytes) => after.with_bytes(&name, Arc::from(bytes)),
                None => after.without(&name).unwrap(),
            };
        }
    }
    (reply, after)
}

/// `value` with each `$name` the refs so far name replaced, as the host replaces them.
fn with_refs(value: &Value, named: &Map<String, Value>) -> Value {
    match value {
        Value::String(text) => text
            .strip_prefix('$')
            .and_then(|name| named.get(name))
            .cloned()
            .unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(|v| with_refs(v, named)).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), with_refs(v, named))).collect()),
        other => other.clone(),
    }
}

#[test]
fn comments_are_listed_added_and_changed_as_0_1_does() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    assert_eq!(cases.len(), 63);
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let start = deck(case["deck"].as_str().unwrap());
        let mut package = start.clone();
        let mut named = Map::new();
        for (index, (given, expected)) in case["steps"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["replies"].as_array().unwrap())
            .enumerate()
        {
            let at = format!("{name} step {index}");
            let (reply, after) = step(&package, &with_refs(&given["arguments"], &named));
            package = after;
            if let Ok(Value::Object(made)) = reply.as_ref().map(|r| r["refs"].clone()) {
                named.extend(made);
            }
            if expected["ok"] == json!(false) {
                let error = reply.err().unwrap_or_else(|| panic!("{at}: not refused"));
                let want = &expected["error"];
                assert_eq!(error.message(), want["message"].as_str().unwrap(), "{at}");
                assert_eq!(error.code().as_str(), want["code"].as_str().unwrap(), "{at}");
                assert_eq!(error.field(), want["field"].as_str(), "{at}");
                let wanted = want["valid_options"].as_array().unwrap();
                if !wanted.is_empty() {
                    let options = error.way_out().map(|w| w.valid_options().to_vec()).unwrap_or_default();
                    assert_eq!(&options, wanted, "{at}");
                }
                continue;
            }
            let reply = reply.unwrap_or_else(|e| panic!("{at}: {}", e.message()));
            for key in [
                "summary",
                "data",
                "changed",
                "created",
                "removed",
                "warnings",
                "next_cursor",
            ] {
                assert_eq!(reply[key], expected[key], "{at}: {key}");
            }
            assert_eq!(
                reply["total"],
                expected.get("total").cloned().unwrap_or(Value::Null),
                "{at}: total"
            );
            let refs = expected.get("refs").cloned().unwrap_or_else(|| json!({}));
            assert_eq!(reply["refs"], refs, "{at}: refs");
        }
        let mut parts = without_unused_authors_as_0_1_kept_them(&start, &package, &case["parts"]);
        if name == "add with creation ids" {
            // its slide has the id AB26DDE2, which names the part as PowerPoint names it
            // (comment-slide-creation-id-2026-12-25); 0.1 named every part 0
            let named = parts
                .to_string()
                .replace("modernComment_100_0.xml", "modernComment_100_AB26DDE2.xml");
            parts = serde_json::from_str(&named).unwrap();
        }
        parts_as_0_1_left_them(name, &start, &package, &parts);
    }
}

/// The parts 0.1 left, but the authors part a deleted comment left naming no comment gone
/// with its relationship and content type (round 61: an uploaded deck keeps no name of its
/// reviewers; 0.1 kept the part).
fn without_unused_authors_as_0_1_kept_them(start: &Package, package: &Package, parts: &Value) -> Value {
    const AUTHORS: &str = "ppt/authors.xml";
    const PRESENTATION_RELS: &str = "ppt/_rels/presentation.xml.rels";
    if package.has_part(AUTHORS) {
        return parts.clone();
    }
    let mut parts = parts.clone();
    let declared = json!(["/ppt/authors.xml", ooxml_slides::comments::CT_AUTHORS]);
    let types = parts["[Content_Types].xml"].clone();
    let without = |list: &Value| -> Vec<Value> {
        list.as_array()
            .into_iter()
            .flatten()
            .filter(|d| **d != declared)
            .cloned()
            .collect()
    };
    let (added, mut removed) = (without(&types["added"]), without(&types["removed"]));
    let mut parts_added = without(&parts["added"]);
    parts_added.retain(|p| p != AUTHORS);
    parts["added"] = Value::from(parts_added);
    if start.has_part(AUTHORS) {
        let mut gone = without(&parts["removed"]);
        gone.push(Value::from(AUTHORS));
        gone.sort_by_key(ToString::to_string);
        parts["removed"] = Value::from(gone);
        removed.push(declared);
    }
    let map = parts.as_object_mut().unwrap();
    map.remove(AUTHORS);
    if added.is_empty() && removed.is_empty() {
        map.remove("[Content_Types].xml");
    } else {
        removed.sort_by_key(ToString::to_string);
        map.insert(
            "[Content_Types].xml".into(),
            json!({"added": added, "removed": removed}),
        );
    }
    // the presentation relates to the authors no more: its relationships as the deck left them
    let held = package.relationships("ppt/presentation.xml").unwrap();
    let mut listed: Vec<Value> = held.iter().map(|r| json!([r.id, r.rel_type, r.target])).collect();
    listed.sort_by_key(ToString::to_string);
    if start.read(PRESENTATION_RELS).ok().flatten() == package.read(PRESENTATION_RELS).ok().flatten() {
        map.remove(PRESENTATION_RELS);
    } else {
        map.insert(PRESENTATION_RELS.into(), Value::from(listed));
    }
    parts
}

#[test]
fn a_legacy_comment_is_listed_and_refused_with_a_thread_beside_it() {
    let start = deck("legacy");
    let (reply, after) = step(&start, &json!({"doc": "d1", "action": "list"}));
    assert_eq!(
        reply.unwrap()["data"],
        json!([{"id": "c:L1.1", "on": "s:256", "author": "Dana Reviewer", "done": false,
                "text": "A legacy comment on the first slide", "created": "2026-06-01T12:30:00Z",
                "legacy": true}])
    );
    let (reply, _) = step(&after, &json!({"doc": "d1", "action": "list", "open_only": true}));
    assert_eq!(reply.unwrap()["total"], json!(1));
    for action in ["reply", "resolve", "reopen", "edit", "delete"] {
        let arguments = json!({"doc": "d1", "action": action, "author": "Sam",
                               "items": [{"comment": "c:l1.1", "text": "x"}]});
        let error = step(&start, &arguments).0.unwrap_err();
        assert_eq!(
            error.message(),
            "c:L1.1 is a legacy comment: PowerPoint shows it but ppt_comments changes modern comments only; add a thread beside it",
            "{action}"
        );
        assert_eq!(error.field(), Some("items[0].comment"));
        let retry = error.way_out().and_then(|w| w.try_call()).unwrap();
        assert_eq!(retry.arguments["items"][0]["target"], json!("s:256"));
    }
    // a thread beside it: listed first, then the legacy one
    let added = json!({"doc": "d1", "action": "add", "author": "Sam", "items": [{"target": "s:256", "text": "New"}]});
    let (reply, after) = step(&start, &added);
    reply.unwrap();
    let (reply, _) = step(&after, &json!({"doc": "d1", "action": "list"}));
    let data = reply.unwrap()["data"].clone();
    assert_eq!(data[0]["text"], json!("New"));
    assert_eq!(data[1]["id"], json!("c:L1.1"));
    let deck = Deck::read(after).unwrap();
    assert_eq!(deck.comment_threads().unwrap(), (2, 2));
}

/// A thread names its slide by the creation id PowerPoint keeps in `p:cSld/p:extLst`, and its
/// part is named by it, as PowerPoint 16.106 writes both
/// (powerpoint/observations/comment-slide-ids.json); one that names 0, as these tools wrote on
/// such a slide before, is still listed, answered and kept in its part.
#[test]
fn a_thread_names_its_slides_creation_id_where_powerpoint_keeps_it() {
    let start = deck("plain");
    let entry = Deck::read(start.clone()).unwrap().slides()[0].clone();
    let xml = |package: &Package, part: &str| String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let ids = r#"<p:extLst><p:ext uri="{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}"><p14:creationId xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" val="3000000001"/></p:ext></p:extLst></p:cSld>"#;
    let slide = xml(&start, &entry.part).replace("</p:cSld>", ids);
    let known = start.with_bytes(&entry.part, Arc::from(slide.into_bytes()));
    let on = |n: u32| {
        json!({"doc": "d1", "action": "add", "author": "Dana Reviewer", "items": [
            {"target": format!("s:{}", entry.id), "text": format!("On the slide {n}")},
            {"target": format!("{}.2", entry.id), "text": format!("On a shape {n}")}]})
    };
    let part = format!("ppt/comments/modernComment_{:X}_B2D05E01.xml", entry.id);
    let (reply, after) = step(&known, &on(1));
    reply.unwrap();
    assert_eq!(xml(&after, &part).matches(r#"cId="3000000001""#).count(), 2);

    // what they wrote before: 0, in the part named by it
    let old = format!("ppt/comments/modernComment_{:X}_0.xml", entry.id);
    let (reply, plain) = step(&start, &on(1));
    reply.unwrap();
    let slide = xml(&plain, &entry.part).replace("</p:cSld>", ids);
    let before = plain.with_bytes(&entry.part, Arc::from(slide.into_bytes()));
    assert_eq!(xml(&before, &old).matches(r#"cId="0""#).count(), 2);
    let (reply, after) = step(&before, &on(2));
    reply.unwrap();
    let held = xml(&after, &old);
    assert_eq!(
        [r#"cId="0""#, r#"cId="3000000001""#].map(|id| held.matches(id).count()),
        [2, 2]
    );
    assert!(!after.has_part(&part));
    let (listed, _) = step(&after, &json!({"doc": "d1", "action": "list"}));
    assert_eq!(listed.unwrap()["total"], json!(4));
    let thread = held.split(r#"<p188:cm id="{"#).nth(1).unwrap()[..8].to_owned();
    let answer = json!({"doc": "d1", "action": "reply", "author": "Lee",
        "items": [{"comment": format!("c:{thread}"), "text": "Seen."}]});
    let (reply, after) = step(&after, &answer);
    reply.unwrap();
    assert!(xml(&after, &old).contains("Seen."));
}
