//! Undo and redo of Word edits (design section 4, Undo; lane P2c): undo and redo are
//! inverses on random sequences of the common edits, byte for byte; the id ledger only
//! grows across them (an id given is never given again); a scoped undo takes back one
//! writer's step while later steps moved its content, and refuses an entangled one; and
//! writers that undo and redo their own steps while others edit equal a serial replay in
//! commit order.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{written, Monotonic, Rng, Unlimited};
use crate::interleave::Paused;
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_store::{Caller, Command, KeySet, Seq, Snapshot, StoreConfig, StoreError, Txn};
use ooxml_word_edit::{
    DeleteBlock, EditError, Editor, InsertParagraph, InsertText, RevisionPolicy, SetText, Tracking, WordDoc,
};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn editor(name: &str) -> Editor {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/ooxml-oracle/fixtures")
        .join(name);
    let bytes: Arc<[u8]> = Arc::from(std::fs::read(&path).unwrap());
    let package = Package::open(bytes, &Limits::default()).unwrap();
    Editor::open(
        package,
        StoreConfig::default(),
        Arc::new(Monotonic(Instant::now())),
        Arc::new(Unlimited),
    )
    .unwrap()
}

/// The body's first paragraphs' ids.
fn targets(editor: &Editor) -> Vec<String> {
    let docx = editor.store().snapshot().doc().docx().unwrap();
    let mut ids: Vec<String> = docx
        .body()
        .unwrap()
        .ids
        .paragraphs()
        .iter()
        .map(|p| p.id.clone())
        .collect();
    ids.truncate(30);
    ids
}

/// Every paragraph id value a version's story parts hold.
fn values(doc: &WordDoc) -> BTreeSet<u32> {
    let docx = doc.docx().unwrap();
    docx.parts
        .iter()
        .flat_map(|p| p.ids.paragraphs().iter().map(|q| q.id.clone()).collect::<Vec<_>>())
        .filter_map(|id| u32::from_str_radix(id.trim_start_matches("p:"), 16).ok())
        .collect()
}

#[derive(Debug, Clone)]
enum Edit {
    Set(SetText),
    Insert(InsertText),
    Paragraph(InsertParagraph),
    Block(DeleteBlock),
}

impl Command<WordDoc> for Edit {
    type Out = ();
    type Error = EditError;

    fn validate(&self, doc: &WordDoc) -> Result<(), EditError> {
        match self {
            Edit::Set(c) => c.validate(doc),
            Edit::Insert(c) => c.validate(doc),
            Edit::Paragraph(c) => c.validate(doc),
            Edit::Block(c) => c.validate(doc),
        }
    }

    fn prepare(&self, tx: &mut Txn<'_, WordDoc>) -> Result<(), EditError> {
        match self {
            Edit::Set(c) => c.prepare(tx).map(drop),
            Edit::Insert(c) => c.prepare(tx).map(drop),
            Edit::Paragraph(c) => c.prepare(tx).map(drop),
            Edit::Block(c) => c.prepare(tx).map(drop),
        }
    }
}

fn policy(rng: &mut Rng, writer: usize) -> RevisionPolicy {
    if rng.below(2) == 0 {
        RevisionPolicy::Untracked
    } else {
        RevisionPolicy::Tracked(Tracking {
            author: format!("Writer {writer}"),
            date: "2026-11-18T10:00:00Z".to_owned(),
        })
    }
}

fn edit(rng: &mut Rng, targets: &[String], writer: usize) -> Edit {
    let target = targets[rng.below(targets.len())].clone();
    let word = ["alpha", "beta", "gamma", "delta"][rng.below(4)];
    match rng.below(6) {
        0 | 1 => Edit::Set(SetText {
            target: ooxml_word_model::address::Address::from(target),
            text: format!("{word} {writer}"),
            policy: policy(rng, writer),
        }),
        2 => Edit::Insert(InsertText {
            at: format!("{target}@0").into(),
            text: format!("{word} "),
            policy: policy(rng, writer),
        }),
        3 | 4 => Edit::Paragraph(InsertParagraph {
            anchor: target,
            after: rng.below(2) == 0,
            text: word.to_owned(),
            style: None,
            policy: policy(rng, writer),
        }),
        _ => Edit::Block(DeleteBlock {
            target: ooxml_word_model::address::Address::from(target),
            policy: policy(rng, writer),
        }),
    }
}

