//! Many writers on one deck at once equal their serial order (phase 4, S2): each writer calls
//! deck tools and undoes and redoes its own steps, seeded; every version the session commits is
//! made again by replaying the committed calls one at a time in commit order, and each version's
//! id ledger -- the slides' `sldId`s and each slide's shape ids (`cNvPr/@id`), and the ids the
//! session has seen since the deck was opened (its `DeckDoc`'s ledger) -- must equal the
//! serial replay's at the same version. With every deck tool refused as not supported, a run
//! commits no version yet: it holds the refusals changing nothing under concurrency, and the
//! history's undo and redo of nothing. As tools are ported their calls commit, and the same
//! harness compares them.

use crate::common::{call_as, minimal, session, DECK};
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

/// What a writer did that committed a version.
#[derive(Debug, Clone)]
enum Op {
    /// A tool call, by name with its arguments.
    Call(String, Value),
    /// An undo of the writer's latest step.
    Undo,
    /// A redo of the writer's latest undone step.
    Redo,
}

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
    exports(false)
        .iter()
        .filter_map(|export| {
            let name = export["name"].as_str()?;
            (!matches!(name, "undo" | "read_batch")).then(|| (name.to_owned(), minimal(export, &doc.to_string())))
        })
        .collect()
}

fn context(writer: &str) -> CallContext {
    CallContext {
        caller: Caller::named(writer),
        ..CallContext::default()
    }
}

/// One op of `writer` on `doc`: the version it committed, if it committed one.
fn run(session: &Session, doc: &DocId, writer: &str, op: &Op) -> Option<u64> {
    let before = session.snapshot(doc).unwrap().number();
    let context = context(writer);
    let made = match op {
        Op::Call(name, arguments) => {
            let reply = call_as(session, name, arguments.clone(), &context);
            if reply["ok"] != Value::Bool(true) {
                // every refusal changes nothing (a not-supported one says what it refused)
                assert_eq!(session.snapshot(doc).unwrap().number(), before, "{name}: {reply}");
                return None;
            }
            reply["version"].as_u64()
        }
        Op::Undo => session
            .undo(doc, 1, &context)
            .ok()
            .filter(|u| u.count > 0)
            .map(|u| u.version),
        Op::Redo => session
            .redo(doc, 1, &context)
            .ok()
            .filter(|u| u.count > 0)
            .map(|u| u.version),
    };
    made.filter(|&version| version != before)
}

/// `writers` writers of `per_writer` ops each on one deck at once; each committed version's
/// ledger against the serial replay's. Returns how many ops committed.
fn writers_run(seed: u64, writers: usize, per_writer: usize) -> usize {
    let shared = session();
    let doc = shared.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let calls = calls(&doc);
    let mut records: Vec<(u64, String, Op)> = Vec::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..writers)
            .map(|w| {
                let (shared, doc, calls) = (&shared, &doc, &calls);
                scope.spawn(move || {
                    let mut rng = Rng(seed ^ (w as u64 + 1).wrapping_mul(0x9E37_79B9));
                    let name = format!("writer {w}");
                    let mut out = Vec::new();
                    for _ in 0..per_writer {
                        let op = match rng.below(6) {
                            4 => Op::Undo,
                            5 => Op::Redo,
                            _ => {
                                let (tool, arguments) = &calls[rng.below(calls.len())];
                                Op::Call(tool.clone(), arguments.clone())
                            }
                        };
                        if let Some(version) = run(shared, doc, &name, &op) {
                            out.push((version, name.clone(), op));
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
    for (version, writer, op) in &records {
        let made = run(&serial, &replayed, writer, op);
        assert_eq!(made, Some(*version), "seed {seed}: commit order ({op:?})");
        // the concurrent run's version of that number (kept in the history's window) against
        // the serial replay's head
        let theirs = shared
            .numbered(&doc, *version)
            .unwrap()
            .expect("a committed version in the window");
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
        let committed = writers_run(seed, 4, 8);
        // nothing commits while every deck tool is refused
        assert_eq!(committed, 0, "seed {seed}");
    }
}

/// Sixty seeds of eight writers (the gate's seeds job: `--ignored`, in release).
#[test]
#[ignore = "the end gate's long run: cargo test --release -- --ignored"]
fn sixty_seeds_of_eight_writers() {
    let committed: usize = (300..360u64).map(|seed| writers_run(seed, 8, 6)).sum();
    println!("60 seeds, 8 writers x 6 ops: {committed} ops committed");
}
