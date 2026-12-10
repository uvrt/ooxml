//! The seen-id ledger as the store keeps it (main's ruling 2026-12-02): only published draws
//! are kept; undo and redo carry it; an op taken back, or a batch refused as a whole, keeps
//! nothing; concurrent writers equal their serial order.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_opc::Limits;
use ooxml_session::PartContent;
use ooxml_slides::Deck;
use ooxml_store::{Batch, Caller, Clock, Command, Error, StoreConfig, Txn};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const DECK: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";
const LAYOUT: &str = "ppt/slideLayouts/slideLayout1.xml";

struct Still;
impl Clock for Still {
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}

fn store() -> Store<DeckDoc> {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    Store::new(DeckDoc::opened(package), StoreConfig::default(), Arc::new(Still))
}

#[derive(Debug)]
enum Refused {
    Store(#[expect(dead_code, reason = "read in a failing test's message only")] Error<DeckDoc>),
    Asked,
}

impl From<Error<DeckDoc>> for Refused {
    fn from(error: Error<DeckDoc>) -> Self {
        Refused::Store(error)
    }
}

/// What a draw is on: a slide's shape ids, a layout's, or a slide id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    Slide,
    Layout,
    SlideId,
}

/// Draw `count` ids on `on` and write a part of its own (a step with content), refusing
/// after the draw where `refuse`.
#[derive(Debug, Clone)]
struct Draw {
    on: On,
    count: usize,
    refuse: bool,
}

impl Draw {
    fn new(on: On, count: usize) -> Draw {
        Draw {
            on,
            count,
            refuse: false,
        }
    }
}

impl Command<DeckDoc> for Draw {
    type Out = Vec<u64>;
    type Error = Refused;

    fn validate(&self, _doc: &DeckDoc) -> Result<(), Refused> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, DeckDoc>) -> Result<Vec<u64>, Refused> {
        let doc = tx.doc().clone();
        let deck = Deck::read(doc.package().clone()).unwrap();
        let (ids, seen, part) = match self.on {
            On::SlideId => {
                tx.read(DeckKey::SlideIds);
                tx.read(DeckKey::Part(deck.presentation().to_owned()));
                let tree = doc.package().tree(deck.presentation()).unwrap().unwrap();
                let in_use = ooxml_slides::slide_ids_in(tree.root());
                let (id, seen) = doc.seen().next_slide_id(&in_use).unwrap().unwrap();
                (vec![u64::from(id)], seen, deck.presentation().to_owned())
            }
            On::Slide | On::Layout => {
                let (key, part) = if self.on == On::Slide {
                    (LedgerKey::Slide(256), SLIDE)
                } else {
                    (LedgerKey::Part(LAYOUT.to_owned()), LAYOUT)
                };
                tx.read(DeckKey::Seen(key.clone()));
                tx.read(DeckKey::Part(part.to_owned()));
                let index = deck.shape_index(part).unwrap();
                let (ids, seen) = doc.seen().next_shape_ids(&key, &index, self.count).unwrap();
                (ids, seen, part.to_owned())
            }
        };
        tx.write(DeckChange::Seen(seen))?;
        // the part the ids went into, changed (its bytes as they were, put again)
        let bytes = doc.package().read(&part).unwrap().unwrap();
        tx.write(DeckChange::Part(PartChange::Put {
            part,
            content: PartContent::Bytes(bytes),
        }))?;
        if self.refuse {
            return Err(Refused::Asked);
        }
        Ok(ids)
    }

    fn read_refusal(&self, _tx: &mut Txn<'_, DeckDoc>) {}
}

fn draw(store: &Store<DeckDoc>, on: On, count: usize) -> Vec<u64> {
    store.run(&Caller::named("w"), &Draw::new(on, count)).unwrap().out
}

#[test]
fn undo_and_redo_keep_every_id_handed_out() {
    let store = store();
    let first = draw(&store, On::Slide, 2);
    let slide = draw(&store, On::SlideId, 1);
    store.undo().unwrap();
    store.undo().unwrap();
    // both steps undone: their ids stay taken
    let after_undo = draw(&store, On::Slide, 1);
    assert_eq!(after_undo, [first[1] + 1]);
    assert_eq!(draw(&store, On::SlideId, 1), [slide[0] + 1]);
    // the head's ledger is carried into undo's and redo's versions alike
    store.undo().unwrap();
    store.undo().unwrap();
    store.redo().unwrap();
    assert_eq!(draw(&store, On::Slide, 1), [after_undo[0] + 1]);
}

#[test]
fn an_op_taken_back_in_a_batch_that_goes_on_keeps_nothing() {
    let store = store();
    let refused = Draw {
        refuse: true,
        ..Draw::new(On::Slide, 1)
    };
    let batch = Batch::new(vec![refused, Draw::new(On::Layout, 1)]);
    let out = store.run(&Caller::named("w"), &batch).unwrap().out;
    assert!(matches!(out[0], Err(Refused::Asked)));
    // the refused op's id was in no reply: the next draw may give it
    let first = store.snapshot();
    let taken = first
        .doc()
        .seen()
        .shape_ids_taken(
            &LedgerKey::Slide(256),
            &Deck::read(first.doc().package().clone())
                .unwrap()
                .shape_index(SLIDE)
                .unwrap(),
        )
        .unwrap();
    let lowest = (2..).find(|id| !taken.contains(id)).unwrap();
    assert_eq!(draw(&store, On::Slide, 1), [lowest]);
}