#[test]
fn undo_and_redo_are_inverses_and_keep_the_ledger() {
    for seed in [1u64, 2, 3] {
        let editor = editor("samplelib/sample-long.docx");
        let targets = targets(&editor);
        let mut rng = Rng(seed);
        let first = editor.store().snapshot();
        // the linear history's states, and where the head is in it
        let mut states = vec![written(first.doc())];
        let mut at = 0usize;
        let mut ever = values(first.doc());
        for step in 0..40 {
            match rng.below(5) {
                0..=2 => {
                    let Ok(done) = editor.run(&Caller::named("w"), &edit(&mut rng, &targets, 0)) else {
                        continue; // a target an earlier step deleted
                    };
                    if done.changed {
                        states.truncate(at + 1);
                        states.push(written(done.version.doc()));
                        at += 1;
                    }
                }
                3 => match editor.store().undo() {
                    Ok(_) => at -= 1,
                    Err(StoreError::NothingToUndo) => assert_eq!(at, 0),
                    Err(other) => panic!("{other}"),
                },
                _ => match editor.store().redo() {
                    Ok(_) => at += 1,
                    Err(StoreError::NothingToRedo) => assert_eq!(at + 1, states.len()),
                    Err(other) => panic!("{other}"),
                },
            }
            let head = editor.store().snapshot();
            assert_eq!(written(head.doc()), states[at], "seed {seed} step {step}");
            ever.extend(values(head.doc()));
            let missing: Vec<u32> = ever
                .iter()
                .copied()
                .filter(|v| !head.doc().ids().contains(*v))
                .collect();
            assert!(
                missing.is_empty(),
                "seed {seed} step {step}: the ledger lost {missing:X?}"
            );
        }
    }
}

#[test]
fn a_scoped_undo_takes_back_a_step_later_steps_moved() {
    let editor = editor("samplelib/sample-long.docx");
    let targets = targets(&editor);
    let (one, two) = (Caller::named("one"), Caller::named("two"));
    // the first edit stamps the document's blocks with ids (the whole part): made by
    // another writer, so the steps below are splices of single blocks
    let stamp = Edit::Set(SetText {
        target: ooxml_word_model::address::Address::from(targets[20].clone()),
        text: "Stamped".to_owned(),
        policy: RevisionPolicy::Untracked,
    });
    editor.run(&Caller::named("zero"), &stamp).unwrap();
    let set = Edit::Set(SetText {
        target: ooxml_word_model::address::Address::from(targets[10].clone()),
        text: "Written by one".to_owned(),
        policy: RevisionPolicy::Untracked,
    });
    let mine = editor.run(&one, &set).unwrap().version;
    // another writer inserts a paragraph before it: its place moves
    let insert = Edit::Paragraph(InsertParagraph {
        anchor: targets[2].clone(),
        after: false,
        text: "New".to_owned(),
        style: None,
        policy: RevisionPolicy::Untracked,
    });
    let theirs = editor.run(&two, &insert).unwrap().version;
    let undone = editor.store().undo_step(mine.seq(), &KeySet::new()).unwrap();
    // their paragraph stays, the text written by one is gone (ids drawn stay drawn, so the
    // bytes are not those of their step alone on the document as opened)
    let body =
        |doc: &WordDoc| String::from_utf8(doc.package().read("word/document.xml").unwrap().unwrap().to_vec()).unwrap();
    let after = body(undone.version.doc());
    assert!(after.contains(">New<"), "theirs gone");
    assert!(!after.contains("Written by one"), "mine kept");
    // and the step comes back on top of theirs
    let redone = editor.store().redo_step(mine.seq()).unwrap();
    assert_eq!(redone.version.seq(), Seq(theirs.seq().0 + 2));
    assert_eq!(written(redone.version.doc()), written(theirs.doc()));
    // a step a later one read is entangled: refused, nothing changed
    let over = Edit::Set(SetText {
        target: ooxml_word_model::address::Address::from(targets[10].clone()),
        text: "Written over".to_owned(),
        policy: RevisionPolicy::Untracked,
    });
    let head = editor.run(&two, &over).unwrap().version;
    let latest = editor.store().latest_step_by("one").unwrap();
    assert!(matches!(
        editor.store().undo_step(latest, &KeySet::new()),
        Err(StoreError::Entangled { .. })
    ));
    assert!(Arc::ptr_eq(&editor.store().snapshot(), &head));
}

