//! `ppt_follow_sample` where the revision is another slide than the one the copies were made
//! from: a duplicate of it, the old version staying in the sample deck (made-up data, main's
//! ruling `follow-revision-duplicate-2026-12-25`). The sample deck is `d2`, the copies' `d1`.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_follow::{ok, on, package, save, with_record, DECK};
use crate::slides_follow_boxes::{bars, box_of, duplicate, kept, local_ids, own_widths, pasted, rect, set};
use crate::slides_host::{call, session};
use ooxml_host::HostSession;
use ooxml_session::{DocId, DocKind};
use ooxml_slides::provenance::tags::slide_value;
use ooxml_slides::sample_colours::{copied, records, Sample, LIMIT, SAMPLE_TAG};
use ooxml_slides::sample_origins::{origins, ORIGINS};
use ooxml_slides::Deck;
use serde_json::{json, Value};

/// `samples` open as `d2` beside the deck of `copies` copies of its slide 258 (slides 259 on),
/// whose shapes are `items`; their ids.
fn decks(items: &Value, copies: usize) -> (HostSession, Vec<String>) {
    let s = session(DECK);
    open(&s, DECK.to_vec());
    let made = ok(
        &s,
        "ppt_add_shape",
        json!({"doc": "d2", "slide": "s:258", "items": items}),
    );
    for _ in 0..copies {
        import(&s, "s:258");
    }
    (s, local_ids(&made))
}

fn open(s: &HostSession, deck: Vec<u8>) {
    s.open(deck.into(), DocKind::Pptx, "samples.pptx").unwrap();
}

fn import(s: &HostSession, slide: &str) {
    ok(
        s,
        "ppt_manage_slides",
        json!({"action": "import", "slide": slide, "source_doc": "d2"}),
    );
}

fn chip() -> Value {
    json!([
        rect("Chip", [40.0, 100.0, 60.0, 20.0]),
        rect("Label", [40.0, 140.0, 90.0, 20.0])
    ])
}

/// The duplicate made of `slide` of `doc`.
fn duplicated(s: &HostSession, doc: &str, slide: &str) -> String {
    let arguments = json!({"doc": doc, "action": "duplicate", "slide": slide});
    let made = ok(s, "ppt_manage_slides", arguments);
    made["created"][0].as_str().unwrap().to_owned()
}

/// The shape `id` of `slide` of `doc` changed.
fn change(s: &HostSession, doc: &str, slide: &str, id: &str, mut change: Value) {
    change["target"] = json!(format!("{}.{id}", &slide[2..]));
    ok(s, "ppt_set_shape", json!({"doc": doc, "items": [change]}));
}

fn saved(s: &HostSession, doc: &str) -> Vec<u8> {
    s.save(&DocId::parse(doc).unwrap()).unwrap().data
}

/// The copies `d1` made to follow `sample` of `doc`, with `more`.
fn arguments(doc: &str, sample: &str, more: Value) -> Value {
    let mut arguments = json!({"doc": "d1", "sample": sample, "sample_doc": doc});
    for (key, value) in more.as_object().unwrap() {
        arguments[key] = value.clone();
    }
    arguments
}

fn follow(s: &HostSession, doc: &str, sample: &str, more: Value) -> Value {
    ok(s, "ppt_follow_sample", arguments(doc, sample, more))
}

fn x_of(s: &HostSession, slide: u32, id: &str) -> f64 {
    box_of(s, slide, id)[0]
}

/// The revision (the sample itself, or a duplicate) moves the chip from 40 to 300; the sample
/// deck is still open, or saved and opened again.
fn moved_on(duplicate: bool, again: bool) {
    let (s, ids) = decks(&chip(), 1);
    let mut slide = "s:258".to_owned();
    if duplicate {
        slide = duplicated(&s, "d2", "s:258");
    }
    change(&s, "d2", &slide, &ids[0], json!({"x": 300}));
    let doc = if again { "d3" } else { "d2" };
    if again {
        open(&s, saved(&s, "d2"));
    }
    let reply = follow(&s, doc, &slide, json!({"copies": ["s:259"]}));
    assert_eq!(x_of(&s, 259, &ids[0]), 300.0, "{reply:#}");
    assert!(!reply.to_string().contains("no record"), "{reply:#}");
    assert_eq!(reply["warnings"], json!([]));
    assert_eq!(kept(&reply).len(), 0);
}