#[test]
fn a_batch_refused_as_a_whole_keeps_nothing() {
    let store = store();
    let before = store.snapshot();
    let refused = Draw {
        refuse: true,
        ..Draw::new(On::Slide, 1)
    };
    let batch = Batch::atomic(vec![Draw::new(On::Slide, 1), refused]);
    assert!(store.run(&Caller::named("w"), &batch).is_err());
    assert_eq!(store.snapshot().seq(), before.seq());
    // as 0.1 (test_an_id_a_rolled_back_call_handed_out_stays_taken): the first op's id again
    let index = Deck::read(before.doc().package().clone())
        .unwrap()
        .shape_index(SLIDE)
        .unwrap();
    let (expected, _) = before
        .doc()
        .seen()
        .next_shape_ids(&LedgerKey::Slide(256), &index, 1)
        .unwrap();
    assert_eq!(draw(&store, On::Slide, 1), expected);
}

/// What a writer's commit made: its version, the command, the ids it returned and the ledger.
type Made = (u64, Draw, Vec<u64>, Seen);

/// The ledger at a version, as a comparable value.
fn ledger(doc: &DeckDoc) -> Seen {
    doc.seen().added().clone()
}

#[test]
fn concurrent_writers_equal_their_serial_order() {
    for seed in 0..6u64 {
        let store = Arc::new(store());
        let made: Arc<Mutex<Vec<Made>>> = Arc::default();
        std::thread::scope(|scope| {
            for writer in 0..4u64 {
                let (store, made) = (Arc::clone(&store), Arc::clone(&made));
                scope.spawn(move || {
                    let mut state = seed.wrapping_mul(31).wrapping_add(writer).wrapping_add(1);
                    for _ in 0..12 {
                        state ^= state << 13;
                        state ^= state >> 7;
                        state ^= state << 17;
                        let on = [On::Slide, On::Layout, On::SlideId][(state % 3) as usize];
                        let command = Draw::new(on, 1 + (state as usize >> 3) % 3);
                        let done = store.run(&Caller::named(&format!("w{writer}")), &command).unwrap();
                        let seen = ledger(done.version.doc());
                        made.lock()
                            .unwrap()
                            .push((done.version.seq().0, command, done.out, seen));
                    }
                });
            }
        });
        let mut made = made.lock().unwrap().clone();
        made.sort_by_key(|(seq, ..)| *seq);
        // the same commands one at a time in commit order: the same ids, the same ledger at
        // every version
        let serial = self::store();
        let mut drawn: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        for (seq, command, out, seen) in &made {
            let done = serial.run(&Caller::named("s"), command).unwrap();
            assert_eq!(&done.out, out, "seed {seed} at {seq}");
            assert_eq!(&ledger(done.version.doc()), seen, "seed {seed} at {seq}");
            drawn.entry(format!("{:?}", command.on)).or_default().extend(out);
        }
        // and no id was handed out twice on one slide, layout or slide list
        for (on, ids) in drawn {
            let mut unique = ids.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(unique.len(), ids.len(), "seed {seed}: {on} {ids:?}");
        }
    }
}

/// A relationships part written whole writes each part it relates to as referenced (put,
/// restored, as bytes too); a removal or another part's write references nothing; two
/// versions agree on a part referenced only where the same parts relate to it.
#[test]
fn a_relationships_part_written_writes_what_it_relates_to_as_referenced() {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let rels = "ppt/slides/_rels/slide1.xml.rels";
    let image = "ppt/media/image1.png".to_owned();
    let written = |change: &DeckChange| {
        let mut keys = KeySet::new();
        DeckDoc::written(change, &mut keys);
        keys
    };
    let put = DeckChange::Part(PartChange::Put {
        part: rels.to_owned(),
        content: PartContent::Tree(package.tree(rels).unwrap().unwrap()),
    });
    let bytes = DeckChange::Part(PartChange::Put {
        part: rels.to_owned(),
        content: PartContent::Bytes(package.read(rels).unwrap().unwrap()),
    });
    let restored = DeckChange::Part(PartChange::Restore {
        part: rels.to_owned(),
        from: package.clone(),
    });
    for change in [&put, &bytes, &restored] {
        let keys = written(change);
        assert!(keys.contains(&DeckKey::Referenced(image.clone())), "{change:?}");
        assert!(keys.contains(&DeckKey::Referenced(LAYOUT.to_owned())), "{change:?}");
    }
    let removed = DeckChange::Part(PartChange::Remove { part: rels.to_owned() });
    let slide = DeckChange::Part(PartChange::Put {
        part: SLIDE.to_owned(),
        content: PartContent::Tree(package.tree(SLIDE).unwrap().unwrap()),
    });
    for change in [&removed, &slide] {
        let keys = written(change).keys().unwrap().clone();
        assert!(!keys.iter().any(|k| matches!(k, DeckKey::Referenced(_))), "{change:?}");
    }
    // the slide no longer relating to the image: the versions disagree on it alone
    let without = package.without(rels).unwrap();
    let (a, b) = (DeckDoc::opened(package), DeckDoc::opened(without));
    assert!(!a.agrees(&b, &KeySet::of([DeckKey::Referenced(image)])));
    assert!(a.agrees(&b, &KeySet::of([DeckKey::Referenced("ppt/none.xml".to_owned())])));
}
