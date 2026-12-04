//! Many writers on one deck at once equal their serial order (phase 4, S2): each writer calls
//! deck tools, seeded, and its own undo and redo (a writer's undo takes its latest step out
//! from under the others'); every call that commits is kept by the store's commit number
//! (`app.commit`: an undo's state number may repeat an older one, or a take-out renumber the
//! later ones), and made again by replaying the committed calls one at a time in that order,
//! each answering the same version, and each version the history still numbers so has its
//! id ledger -- the slides' `sldId`s and each slide's shape ids (`cNvPr/@id`), and the ids the
//! session has seen since the deck was opened (its `DeckDoc`'s ledger) -- must equal the
//! serial replay's at the same version. The ported tools' calls commit (since T3a: ppt_add_shape
//! with the smallest arguments it takes); the rest are refused, committing nothing, and the
//! same harness compares each tool's commits as it is ported.

use crate::common::{minimal, session, DECK};
use ooxml_opc::Package;
use ooxml_session::{AnyVersion, CallContext, Caller, DocId, DocKind, Session};
use ooxml_session_slides::{exports, DeckDoc};
use ooxml_slides::{Deck, Seen};
use ooxml_xml::view::{attr, local};
use ooxml_xml::Element;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A seeded generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % n as u64) as usize
    }
}

/// What a writer did that committed a version: a tool call, by name with its arguments.
#[derive(Debug, Clone)]
struct Op(String, Value);

/// A deck's id ledger at one version: each slide's `sldId` in order with the shape ids of its
/// part, and the ids seen since the deck was opened.
fn ledger(version: &AnyVersion) -> (BTreeMap<u32, Vec<String>>, Seen) {
    let seen = version
        .snapshot::<DeckDoc>()
        .expect("a deck's version")
        .doc()
        .seen()
        .added()
        .clone();
    (file_ids(version.package()), seen)
}

/// Each slide's `sldId` in order, with the shape ids of its part.
fn file_ids(package: &Package) -> BTreeMap<u32, Vec<String>> {
    let deck = Deck::read(package.clone()).unwrap();
    deck.slides()
        .iter()
        .map(|slide| {
            let tree = package.tree(&slide.part).unwrap().unwrap();
            let mut ids = Vec::new();
            shape_ids(tree.root(), &mut ids);
            (slide.id, ids)
        })
        .collect()
}

fn shape_ids(element: &Element, out: &mut Vec<String>) {
    if local(element) == "cNvPr" {
        out.extend(attr(element, "id").map(str::to_owned));
    }
    for child in ooxml_xml::view::elements(element) {
        shape_ids(child, out);
    }
}

/// The calls a writer draws from: every deck tool with the smallest arguments it takes.
fn calls(doc: &DocId) -> Vec<(String, Value)> {
    let mut calls: Vec<(String, Value)> = exports(false)
        .iter()
        .filter_map(|export| {
            let name = export["name"].as_str()?;
            (!matches!(name, "undo" | "read_batch")).then(|| (name.to_owned(), minimal(export, &doc.to_string())))
        })
        .collect();
    // the writer's own undo and redo
    calls.push(("undo".into(), serde_json::json!({"doc": doc.to_string()})));
    calls.push(("undo".into(), serde_json::json!({"doc": doc.to_string(), "redo": true})));
    calls
}

fn context(writer: &str) -> CallContext {
    CallContext {
        caller: Caller::named(writer),
        ..CallContext::default()
    }
}

/// One op of `writer`: the store's commit number and the version it committed, if it
/// committed one.
fn run(session: &Session, writer: &str, op: &Op) -> Option<(u64, u64)> {
    let Op(name, arguments) = op;
    let result = session.call(name, arguments.clone(), &context(writer));
    let commit = result.app.commit;
    let reply = Value::Object(result.to_json());
    // a call that changed something says what (a read, a refusal or a call that changed
    // nothing commits no version: one that did would put the serial replay's numbers out of
    // step with the commit order, which the replay checks); its version is the one it made,
    // where a read's is the head's, which another writer may have moved meanwhile
    let changed = ["created", "changed", "removed"]
        .iter()
        .any(|key| reply[*key].as_array().is_some_and(|said| !said.is_empty()));
    if reply["ok"] != Value::Bool(true) || !changed {
        return None;
    }
    Some((commit?, reply["version"].as_u64()?))
}

/// `writers` writers of `per_writer` ops each on one deck at once; each committed version's
/// ledger against the serial replay's. Returns how many ops committed.
fn writers_run(seed: u64, writers: usize, per_writer: usize) -> usize {
    let shared = session();
    let doc = shared.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let calls = calls(&doc);
    let mut records: Vec<((u64, u64), String, Op)> = Vec::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..writers)
            .map(|w| {
                let (shared, calls) = (&shared, &calls);
                scope.spawn(move || {
                    let mut rng = Rng(seed ^ (w as u64 + 1).wrapping_mul(0x9E37_79B9));
                    let name = format!("writer {w}");
                    let mut out = Vec::new();
                    for _ in 0..per_writer {
                        let (tool, arguments) = &calls[rng.below(calls.len())];
                        let op = Op(tool.clone(), arguments.clone());
                        if let Some(made) = run(shared, &name, &op) {
                            out.push((made, name.clone(), op));
                        }
                    }
                    out
                })
            })
            .collect();
        for handle in handles {
            records.extend(handle.join().unwrap());
        }
    });
    records.sort_by_key(|r| r.0);
    let serial = session();
    let replayed = serial.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    for (at, (made, writer, op)) in records.iter().enumerate() {
        assert_eq!(
            run(&serial, writer, op),
            Some(*made),
            "seed {seed}: commit order ({op:?})"
        );
        // the concurrent run's version of that number, where the history still numbers one so
        // (a later take-out renumbers the states after the step it takes) and no later call
        // published that number again (an undo's state carries the ids drawn since), against
        // the serial replay's head
        let version = made.1;
        if records
            .get(at + 1..)
            .unwrap_or_default()
            .iter()
            .any(|later| later.0 .1 == version)
        {
            continue;
        }
        let Some(theirs) = shared.numbered(&doc, version).unwrap() else {
            continue;
        };
        let mine = serial.snapshot(&replayed).unwrap();
        assert_eq!(
            ledger(mine.any()),
            ledger(theirs.any()),
            "seed {seed}: version {version}"
        );
    }
    // the head of both is the same ledger, and a refused call left the deck as opened
    let head = shared.snapshot(&doc).unwrap();
    assert_eq!(ledger(head.any()), ledger(serial.snapshot(&replayed).unwrap().any()));
    records.len()
}

#[test]
fn writers_on_one_deck_equal_their_serial_order() {
    for seed in [31u64, 32] {
        // (the ported tools' calls commit where a writer draws them; each commit's ledger is
        // compared with the serial replay's in the run)
        writers_run(seed, 4, 8);
    }
}

/// Sixty seeds of eight writers (the gate's seeds job: `--ignored`, in release).
#[test]
#[ignore = "the end gate's long run: cargo test --release -- --ignored"]
fn sixty_seeds_of_eight_writers() {
    let committed: usize = (300..360u64).map(|seed| writers_run(seed, 8, 6)).sum();
    println!("60 seeds, 8 writers x 6 ops: {committed} ops committed");
}
