//! What a deck's batch answers (made-up batches, `../data/batch-replies/`): whole, with
//! `detail: "full"`, as v2026.12.28.2 answered (`batches.json`, each reply in `<batch>.json`,
//! character by character: `every_tool` holds an op of each of the 15 tools with a short form,
//! `charts` one of each action of `edit_chart`, `checked` checks before and after its last change, the
//! others one that failed, was refused, was not run or changed nothing, and tools without one);
//! and short, by default (decision short-batch-replies-2026-12-29): every short reply held to the whole
//! one of the same batch, and what each tool and the checks tell in it (`short.json`).
//!
//! A tool's whole answer that changes on purpose is recorded again with
//! `BATCH_REPLIES_WRITE=1 cargo test -p ooxml-oracle --test integration slides_batch_replies`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, opened};
use ooxml_base::context::Timestamp;
use ooxml_base::Clock;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{CallAs, HostSession, HostSettings};
use ooxml_session::assets::{AssetCatalogue, CatalogueError};
use ooxml_session::datasets::DatasetEntry;
use ooxml_session::{DocId, DocKind};
use ooxml_session_slides::SlidesFormat;
use ooxml_tools::assets::Asset;
use ooxml_tools::datasets::Dataset;
use ooxml_tools::sources::Cell;
use ooxml_tools::{Limits, ToolResult, MAX_RESULT_CHARS};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// `d1`: s:256 "Plan" (Title Only), s:257 "Detail" (Title and Content), and PowerPoint's layouts.
const DECK: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/3676f2c8a42d12d8adf456ec9173a9b58e941c5b94831a9916fae35d2bf58edd.pptx"
);
/// `d2`: two slides, a list of three steps (256.3) and one of two levels.
const DIAGRAMS: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/e1258408478858ac17395b476a206a3b81bc83a2f77531076c4e5cd3a9009fe5.pptx"
);
/// `b1`: a small picture, 64 by 32 pixels.
const PNG: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/slides/draft-marker.png");

/// `b2`: a made-up icon, a square one.
const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#333" d="M9 16 5 12l-1 1 5 6L21 8l-1-1z"/></svg>"##;

/// The fields only a short reply has: a size or a count the whole answer tells in its summary, or
/// not at all, what a layout's slides share, and what an edit of a chart did beside.
const OWN: [&str; 15] = [
    "row_h",
    "frame_h",
    "rows_left_out",
    "boxes_left_out",
    "note",
    "cell",
    "columns",
    "rows",
    "name",
    "layouts",
    "matched",
    "values",
    "second_axis",
    "data_labels",
    "gone",
];

/// A clock that stands still until something moves it.
#[derive(Default)]
struct Moved(AtomicU64);
impl Clock for Moved {
    fn now(&self) -> Timestamp {
        Timestamp::default()
    }
    fn monotonic(&self) -> Duration {
        Duration::from_secs(self.0.load(Ordering::SeqCst))
    }
}

/// A catalogue whose one picture takes two minutes to fetch.
struct Slow(Arc<Moved>);
impl std::fmt::Debug for Slow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Slow")
    }
}
impl AssetCatalogue for Slow {
    fn search(&self, _: &str, _: usize) -> Vec<Asset> {
        Vec::new()
    }
    fn get(&self, _: &str) -> Result<(Vec<u8>, String), CatalogueError> {
        self.0 .0.fetch_add(120, Ordering::SeqCst);
        Ok((PNG.to_vec(), "image/png".into()))
    }
}

/// A host with both decks open, the picture, the datasets `d:depots` and `d:trips` (one value blank) of
/// three rows and the first slide of `d2` imported as s:258; the application's own tool `stamp_depot`.
fn session() -> HostSession {
    session_of(MAX_RESULT_CHARS)
}

