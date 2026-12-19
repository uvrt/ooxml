//! The save contract (docs/architecture/README.md, section 4, "Packages"), over every Word
//! fixture of the oracle: a save keeps each part no edit changed byte for byte -- its stored
//! bytes and its entry's metadata as they were read -- and in the order read, and two saves
//! with no edit between them are byte-identical. A co-authoring host relies on it ("Open in
//! Word": only the changed parts differ from the file the application has).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{Never, NoFonts, NoParts, Unlimited};
use ooxml_base::context::Timestamp;
use ooxml_base::{Clock, Context, Limits};
use ooxml_session::{CallContext, DocKind, Session, SessionConfig};
use ooxml_zip::{Archive, Limits as ZipLimits};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/ooxml-oracle/fixtures");

struct Still;
impl Clock for Still {
    fn now(&self) -> Timestamp {
        Timestamp {
            seconds: 1_795_000_000,
            nanos: 0,
        }
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}

fn session() -> Session {
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Still),
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: ooxml_base::Locale::default(),
    };
    Session::new(SessionConfig::default(), context, ooxml_session_word::formats(None))
}

/// Every `.docx` under `dir`, in name order.
fn fixtures(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            fixtures(&path, out);
        } else if path.extension().is_some_and(|e| e == "docx") {
            out.push(path);
        }
    }
}

/// Each part's name, its entry's metadata and stored bytes, in the archive's order.
fn entries(bytes: &[u8]) -> Vec<(String, String, Vec<u8>)> {
    let archive = Archive::read(Arc::from(bytes), &ZipLimits::default()).unwrap();
    archive
        .entries()
        .iter()
        .map(|e| {
            let meta = e.meta();
            (
                meta.name.clone(),
                format!("{meta:?}"),
                archive.stored_data(e).unwrap().to_vec(),
            )
        })
        .collect()
}

#[test]
fn a_save_keeps_every_part_no_edit_changed_byte_for_byte_and_in_order() {
    let mut paths = Vec::new();
    fixtures(Path::new(FIXTURES), &mut paths);
    assert!(paths.len() >= 30, "{paths:?}");
    for path in paths {
        let name = path.display().to_string();
        let input = std::fs::read(&path).unwrap();
        let s = session();
        let d = s.open(Arc::from(input.as_slice()), DocKind::Docx, "a.docx").unwrap();
        // two saves with no edit between them
        let unchanged = s.save(&d).unwrap();
        assert_eq!(s.save(&d).unwrap(), unchanged, "{name}: two saves differ");
        // one edit, then a save
        let opened = s.snapshot(&d).unwrap();
        let reply = s.call(
            "word_insert_markdown",
            json!({"doc": "d1", "at": "end", "markdown": "One more paragraph."}),
            &CallContext::default(),
        );
        let reply = Value::Object(reply.to_json());
        assert_eq!(reply["ok"], json!(true), "{name}: {reply}");
        let changed = s.snapshot(&d).unwrap().parts_changed_since(&opened).unwrap();
        assert!(changed.iter().any(|p| p == "word/document.xml"), "{name}: {changed:?}");
        let edited = s.save(&d).unwrap();
        let before = entries(&input);
        let after = entries(&edited);
        // every part read is still there, in the order read (an added part may follow)
        let kept: Vec<&str> = after
            .iter()
            .map(|(n, ..)| n.as_str())
            .filter(|n| before.iter().any(|(b, ..)| b == n))
            .collect();
        let read: Vec<&str> = before.iter().map(|(n, ..)| n.as_str()).collect();
        assert_eq!(kept, read, "{name}: the parts' order");
        for (part, meta, stored) in &before {
            if changed.iter().any(|c| c == part) {
                continue;
            }
            let (_, meta_now, stored_now) = after.iter().find(|(n, ..)| n == part).unwrap();
            assert_eq!(meta_now, meta, "{name}: {part}'s entry");
            assert!(
                stored_now == stored,
                "{name}: {part}'s bytes changed, and no edit changed it"
            );
        }
    }
}