#[test]
fn an_untouched_copy_follows_the_sample_itself() {
    moved_on(false, false);
}

#[test]
fn an_untouched_copy_follows_the_sample_itself_opened_again() {
    moved_on(false, true);
}

#[test]
fn an_untouched_copy_follows_a_duplicate_of_its_sample() {
    moved_on(true, false);
}

#[test]
fn an_untouched_copy_follows_a_duplicate_of_its_sample_opened_again() {
    moved_on(true, true);
}

#[test]
fn a_copy_follows_the_third_version_with_the_second_deleted_and_a_long_chain() {
    let (s, ids) = decks(&chip(), 1);
    let second = duplicated(&s, "d2", "s:258");
    let mut last = duplicated(&s, "d2", &second);
    ok(
        &s,
        "ppt_manage_slides",
        json!({"doc": "d2", "action": "delete", "slide": second}),
    );
    change(&s, "d2", &last, &ids[0], json!({"x": 300}));
    follow(&s, "d2", &last, json!({}));
    assert_eq!(x_of(&s, 259, &ids[0]), 300.0);
    // more versions than a slide keeps records of, each one gone but the last
    for _ in 0..6 {
        let next = duplicated(&s, "d2", &last);
        let gone = json!({"doc": "d2", "action": "delete", "slide": last});
        ok(&s, "ppt_manage_slides", gone);
        last = next;
    }
    change(&s, "d2", &last, &ids[0], json!({"x": 120}));
    open(&s, saved(&s, "d2"));
    let reply = follow(&s, "d3", &last, json!({}));
    assert_eq!(x_of(&s, 259, &ids[0]), 120.0, "{reply:#}");
}

#[test]
fn a_copy_follows_each_version_in_turn_back_to_the_first_and_onto_a_branch() {
    let (s, ids) = decks(&chip(), 1);
    let second = duplicated(&s, "d2", "s:258");
    change(&s, "d2", &second, &ids[0], json!({"x": 300}));
    let third = duplicated(&s, "d2", &second);
    change(&s, "d2", &third, &ids[0], json!({"y": 200}));
    let branch = duplicated(&s, "d2", "s:258");
    change(&s, "d2", &branch, &ids[0], json!({"x": 70}));
    let steps = [
        (&*second, [300.0, 100.0]),
        (&*third, [300.0, 200.0]),
        ("s:258", [40.0, 100.0]),
        (&*third, [300.0, 200.0]),
        (&*branch, [70.0, 100.0]),
        (&*second, [300.0, 100.0]),
    ];
    for (n, (version, place)) in steps.into_iter().enumerate() {
        let reply = follow(&s, "d2", version, json!({}));
        assert_eq!(box_of(&s, 259, &ids[0])[..2], place, "{n} {version}: {reply:#}");
        assert_eq!(
            (kept(&reply).len(), &reply["warnings"]),
            (0, &json!([])),
            "{n}: {reply:#}"
        );
    }
}

#[test]
fn bars_a_copy_sized_itself_stay_where_the_revision_resizes_them_and_the_rest_follows() {
    let (s, ids) = decks(&bars(), 2);
    own_widths(&s, 259, &ids, [90.0, 150.0, 194.0]);
    let second = duplicated(&s, "d2", "s:258");
    for id in &ids[..3] {
        change(&s, "d2", &second, id, json!({"x": 130}));
    }
    change(&s, "d2", &second, &ids[0], json!({"w": 170}));
    // a shape more, and one less
    let note = json!([{"preset": "textbox", "text": "Source", "box": {"x": 40, "y": 480, "w": 200, "h": 20}}]);
    ok(
        &s,
        "ppt_add_shape",
        json!({"doc": "d2", "slide": second, "items": note}),
    );
    let label = format!("{}.{}", &second[2..], ids[3]);
    let gone = json!({"doc": "d2", "targets": [label], "action": "delete"});
    ok(&s, "ppt_arrange", gone);
    let reply = follow(&s, "d2", &second, json!({}));
    let boxes = |slide| {
        [0, 1, 2]
            .map(|n: usize| box_of(&s, slide, &ids[n]))
            .map(|b| [b[0], b[2]])
    };
    assert_eq!(boxes(259), [[130.0, 90.0], [130.0, 150.0], [130.0, 194.0]], "{reply:#}");
    // (one copy's own width there tells it shows a value: the other keeps the example's, said)
    assert_eq!(boxes(260), [[130.0, 140.0], [130.0, 160.0], [130.0, 230.0]]);
    assert_eq!(kept(&reply).len(), 1, "{reply:#}");
    assert_eq!(kept(&reply)[0]["copies"], json!({"w": {"s:259": 90, "s:260": 140}}));
    for copy in reply["data"]["copies"].as_array().unwrap() {
        assert_eq!(copy["added"].as_array().unwrap().len(), 1, "{reply:#}");
        assert_eq!(copy["removed"].as_array().unwrap().len(), 1, "{reply:#}");
    }
}