/// [`session`], whose replies are sent in at most `chars` characters.
fn session_of(chars: usize) -> HostSession {
    let clock = Arc::new(Moved::default());
    let settings = HostSettings {
        limits: Limits {
            result_chars: chars,
            ..Limits::DEFAULT
        },
        assets: Some(Arc::new(Slow(Arc::clone(&clock)))),
        own_tools: vec!["stamp_depot".into()],
        batch_timeout: Duration::from_secs(60),
        ..HostSettings::default()
    };
    let format = SlidesFormat {
        assets: true,
        ..SlidesFormat::new(repo_office_tables())
    };
    let s = opened(DECK, format, settings, clock);
    s.open(Arc::from(DIAGRAMS), DocKind::Pptx, "steps.pptx").unwrap();
    s.add_blob(Arc::from(PNG), "van.png", None).unwrap();
    s.add_blob(Arc::from(ICON.as_bytes()), "go.svg", Some("image/svg+xml"))
        .unwrap();
    let row = |name: &str, vans: i64| vec![Cell::Text(name.into()), Cell::Int(vans.to_string())];
    let rows = vec![row("North", 12), row("South", 9), row("East", 15)];
    let depots = Dataset::new(vec!["Depot".into(), "Vans".into()], rows).unwrap();
    let year = |name: &str, before: Cell, now: i64| vec![Cell::Text(name.into()), before, Cell::Int(now.to_string())];
    let number = |n: i64| Cell::Int(n.to_string());
    let rows = vec![
        year("North", number(120), 140),
        year("South", Cell::Blank, 121),
        year("East", number(150), 166),
    ];
    let trips = Dataset::new(vec!["Depot".into(), "2025".into(), "2026".into()], rows).unwrap();
    s.keep_datasets(vec![
        DatasetEntry::new("depots", Arc::new(depots), None),
        DatasetEntry::new("trips", Arc::new(trips), None),
    ])
    .unwrap();
    let import = json!({"doc": "d1", "action": "import", "source_doc": "d2", "slide": "s:256", "layout": "source"});
    assert_eq!(call(&s, "ppt_manage_slides", import)["created"], json!(["s:258"]));
    s
}

fn file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/data/batch-replies/{name}.json"))
}

fn read(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(file(name)).unwrap()).unwrap()
}

/// A reply, `deep` in the file it is kept in: a field a line, and in its `data` an op a line.
fn lines(value: &Value, name: &str, deep: usize) -> String {
    let indent = " ".repeat(deep);
    let within: Vec<String> = match value {
        Value::Object(fields) if name == "data" => {
            let line = |(name, value): (&String, &Value)| format!("{}: {}", json!(name), lines(value, name, deep + 1));
            fields.iter().map(line).collect()
        }
        Value::Array(ops) if name == "ops" => ops.iter().map(Value::to_string).collect(),
        _ => return value.to_string(),
    };
    let (open, close) = if value.is_array() { ('[', ']') } else { ('{', '}') };
    format!(
        "{open}\n{indent} {}\n{indent}{close}",
        within.join(&format!(",\n{indent} "))
    )
}

/// `batch` called with `case`'s ops, each `[tool, arguments]` on `d1`, whole or short.
fn batch(s: &HostSession, case: &Value, full: bool) -> ToolResult {
    let op = |op: &Value| {
        let mut arguments = op[1].clone();
        arguments["doc"] = json!("d1");
        json!({"tool": op[0], "arguments": arguments})
    };
    let mut arguments = json!({"ops": case["ops"].as_array().unwrap().iter().map(op).collect::<Vec<_>>()});
    if let Some(atomic) = case.get("atomic") {
        arguments["atomic"] = atomic.clone();
    }
    if full {
        arguments["detail"] = json!("full");
    }
    s.call("batch", arguments, &CallAs::default()).unwrap()
}

/// `case`'s short reply and its whole one, each in a session of its own, the short one held to
/// the whole; both left the deck the same.
fn both(name: &str, case: &Value) -> (Value, Value) {
    let (one, other) = (session(), session());
    let (short, whole) = (batch(&one, case, false), batch(&other, case, true));
    let saved = |s: &HostSession| s.save(&DocId::parse("d1").unwrap()).unwrap().data;
    assert!(saved(&one) == saved(&other), "{name}: the decks differ");
    let (short, whole) = (Value::Object(short.to_json()), Value::Object(whole.to_json()));
    held(name, &short, &whole);
    (short, whole)
}

fn list<'v>(value: &'v Value, key: &str) -> &'v [Value] {
    value.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Whether `short` says nothing `whole` does not: each of its fields there with the same value, or
