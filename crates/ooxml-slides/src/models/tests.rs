#![allow(clippy::unwrap_used)]

use super::newest::{Newest, BYTES, IN_DECK, PER_PART};
use super::*;
use crate::{Deck, PartKind};
use ooxml_derive::Limit;
use ooxml_opc::{Limits, PartIdentity};
use ooxml_xml::owned::Owned;

/// A made-up deck of one slide.
const DECK: &[u8] = include_bytes!("../../tests/fixtures/authoring-integration.pptx");

/// A deck whose reads are counted against the budget handed back, which holds everything.
fn deck() -> (Deck, Arc<Limit>, String) {
    let budget = Arc::new(Limit::new(usize::MAX));
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let deck = Deck::read_with(package, Arc::new(PartModels::new(budget.clone()))).unwrap();
    let slide = deck.slides().first().unwrap().part.clone();
    (deck, budget, slide)
}

/// `deck` with its slide named `name`: an edit's version, the slide's tree anew.
fn renamed(deck: &Deck, slide: &str, name: &str) -> Deck {
    let tree = deck.package().tree(slide).unwrap().unwrap();
    let mut root = Owned::open(tree.root());
    root.set_attr("made", name);
    let tree = tree.with_root(Arc::new(root.close()));
    Deck::read_from(deck.package().with_tree(slide, tree).unwrap(), deck).unwrap()
}

fn read(deck: &Deck, slide: &str) -> Arc<SlidePart> {
    deck.shape_index(slide).unwrap();
    deck.slide_part(slide).unwrap().unwrap()
}

/// As many contents of the slide as were made are read; the newest and [`PER_PART`] stay,
/// counted by their size, and the parts no edit wrote are read once.
#[test]
fn edits_leave_the_newest_contents_of_a_part_and_no_more() {
    let (mut deck, budget, slide) = deck();
    let layout = deck.slides().first().unwrap().layout.clone().unwrap();
    let kept_layout = deck.layout(&layout).unwrap().unwrap();
    let opened = (deck.clone(), read(&deck, &slide));
    let (one, counted) = (deck.models().kept(), budget.used());
    let mut versions = vec![deck.clone()];
    for k in 0..60 {
        deck = renamed(&deck, &slide, &format!("edit {k}"));
        read(&deck, &slide);
        versions.push(deck.clone());
        assert!(deck.models().kept() <= one + 2 * PER_PART, "edit {k}");
    }
    assert_eq!(
        deck.models().kept(),
        one + 2 * PER_PART,
        "a model and the ids of each content"
    );
    let xml = deck.package().read(&slide).unwrap().unwrap().len();
    let each = (budget.used() - counted) / PER_PART;
    assert!(
        each > xml / 2 && each < xml * 2,
        "an edited slide counts {each}, its XML {xml}"
    );
    assert!(Arc::ptr_eq(&kept_layout, &deck.layout(&layout).unwrap().unwrap()));
    // back through the versions, as undo and a reader of an old one go: read again, the
    // same, and as few kept
    for version in versions.iter().rev() {
        read(version, &slide);
        assert_eq!(version.models().kept(), one + 2 * PER_PART);
    }
    let again = read(&opened.0, &slide);
    assert_eq!(*again, *opened.1);
}

/// Every edited content asked for in turn, the last [`PER_PART`] and the newest are answered
/// from what is kept, and one a reader holds stays the reader's when it is let go.
#[test]
fn the_contents_kept_are_those_asked_for_last() {
    let (first, _, slide) = deck();
    let versions: Vec<Deck> = (0..=PER_PART + 1)
        .map(|k| renamed(&first, &slide, &k.to_string()))
        .collect();
    let reads: Vec<_> = versions.iter().map(|v| read(v, &slide)).collect();
    for (version, model) in versions.iter().zip(&reads).skip(1).rev() {
        assert!(Arc::ptr_eq(model, &read(version, &slide)));
    }
    let (oldest, held) = (versions.first().unwrap(), reads.first().unwrap());
    let again = read(oldest, &slide);
    assert!(!Arc::ptr_eq(held, &again), "let go, read again");
    assert_eq!(**held, *again);
}

/// Contents of parts of no deck: `count` trees.
fn contents(count: usize) -> Vec<PartIdentity> {
    let (deck, _, slide) = deck();
    let made = (0..count).map(|k| renamed(&deck, &slide, &k.to_string()));
    made.map(|d| d.package().part(&slide).unwrap().identity()).collect()
}

#[test]
fn a_deck_keeps_so_many_superseded_contents_of_all_its_parts_and_so_many_bytes() {
    let parts = IN_DECK + 4;
    let made = contents(parts * 2);
    let mut newest = Newest::default();
    let mut gone = Vec::new();
    for (k, content) in made.iter().enumerate() {
        gone.extend(newest.asked(&format!("slide{}", k % parts), content, |_| 1));
    }
    assert_eq!(gone, made.get(..4).unwrap(), "the first asked for go first");

    let mut newest = Newest::default();
    for content in made.iter().take(3) {
        // past the bytes alone: the content before the newest stays whatever it counts
        let gone = newest.asked("slide", content, |_| BYTES + 1);
        assert!(gone.len() <= 1);
        assert!(!gone.contains(content));
    }
    let gone = newest.asked("slide", made.get(3).unwrap(), |_| BYTES + 1);
    assert_eq!(gone, made.get(1..2).unwrap());
}

/// A copied slide shares its content with the slide it was made of: let go for the one, it
/// is still the other's newest.
#[test]
fn a_content_that_is_another_parts_newest_stays() {
    let made = contents(PER_PART + 3);
    let mut newest = Newest::default();
    let shared = made.first().unwrap();
    newest.asked("copy", shared, |_| 1);
    let gone: Vec<_> = made.iter().flat_map(|c| newest.asked("slide", c, |_| 1)).collect();
    assert_eq!(gone, made.get(1..2).unwrap(), "not the shared one");
}

/// What the budget let go is not named any more, so nothing holds its content.
#[test]
fn a_spent_budget_still_answers_and_holds_no_content_it_let_go() {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let deck = Deck::read_with(package, Arc::new(PartModels::within(1))).unwrap();
    let slide = deck.slides().first().unwrap().part.clone();
    let edited = renamed(&deck, &slide, "edited");
    assert_eq!(*read(&edited, &slide), *read(&deck, &slide));
    assert_eq!(deck.models().kept(), 0);
    assert_eq!(deck.kind_of(&slide), Some(PartKind::Slide));
}