fn set(target: &str, text: &str) -> Edit {
    Edit::Set(SetText {
        target: ooxml_word_model::address::Address::from(target.to_owned()),
        text: text.to_owned(),
        policy: RevisionPolicy::Untracked,
    })
}

/// A text edit prepared on the version a first edit wrote (its part's ids written, so the
/// paragraph's textId is renewed), committed past an undo of that first edit (the part back
/// to its ids as given at open, where a first write keeps a textId): its textId is the one a
/// serial run in commit order gives, decided where it lands and not where it was prepared
/// (lane fix-textid-mint; seed 21's version 3 of the history test below, forced). Alone and
/// as a batch's ops.
#[test]
fn a_text_edit_committed_past_an_undo_of_the_first_write_keeps_the_serial_text_id() {
    let probe = editor("samplelib/sample-long.docx");
    let targets = targets(&probe);
    let first = set(&targets[20], "First");
    let second = set(&targets[10], "Second");
    let rebased = "committed by rebase past the undo, not prepared again";
    assert_eq!(past_an_undo(&first, None, second.clone()), 1, "{rebased}");
    let batch = ooxml_store::Batch::new(vec![second, set(&targets[12], "Third"), set(&targets[10], "Again")]);
    assert_eq!(past_an_undo(&first, None, batch), 1, "{rebased}");
}

/// An edit that read which block follows its anchor, prepared while the block after the
/// anchor was deleted, committed after an undo put that block back: prepared again, so it
/// reads the block put back, as a serial run in commit order does. Committed by rebase on
/// its old reads instead, its step recorded reads no serial run makes, and a later undo was
/// taken back concurrently where the serial replay refused it as entangled (lane p5-flake:
/// the eight-writer history test's `Entangled`). The undo exact (the head the deletion's
/// version) and moved past a later edit; the edit untracked and tracked.
#[test]
fn an_edit_prepared_before_an_undo_put_a_block_back_reads_it_as_a_serial_run() {
    let probe = editor("samplelib/sample-long.docx");
    let targets = targets(&probe);
    let delete = Edit::Block(DeleteBlock {
        target: ooxml_word_model::address::Address::from(targets[11].clone()),
        policy: RevisionPolicy::Untracked,
    });
    let later = set(&targets[20], "Later");
    for between in [None, Some(&later)] {
        for policy in [
            RevisionPolicy::Untracked,
            RevisionPolicy::Tracked(Tracking {
                author: "Writer 2".to_owned(),
                date: "2026-11-18T10:00:00Z".to_owned(),
            }),
        ] {
            let insert = Edit::Paragraph(InsertParagraph {
                anchor: targets[10].clone(),
                after: true,
                text: "late".to_owned(),
                style: None,
                policy,
            });
            assert_eq!(past_an_undo(&delete, between, insert), 2, "prepared again");
        }
    }
}

