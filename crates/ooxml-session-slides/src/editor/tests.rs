//! A deck edit committed through the store (a made-up edit, test-only: no tool is served by
//! it): one step per edit, the shape it mutates stamped on its first mutation, the ids it
//! draws kept by the ledger through undo, a refusal keeping nothing, and in a host's batch
//! the edits run in the batch's transaction, each op reading the one before it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_opc::{Limits, Package};
use ooxml_session::{OpRan, Stored, StoredDoc};
use ooxml_slides::{LedgerKey, PartModels, ShapeIndex};
use ooxml_store::{Clock, StoreConfig, TxnOwner};
use ooxml_tools_slides::Working;
use serde_json::json;

const DECK: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";
const TITLE: &str = "1";

struct Still;
impl Clock for Still {
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}

fn stored() -> Stored<DeckDoc> {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    Stored::new(Store::new(
        DeckDoc::opened(package),
        StoreConfig::default(),
        Arc::new(Still),
    ))
}

/// The made-up edit: the title is about to change (stamped), and `draw` new shape ids are
/// drawn on the slide; refused after that where `refuse`.
struct Touch {
    draw: usize,
    refuse: bool,
}

impl DeckEdit for Touch {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        working.mutating(SLIDE, TITLE)?;
        let ids = working.new_shape_ids(&LedgerKey::Slide(256), SLIDE, self.draw)?;
        if self.refuse {
            return Err(ToolError::internal("asked to refuse", "test"));
        }
        Ok(json!(ids))
    }
}

fn touch(draw: usize) -> Touch {
    Touch { draw, refuse: false }
}

fn editor<'a>(
    stored: &'a Stored<DeckDoc>,
    models: &'a DeckReads,
    caller: &'a Caller,
    made: &'a Mutex<Option<Box<dyn Any + Send>>>,
    txn: Option<&'a dyn OpTxn>,
) -> CallEditor<'a> {
    CallEditor {
        store: stored.store(),
        decks: models,
        caller,
        txn,
        made,
    }
}

fn models() -> DeckReads {
    DeckReads::new(Arc::new(PartModels::standalone()), ooxml_base::VERSION_CACHE_BYTES)
}

fn made_of(made: &Mutex<Option<Box<dyn Any + Send>>>) -> Option<Made> {
    made.lock()
        .unwrap()
        .as_ref()
        .and_then(|m| m.downcast_ref::<Made>())
        .cloned()
}