/// `s` with the record of slide 259 of `d1` made `record`, `samples` open as `d2`.
fn recording(s: &HostSession, record: Option<&str>, samples: Vec<u8>) -> HostSession {
    let s = with_record(s, 259, record);
    open(&s, samples);
    s
}

#[test]
fn a_copy_of_an_earlier_version_follows_by_was_and_keeps_its_own() {
    // none, as before 0.2.14, or one of 0.2.14: without the slide it is on
    let old = r#"{"v":1,"of":[{"id":258,"elsewhere":true,"shapes":{"5":"223344//"}}]}"#;
    for record in [None, Some(old)] {
        let (s, ids) = decks(&bars(), 1);
        set(&s, &on(259, &ids[1]), json!({"w": 90}));
        let second = duplicated(&s, "d2", "s:258");
        change(&s, "d2", &second, &ids[0], json!({"x": 300}));
        change(&s, "d2", &second, &ids[1], json!({"y": 300, "w": 170}));
        let s = recording(&s, record, saved(&s, "d2"));
        let reply = follow(&s, "d2", &second, json!({"preview": true}));
        assert!(
            reply["summary"].as_str().unwrap().contains("name that as was"),
            "{reply:#}"
        );
        let reply = follow(&s, "d2", &second, json!({"was": "s:258"}));
        assert_eq!(box_of(&s, 259, &ids[0]), [300.0, 100.0, 140.0, 20.0], "{reply:#}");
        assert_eq!(box_of(&s, 259, &ids[1]), [100.0, 300.0, 90.0, 20.0]);
        assert_eq!(kept(&reply)[0]["copies"], json!({"w": {"s:259": 90}}), "{reply:#}");
        // the next version needs no was
        let third = duplicated(&s, "d2", &second);
        change(&s, "d2", &third, &ids[0], json!({"x": 20}));
        follow(&s, "d2", &third, json!({}));
        assert_eq!(x_of(&s, 259, &ids[0]), 20.0);
    }
}

/// The copies' deck of `s` beside its sample deck with slide 258 duplicated by PowerPoint as
/// slide 270 (measured, 16.106: the shapes' ids kept, no memory of the slide it was made of),
/// the chip moved to 300 there.
fn powerpoint_duplicate(items: &Value) -> (HostSession, Vec<String>) {
    let (s, ids) = decks(items, 1);
    let samples = package(&saved(&s, "d2"));
    let samples = pasted(&samples, 258, &samples, 258, 270);
    set(&samples, &on(270, &ids[0]), json!({"x": 300}));
    let with = session(&save(&s));
    open(&with, save(&samples));
    (with, ids)
}

#[test]
fn powerpoint_s_own_duplicate_is_followed_by_was_once() {
    let (s, ids) = powerpoint_duplicate(&chip());
    // it remembers nothing: kept, and the reply names the slide the copy's record does
    let reply = follow(&s, "d2", "s:270", json!({}));
    assert_eq!(x_of(&s, 259, &ids[0]), 40.0);
    let summary = reply["summary"].as_str().unwrap();
    assert!(
        summary.contains("name that as was (their records name s:258)"),
        "{summary}"
    );
    // asked again, the copy's record is of the sample as it is: still said, and the way out
    let reply = follow(&s, "d2", "s:270", json!({}));
    let warnings = reply["warnings"].to_string();
    assert!(
        warnings.contains("s:259 still looks as s:258 did") && warnings.contains("was: \\\"s:258\\\""),
        "{warnings}"
    );
    let reply = follow(&s, "d2", "s:270", json!({"was": "s:258"}));
    assert_eq!(x_of(&s, 259, &ids[0]), 300.0, "{reply:#}");
    assert_eq!(reply["warnings"], json!([]));
    // remembered from then on: back to the first, without was
    follow(&s, "d2", "s:258", json!({}));
    assert_eq!(x_of(&s, 259, &ids[0]), 40.0);
    follow(&s, "d2", "s:270", json!({}));
    assert_eq!(x_of(&s, 259, &ids[0]), 300.0);
}

