#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! The rules of [`super::old`] that a run made with the tools does not show (`slides_old_texts` of
//! ooxml-oracle has those), on made-up slides.

use super::old::{Run, Told, LEFT, MAYBE, ON_ALL};
use super::read::{Holder, Part, SlideTexts, Text};
use serde_json::{json, Value};

/// The slide `id` that says `texts`, each the shape it is in, which text of it, and what it says.
fn slide(id: u32, texts: &[(usize, Part, String)]) -> SlideTexts {
    let mut out = SlideTexts {
        address: format!("s:{id}"),
        ..SlideTexts::default()
    };
    for (shape, part, text) in texts {
        let holder = out.places.entry((*shape, 0)).or_default();
        holder.address = format!("{id}.{shape}");
        holder.texts.insert(*part, Text::new(text.clone()));
    }
    out
}

/// The slide `id` of one line a shape, its title its own.
fn lined(id: u32, lines: &[(usize, &str)]) -> SlideTexts {
    let title = (2, Part::Paragraph(0), format!("Slide {id}"));
    let lines = lines
        .iter()
        .map(|(shape, text)| (*shape, Part::Paragraph(0), (*text).to_owned()));
    slide(id, &std::iter::once(title).chain(lines).collect::<Vec<_>>())
}

/// The slide `id` with a table of twenty labels and the five `values`.
fn labelled(id: u32, values: [&str; 5]) -> SlideTexts {
    let labels = ["Van", "Road", "Shift", "Yard"].into_iter().enumerate();
    let row = |(r, value): (usize, &str)| {
        let labels = labels
            .clone()
            .map(move |(c, label)| (7, Part::Cell(r, c), label.to_owned()));
        labels
            .chain([(7, Part::Cell(r, 4), value.to_owned())])
            .collect::<Vec<_>>()
    };
    slide(id, &values.into_iter().enumerate().flat_map(row).collect::<Vec<_>>())
}

/// What is told of `slides`, all copies of the first.
fn told(slides: Vec<SlideTexts>) -> Told {
    let from = (0..slides.len()).map(|n| if n == 0 { vec![] } else { vec![0] });
    let from = from.collect();
    Run { slides, from }.told()
}

fn list(told: &Told, name: &str) -> Value {
    let entries = told.entries.iter().filter(|(list, _)| *list == name);
    entries.map(|(_, entry)| entry.clone()).collect()
}

const FIRST: [&str; 5] = ["9 of 12 vans", "Late", "Two open keys", "Gate 3", "Ask the north yard"];
const FILLED: [&str; 5] = ["7 of 9 vans", "On time", "No open keys", "Gate 1", "Ask the south yard"];

#[test]
fn labels_do_not_make_a_filled_copy_unfilled() {
    // (twenty of its twenty-five texts are the first slide's)
    let found = told(vec![labelled(256, FIRST), labelled(257, FILLED)]);
    let column = |n: usize, text: &str| {
        let shown = [text; 4].join(" | ") + " |…";
        json!([format!("256.7/col{n}"), shown])
    };
    let want = json!([
        column(0, "Van"),
        column(1, "Road"),
        column(2, "Shift"),
        column(3, "Yard")
    ]);
    assert_eq!(list(&found, ON_ALL), want);
    assert_eq!(found.entries.len(), 4, "{found:?}");
}

#[test]
fn a_copy_is_unfilled_by_the_texts_another_copy_changed() {
    let (mut most, mut some) = (FIRST, FILLED);
    most[1] = "On time";
    (some[0], some[4]) = (FIRST[0], FIRST[4]);
    let copies = [(256, FIRST), (257, FILLED), (258, most), (259, some), (260, FIRST)];
    let found = told(copies.map(|(id, values)| labelled(id, values)).into());
    let want = json!([{"slide": "s:258", "old": 4, "of": 5}, {"slide": "s:260", "untouched": true}]);
    assert_eq!(list(&found, "unfilled"), want);
    // (their texts are not listed again)
    let want = json!([
        {"text": "9 of 12 vans", "at": ["259.7/cell0,4"]},
        {"text": "Ask the north yard", "at": ["259.7/cell4,4"]},
    ]);
    assert_eq!(list(&found, LEFT), want);
}

#[test]
fn short_texts_may_be_right_the_rarest_first_and_the_rest_counted() {
    // copy c has a number of its own in the first c of thirteen boxes: the first four copies are
    // unfilled, and box n is old on the others up to copy n
    let own = |c: usize, n: usize| if c > n { format!("{c} of {n}") } else { format!("{n}%") };
    let numbers = |id, c| {
        let boxes = (0..13).map(|n| (10 + n, Part::Paragraph(0), own(c, n)));
        slide(id, &boxes.collect::<Vec<_>>())
    };
    let mut slides = vec![numbers(256, 0)];
    slides.extend((257..).zip(0..14).map(|(id, c)| numbers(id, c)));
    let found = told(slides);
    assert_eq!(list(&found, "unfilled").as_array().unwrap().len(), 4, "{found:?}");
    let maybe = list(&found, MAYBE);
    let texts: Vec<Value> = maybe.as_array().unwrap().iter().map(|m| m["text"].clone()).collect();
    assert_eq!(json!(texts), json!(["4%", "5%", "6%", "7%", "8%", "9%", "10%", "11%"]));
    assert_eq!(found.maybe_more, 1);
    assert_eq!(maybe[1], json!({"text": "5%", "at": ["261.15", "262.15"]}));
    assert_eq!(list(&found, LEFT), json!([]));
}

#[test]
fn spaces_and_capitals_make_no_other_text_a_number_does_and_twelve_places_are_listed() {
    let text = |id: u32| match id {
        256 => "Say first that  the north depot was measured in week 14",
        271 => "Say first that the north depot was measured in week 15",
        _ => "SAY first that the north depot was measured in week 14",
    };
    let found = told((256..272).map(|id| lined(id, &[(3, text(id))])).collect());
    let at: Vec<String> = (257..269).map(|id| format!("{id}.3")).collect();
    let want = json!([{"text": "SAY first that the north depot was measured…", "at": at, "more": 2}]);
    assert_eq!(list(&found, LEFT), want);
}

#[test]
fn an_emptied_text_was_changed_and_a_deleted_shape_tells_nothing_of_it() {
    let source = "Source: gate log, week 14";
    let run = |last| told(vec![lined(256, &[(3, source)]), lined(257, &[(3, source)]), last]);
    let deleted = lined(258, &[]);
    let mut emptied = deleted.clone();
    emptied.places.insert((3, 0), Holder::default());
    assert_eq!(list(&run(deleted), ON_ALL), json!([["256.3", source]]));
    let found = run(emptied);
    assert_eq!(list(&found, LEFT), json!([{"text": source, "at": ["257.3"]}]));
    assert_eq!(list(&found, ON_ALL), json!([]));
}