/// `first` committed (and `between`, where given), `last` prepared on that version, `first`
/// undone meanwhile, then `last` committed: the version it made, and the steps the history
/// holds, equal a serial run's in commit order. Returns how many times `last` was prepared.
fn past_an_undo<C>(first: &Edit, between: Option<&Edit>, last: C) -> u32
where
    C: Command<WordDoc, Error = EditError> + Send + Sync,
    C::Out: Send,
{
    let concurrent = editor("samplelib/sample-long.docx");
    let one = concurrent.store().run(&Caller::named("one"), first).unwrap().version;
    if let Some(edit) = between {
        concurrent.store().run(&Caller::named("one"), edit).unwrap();
    }
    let (prepared, wait) = channel();
    let (release, go) = channel();
    let paused = Paused {
        command: last,
        prepared,
        go: Mutex::new(go),
        first: AtomicBool::new(true),
    };
    let (undone, done) = std::thread::scope(|scope| {
        let handle = scope.spawn(|| concurrent.store().run(&Caller::named("two"), &paused).unwrap());
        // prepared on the first edit's version; the first edit undone meanwhile
        wait.recv().unwrap();
        let undone = concurrent.store().undo_step(one.seq(), &KeySet::new()).unwrap().version;
        release.send(()).unwrap();
        (undone, handle.join().unwrap())
    });
    assert!(Arc::ptr_eq(done.previous.as_ref().unwrap(), &undone));
    let serial = editor("samplelib/sample-long.docx");
    let one = serial.store().run(&Caller::named("one"), first).unwrap().version;
    if let Some(edit) = between {
        serial.store().run(&Caller::named("one"), edit).unwrap();
    }
    serial.store().undo_step(one.seq(), &KeySet::new()).unwrap();
    let made = serial
        .store()
        .run(&Caller::named("two"), &paused.command)
        .unwrap()
        .version;
    assert_eq!(made.seq(), done.version.seq());
    assert_eq!(text_ids(&made), text_ids(&done.version));
    assert_eq!(written(made.doc()), written(done.version.doc()));
    assert_eq!(serial.store().steps(), concurrent.store().steps());
    done.attempts
}

/// Each story part's textIds, in document order, by part; a textId repeated in a part fails.
fn text_ids(version: &Snapshot<WordDoc>) -> Vec<(String, Vec<String>)> {
    let doc = version.doc();
    let docx = doc.docx().unwrap();
    docx.parts
        .iter()
        .map(|part| {
            let bytes = doc.package().read(&part.part).unwrap().unwrap();
            let xml = std::str::from_utf8(&bytes).unwrap();
            let ids: Vec<String> = xml
                .split(":textId=\"")
                .skip(1)
                .filter_map(|rest| rest.split('"').next().map(str::to_owned))
                .collect();
            let unique: BTreeSet<&String> = ids.iter().collect();
            assert_eq!(unique.len(), ids.len(), "a textId repeated in {}", part.part);
            (part.part.clone(), ids)
        })
        .collect()
}

/// What a writer did, as committed.
#[derive(Debug, Clone)]
enum Op {
    Edit(Edit),
    Undo(Seq),
    Redo(Seq),
}

/// One commit of a writers run: the version it made, the writer, what it did, and the value
/// that replays it (an edit's rng state, an undo's or redo's step).
type Record = (Seq, usize, Op, u64, Snapshot<WordDoc>);

