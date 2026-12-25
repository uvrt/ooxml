#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;

fn given(pairs: &[(&str, Option<&str>)]) -> Given {
    let pairs = pairs
        .iter()
        .map(|(was, now)| ((*was).to_owned(), now.map(str::to_owned)))
        .collect();
    Given::default().after(&pairs, "Ada")
}

fn doubt(given: &Given, sent: &str) -> (Option<String>, String) {
    match given.sent(sent) {
        Sent::Doubt(doubt) => (doubt.ours, doubt.theirs),
        other => panic!("{sent}: {other:?}"),
    }
}

#[test]
fn an_address_given_for_another_names_both_with_what_follows_it() {
    let given = given(&[("256.7", Some("256.8")), ("s:257", Some("s:258")), ("L12", None)]);
    let both = |ours: &str, theirs: &str| (Some(ours.to_owned()), theirs.to_owned());
    assert_eq!(doubt(&given, "256.7"), both("256.8", "256.7!"));
    assert_eq!(doubt(&given, "256.7/cell0,1"), both("256.8/cell0,1", "256.7!/cell0,1"));
    assert_eq!(doubt(&given, "s:257"), both("s:258", "s:257!"));
    assert_eq!(doubt(&given, "257.2"), both("258.2", "257!.2"));
    assert_eq!(doubt(&given, "s:257/title"), both("s:258/title", "s:257!/title"));
    assert_eq!(doubt(&given, "256.3, 256.7"), both("256.8", "256.7!"));
    assert_eq!(doubt(&given, "L12.2"), (None, "L12!.2".to_owned()));
}

#[test]
fn a_mark_is_taken_off_an_address_kept_and_refused_of_any_other() {
    let given = given(&[("256.7", Some("256.8")), ("s:257", Some("s:258"))]);
    let address = |text: &str| Sent::Address(text.to_owned());
    for (sent, read) in [
        ("256.7!/cell0,1", "256.7/cell0,1"),
        ("s:257!", "s:257"),
        ("257!.2", "257.2"),
        ("256.7!,256.9", "256.7,256.9"),
        ("256.71", "256.71"),
        ("Title!", "Title!"),
    ] {
        assert_eq!(given.sent(sent), address(read), "{sent}");
    }
    assert_eq!(given.sent("256.9!"), Sent::Single("256.9".to_owned()));
    assert_eq!(Given::default().sent("256.7!"), Sent::Single("256.7".to_owned()));
    assert_eq!(given.theirs("257.4"), "257!.4");
}

#[test]
fn an_address_stands_for_what_it_was_first_given_for() {
    let first = given(&[("256.7", Some("256.8"))]);
    let pairs = [
        ("256.8".to_owned(), Some("256.9".to_owned())),
        ("256.7".to_owned(), None),
    ];
    let mut both = first.clone();
    both.extend(&first.after(&pairs.into(), "Ben"));
    assert_eq!(doubt(&both, "256.7").0.as_deref(), Some("256.9"));
    assert_eq!(doubt(&both, "256.8").0.as_deref(), Some("256.9"));
    assert_eq!(Given::from_json(&both.to_json()), Some(both));
}

#[test]
fn a_text_names_an_address_only_whole() {
    let given = given(&[("256.7", None), ("s:257", None)]);
    let named = |text: &str| {
        given
            .named_in(text)
            .iter()
            .map(|(was, _)| was.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(named("[256.7] and 257.2"), ["256.7", "s:257"]);
    assert_eq!(named("s:257."), ["s:257"]);
    assert!(named("256.71, 1256.7, 257 sold, 3257.2").is_empty());
}
