//! Many writers on one workbook at once equal their serial order (phase 4, S3, as S2's decks):
//! each writer calls workbook tools and undoes and redoes its own steps, seeded; every call that
//! commits is kept by the store's commit number (`app.commit`, an undo's `seq`: a plain undo's
//! state number repeats an older one) and made again by replaying the committed calls one at a
//! time in that order, each answering the same version, and each version's id ledger -- the sheets' `sheetId`s, names and parts, and every table's
//! `id` -- must equal the serial replay's at the same version. With every workbook tool refused as
//! not supported, a run commits no version yet: it holds the refusals changing nothing under
//! concurrency, and the history's undo and redo of nothing. As tools are ported their calls
//! commit, and the same harness compares them.

use crate::common::{minimal, session};
use crate::frozen::opened;
use ooxml_opc::Package;
use ooxml_session::{CallContext, Caller, DocId, DocKind, Session};
use ooxml_session_sheets::exports;
use ooxml_sheets::Workbook;
use serde_json::{json, Value};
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

/// A workbook's id ledger at one version: each sheet's `sheetId`, name and part in order, and
/// each table's `id` and name.
#[allow(clippy::type_complexity)]
fn ledger(package: &Package) -> (Vec<(Option<i64>, String, Option<String>)>, Vec<(Option<i64>, String)>) {
    let book = Workbook::from_package(package.clone()).unwrap();
    let sheets = book
        .sheets()
        .iter()
        .map(|s| (s.id, s.name.clone(), s.part.clone()))
        .collect();
    let tables = book.tables().unwrap().iter().map(|t| (t.id, t.name.clone())).collect();
    (sheets, tables)
}

/// A workbook of the frozen streams that 0.1 opened, with a table.
fn book() -> (Vec<u8>, String) {
    let found = opened()
        .into_iter()
        .find(|o| {
            o.result["ok"] == json!(true)
                && o.config.is_null()
                && o.result["data"]["summary"]["tables"].as_u64().unwrap_or(0) > 0
        })
        .unwrap();
    (found.bytes, found.name)
}

/// The calls a writer draws from: every workbook tool with the smallest arguments it takes.
fn calls(doc: &DocId) -> Vec<(String, Value)> {
    exports()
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

/// One op of `writer` on `doc`: the store's commit number and the version it committed, if it
/// committed one.
fn run(session: &Session, doc: &DocId, writer: &str, op: &Op) -> Option<(u64, u64)> {
    let before = session.snapshot(doc).unwrap().version();
    let context = context(writer);
    let made = match op {
        Op::Call(name, arguments) => {
            let result = session.call(name, arguments.clone(), &context);
            let commit = result.app.commit;
            let reply = Value::Object(result.to_json());
            if reply["ok"] != Value::Bool(true) {
                // every refusal changes nothing (a not-supported one says what it refused)
                assert_eq!(session.snapshot(doc).unwrap().version(), before, "{name}: {reply}");
                return None;
            }
            commit.zip(reply["version"].as_u64())
        }
        Op::Undo => session
            .undo(doc, 1, &context)
            .ok()
            .filter(|u| u.count > 0)
            .and_then(|u| u.seq.zip(Some(u.version))),
        Op::Redo => session
            .redo(doc, 1, &context)
            .ok()
            .filter(|u| u.count > 0)
            .and_then(|u| u.seq.zip(Some(u.version))),
    };
    made.filter(|&(commit, _)| commit != before)
}

/// `writers` writers of `per_writer` ops each on one workbook at once; each committed version's
/// ledger against the serial replay's. Returns how many ops committed.
fn writers_run(seed: u64, writers: usize, per_writer: usize) -> usize {
    let (bytes, name) = book();
    let shared = session();
    let doc = shared.open(Arc::from(bytes.as_slice()), DocKind::Xlsx, &name).unwrap();
    let calls = calls(&doc);
    let mut records: Vec<((u64, u64), String, Op)> = Vec::new();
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
                        if let Some(made) = run(shared, doc, &name, &op) {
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
    let replayed = serial.open(Arc::from(bytes.as_slice()), DocKind::Xlsx, &name).unwrap();
    for (at, (made, writer, op)) in records.iter().enumerate() {
        assert_eq!(
            run(&serial, &replayed, writer, op),
            Some(*made),
            "seed {seed}: commit order ({op:?})"
        );
        // the concurrent run's version of that number, where the history still numbers one so
        // (a take-out renumbers the states after the step it takes) and no later call published
        // that number again (a plain undo's), against the serial replay's head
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
            ledger(mine.package()),
            ledger(theirs.package()),
            "seed {seed}: version {version}"
        );
    }
    // the head of both is the same ledger, and a refused call left the workbook as opened
    let head = shared.snapshot(&doc).unwrap();
    assert_eq!(
        ledger(head.package()),
        ledger(serial.snapshot(&replayed).unwrap().package())
    );
    records.len()
}

#[test]
fn writers_on_one_workbook_equal_their_serial_order() {
    for seed in [31u64, 32] {
        let committed = writers_run(seed, 4, 8);
        // nothing commits while every workbook tool is refused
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
