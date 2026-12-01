//! The random multi-writer oracle for the structure edits (lane P4b): writers on threads
//! mix tracked and untracked `set_text` and `insert_text` with bookmarks added and removed,
//! hyperlinks, notes inserted, edited and deleted, page setup, section breaks, headers and
//! footers and blocks moved, through one document's store; replayed serially in commit
//! order on the document as opened, every version is the same, byte for byte, as the
//! concurrent run made it.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{editor, fixture, policy, written, Rng, WORDS};
use ooxml_store::{Caller, Command, KeySet, Seq, Snapshot, Txn};
use ooxml_word_edit::{
    AddBookmark, AddHyperlink, BookmarkPolicy, CopyBlocks, CopyRange, CopySource, Day, DeleteNote, EditError, EditNote,
    Editor, InsertCaption, InsertField, InsertNote, InsertSectionBreak, InsertText, Key, ListPolicy, MoveBlocks,
    MoveNote, Moving, NoteKind, RemoveBookmark, RevisionPolicy, SectionValues, SetSection, SetStoryText, SetText,
    StylePolicy, Tracking, UnmappedPolicy, UpdateFields, WordDoc,
};
use ooxml_word_model::docx::sections::{HeaderFooter, HeaderOrFooter, SectionBreakKind, StoryKind};