#[test]
fn powerpoint_s_duplicate_of_a_version_made_here_is_followed_as_that_version() {
    let (s, ids) = decks(&chip(), 1);
    let second = duplicated(&s, "d2", "s:258");
    let number = second[2..].parse().unwrap();
    let samples = package(&saved(&s, "d2"));
    let samples = pasted(&samples, number, &samples, number, 270);
    set(&samples, &on(270, &ids[0]), json!({"x": 300}));
    let third = duplicated(&samples, "d1", "s:270");
    let s = session(&save(&s));
    open(&s, save(&samples));
    follow(&s, "d2", &third, json!({}));
    assert_eq!(x_of(&s, 259, &ids[0]), 300.0);
    // the slide PowerPoint duplicated is one it came from too
    let deck = Deck::read(package(&saved(&s, "d2"))).unwrap();
    let from = origins(&deck, deck.slide(third[2..].parse().unwrap()).unwrap());
    assert_eq!(from.iter().map(|s| s.id).collect::<Vec<_>>(), [270, number, 258]);
}

#[test]
fn a_was_the_copies_were_not_made_from_is_refused_and_nothing_changes() {
    let (s, ids) = decks(&chip(), 5);
    let second = duplicated(&s, "d2", "s:258");
    change(&s, "d2", &second, &ids[0], json!({"x": 300}));
    let before = save(&s);
    let other = json!({"was": "s:256"});
    let refused = |s: &HostSession, more: Value| {
        let reply = call(s, "ppt_follow_sample", arguments("d2", &second, more));
        assert_eq!(reply["ok"], json!(false), "{reply:#}");
        reply["error"].to_string()
    };
    let said = refused(&s, other.clone());
    for part in [
        "5 copies were not made from was",
        "s:259 (made from s:258)",
        "s:261 (made from s:258) and 2 more",
        "[\"s:258\"]",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(package(&save(&s))
        .changed_parts(&package(&before))
        .iter()
        .all(|p| p.starts_with("docProps/")));
    // one without a record whose shapes are not that slide's; the others left out
    let bare = recording(&s, None, saved(&s, "d2"));
    let said = refused(&bare, json!({"was": "s:256", "copies": ["s:259"]}));
    assert!(
        said.contains("s:259 (no record, and fewer than half of was's shapes)"),
        "{said}"
    );
    // the sample itself, or nothing: as not given
    for was in [json!(second), json!(""), Value::Null] {
        let s = session(&save(&s));
        open(&s, saved(&bare, "d2"));
        follow(&s, "d2", &second, json!({"was": was}));
        assert_eq!(x_of(&s, 259, &ids[0]), 300.0);
    }
    assert!(refused(&s, json!({"was": "s:999"})).contains("s:999"));
}

#[test]
fn in_one_deck_the_old_versions_are_left_as_they_are_unless_named() {
    let s = session(DECK);
    let ids = local_ids(&ok(&s, "ppt_add_shape", json!({"slide": "s:258", "items": chip()})));
    duplicate(&s, 2);
    let second = duplicated(&s, "d1", "s:258");
    let third = duplicated(&s, "d1", &second);
    change(&s, "d1", &third, &ids[0], json!({"x": 300}));
    let reply = ok(&s, "ppt_follow_sample", json!({"sample": third}));
    let number = |slide: &str| slide[2..].parse::<u32>().unwrap();
    let places = [258, 259, 260, number(&second)].map(|n| x_of(&s, n, &ids[0]));
    assert_eq!(places, [40.0, 300.0, 300.0, 40.0], "{reply:#}");
    let warnings = reply["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let left = format!("s:258, {second} left as they are");
    assert!(warnings[0].as_str().unwrap().contains(&left), "{warnings:?}");
    // back to the first: the later versions stay too
    ok(&s, "ppt_follow_sample", json!({"sample": "s:258"}));
    let places = [259, 260, number(&second), number(&third)].map(|n| x_of(&s, n, &ids[0]));
    assert_eq!(places, [40.0, 40.0, 40.0, 300.0]);
    // named, it follows
    ok(&s, "ppt_follow_sample", json!({"sample": third, "copies": [second]}));
    assert_eq!(x_of(&s, number(&second), &ids[0]), 300.0);
}

/// A copy filled with its own widths, and a copy made of that one, follow the second version of
/// the slide the first was made from, `doc` the sample's deck.
fn a_filled_copy_and_its_copy_follow(doc: &str) {
    let here = doc == "d1";
    let (s, ids) = decks(&bars(), usize::from(!here));
    let ids = if here {
        let ids = local_ids(&ok(&s, "ppt_add_shape", json!({"slide": "s:258", "items": bars()})));
        duplicate(&s, 1);
        ids
    } else {
        ids
    };
    own_widths(&s, 259, &ids, [90.0, 150.0, 194.0]);
    assert_eq!(duplicated(&s, "d1", "s:259"), "s:260");
    let second = duplicated(&s, doc, "s:258");
    for id in &ids[..3] {
        change(&s, doc, &second, id, json!({"x": 130}));
    }
    let reply = follow(&s, doc, &second, json!({}));
    for slide in [259, 260] {
        let boxes = [0, 1, 2]
            .map(|n: usize| box_of(&s, slide, &ids[n]))
            .map(|b| [b[0], b[2]]);
        assert_eq!(
            boxes,
            [[130.0, 90.0], [130.0, 150.0], [130.0, 194.0]],
            "s:{slide}: {reply:#}"
        );
    }
    assert_eq!(
        (&reply["data"]["followed"], kept(&reply).len()),
        (&json!(2), 0),
        "{reply:#}"
    );
    // (the first version, in their deck, is the only one left out)
    let warnings = reply["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), usize::from(here), "{warnings:?}");
    assert!(warnings
        .iter()
        .all(|w| w.as_str().unwrap().starts_with("s:258 left as it is")));
}

#[test]
fn a_filled_copy_and_a_copy_of_it_follow_the_second_version_in_their_deck() {
    a_filled_copy_and_its_copy_follow("d1");
}

#[test]
fn a_filled_copy_and_a_copy_of_it_follow_the_second_version_in_another_deck() {
    a_filled_copy_and_its_copy_follow("d2");
}

#[test]
fn a_copy_of_the_second_version_asked_back_to_the_first_says_how() {
    let (s, ids) = decks(&chip(), 0);
    let second = duplicated(&s, "d2", "s:258");
    change(&s, "d2", &second, &ids[0], json!({"x": 300}));
    import(&s, &second);
    let reply = follow(&s, "d2", "s:258", json!({}));
    assert_eq!(x_of(&s, 259, &ids[0]), 300.0);
    let warnings = reply["warnings"].to_string();
    assert!(warnings.contains(&format!("still looks as {second} did")), "{warnings}");
    follow(&s, "d2", "s:258", json!({"was": second}));
    assert_eq!(x_of(&s, 259, &ids[0]), 40.0);
}

#[test]
fn a_duplicate_in_another_deck_is_followed_and_a_shape_with_another_id_there() {
    let (s, ids) = decks(&chip(), 0);
    // (a slide made here has a creation id: another deck can tell it)
    let first = duplicated(&s, "d2", "s:258");
    let second = duplicated(&s, "d2", &first);
    // the first version gains a shape, which the second takes under an id of its own
    let extra = json!([rect("Extra", [400.0, 100.0, 60.0, 20.0])]);
    let made = ok(
        &s,
        "ppt_add_shape",
        json!({"doc": "d2", "slide": first, "items": extra}),
    );
    let extra = local_ids(&made)[0].clone();
    let filler = json!([rect("Filler", [40.0, 400.0, 60.0, 20.0])]);
    ok(
        &s,
        "ppt_add_shape",
        json!({"doc": "d2", "slide": second, "items": filler}),
    );
    let reply = ok(
        &s,
        "ppt_follow_sample",
        json!({"doc": "d2", "sample": first, "copies": [second], "remove": "none"}),
    );
    let added = &reply["data"]["copies"][0]["added"][0]["shape"];
    let theirs = added.as_str().unwrap().split('.').nth(1).unwrap().to_owned();
    assert_ne!(theirs, extra);
    import(&s, &first);
    // the second version goes on in a deck of its own
    // (after a slide of that deck: two decks give their slides of the same number one creation id)
    open(&s, DECK.to_vec());
    duplicated(&s, "d3", "s:256");
    let import = json!({"doc": "d3", "action": "import", "slide": second, "source_doc": "d2"});
    let third = ok(&s, "ppt_manage_slides", import)["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    change(&s, "d3", &third, &ids[0], json!({"x": 300}));
    change(&s, "d3", &third, &theirs, json!({"x": 500}));
    let reply = follow(&s, "d3", &third, json!({}));
    assert_eq!(x_of(&s, 259, &ids[0]), 300.0, "{reply:#}");
    assert_eq!(x_of(&s, 259, &extra), 500.0, "{reply:#}");
}

#[test]
fn a_filled_copy_followed_by_another_says_what_moved() {
    let s = session(DECK);
    let ids = local_ids(&ok(&s, "ppt_add_shape", json!({"slide": "s:258", "items": bars()})));
    duplicate(&s, 2);
    own_widths(&s, 259, &ids, [90.0, 150.0, 194.0]);
    set(&s, &on(260, &ids[1]), json!({"w": 33}));
    let reply = ok(&s, "ppt_follow_sample", json!({"sample": "s:259", "copies": ["s:260"]}));
    assert_eq!(box_of(&s, 260, &ids[0])[2], 90.0);
    assert_eq!(box_of(&s, 260, &ids[1])[2], 33.0);
    let shapes = reply["data"]["copies"][0]["shapes"].as_array().unwrap();
    assert_eq!(shapes.len(), 2, "{reply:#}");
    assert!(shapes.iter().all(|s| s["what"] == json!(["box"])), "{reply:#}");
    assert_eq!(kept(&reply)[0]["copies"], json!({"w": {"s:260": 33}}), "{reply:#}");
}

#[test]
fn two_hundred_shapes_and_the_most_origins_fit_the_record() {
    let many: Vec<Value> = (0..200)
        .map(|n| rect("1", [f64::from(n % 20) * 33.3, f64::from(n / 20) * 41.7, 27.77, 13.33]))
        .collect();
    let (s, _) = decks(&Value::from(many), 1);
    let deck = Deck::read(package(&save(&s))).unwrap();
    let entry = deck.slide(259).unwrap();
    let from: Vec<Sample> = (0..40)
        .map(|n| Sample {
            id: 2_147_483_600 + n,
            creation: Some((4_294_967_200 + u64::from(n)).to_string()),
            elsewhere: true,
        })
        .collect();
    let known = (
        records(&deck, entry).0,
        ooxml_slides::sample_origins::distinct(from, &sample_of(259)),
    );
    let stored = copied(deck.package(), (259, &entry.part), sample_of(300), known)
        .unwrap()
        .unwrap();
    let kept = stored.package.unwrap();
    let text = slide_value(&kept, &entry.part, SAMPLE_TAG).unwrap().unwrap();
    println!("200 shapes, {ORIGINS} origins: {} characters", text.len());
    assert!(text.len() < LIMIT);
    let deck = Deck::read(kept).unwrap();
    let found = &records(&deck, deck.slide(259).unwrap()).0;
    assert_eq!((found.len(), found[0].lineage().count()), (2, 1 + ORIGINS));
    assert!(found
        .iter()
        .all(|r| r.shapes().all(|(id, mine, _)| r.placed(id, mine).is_some())));
}

fn sample_of(id: u32) -> Sample {
    Sample {
        id,
        creation: Some("4294967295".to_owned()),
        elsewhere: true,
    }
}

#[test]
#[ignore = "writes two decks a released reader is run on by hand: samples.pptx and copies.pptx in REVISION_DECKS"]
fn decks_for_a_released_reader() {
    let (s, ids) = decks(&bars(), 2);
    own_widths(&s, 259, &ids, [90.0, 150.0, 194.0]);
    let second = duplicated(&s, "d2", "s:258");
    change(&s, "d2", &second, &ids[0], json!({"x": 300}));
    follow(&s, "d2", &second, json!({}));
    change(&s, "d2", &second, &ids[0], json!({"y": 300}));
    let to = std::path::PathBuf::from(std::env::var("REVISION_DECKS").unwrap());
    std::fs::write(to.join("samples.pptx"), saved(&s, "d2")).unwrap();
    std::fs::write(to.join("copies.pptx"), save(&s)).unwrap();
}