/// with one it is part of; at the `top`, or one of its own, and of `items` some, each by its place.
fn part(short: &Value, whole: &Value, top: bool) -> bool {
    match (short, whole) {
        (Value::Object(short), Value::Object(whole)) => short.iter().all(|(key, value)| match whole.get(key) {
            Some(said) if top && key == "items" => value.as_array().unwrap().iter().all(|entry| {
                let mut entry = entry.clone();
                let place = entry.as_object_mut().unwrap().shift_remove("item").unwrap();
                let whole = said.get(usize::try_from(place.as_u64().unwrap()).unwrap());
                whole.is_some_and(|whole| part(&entry, whole, false))
            }),
            Some(said) => part(value, said, false),
            None => top && OWN.contains(&key.as_str()),
        }),
        (Value::Array(short), Value::Array(whole)) => {
            short.len() == whole.len() && short.iter().zip(whole).all(|(a, b)| part(a, b, false))
        }
        _ => short == whole,
    }
}

/// The batch `name`'s reply `short` leaves out of `whole` only what it may.
fn held(name: &str, short: &Value, whole: &Value) {
    if short.get("data").is_none_or(|data| *data == whole["data"]) {
        assert_eq!(short, whole, "{name}: no op has a short form");
        return;
    }
    let said = |value: &Value| match value {
        Value::Array(items) if items.is_empty() => Value::Null,
        Value::Object(fields) if fields.is_empty() => Value::Null,
        value => value.clone(),
    };
    for key in ["ok", "doc", "version", "renamed", "warnings", "refs", "datasets"] {
        assert_eq!(said(&short[key]), said(&whole[key]), "{name}: {key}");
    }
    let (told, all) = (&short["data"], &whole["data"]);
    checks_held(name, &short["checks"], &whole["checks"], list(told, "ops"));
    for key in ["applied", "failed", "not_run"] {
        assert_eq!(told.get(key), all.get(key), "{name}: {key}");
    }
    // each new id once: by its ref, in `created`, or by the page it is on
    let refs = whole
        .get("refs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    // (a ref can name a group's member, which is not in `created`)
    let named = refs.values().filter(|id| list(whole, "created").contains(id));
    let mut ids: Vec<&Value> = list(short, "created").iter().chain(named).collect();
    for page in list(told, "ops").iter().flat_map(|op| list(&op["data"], "pages")) {
        // (a ref names the first page's)
        ids.extend((!refs.values().any(|id| *id == page["table"])).then_some(&page["table"]));
        ids.extend(list(whole, "created").iter().filter(|id| **id == page["slide"]));
    }
    let mut made: Vec<&Value> = list(whole, "created").iter().collect();
    made.sort_by_key(|id| id.to_string());
    ids.sort_by_key(|id| id.to_string());
    assert_eq!(ids, made, "{name}: the new ids");
    // and each member of a group of a picture's: by its ref, or beside the picture's place
    let members = |data: &Value| -> Vec<Value> {
        let pictures = list(data, "ops").iter().flat_map(|op| list(&op["data"], "items"));
        let ids = pictures.flat_map(|picture| [picture["tile"].clone(), picture["icon"].clone()]);
        ids.filter(|id| !id.is_null()).collect()
    };
    let shown = members(told);
    for id in members(all) {
        assert!(
            refs.values().any(|named| *named == id) != shown.contains(&id),
            "{name}: {id} once"
        );
    }
    for key in ["changed", "removed"] {
        assert!(
            list(short, key).iter().all(|id| list(whole, key).contains(id)),
            "{name}: {key}"
        );
    }
    let mut entries: BTreeMap<u64, &Value> = list(told, "ops")
        .iter()
        .map(|e| (e["op"].as_u64().unwrap(), e))
        .collect();
    for outcome in list(all, "ops") {
        let failed = outcome.get("error").is_some();
        let same = list(told, "unchanged").contains(&outcome["op"]);
        assert!(!(failed && same), "{name}: {outcome}");
        match entries.remove(&outcome["op"].as_u64().unwrap()) {
            None => assert!(!failed, "{name}: left out {outcome}"),
            Some(entry) if failed || entry.get("tool").is_some() => assert_eq!(entry, outcome, "{name}"),
            Some(entry) => {
                let empty = json!({});
                let (news, answer) = (
                    entry.get("data").unwrap_or(&empty),
                    outcome.get("data").unwrap_or(&empty),
                );
                assert!(part(news, answer, true), "{name}: {entry} of {outcome}");
                assert!(entry
                    .get("unchanged")
                    .is_none_or(|kept| Some(kept) == outcome.get("unchanged")));
                assert!(
                    entry.as_object().unwrap().len() > 1,
                    "{name}: an entry with nothing in it: {entry}"
                );
            }
        }
    }
    assert!(entries.is_empty(), "{name}: {entries:?}");
}

/// The checks `short` tell each fact of `whole` once, here or in the ops of `ops` they name; they count the
/// slides, say so where nothing was found, and have no field with nothing in it.
fn checks_held(name: &str, short: &Value, whole: &Value, ops: &[Value]) {
    if whole.get("slides").is_none() {
        for (doc, whole) in whole.as_object().unwrap() {
            checks_held(name, &short[doc], whole, ops);
        }
        return;
    }
    let by = list(short, "told_by_ops");
    let by = Value::from_iter(ops.iter().filter(|entry| by.contains(&entry["op"])).cloned()).to_string();
    let said = short.to_string();
    let entries = |(_, value): (&String, &Value)| match value {
        Value::Object(fields) => fields.values().filter_map(Value::as_array).flatten().cloned().collect(),
        value => value.as_array().cloned().unwrap_or_default(),
    };
    let found = whole.as_object().unwrap().iter();
    let found: Vec<Value> = found
        .filter(|(field, _)| !["slides", "affects"].contains(&field.as_str()))
        .flat_map(entries)
        .collect();
    for fact in &found {
        let (here, there) = (said.contains(&fact.to_string()), by.contains(&fact.to_string()));
        assert!(here != there, "{name}: {fact} once in {short}");
    }
    let slides = list(whole, "slides").len();
    if slides == 0 && found.is_empty() {
        assert!(short.is_null(), "{name}: {short}");
        return;
    }
    assert_eq!(short["slides"], json!(slides), "{name}: {short}");
    assert_eq!(short.get("found").is_some(), found.is_empty(), "{name}: {short}");
    let empty = |value: &Value| *value == json!([]) || *value == json!({});
    assert!(!short.as_object().unwrap().values().any(empty), "{name}: {short}");
}

#[test]
fn a_batchs_whole_reply_is_as_it_was() {
    let write = std::env::var_os("BATCH_REPLIES_WRITE").is_some();
    for (name, case) in read("batches").as_object().unwrap() {
        let reply = batch(&session(), case, true).to_text(None);
        let kept = || {
            if file(name).exists() {
                read(name).to_string()
            } else {
                String::new()
            }
        };
        if write && kept() != reply {
            let reply = lines(&serde_json::from_str(&reply).unwrap(), "data", 0);
            std::fs::write(file(name), reply + "\n").unwrap();
        }
        let kept = kept();
        let same = reply.chars().zip(kept.chars()).take_while(|(a, b)| a == b).count();
        let near = |text: &str| -> String { text.chars().skip(same.saturating_sub(60)).take(160).collect() };
        assert!(
            reply == kept,
            "{name}, from character {same}:\n{}\nwas\n{}",
            near(&reply),
            near(&kept)
        );
    }
}

#[test]
fn a_short_reply_leaves_out_only_what_it_may() {
    for (name, case) in read("batches").as_object().unwrap() {
        both(name, case);
    }
}

/// `short.json`: what each batch says (its own ops, or those of a batch of `batches.json`): its data, the
/// ids it created, changed and removed, and its checks where the case has any.
#[test]
fn a_short_reply_tells_what_its_calls_do_not_say() {
    let batches = read("batches");
    for (name, case) in read("short").as_object().unwrap() {
        let (short, _) = both(name, batches.get(name).unwrap_or(case));
        if let Some(checks) = case.get("checks") {
            assert_eq!(short["checks"], *checks, "{name}");
        }
        let (mut says, mut wanted) = (short["data"].clone(), case["says"].clone());
        for key in ["created", "changed", "removed"] {
            if let Some(ids) = short.get(key) {
                says[key] = ids.clone();
            }
        }
        // (an op told whole is held to the whole reply: that it is there is enough)
        for entry in [&mut says, &mut wanted]
            .map(|of| of["ops"].as_array_mut().unwrap())
            .into_iter()
            .flatten()
        {
            if entry.get("tool").is_some() {
                *entry = json!({"op": entry["op"], "tool": entry["tool"]});
            }
        }
        assert_eq!(says, wanted, "{name}: {short}");
    }
}

/// What the model reads of a reply too long to be sent has no data: the faults that a `check` in it
/// tells are in its own checks then.
#[test]
fn a_fault_is_told_where_the_data_is_cut() {
    let text = "Depot north opens an hour earlier from April, so its first tour leaves before seven";
    let shape =
        |n: i32| json!({"preset": "rect", "box": {"x": 60 + 130 * n, "y": 150, "w": 120, "h": 30}, "text": text});
    let items: Vec<Value> = (0..6).map(shape).collect();
    let case =
        json!({"ops": [["ppt_add_shape", {"slide": "s:256", "items": items}], ["check", {"slides": ["s:256"]}]]});
    let sent = |chars: usize| -> Value {
        let reply = batch(&session_of(chars), &case, false);
        serde_json::from_str(&reply.to_text(Some(chars))).unwrap()
    };
    let whole = sent(MAX_RESULT_CHARS);
    assert_eq!(whole["checks"], json!({"slides": 1, "told_by_ops": [1]}));
    let cut = sent(1_800);
    assert!(cut["data"].is_null() && cut["truncated"].is_string(), "{cut}");
    assert_eq!(
        cut["checks"]["overflows"], whole["data"]["ops"][0]["data"]["overflows"],
        "{cut}"
    );
}

/// Of 45 stretched pictures of one op 40 are told, as in the whole reply.
#[test]
fn of_many_pictures_in_one_op_forty_are_told() {
    let square = |n: i32| json!({"image": "b1", "box": {"x": 10 * n, "y": 20, "w": 8, "h": 8}});
    let items: Vec<Value> = (0..45).map(square).collect();
    let (short, _) = both(
        "45 pictures",
        &json!({"ops": [["ppt_add_picture", {"slide": "s:256", "items": items}]]}),
    );
    let told = &short["data"]["ops"][0]["data"];
    assert_eq!((list(told, "items").len(), &told["items_left_out"]), (40, &json!(5)));
}

/// Sixteen slides with a table and a chart each: the batches whose replies said the table or the chart again
/// for every op. What the model does not read is still the application's.
#[test]
fn sixteen_tables_and_charts_are_answered_in_few_characters() {
    let s = session();
    let ran = |tool: &str, of: &dyn Fn(usize) -> Value, most: usize| {
        let ops: Vec<Value> = (0..16).map(|n| json!([tool, of(n)])).collect();
        let reply = batch(&s, &json!({ "ops": ops }), false);
        let size = reply.to_text(None).chars().count();
        assert!(
            !reply.is_error() && size <= most,
            "{tool}: {size} characters: {}",
            reply.to_text(None)
        );
        reply
    };
    let slide = |n| json!({"layout": "Title Only", "title": format!("Depot {n}"), "ref": format!("page{n}")});
    ran("ppt_add_slide", &slide, 1_000);
    let row = |name: &str, n: usize| json!([name, n.to_string(), (12 * n).to_string()]);
    let table = |n| {
        let data = json!([
            ["Depot", "Vans", "Trips a day"],
            row("North", 12 + n),
            row("South", 9 + n),
            row("East", n),
            row("All", 21 + 3 * n)
        ]);
        json!({"slide": format!("$page{n}"), "box": {"x": 60, "y": 130, "w": 600, "h": 300}, "data": data})
    };
    let made = ran("ppt_add_table", &table, 1_100).app.whole.unwrap().created;
    assert_eq!(made.len(), 16);
    let flags = |n: usize| json!({"target": made[n], "action": "set_flags", "flags": {"banded_rows": false}});
    let whole = ran("ppt_edit_table", &flags, 200).app.whole.unwrap();
    assert_eq!(whole.changed, made);
    assert_eq!(whole.checks["slides"].as_array().unwrap().len(), 16);
    assert!(
        whole.summary.contains(&format!("set_flags on table {}", made[4])),
        "{}",
        whole.summary
    );
    assert_eq!(s.log().last().unwrap().summary, whole.summary);
    let cell = |n: usize| json!({"items": [{"target": format!("{}/cell1,1", made[n]), "text": n.to_string()}]});
    ran("ppt_set_text", &cell, 200);
    let chart = |n| {
        let data = json!([{"name": "Trips", "values": [12 + n, 14, 13]}]);
        json!({"target": format!("$page{n}"), "action": "add", "chart_type": "column", "data": data,
            "box": {"x": 60, "y": 300, "w": 600, "h": 200}, "categories": ["May", "June", "July"]})
    };
    let made = ran("edit_chart", &chart, 400).app.whole.unwrap().created;
    let title = |n: usize| json!({"target": made[n], "action": "set_title", "text": format!("Trips {n}")});
    ran("edit_chart", &title, 200);
}
