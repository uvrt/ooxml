//! What a deck's batch answers, whole: the replies of made-up batches as v2026.12.28.2 gave
//! them (`../data/batch-replies/<batch>.json`), character by character. `every_tool` holds an
//! op of each of the 15 tools whose short form says less than its whole answer; the others an
//! op that failed, was refused, was not run or changed nothing, and tools without a short form.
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
use ooxml_session::DocKind;
use ooxml_session_slides::SlidesFormat;
use ooxml_tools::assets::Asset;
use ooxml_tools::datasets::Dataset;
use ooxml_tools::sources::Cell;
use serde_json::{json, Value};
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
/// `b1`: a small picture.
const PNG: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/slides/draft-marker.png");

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

/// A host with both decks open, the picture, a dataset `d:depots` of three rows and the first
/// slide of `d2` imported as s:258; the application's own tool `stamp_depot`.
pub fn session() -> HostSession {
    let clock = Arc::new(Moved::default());
    let settings = HostSettings {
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
    let row = |name: &str, vans: i64| vec![Cell::Text(name.into()), Cell::Int(vans.to_string())];
    let rows = vec![row("North", 12), row("South", 9), row("East", 15)];
    let depots = Dataset::new(vec!["Depot".into(), "Vans".into()], rows).unwrap();
    s.keep_datasets(vec![DatasetEntry::new("depots", Arc::new(depots), None)])
        .unwrap();
    let import = json!({"doc": "d1", "action": "import", "source_doc": "d2", "slide": "s:256", "layout": "source"});
    assert_eq!(call(&s, "ppt_manage_slides", import)["created"], json!(["s:258"]));
    s
}

/// An op of `tool` on `d1`.
pub fn op(tool: &str, mut arguments: Value) -> Value {
    arguments["doc"] = json!("d1");
    json!({"tool": tool, "arguments": arguments})
}

fn boxed(x: i64, y: i64, w: i64, h: i64) -> Value {
    json!({"x": x, "y": y, "w": w, "h": h})
}

/// The rows of a table of `count` depots under its header.
fn depots(count: usize) -> Vec<Vec<String>> {
    let header = ["Depot", "Vans", "Trips a day"].map(str::to_owned).to_vec();
    let row = |n: usize| {
        vec![
            format!("Depot {n}"),
            format!("{}", 9 + n % 7),
            format!("{}", 120 + 3 * n),
        ]
    };
    std::iter::once(header).chain((1..=count).map(row)).collect()
}

/// A slide built, edited and followed by others: every tool with a short form, each of its
/// actions that has something to say.
fn every_tool() -> Value {
    let shape = |preset: &str, place: Value, text: &str, name: &str| json!({"preset": preset, "box": place, "text": text, "ref": name});
    let line = "Depot north opens an hour earlier from April, so its first tour leaves before seven";
    json!([
        op(
            "ppt_add_slide",
            json!({"layout": "Two Content", "title": "Three depots", "ref": "page"})
        ),
        op(
            "ppt_add_slide",
            json!({"layout": "Two Content", "title": "What comes next"})
        ),
        op(
            "ppt_add_slide",
            json!({"layout": "Title Only", "title": "Depots by vans", "ref": "vans"})
        ),
        op(
            "ppt_set_text",
            json!({"items": [{"target": "$page/1", "text": "Vans"}, {"target": "$page/2", "text": "Trips"}]})
        ),
        op(
            "ppt_add_shape",
            json!({"slide": "$vans", "items": [
                shape("roundRect", boxed(60, 150, 160, 60), "North", "north"),
                shape("roundRect", boxed(60, 250, 160, 60), "South", "south"),
                {"preset": "rect", "box": boxed(320, 150, 160, 10), "text": line, "fit_height": true},
                {"path": "M 320 300 L 480 300 L 400 380 Z", "fill": "accent2", "ref": "wedge"}]})
        ),
        op(
            "ppt_arrange",
            json!({"targets": ["$north", "$south"], "action": "group", "ref": "pair"})
        ),
        op(
            "ppt_add_connector",
            json!({"slide": "$vans", "items": [
                {"kind": "straight", "from": {"shape": "$pair"}, "to": {"shape": "$wedge"}, "line": {"end": "triangle"}, "ref": "road"},
                {"kind": "elbow", "from": {"x": 500, "y": 200}, "to": {"x": 600, "y": 300}}]})
        ),
        op(
            "ppt_arrange",
            json!({"targets": ["$wedge", "$pair"], "action": "align", "edge": "bottom"})
        ),
        op(
            "ppt_set_shape",
            json!({"items": [{"targets": ["$wedge"], "x": 330, "alt_text": "The depot in the east"},
                {"targets": ["$wedge", "$north"], "fill": "accent2"}]})
        ),
        op(
            "ppt_add_picture",
            json!({"slide": "$vans", "image": "b1", "alt_text": "A van"})
        ),
        op(
            "ppt_add_picture",
            json!({"slide": "$vans", "image": "b1", "box": boxed(640, 420, 240, 40), "ref": "van"})
        ),
        op(
            "ppt_add_table",
            json!({"slide": "s:256", "box": boxed(60, 130, 600, 60), "data": depots(4), "size": 14})
        ),
        op(
            "ppt_add_table",
            json!({"slide": "$vans", "box": boxed(640, 150, 260, 200), "from": "d:depots", "ref": "fleet"})
        ),
        op(
            "ppt_edit_table",
            json!({"target": "$fleet", "action": "set_flags", "flags": {"banded_rows": false}})
        ),
        op("ppt_edit_table", json!({"target": "$fleet", "action": "insert_row"})),
        op(
            "ppt_set_text",
            json!({"items": [{"target": "$fleet/cell4,0", "text": line}, {"target": "$fleet/cell4,1", "text": "7"}]})
        ),
        op("ppt_edit_table", json!({"target": "$fleet", "action": "fit_rows"})),
        op(
            "ppt_format_text",
            json!({"items": [{"targets": ["$north", "$south"], "bold": true}]})
        ),
        op(
            "ppt_comments",
            json!({"action": "add", "author": "Dana Reviewer", "items": [{"target": "s:256", "text": "Counted in May?"}]})
        ),
        op("set_properties", json!({"title": "Depots 2026", "clear": true})),
        op(
            "edit_smartart",
            json!({"target": "258.3", "action": "add_node", "text": "Review"})
        ),
        op(
            "edit_smartart",
            json!({"target": "258.3", "action": "set_text", "node": 0, "text": "Plans"})
        ),
        op("ppt_edit_master", json!({"action": "add_layout", "text": "Depot page"})),
        op(
            "ppt_edit_master",
            json!({"action": "duplicate_layout", "target": "Title Only"})
        ),
        op("ppt_manage_slides", json!({"action": "duplicate", "slide": "$vans"})),
        op(
            "ppt_manage_slides",
            json!({"action": "move", "slide": "$page", "to": 1})
        ),
        op(
            "ppt_manage_slides",
            json!({"action": "delete_empty_placeholders", "slide": "s:260"})
        ),
        op(
            "ppt_arrange",
            json!({"targets": ["$wedge", "$van", "$fleet"], "action": "grid", "gap": 12})
        ),
        op("ppt_arrange", json!({"targets": ["$pair"], "action": "ungroup"})),
        op(
            "ppt_set_shape",
            json!({"items": [{"targets": ["$wedge", "$north"], "fill": "accent2"}]})
        ),
        op(
            "ppt_add_table",
            json!({"slide": "s:257", "box": boxed(60, 130, 600, 360), "data": depots(30), "continue": true})
        ),
    ])
}

/// An op that applied beside each kind that did not, a warning, and tools without a short form
/// before the batch's last change and after it.
fn some_failed() -> Value {
    json!([
        op(
            "ppt_set_text",
            json!({"items": [{"target": "$nowhere", "text": "Lost"}]})
        ),
        op("ppt_add_shape", json!({"slide": "s:256"})),
        json!({"tool": "ppt_draw", "arguments": {"doc": "d1"}}),
        op("stamp_depot", json!({"depot": "North"})),
        op("replace_text", json!({"find": "Detail", "replace": "Details"})),
        op("check", json!({"slides": ["s:256"]})),
        op(
            "ppt_add_shape",
            json!({"slide": "s:256", "items": [{"preset": "rect", "box": boxed(60, 150, 200, 60),
                "text": "North", "paragraphs": [{"runs": [{"text": "North"}]}]}]})
        ),
        op("ppt_set_text", json!({"items": []})),
        op("find_text", json!({"text": "Details"})),
        op("ppt_read_slides", json!({"slides": ["s:999"], "detail": "outline"})),
    ])
}

/// Slides brought from the other deck, a layout deleted, a slide deleted.
fn two_decks() -> Value {
    let import = |more: Value| {
        let mut arguments = json!({"action": "import", "source_doc": "d2", "slide": "s:257"});
        arguments
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        op("ppt_manage_slides", arguments)
    };
    json!([
        import(json!({"ref": "goals"})),
        import(json!({"to": 1, "notes": "Say which goal is new."})),
        op(
            "ppt_edit_master",
            json!({"action": "delete_layout", "target": "Title Only", "reassign_to": "Title and Content"})
        ),
        op(
            "ppt_edit_master",
            json!({"action": "rename_layout", "target": "Blank", "text": "Empty"})
        ),
        op("ppt_manage_slides", json!({"action": "delete", "slide": "s:257"})),
    ])
}

/// Each batch by name.
fn batches() -> Vec<(&'static str, Value)> {
    let title = |text: &str| op("ppt_set_text", json!({"items": [{"target": "256.2", "text": text}]}));
    let read = op("ppt_read_slides", json!({"slides": ["s:999"], "detail": "outline"}));
    let slow = op(
        "ppt_add_picture",
        json!({"slide": "s:256", "asset": "van", "box": boxed(60, 200, 90, 90)}),
    );
    let bold = op(
        "ppt_format_text",
        json!({"items": [{"targets": ["256.2"], "bold": true}]}),
    );
    let named = op(
        "ppt_set_shape",
        json!({"items": [{"targets": ["256.2"], "name": "Title 1"}]}),
    );
    let nowhere = op("ppt_set_text", json!({"items": [{"target": "$x", "text": "Lost"}]}));
    let detail = op("replace_text", json!({"find": "Detail", "replace": "Details"}));
    vec![
        ("every_tool", json!({ "ops": every_tool() })),
        ("two_decks", json!({ "ops": two_decks() })),
        ("some_failed", json!({ "ops": some_failed() })),
        (
            "past_the_deadline",
            json!({"ops": [title("Late"), slow, title("Later"), bold]}),
        ),
        (
            "read_not_answered",
            json!({"atomic": true, "ops": [title("Read"), read]}),
        ),
        ("nothing_changed", json!({"ops": [title("Plan"), named]})),
        ("no_short_form", json!({ "ops": [detail] })),
        (
            "all_refused",
            json!({"ops": [nowhere, op("ppt_add_shape", json!({"slide": "s:999", "items": []}))]}),
        ),
    ]
}

/// The text a batch answers, as the model reads it.
fn text(s: &HostSession, arguments: Value) -> String {
    s.call("batch", arguments, &CallAs::default()).unwrap().to_text(None)
}

fn recorded(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/data/batch-replies/{name}.json"))
}

#[test]
fn a_batchs_whole_reply_is_as_it_was() {
    let write = std::env::var_os("BATCH_REPLIES_WRITE").is_some();
    for (name, arguments) in batches() {
        let reply = text(&session(), arguments);
        if write {
            let read: Value = serde_json::from_str(&reply).unwrap();
            std::fs::create_dir_all(recorded(name).parent().unwrap()).unwrap();
            std::fs::write(
                recorded(name),
                format!("{}\n", serde_json::to_string_pretty(&read).unwrap()),
            )
            .unwrap();
        }
        let kept: Value = serde_json::from_str(&std::fs::read_to_string(recorded(name)).unwrap()).unwrap();
        let kept = kept.to_string();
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