fn writers_run(seed: u64, writers: usize, per_writer: usize) -> usize {
    let shared = editor("samplelib/sample-long.docx");
    let targets = targets(&shared);
    let mut records: Vec<Record> = Vec::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..writers)
            .map(|w| {
                let (shared, targets) = (&shared, &targets);
                scope.spawn(move || {
                    let mut rng = Rng(seed ^ (w as u64 + 1).wrapping_mul(0x9E37_79B9));
                    let name = format!("writer {w}");
                    let caller = Caller::named(&name);
                    let mut undone: Vec<Seq> = Vec::new();
                    let mut out = Vec::new();
                    for _ in 0..per_writer {
                        let roll = rng.below(6);
                        let latest = shared.store().latest_step_by(&name);
                        let record = match (roll, latest, undone.last()) {
                            (4, Some(step), _) => shared.store().undo_step(step, &KeySet::new()).ok().map(|o| {
                                undone.push(step);
                                (o.version.seq(), w, Op::Undo(step), step.0, o.version)
                            }),
                            (5, _, Some(&step)) => shared.store().redo_step(step).ok().map(|o| {
                                undone.pop();
                                (o.version.seq(), w, Op::Redo(step), step.0, o.version)
                            }),
                            _ => {
                                let state = rng.0;
                                let command = edit(&mut rng, targets, w);
                                shared
                                    .run(&caller, &command)
                                    .ok()
                                    .filter(|d| d.changed)
                                    .map(|d| (d.version.seq(), w, Op::Edit(command), state, d.version))
                            }
                        };
                        out.extend(record);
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
    // a failure names the seed and the committed order, replayable as SEED_226 is
    let replayed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        serial_equals(seed, &records, &shared);
    }));
    if let Err(panic) = replayed {
        let order: Vec<String> = records
            .iter()
            .map(|(at, w, op, value, _)| {
                let kind = match op {
                    Op::Edit(_) => 'E',
                    Op::Undo(_) => 'U',
                    Op::Redo(_) => 'R',
                };
                format!("    ({}, {w}, b'{kind}', {value}),", at.0)
            })
            .collect();
        eprintln!(
            "seed {seed}: the committed order (version, writer, kind, value):\n{}",
            order.join("\n")
        );
        std::panic::resume_unwind(panic);
    }
    records.iter().filter(|r| !matches!(r.2, Op::Edit(_))).count()
}

/// The records replayed serially in commit order, each writer's edits as that writer: every
/// version the run published, and the history it left (each step's reads and writes, what
/// scoped undo took out), equal the serial run's.
fn serial_equals(seed: u64, records: &[Record], shared: &Editor) {
    let serial = editor("samplelib/sample-long.docx");
    for (at, w, op, _, version) in records {
        let made = match op {
            Op::Edit(command) => {
                serial
                    .run(&Caller::named(&format!("writer {w}")), command)
                    .unwrap()
                    .version
            }
            Op::Undo(step) => serial.store().undo_step(*step, &KeySet::new()).unwrap().version,
            Op::Redo(step) => serial.store().redo_step(*step).unwrap().version,
        };
        assert_eq!(made.seq(), *at, "seed {seed}: commit order");
        // the ids a version gives (its textIds, none repeated in a part, and its ledger) are
        // a function of the committed history: the serial replay's
        assert_eq!(text_ids(&made), text_ids(version), "seed {seed}: version {at} ({op:?})");
        let (mine, theirs) = (made.doc().ids(), version.doc().ids());
        assert_eq!(mine.cursors(), theirs.cursors(), "seed {seed}: version {at}: cursors");
        assert_eq!(
            mine.values().collect::<BTreeSet<u32>>(),
            theirs.values().collect::<BTreeSet<u32>>(),
            "seed {seed}: version {at}: the ledger's values"
        );
        assert_eq!(
            written(made.doc()),
            written(version.doc()),
            "seed {seed}: version {at} ({op:?})"
        );
    }
    // what each step read decides what a later undo may take back, and a take-out's
    // rewrite keeps the ids each later step first drew: the history is the serial run's
    let (mine, theirs) = (serial.store().steps(), shared.store().steps());
    for (made, run) in mine.iter().zip(&theirs) {
        assert_eq!(made, run, "seed {seed}: step {}", run.step.0);
    }
    assert_eq!(mine.len(), theirs.len(), "seed {seed}: the steps");
    let (mine, theirs) = (serial.store().taken_out(), shared.store().taken_out());
    for (made, run) in mine.iter().zip(&theirs) {
        assert_eq!(made, run, "seed {seed}: taken out {}", run.step.0);
    }
    assert_eq!(mine.len(), theirs.len(), "seed {seed}: taken out");
}

#[test]
fn writers_undoing_their_own_steps_equal_their_serial_order() {
    let history_ops: usize = [21u64, 22].iter().map(|&seed| writers_run(seed, 4, 8)).sum();
    assert!(history_ops > 0, "some undo or redo should have committed");
}

/// Two hundred seeds of the history test above (lane fix-textid-mint: an edit prepared before
/// an undo and committed after it, in every interleaving the seeds reach; run with
/// `--ignored`, in release).
#[test]
#[ignore = "the end gate's long run: cargo test --release -- --ignored"]
fn two_hundred_seeds_of_four_writers_with_undo() {
    let history_ops: usize = (1000..1200u64).map(|seed| writers_run(seed, 4, 8)).sum();
    println!("200 seeds, 4 writers x 8 ops: {history_ops} undos and redos committed");
}

/// The lane's end gate: sixty seeds of eight writers (run with `--ignored`, in release).
#[test]
#[ignore = "the end gate's long run: cargo test --release -- --ignored"]
fn sixty_seeds_of_eight_writers_with_undo() {
    let history_ops: usize = (200..260u64).map(|seed| writers_run(seed, 8, 6)).sum();
    println!("60 seeds, 8 writers x 6 ops: {history_ops} undos and redos committed");
}

/// Seed 226 of the eight-writer history test as one run committed it: (version, writer,
/// `E` an edit made from that writer's rng state, `U` or `R` an undo or redo of the step
/// that made the version given). Version 47 takes out step 31 under later steps, rewritten
/// without it; version 52 takes out step 46, the newest of them, restoring its rewritten
/// "before". The rewrite drew textIds again from the old ledger, and one repeated a textId
/// the head held (the take-out rewrite of S-a2; the store now carries the head's ledger).
const SEED_226: &[(u64, usize, u8, u64)] = &[
    (1, 2, b'E', 8522852568787153746),
    (2, 0, b'E', 2865389002396803433),
    (3, 5, b'E', 17045705450823380481),
    (4, 3, b'E', 11461556245043944522),
    (5, 5, b'E', 2251955960738103632),
    (6, 4, b'E', 14143716245393028479),
    (7, 2, b'E', 6197200864661403887),
    (8, 1, b'E', 5730778240762956407),
    (9, 6, b'E', 1639567789505365764),
    (10, 1, b'E', 15038747031491477101),
    (11, 6, b'E', 1849278637966813989),
    (12, 2, b'E', 11658299780451084977),
    (13, 6, b'U', 11),
    (14, 3, b'E', 2895464458718566688),
    (15, 4, b'E', 1404343136057998315),
    (16, 3, b'U', 14),
    (17, 7, b'E', 4476368102601175088),
    (18, 5, b'E', 10624722210768913302),
    (19, 6, b'E', 10992571185794307321),
    (20, 1, b'E', 3710599765942564382),
    (21, 7, b'U', 17),
    (24, 5, b'U', 18),
    (26, 3, b'E', 1192238341858657029),
    (27, 6, b'E', 1642662587104775460),
    (28, 1, b'U', 20),
    (30, 1, b'R', 20),
    (31, 5, b'E', 9373119728814067381),
    (32, 4, b'E', 6552658637139076741),
    (33, 6, b'U', 27),
    (36, 3, b'E', 14944536554435768865),
    (37, 1, b'E', 15303159992739029346),
    (38, 3, b'E', 1856601513441467391),
    (39, 4, b'E', 8377737817765433642),
    (40, 7, b'E', 4923897566056420052),
    (41, 4, b'U', 39),
    (42, 4, b'U', 32),
    (46, 2, b'E', 6054366626832079639),
    (47, 5, b'U', 31),
    (52, 2, b'U', 46),
    (53, 7, b'E', 11957856320339107182),
    (54, 0, b'E', 1866846850506047831),
    (55, 7, b'E', 11761718339450457499),
    (56, 0, b'E', 16175770742085004421),
    (57, 7, b'E', 8384081397534505539),
    (58, 0, b'E', 6279888318983593260),
    (59, 2, b'E', 6824494246816785122),
    (60, 0, b'E', 7207567727196274752),
];

/// Seed 226 replayed serially (its interleaving is the one a run found): every version's
/// textIds unique in each part, as the eight-writer test checks.
#[test]
fn a_take_out_restoring_a_rewritten_state_repeats_no_text_id() {
    replayed_serially(SEED_226);
}

/// Seed 231 replayed serially (lane p5-rewrite): a take-out rebuilt the later steps' states
/// with their paragraphs' ids drawn anew, and an undo then a redo published one paragraph's
/// textId twice. A step's changes are kept pinned to the ids they first drew.
#[test]
fn an_undo_and_redo_past_a_rewritten_step_repeats_no_text_id() {
    replayed_serially(SEED_231);
}

/// Seed 243 replayed serially (lane p5-rewrite): an exact take-out published a state a
/// take-out had rebuilt, with a paragraph renamed (an id no version had held).
#[test]
fn a_take_out_restoring_a_rewritten_state_renames_no_paragraph() {
    replayed_serially(SEED_243);
}

/// `order` (version, writer, kind, value, as a writers run reports a failure) replayed
/// serially, each edit as its writer: every version's textIds unique in each part, and an
/// undo or redo gives no paragraph an id no version had held (it draws none: a block keeps
/// its identity across undo).
fn replayed_serially(order: &[(u64, usize, u8, u64)]) {
    let serial = editor("samplelib/sample-long.docx");
    let targets = targets(&serial);
    let mut held = block_ids(&serial.store().snapshot());
    for &(at, writer, kind, value) in order {
        let made = match kind {
            b'E' => {
                let command = edit(&mut Rng(value), &targets, writer);
                serial
                    .run(&Caller::named(&format!("writer {writer}")), &command)
                    .unwrap()
                    .version
            }
            b'U' => serial.store().undo_step(Seq(value), &KeySet::new()).unwrap().version,
            _ => serial.store().redo_step(Seq(value)).unwrap().version,
        };
        assert_eq!(made.seq(), Seq(at), "commit order");
        text_ids(&made);
        let ids = block_ids(&made);
        if kind != b'E' {
            let new: Vec<&String> = ids.difference(&held).collect();
            assert!(
                new.is_empty(),
                "version {at} ({}): ids no version held: {new:?}",
                kind as char
            );
        }
        held.extend(ids);
    }
}

/// Every paraId and textId in the version's story parts.
fn block_ids(version: &Snapshot<WordDoc>) -> BTreeSet<String> {
    let doc = version.doc();
    let docx = doc.docx().unwrap();
    let mut ids = BTreeSet::new();
    for part in &docx.parts {
        let bytes = doc.package().read(&part.part).unwrap().unwrap();
        let xml = std::str::from_utf8(&bytes).unwrap();
        for attribute in [":paraId=\"", ":textId=\""] {
            ids.extend(
                xml.split(attribute)
                    .skip(1)
                    .filter_map(|rest| rest.split('"').next().map(str::to_owned)),
            );
        }
    }
    ids
}

const SEED_231: &[(u64, usize, u8, u64)] = &[
    (1, 4, b'E', 14143716242130211898),
    (2, 4, b'E', 16892142030114841517),
    (3, 0, b'E', 2865388999150043180),
    (4, 5, b'E', 17045705447577669444),
    (5, 2, b'E', 8522852563377181207),
    (6, 1, b'E', 5730778243959384882),
    (7, 3, b'E', 11461556239650766095),
    (8, 5, b'E', 16596122011199084822),
    (9, 6, b'E', 1639567786242565697),
    (10, 2, b'E', 12614910571455488169),
    (11, 3, b'E', 15077781743911960934),
    (12, 4, b'E', 7401158561925413355),
    (13, 2, b'E', 8842323858900646253),
    (14, 1, b'E', 3554418494735969051),
    (15, 6, b'E', 16192760725590291299),
    (16, 7, b'E', 4476368107944022389),
    (17, 3, b'E', 3229683857764670571),
    (18, 2, b'E', 10788722273384425893),
    (19, 1, b'U', 14),
    (23, 3, b'U', 17),
    (24, 0, b'E', 3991910663032574307),
    (25, 5, b'E', 18392048365948359295),
    (26, 3, b'E', 1151346719140073145),
    (27, 2, b'E', 10208173190312141684),
    (28, 0, b'U', 24),
    (31, 0, b'R', 24),
    (32, 7, b'E', 6839781482378297221),
    (33, 1, b'E', 8429379516249528098),
    (34, 7, b'U', 32),
    (35, 7, b'U', 16),
    (41, 1, b'U', 33),
    (42, 1, b'R', 33),
    (43, 6, b'E', 11877398971527760791),
    (44, 7, b'E', 4637043841915337326),
    (45, 5, b'E', 5362050898827479839),
    (46, 6, b'U', 43),
    (48, 7, b'U', 44),
    (49, 5, b'U', 45),
    (50, 4, b'E', 13564387369121338496),
    (51, 0, b'E', 1920985963420586635),
    (52, 4, b'U', 50),
    (53, 3, b'E', 18044762768835047766),
    (54, 4, b'E', 12013614085340106243),
    (55, 5, b'E', 10013073994549174515),
    (56, 6, b'E', 6733062856369622943),
    (57, 0, b'E', 2155188114294733055),
    (58, 6, b'E', 17799598280111504378),
];

const SEED_243: &[(u64, usize, u8, u64)] = &[
    (1, 4, b'E', 14143716229414818094),
    (2, 1, b'E', 5730778256741166630),
    (3, 0, b'E', 2865388986162742584),
    (4, 1, b'E', 16412696531139640087),
    (5, 2, b'E', 8522852584752764675),
    (6, 6, b'E', 1639567773254542165),
    (7, 4, b'E', 14577950492310091453),
    (8, 7, b'E', 4476368120726852705),
    (9, 6, b'E', 13878835143266526835),
    (10, 5, b'E', 17045705469221685840),
    (11, 2, b'E', 2003011300543314962),
    (12, 4, b'E', 4099717256409938317),
    (13, 6, b'E', 8332737374192218310),
    (14, 3, b'E', 11461556226666608667),
    (15, 2, b'E', 5396500785685253774),
    (16, 3, b'E', 17373958883236729974),
    (17, 1, b'E', 11274988826744292973),
    (18, 5, b'U', 10),
    (25, 4, b'E', 9167256478209538855),
    (26, 3, b'U', 16),
    (28, 4, b'U', 25),
    (29, 7, b'E', 9135675080311614101),
    (30, 0, b'E', 13896469395222907905),
    (31, 5, b'E', 8759228713340507000),
    (32, 2, b'E', 8902177646846128021),
    (33, 0, b'E', 816630340663494842),
    (34, 6, b'E', 4305590756112437808),
    (35, 1, b'E', 8338440975318974970),
    (36, 7, b'E', 18256386388664025885),
    (37, 3, b'E', 8631212095583576695),
    (38, 5, b'E', 9045724736684087616),
    (39, 0, b'E', 15747009523153212007),
    (40, 2, b'E', 344740824195253722),
    (41, 6, b'E', 3520396992546619261),
    (42, 1, b'E', 5368222756189395848),
    (43, 5, b'E', 3524335770961021539),
    (44, 1, b'E', 10397705562152937302),
    (45, 0, b'E', 1724215884634394546),
    (46, 7, b'E', 8783112615218889164),
    (47, 5, b'E', 13521388586610721471),
    (48, 7, b'E', 10802184303004283307),
    (49, 7, b'E', 1232377353746506620),
];
