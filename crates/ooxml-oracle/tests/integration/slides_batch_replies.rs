//! What a deck's batch answers, whole: made-up batches (`../data/batch-replies/batches.json`), each
//! reply as it was (`<batch>.json`), character by character: `every_tool` holds an op of each of 15
//! deck tools, the others one that failed, was refused, was not run or changed nothing.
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
use ooxml_tools::ToolResult;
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
/// `b1`: a small picture, 64 by 32 pixels.
const PNG: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/slides/draft-marker.png");

/// `b2`: a made-up icon, a square one.
const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#333" d="M9 16 5 12l-1 1 5 6L21 8l-1-1z"/></svg>"##;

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
fn session() -> HostSession {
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
    s.add_blob(Arc::from(ICON.as_bytes()), "go.svg", Some("image/svg+xml"))
        .unwrap();
    let row = |name: &str, vans: i64| vec![Cell::Text(name.into()), Cell::Int(vans.to_string())];
    let rows = vec![row("North", 12), row("South", 9), row("East", 15)];
    let depots = Dataset::new(vec!["Depot".into(), "Vans".into()], rows).unwrap();
    s.keep_datasets(vec![DatasetEntry::new("depots", Arc::new(depots), None)])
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

/// `batch` called with `case`'s ops, each `[tool, arguments]` on `d1`.
fn batch(s: &HostSession, case: &Value) -> ToolResult {
    let op = |op: &Value| {
        let mut arguments = op[1].clone();
        arguments["doc"] = json!("d1");
        json!({"tool": op[0], "arguments": arguments})
    };
    let mut arguments = json!({"ops": case["ops"].as_array().unwrap().iter().map(op).collect::<Vec<_>>()});
    if let Some(atomic) = case.get("atomic") {
        arguments["atomic"] = atomic.clone();
    }
    s.call("batch", arguments, &CallAs::default()).unwrap()
}

#[test]
fn a_batchs_whole_reply_is_as_it_was() {
    let write = std::env::var_os("BATCH_REPLIES_WRITE").is_some();
    for (name, case) in read("batches").as_object().unwrap() {
        let reply = batch(&session(), case).to_text(None);
        if write {
            let read: Value = serde_json::from_str(&reply).unwrap();
            std::fs::write(file(name), format!("{read:#}\n")).unwrap();
        }
        let kept = read(name).to_string();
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