/// One edit of the mix.
#[derive(Debug, Clone)]
enum Edit {
    Set(SetText),
    Insert(InsertText),
    Bookmark(AddBookmark),
    Unmark(RemoveBookmark),
    Link(AddHyperlink),
    Note(InsertNote),
    Rewrite(EditNote),
    Unnote(DeleteNote),
    Setup(SetSection),
    Break(InsertSectionBreak),
    Story(SetStoryText),
    Move(MoveBlocks),
    Field(InsertField<'static>),
    Caption(InsertCaption<'static>),
    Update(UpdateFields<'static>),
}

impl Command<WordDoc> for Edit {
    type Out = bool;
    type Error = EditError;

    fn validate(&self, doc: &WordDoc) -> Result<(), EditError> {
        match self {
            Edit::Set(c) => c.validate(doc),
            Edit::Insert(c) => c.validate(doc),
            Edit::Bookmark(c) => c.validate(doc),
            Edit::Unmark(c) => c.validate(doc),
            Edit::Link(c) => c.validate(doc),
            Edit::Note(c) => c.validate(doc),
            Edit::Rewrite(c) => c.validate(doc),
            Edit::Unnote(c) => c.validate(doc),
            Edit::Setup(c) => c.validate(doc),
            Edit::Break(c) => c.validate(doc),
            Edit::Story(c) => c.validate(doc),
            Edit::Move(c) => c.validate(doc),
            Edit::Field(c) => c.validate(doc),
            Edit::Caption(c) => c.validate(doc),
            Edit::Update(c) => c.validate(doc),
        }
    }

    fn prepare(&self, tx: &mut Txn<'_, WordDoc>) -> Result<bool, EditError> {
        Ok(match self {
            Edit::Set(c) => c.prepare(tx)?.changed,
            Edit::Insert(c) => c.prepare(tx).map(|_| true)?,
            Edit::Bookmark(c) => c.prepare(tx)?.changed,
            Edit::Unmark(c) => c.prepare(tx)?.changed,
            Edit::Link(c) => c.prepare(tx)?.changed,
            Edit::Note(c) => c.prepare(tx).map(|_| true)?,
            Edit::Rewrite(c) => c.prepare(tx).map(|_| true)?,
            Edit::Unnote(c) => c.prepare(tx).map(|_| true)?,
            Edit::Setup(c) => c.prepare(tx)?.changed,
            Edit::Break(c) => c.prepare(tx)?.changed,
            Edit::Story(c) => c.prepare(tx).map(|_| true)?,
            Edit::Move(c) => c.prepare(tx)?.changed,
            Edit::Field(c) => c.prepare(tx)?.changed,
            Edit::Caption(c) => c.prepare(tx)?.changed,
            Edit::Update(c) => c.prepare(tx)?.changed,
        })
    }
}

/// A random edit of the mix (`n`: the writer's edit count, for unique names).
fn edit(rng: &mut Rng, targets: &[String], writer: u64, n: usize) -> Edit {
    let target = targets[rng.below(targets.len())].clone();
    let other = targets[rng.below(targets.len())].clone();
    let words: Vec<&str> = (0..1 + rng.below(4)).map(|_| WORDS[rng.below(WORDS.len())]).collect();
    let name = format!("W{writer}N{n}");
    let note = format!("fn:{}", 1 + rng.below(3));
    match rng.below(17) {
        0 | 1 => Edit::Set(SetText {
            target: ooxml_word_model::address::Address::from(target),
            text: words.join(" "),
            policy: policy(rng, writer),
        }),
        2 => Edit::Insert(InsertText {
            at: format!("{target}@{}", rng.below(3)).into(),
            text: format!("{} ", words.join(" ")),
            policy: policy(rng, writer),
        }),
        3 => Edit::Bookmark(AddBookmark {
            place: format!("{target}@0:{}", 1 + rng.below(2)),
            name,
        }),
        4 => Edit::Unmark(RemoveBookmark {
            name: format!("W{}N{}", rng.below(4), rng.below(6)),
        }),
        5 => Edit::Link(AddHyperlink {
            range: format!("{target}@0:1").into(),
            url: Some(format!("https://example.com/{name}")),
            anchor: None,
            policy: RevisionPolicy::Untracked,
        }),
        6 => Edit::Note(InsertNote {
            kind: if rng.below(2) == 0 {
                NoteKind::Footnote
            } else {
                NoteKind::Endnote
            },
            at: ooxml_word_model::address::Address::from(format!("{target}@{}", rng.below(2))),
            text: words.join(" "),
            policy: policy(rng, writer),
        }),
        7 => Edit::Rewrite(EditNote {
            note,
            text: words.join(" "),
            policy: policy(rng, writer),
        }),
        8 => Edit::Unnote(DeleteNote {
            note,
            policy: policy(rng, writer),
        }),
        9 => Edit::Setup(SetSection {
            section: ooxml_word_model::address::Address::from("s:body".to_owned()),
            values: SectionValues {
                columns: Some(1 + i64::try_from(rng.below(3)).unwrap()),
                ..SectionValues::default()
            },
            policy: policy(rng, writer),
        }),
        10 => Edit::Break(InsertSectionBreak {
            after: Some(ooxml_word_model::address::Address::from(target)),
            before: None,
            kind: SectionBreakKind::Continuous,
            policy: policy(rng, writer),
        }),
        11 => Edit::Story(SetStoryText {
            section: ooxml_word_model::address::Address::from("s:body".to_owned()),
            story: HeaderFooter {
                part: [HeaderOrFooter::Header, HeaderOrFooter::Footer][rng.below(2)],
                kind: StoryKind::Default,
            },
            text: words.join(" "),
            policy: policy(rng, writer),
        }),
        14..=16 => field_edit(rng, target, writer, &words),
        _ => Edit::Move(MoveBlocks {
            blocks: Moving::Blocks(ooxml_word_model::address::Address::from(target)),
            after: Some(ooxml_word_model::address::Address::from(other)),
            before: None,
            policy: policy(rng, writer),
        }),
    }
}

/// A field edit of the mix: a field or caption inserted (its result counted through the
/// document), or every result updated.
fn field_edit(rng: &mut Rng, target: String, writer: u64, words: &[&str]) -> Edit {
    let today = Day {
        year: 2026,
        month: 11,
        day: 17,
    };
    match 14 + rng.below(3) {
        14 => Edit::Field(InsertField {
            at: ooxml_word_model::address::Address::from(format!("{target}@{}", rng.below(2))),
            instruction: if rng.below(2) == 0 {
                "SEQ Figure \\* ARABIC"
            } else {
                "DATE"
            }
            .to_owned(),
            result: None,
            simple: rng.below(2) == 0,
            policy: policy(rng, writer),
            today,
            layout: None,
            locale: None,
        }),
        15 => Edit::Caption(InsertCaption {
            anchor: target,
            after: rng.below(2) == 0,
            label: "Figure".to_owned(),
            text: words.join(" "),
            policy: policy(rng, writer),
            today,
            layout: None,
        }),
        _ => Edit::Update(UpdateFields {
            ids: None,
            today,
            layout: None,
            locale: None,
        }),
    }
}

fn run(seed: u64, writers: u64, per_writer: usize) -> (u64, u64, usize) {
    let bytes = fixture("generated/ids-and-markup.docx");
    let shared = editor(&bytes);
    let docx = shared.store().snapshot().doc().docx().unwrap();
    let targets: Vec<String> = docx
        .body()
        .unwrap()
        .ids
        .paragraphs()
        .iter()
        .filter(|p| p.path.len() == 2)
        .map(|p| p.id.clone())
        .collect();
    let mut records: Vec<(Seq, Edit, Snapshot<WordDoc>)> = Vec::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..writers)
            .map(|w| {
                let (shared, targets) = (&shared, &targets);
                scope.spawn(move || {
                    let mut rng = Rng(seed ^ (w + 1).wrapping_mul(0x9E37_79B9));
                    let caller = Caller::named(&format!("writer {w}"));
                    (0..per_writer)
                        .filter_map(|n| {
                            let command = edit(&mut rng, targets, w, n);
                            // a refusal (a block a concurrent edit removed, a name taken, an
                            // edit not ported tracked) changes nothing
                            let done = shared.run(&caller, &command).ok()?;
                            done.changed.then(|| (done.version.seq(), command, done.version))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for handle in handles {
            records.extend(handle.join().unwrap());
        }
    });
    records.sort_by_key(|r| r.0);
    let serial = editor(&bytes);
    for (at, command, version) in &records {
        let done = serial.run(&Caller::anonymous(), command).unwrap();
        assert!(done.changed, "seed {seed}: {command:?} changed nothing serially");
        assert_eq!(done.version.seq(), *at, "seed {seed}: commit order");
        assert_eq!(
            written(done.version.doc()),
            written(version.doc()),
            "seed {seed}: the document at version {at} after {command:?}"
        );
    }
    let stats = shared.store().stats();
    let structure = records
        .iter()
        .filter(|r| !matches!(r.1, Edit::Set(_) | Edit::Insert(_)))
        .count();
    (stats.conflicts, stats.exclusive, structure)
}

#[test]
fn concurrent_structure_edits_equal_their_serial_order() {
    let mut structure = 0;
    for seed in [31u64, 32, 33] {
        structure += run(seed, 4, 6).2;
    }
    assert!(structure > 0, "the mix commits structure edits");
}

/// The lane's end gate: sixty seeds of eight writers (run with `--ignored`, in release).
#[test]
#[ignore = "the end gate's long run: cargo test --release -- --ignored"]
fn sixty_seeds_of_eight_writers_structuring() {
    let (mut conflicts, mut exclusive, mut structure) = (0, 0, 0);
    for seed in 300..360u64 {
        let (c, e, s) = run(seed, 8, 6);
        conflicts += c;
        exclusive += e;
        structure += s;
    }
    println!(
        "60 seeds, 8 writers x 6 edits: {structure} structure edits committed; {conflicts} conflicts, \
         {exclusive} exclusive runs"
    );
}

/// An edit that, the first time it is prepared, waits after preparing until it is let go
/// (another commit made in between, deterministically).
struct Paused {
    edit: Edit,
    prepared: std::sync::mpsc::Sender<()>,
    go: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
    first: std::sync::atomic::AtomicBool,
}

impl Command<WordDoc> for Paused {
    type Out = bool;
    type Error = EditError;

    fn validate(&self, doc: &WordDoc) -> Result<(), EditError> {
        self.edit.validate(doc)
    }

    fn prepare(&self, tx: &mut Txn<'_, WordDoc>) -> Result<bool, EditError> {
        let out = self.edit.prepare(tx)?;
        if self.first.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.prepared.send(()).unwrap();
            self.go.lock().unwrap().recv().unwrap();
        }
        Ok(out)
    }
}

/// A step of the history: an edit, or the undo or redo of the step at that version.
enum Step<'a> {
    Edit(&'a Edit),
    Undo(Seq),
    Redo(Seq),
}

/// `step` run on `editor`: the version it made.
fn run_step(editor: &Editor, step: &Step<'_>) -> Snapshot<WordDoc> {
    match step {
        Step::Edit(edit) => editor.store().run(&Caller::anonymous(), *edit).unwrap().version,
        Step::Undo(seq) => editor.store().undo_step(*seq, &KeySet::new()).unwrap().version,
        Step::Redo(seq) => editor.store().redo_step(*seq).unwrap().version,
    }
}

/// `last` prepared on the fixture `name` as the steps `before` leave it, `between`
/// committed before `last` commits; each version the same, byte for byte, as the steps run
/// serially in that order make it.
fn interleaved(name: &str, before: &[Step<'_>], between: &Step<'_>, last: &Edit) {
    let bytes = fixture(name);
    let (shared, serial) = (editor(&bytes), editor(&bytes));
    for step in before {
        assert_eq!(
            written(run_step(&shared, step).doc()),
            written(run_step(&serial, step).doc())
        );
    }
    let (prepared, wait) = std::sync::mpsc::channel();
    let (release, go) = std::sync::mpsc::channel();
    let paused = Paused {
        edit: last.clone(),
        prepared,
        go: std::sync::Mutex::new(go),
        first: std::sync::atomic::AtomicBool::new(true),
    };
    let (first, second) = std::thread::scope(|scope| {
        let handle = scope.spawn(|| shared.store().run(&Caller::named("last"), &paused));
        wait.recv().unwrap();
        let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_step(&shared, between)));
        release.send(()).unwrap();
        (first.unwrap(), handle.join().unwrap().unwrap())
    });
    assert_eq!(
        written(run_step(&serial, between).doc()),
        written(first.doc()),
        "the step between"
    );
    let replayed = serial.store().run(&Caller::anonymous(), last).unwrap();
    assert_eq!(
        written(replayed.version.doc()),
        written(second.version.doc()),
        "{last:?}"
    );
}

fn tracked(author: &str) -> RevisionPolicy {
    RevisionPolicy::Tracked(Tracking {
        author: author.to_owned(),
        date: "2026-11-17T10:00:00Z".to_owned(),
    })
}

/// Seeds 344 and 349: the first tracked edit of the body declares `w16du` on its root; a
/// whole-part rewrite for it, made after the paragraph's revision ids were drawn, kept the
/// ids the snapshot gave (209/210) where a tracked note edit committed in between had
/// taken them, and the serial order gives 211/212. The root's head is written instead.
#[test]
fn a_tracked_edit_rebased_past_another_keeps_the_ids_drawn_where_it_lands() {
    // an untracked edit stamps the document first, as the seeds' earlier edits did
    let stamp = Edit::Set(SetText {
        target: ooxml_word_model::address::Address::from("p:1A2B3C0B".to_owned()),
        text: "Quarter and".to_owned(),
        policy: RevisionPolicy::Untracked,
    });
    let note = Edit::Rewrite(EditNote {
        note: "fn:1".to_owned(),
        text: "beta alpha gamma Quarter".to_owned(),
        policy: tracked("Writer 3"),
    });
    let set = Edit::Set(SetText {
        target: ooxml_word_model::address::Address::from("p:1A2B3C01".to_owned()),
        text: "and alpha".to_owned(),
        policy: tracked("Writer 0"),
    });
    interleaved(
        "generated/ids-and-markup.docx",
        &[Step::Edit(&stamp)],
        &Step::Edit(&note),
        &set,
    );
}

/// History seed 209: a tracked edit prepared where the body's root declares `w16du` (a
/// tracked edit's step, redone) declares nothing; the undo of that redo, committed in
/// between, takes the declaration away, so the edit reads the root's head and is prepared
/// again.
#[test]
fn a_tracked_edit_reads_the_root_declarations_it_relies_on() {
    // an untracked edit stamps the document first, as the seed's earlier edits did
    let stamp = Edit::Set(SetText {
        target: ooxml_word_model::address::Address::from(crate::common::now(
            &fixture("samplelib/sample-long.docx"),
            "p@body/29",
        )),
        text: "gamma 0".to_owned(),
        policy: RevisionPolicy::Untracked,
    });
    let first = Edit::Set(SetText {
        target: ooxml_word_model::address::Address::from(crate::common::now(
            &fixture("samplelib/sample-long.docx"),
            "p@body/0",
        )),
        text: "alpha 3".to_owned(),
        policy: tracked("Writer 3"),
    });
    let set = Edit::Set(SetText {
        target: ooxml_word_model::address::Address::from(crate::common::now(
            &fixture("samplelib/sample-long.docx"),
            "p@body/5",
        )),
        text: "alpha 5".to_owned(),
        policy: tracked("Writer 5"),
    });
    interleaved(
        "samplelib/sample-long.docx",
        &[
            Step::Edit(&stamp),
            Step::Edit(&first),
            Step::Undo(Seq(2)),
            Step::Redo(Seq(2)),
        ],
        &Step::Undo(Seq(4)),
        &set,
    );
}

/// A tracked field's revision ids are drawn where it lands: it writes the annotation ids in
/// use, so an edit that numbered ids past them where it was prepared is prepared again.
#[test]
fn a_tracked_field_writes_the_annotation_ids() {
    let shared = editor(&fixture("generated/ids-and-markup.docx"));
    let field = Edit::Field(InsertField {
        at: ooxml_word_model::address::Address::from("p:1A2B3C0E@0".to_owned()),
        instruction: "DATE".to_owned(),
        result: None,
        simple: false,
        policy: tracked("Writer 1"),
        today: Day {
            year: 2026,
            month: 11,
            day: 17,
        },
        layout: None,
        locale: None,
    });
    let done = shared.store().run(&Caller::anonymous(), &field).unwrap();
    assert!(done.changed);
    assert!(done.writes.contains(&Key::Annotations));
}

/// The footnotes part as written, and the body.
fn notes_and_body(editor: &Editor) -> (String, String) {
    let head = editor.store().snapshot();
    let text = |part: &str| String::from_utf8(head.doc().tree(part).unwrap().unwrap().write()).unwrap();
    (text("word/footnotes.xml"), text("word/document.xml"))
}

/// docx-agent's tracked `move_note`: a reference has one note, so the reference is deleted
/// where it was and a copy of the note, numbered next, goes after it with a new reference
/// at the new place, both insertions; one's own inserted reference goes outright, and the
/// old note with it.
#[test]
fn a_note_moved_while_tracking_deletes_the_reference_and_inserts_a_copy() {
    let editor = editor(&fixture("generated/ids-and-markup.docx"));
    let moved = MoveNote {
        note: "fn:1".to_owned(),
        to: ooxml_word_model::address::Address::from("p:1A2B3C02@1".to_owned()),
        policy: tracked("Writer A"),
    };
    let done = editor.run(&Caller::anonymous(), &moved).unwrap();
    assert_eq!(done.out.id.as_deref(), Some("fn:2"));
    assert_eq!(done.out.created, ["fn:2"]);
    let (notes, body) = notes_and_body(&editor);
    assert!(notes.contains(r#"<w:footnote w:id="1">"#), "the note stays: {notes}");
    let copy = &notes[notes.find(r#"<w:footnote w:id="2">"#).unwrap()..];
    assert!(copy.contains("<w:ins "), "the copy's content inserted: {copy}");
    assert!(body.contains(r#"<w:footnoteReference w:id="2"/>"#));
    let deleted = &body[body.find("<w:del ").unwrap()..];
    assert!(
        deleted.contains(r#"<w:footnoteReference w:id="1"/>"#),
        "the old reference deleted"
    );
    // moved again by its own author: the inserted reference goes outright, with its note
    let again = MoveNote {
        note: "fn:2".to_owned(),
        to: ooxml_word_model::address::Address::from("p:1A2B3C02@3".to_owned()),
        policy: tracked("Writer A"),
    };
    let done = editor.run(&Caller::anonymous(), &again).unwrap();
    assert_eq!(done.out.id.as_deref(), Some("fn:3"));
    let (notes, body) = notes_and_body(&editor);
    assert!(!notes.contains(r#"<w:footnote w:id="2">"#), "{notes}");
    assert!(!body.contains(r#"<w:footnoteReference w:id="2"/>"#));
    assert!(body.contains(r#"<w:footnoteReference w:id="3"/>"#));
}

/// docx-agent's tracked `move_block`: the paragraph stays where it was in `w:moveFrom`, a
/// copy with ids of its own goes where it moves in `w:moveTo`, both between named ranges;
/// the copy's id is the block's from then on.
#[test]
fn a_paragraph_moved_while_tracking_takes_words_move_form() {
    let editor = editor(&fixture("generated/ids-and-markup.docx"));
    let moved = MoveBlocks {
        blocks: Moving::Blocks(ooxml_word_model::address::Address::from("p:1A2B3C02".to_owned())),
        after: Some(ooxml_word_model::address::Address::from("p:1A2B3C0D".to_owned())),
        before: None,
        policy: tracked("Writer A"),
    };
    let done = editor.run(&Caller::anonymous(), &moved).unwrap();
    let copy = done.out.created.first().cloned().unwrap();
    assert_eq!(done.out.moved, std::slice::from_ref(&copy));
    assert!(done.out.renamed.contains(&("p:1A2B3C02".into(), copy.as_str().into())));
    let (_, body) = notes_and_body(&editor);
    let from = body.find("<w:moveFromRangeStart ").unwrap();
    let to = body.find("<w:moveToRangeStart ").unwrap();
    assert!(from < to, "moved down the body");
    let name = |at: usize| {
        body[at..]
            .split("w:name=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_owned()
    };
    assert_eq!(name(from), name(to), "both ends named alike");
    assert!(body[to..].starts_with("<w:moveToRangeStart ") && body.contains("<w:moveTo "));
    let paragraph = format!(r#"w14:paraId="{}""#, copy.trim_start_matches("p:"));
    assert!(body.contains(&paragraph), "the copy holds its id");
}

/// Seed 307: a tracked move takes Word's move form only where a block follows its copy. The
/// block after the stretch (an earlier tracked move's copy) was moved away by a commit made
/// between its prepare and its commit, and the move form decided on the older version was
/// kept, where the serial order deletes and inserts. The move reads the blocks outside its
/// stretch that it looked at, so it is prepared again.
#[test]
fn a_tracked_move_reads_the_block_after_its_stretch() {
    let moved = |block: &str, after: &str, policy: RevisionPolicy| {
        Edit::Move(MoveBlocks {
            blocks: Moving::Blocks(ooxml_word_model::address::Address::from(block.to_owned())),
            after: Some(ooxml_word_model::address::Address::from(after.to_owned())),
            before: None,
            policy,
        })
    };
    // the first paragraph's copy goes after the last; its id is the copy's from then on
    let first = moved("p:1A2B3C01", "p:1A2B3C17", tracked("Writer 3"));
    let away = moved("p:1A2B3C01", "p:16425160", RevisionPolicy::Untracked);
    let last = moved("p:1A2B3C16", "p:1A2B3C17", tracked("Writer 0"));
    interleaved(
        "generated/ids-and-markup.docx",
        &[Step::Edit(&first)],
        &Step::Edit(&away),
        &last,
    );
}

/// docx-agent's `copy_blocks(lists=...)`: a copied list item goes into a new list of its own
/// (`separate`), or into the list before the place when its first level counts as the
/// copied one's (`continue`, `_continued`).
#[test]
fn a_copied_list_item_starts_a_list_or_continues_the_one_before_it() {
    let bytes = fixture("generated/lists-and-styles.docx");
    for (lists, num_id, nums) in [(ListPolicy::Separate, "5", 5), (ListPolicy::Continue, "2", 4)] {
        let editor = editor(&bytes);
        let command = CopyBlocks {
            source: CopySource::Own,
            range: CopyRange::Blocks("p:5A000003".to_owned()),
            at: "after:p:5A000008".into(),
            policy: RevisionPolicy::Untracked,
            styles: StylePolicy::UseDestination,
            style_map: Vec::new(),
            unmapped: UnmappedPolicy::Import,
            lists,
            bookmarks: BookmarkPolicy::Rename,
        };
        let out = editor.store().run(&Caller::anonymous(), &command).unwrap().out;
        let made = out.blocks[0].trim_start_matches("p:").to_owned();
        let head = editor.store().snapshot();
        let text = |part: &str| String::from_utf8(head.doc().tree(part).unwrap().unwrap().write()).unwrap();
        let body = text("word/document.xml");
        let at = body.find(&format!("w14:paraId=\"{made}\"")).unwrap();
        let copy = &body[at..at + body[at..].find("</w:p>").unwrap()];
        assert!(
            copy.contains(&format!("<w:numId w:val=\"{num_id}\"/>")),
            "{lists:?}: {copy}"
        );
        assert_eq!(text("word/numbering.xml").matches("<w:num ").count(), nums, "{lists:?}");
    }
}

/// docx-agent's importer (`_relationships`, `copy_part`, `_drawing_ids`): a picture copied
/// from the document itself, twice, names the relationship it had (one of that type to that
/// part reused), its picture found by its bytes (never copied again), and a drawing number
/// past every one the document has and had each time.
#[test]
fn a_copied_picture_reuses_its_part_and_takes_a_new_drawing_number() {
    let bytes = fixture("generated/lists-and-styles.docx");
    let editor = editor(&bytes);
    let parts_before = editor.store().snapshot().doc().package().part_names();
    let command = CopyBlocks {
        source: CopySource::Own,
        range: CopyRange::Blocks("p:5A00000D".to_owned()),
        at: "end".into(),
        policy: RevisionPolicy::Untracked,
        styles: StylePolicy::UseDestination,
        style_map: Vec::new(),
        unmapped: UnmappedPolicy::Import,
        lists: ListPolicy::Separate,
        bookmarks: BookmarkPolicy::Rename,
    };
    for _ in 0..2 {
        editor.store().run(&Caller::anonymous(), &command).unwrap();
    }
    let head = editor.store().snapshot();
    assert_eq!(head.doc().package().part_names(), parts_before, "no part added");
    let body = String::from_utf8(head.doc().tree("word/document.xml").unwrap().unwrap().write()).unwrap();
    let numbers: Vec<&str> = body
        .split("<wp:docPr id=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect();
    assert_eq!(numbers.len(), 3, "{numbers:?}");
    let mut distinct = numbers.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), 3, "each drawing its own number: {numbers:?}");
    let embeds: Vec<&str> = body
        .split("r:embed=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect();
    assert!(embeds.windows(2).all(|w| w[0] == w[1]), "one relationship: {embeds:?}");
}

/// The occurrences of `needle` in part `name` of `snapshot` (none without the part).
fn count_in(snapshot: &Snapshot<WordDoc>, name: &str, needle: &str) -> usize {
    snapshot.doc().tree(name).unwrap().map_or(0, |tree| {
        String::from_utf8(tree.write()).unwrap().matches(needle).count()
    })
}

/// A copy of block `block` of fixture `name` from the document itself, to the end: the
/// snapshots before and after, and what it reported.
fn copy_own(name: &str, block: &str) -> (Snapshot<WordDoc>, Snapshot<WordDoc>, ooxml_word_edit::BlocksCopied) {
    let editor = editor(&fixture(name));
    let before = editor.store().snapshot();
    let command = CopyBlocks {
        source: CopySource::Own,
        range: CopyRange::Blocks(block.to_owned()),
        at: "end".into(),
        policy: RevisionPolicy::Untracked,
        styles: StylePolicy::UseDestination,
        style_map: Vec::new(),
        unmapped: UnmappedPolicy::Import,
        lists: ListPolicy::Separate,
        bookmarks: BookmarkPolicy::Rename,
    };
    let out = editor.store().run(&Caller::anonymous(), &command).unwrap().out;
    (before, editor.store().snapshot(), out)
}

/// docx-agent's importer (`_notes`): a paragraph holding a footnote, copied from the
/// document itself, brings a new note, its reference numbered as it, its paragraphs new.
#[test]
fn a_copied_footnote_comes_with_its_block() {
    let (before, head, out) = copy_own("generated/own-tracked-note.docx", "p:7F100002");
    let notes = "word/footnotes.xml";
    assert_eq!(
        count_in(&head, notes, "<w:footnote "),
        count_in(&before, notes, "<w:footnote ") + 1
    );
    let note = out
        .copied
        .iter()
        .find(|(old, _)| old.starts_with("fn:"))
        .expect("a note copied");
    let body = String::from_utf8(head.doc().tree("word/document.xml").unwrap().unwrap().write()).unwrap();
    let number = note.1.trim_start_matches("fn:");
    assert!(body.contains(&format!("w:id=\"{number}\"/>")), "{note:?}");
    assert!(
        out.created.iter().any(|c| c.starts_with("footnotes/p:")),
        "{:?}",
        out.created
    );
}

/// docx-agent's importer (`_comments`): a paragraph holding a comment, copied from the
/// document itself, brings a new comment (its markers on the next annotation id) with an
/// entry in each modern comment part.
#[test]
fn a_copied_comment_comes_with_its_block() {
    let (before, head, out) = copy_own("generated/pilot/agreement-summary.docx", "p:3B212964");
    let comments = |s: &Snapshot<WordDoc>| count_in(s, "word/comments.xml", "<w:comment ");
    assert!(comments(&head) > comments(&before));
    for (part, needle) in [
        ("word/commentsExtended.xml", "<w15:commentEx "),
        ("word/commentsIds.xml", "<w16cid:commentId "),
    ] {
        assert_eq!(
            count_in(&head, part, needle),
            comments(&head),
            "{part}: an entry per comment"
        );
    }
    let comment = out
        .copied
        .iter()
        .find(|(old, _)| old.starts_with("comment#"))
        .expect("a comment copied");
    let body = String::from_utf8(head.doc().tree("word/document.xml").unwrap().unwrap().write()).unwrap();
    let id = comment.1.trim_start_matches("comment#");
    assert!(
        body.contains(&format!("<w:commentRangeStart w:id=\"{id}\"/>")),
        "{comment:?}"
    );
}

/// docx-agent's importer (`_bookmarks_in`): a bookmark copied from the document itself is
/// renamed (its name is taken), with a warning, on the next annotation id; the copy's link
/// to it follows the rename, the original's does not.
#[test]
fn a_copied_bookmark_is_renamed_and_its_link_follows() {
    let (before, head, out) = copy_own("generated/lists-and-styles.docx", "p:5A00000B..p:5A00000C");
    let body = "word/document.xml";
    assert_eq!(count_in(&before, body, "w:name=\"target_1\""), 0);
    assert_eq!(
        count_in(&head, body, "<w:bookmarkStart w:id=\"1\" w:name=\"target_1\"/>"),
        1
    );
    assert_eq!(count_in(&head, body, "<w:bookmarkEnd w:id=\"1\"/>"), 1);
    assert_eq!(
        count_in(&head, body, "w:name=\"target\""),
        1,
        "the original keeps its name"
    );
    assert_eq!(count_in(&head, body, "w:anchor=\"target_1\""), 1);
    assert_eq!(count_in(&head, body, "w:anchor=\"target\""), 1);
    assert!(
        out.warnings
            .contains(&"bookmark 'target' renamed 'target_1': the destination has one".to_owned()),
        "{:?}",
        out.warnings
    );
}

/// docx-agent's importer (`_control_ids`, `copy_blocks`' top blocks): a block-level content
/// control copied from the document itself takes an id no control has (its id is taken),
/// and is a top-level block of its own, named by its new id.
#[test]
fn a_copied_block_control_takes_a_new_id_and_is_a_block_of_its_own() {
    let (_, head, out) = copy_own("generated/controls.docx", "cc:311");
    let pair = |old: &str| out.copied.iter().find(|(o, _)| o == old).map(|(_, n)| n.clone());
    let new = pair("sdt#311").expect("the control's id changed");
    assert_ne!(new, "sdt#311");
    let number = new.trim_start_matches("sdt#");
    assert_eq!(out.blocks, vec![format!("cc:{number}")]);
    assert_eq!(out.id.as_deref(), Some(format!("cc:{number}").as_str()));
    assert_eq!(pair("cc:311"), Some(format!("cc:{number}")));
    assert_eq!(
        count_in(&head, "word/document.xml", &format!("<w:id w:val=\"{number}\"/>")),
        1
    );
}