fn stamped(doc: &DeckDoc) -> bool {
    let bytes = doc.package().read(SLIDE).unwrap().unwrap();
    String::from_utf8_lossy(&bytes).contains(r#"val="1"/></a:ext></a:extLst>"#)
}

#[test]
fn an_edit_is_one_step_its_shape_stamped_and_its_draws_kept_through_undo() {
    let stored = stored();
    let (models, caller, made) = (models(), Caller::named("w"), Mutex::new(None));
    let opened = stored.head();
    assert!(!stamped(opened.doc()), "a deck is never stamped on open");
    let edited = editor(&stored, &models, &caller, &made, None).run(&touch(2)).unwrap();
    assert!(edited.changed);
    // the slide's shapes are 1 to 6
    assert_eq!(edited.out, json!([7, 8]));
    let head = stored.head();
    assert!(stamped(head.doc()));
    let index = ShapeIndex::of_part(head.doc().package().tree(SLIDE).unwrap().unwrap().root());
    assert!(index.find(TITLE).is_some(), "stamped with the id it had");
    let made = made_of(&made).unwrap();
    assert_eq!(made.before.seq(), opened.seq());
    assert_eq!((made.first.seq(), made.last.seq()), (head.seq(), head.seq()));
    assert!(!made.batch);
    // the step taken back: the stamp goes, the ids handed out stay taken
    stored.store().undo().unwrap();
    assert!(!stamped(stored.head().doc()));
    let again = Mutex::new(None);
    let edited = editor(&stored, &models, &caller, &again, None).run(&touch(1)).unwrap();
    assert_eq!(edited.out, json!([9]));
}

#[test]
fn a_second_edit_of_the_call_goes_on_from_the_first_and_a_refusal_keeps_only_its_draws() {
    let stored = stored();
    let (models, caller, made) = (models(), Caller::named("w"), Mutex::new(None));
    let opened = stored.head();
    let editing = editor(&stored, &models, &caller, &made, None);
    editing.run(&touch(1)).unwrap();
    let refused = editing.run(&Touch { draw: 1, refuse: true });
    assert_eq!(refused.unwrap_err().to_json()["message"], json!("asked to refuse"));
    editing.run(&touch(1)).unwrap();
    let made = made_of(&made).unwrap();
    assert_eq!(made.before.seq(), opened.seq());
    assert_eq!(made.last.seq(), stored.head().seq());
    assert_eq!(
        made.last.doc().seen().added().shapes[&LedgerKey::Slide(256)].len(),
        9,
        "1 to 9"
    );
    assert!(made.first.seq() < made.last.seq());
    // the refused edit's draw stays drawn (0.1: an id a refused call drew stays taken), with
    // no step: the next edit was handed the id after it
    assert_eq!(stored.store().listed().steps.len(), 2, "two steps");
    let ids = made.last.doc().seen().added().shapes[&LedgerKey::Slide(256)].clone();
    assert!(ids.contains(&7) && ids.contains(&8) && ids.contains(&9));
}

#[test]
fn in_a_hosts_batch_the_edits_run_in_its_transaction_and_publish_once() {
    let stored = stored();
    let (models, caller) = (models(), Caller::named("w"));
    let owner = TxnOwner::new(1);
    let opened = stored.head();
    stored.open_group(owner).unwrap();
    let attempt = Mutex::new(None);
    let mut outs = Vec::new();
    let mut mades = Vec::new();
    for _ in 0..2 {
        let made = Mutex::new(None);
        let ran = stored
            .in_group(owner, &attempt, &mut |txn| {
                let out = editor(&stored, &models, &caller, &made, Some(txn)).run(&touch(1));
                outs.push(out.unwrap().out);
                OpRan::Applied
            })
            .unwrap();
        assert_eq!(ran, OpRan::Applied);
        mades.push(made_of(&made).unwrap());
    }
    // the second op read what the first left; nothing is published until the batch commits
    assert_eq!(outs, [json!([7]), json!([8])]);
    assert_eq!(stored.head().seq(), opened.seq());
    assert!(mades.iter().all(|m| m.batch));
    assert!(stamped(mades[1].before.doc()), "the second op went on from the first");
    let (_, number) = stored.commit_group(owner, &caller).unwrap().unwrap();
    assert_eq!(number, 1, "one step");
    assert!(stamped(stored.head().doc()));
}

/// The decks read of a deck's versions are kept within their byte budget, the oldest let
/// go first, and a version kept reads as the deck it is.
#[test]
fn deck_reads_keep_the_newest_versions_within_their_budget() {
    let stored = stored();
    let (models, caller, made) = (models(), Caller::named("w"), Mutex::new(None));
    let opened = stored.head();
    editor(&stored, &models, &caller, &made, None).run(&touch(1)).unwrap();
    let edited = stored.head();
    let one = models.of(&opened).unwrap().weight();
    let reads = DeckReads::new(Arc::new(PartModels::standalone()), one as u64);
    let first = reads.of(&opened).unwrap();
    assert_eq!(reads.kept(), (1, one));
    let again = reads.of(&opened).unwrap();
    assert!(std::ptr::eq(first.slides().as_ptr(), again.slides().as_ptr()), "kept");
    reads.of(&edited).unwrap();
    assert_eq!(reads.kept().0, 1, "the opened version let go for the edited one");
    let none = DeckReads::new(Arc::new(PartModels::standalone()), 0);
    none.of(&opened).unwrap();
    assert_eq!(none.kept(), (0, 0), "a read past the budget is not kept");
}
