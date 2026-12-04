use super::{literal, summary};

#[test]
fn a_literal_is_found_as_re_finditer_finds_it() {
    let chars = |t: &str| t.chars().collect::<Vec<_>>();
    assert_eq!(literal(&chars("aaaa"), &chars("aa")), vec![(0, 2), (2, 4)]);
    assert_eq!(literal(&chars("éa-éa"), &chars("éa")), vec![(0, 2), (3, 5)]);
    assert!(literal(&chars("ab"), &chars("abc")).is_empty());
}

#[test]
fn summaries_say_which_matches_a_page_gives() {
    assert_eq!(summary(0, 0, 0, false), "0 matches");
    assert_eq!(summary(0, 0, 3, true), "3 match(es)");
    assert_eq!(summary(4, 2, 9, true), "9 match(es); 5-6 given; more with next_cursor");
    assert_eq!(summary(0, 9, 9, false), "9 match(es); 1-9 given");
}
