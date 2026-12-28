//! Every pair of texts Excel compared (crates/ooxml-oracle/excel/observations/
//! text-order-excel.json: Excel for Mac 16.106, probes/text_order_probe.py): the order and the
//! equality are Excel's, or a doubt; and how many are a doubt, so that none is one unseen.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_formula::collate::{equal, like, order, Doubt, Letters};
use serde_json::Value;
use std::cmp::Ordering;

fn measured() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../ooxml-oracle/excel/observations/text-order-excel.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn texts(list: &Value) -> Vec<&str> {
    list.as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect()
}

/// Pairs answered by the order, in doubt, and by the equality in doubt; panics at a wrong one.
fn replayed(texts: &[&str], rows: &Value, letters: Letters) -> [usize; 3] {
    let mut counts = [0; 3];
    for (b, row) in texts.iter().zip(rows.as_array().unwrap()) {
        for (a, mark) in texts.iter().zip(row.as_str().unwrap().chars()) {
            let excel = match mark {
                '<' => Ordering::Less,
                '=' => Ordering::Equal,
                _ => Ordering::Greater,
            };
            match order(a, b, letters) {
                Ok(found) => {
                    assert_eq!(found, excel, "{a:?} against {b:?}");
                    counts[0] += 1;
                }
                Err(_) => counts[1] += 1,
            }
            match equal(a, b) {
                Ok(found) => assert_eq!(found, excel.is_eq(), "{a:?} = {b:?}"),
                Err(_) => counts[2] += 1,
            }
        }
    }
    counts
}

#[test]
fn texts_are_ordered_as_excel_orders_them() {
    let measured = measured();
    let first = &measured["locales"]["en_US"];
    let mut counts = Vec::new();
    for list in ["words", "singles", "more", "letters", "others"] {
        let texts = texts(&measured[list]);
        counts.push((list, replayed(&texts, &first[list]["compared"], Letters::Plain)));
        let dutch = &measured["locales"]["nl_BE"][list];
        let same = |v: &Value| v == "as en_US";
        assert!(same(dutch) || same(&dutch["compared"]), "{list} in nl_BE");
    }
    for region in ["de_DE", "fr_FR", "it_IT", "pt_PT"] {
        let run = &measured["regions"][region];
        assert!(*run == "as en_US" || run["compared"] == "as en_US", "{region}");
    }
    // where letters have places of their own, what is answered is that region's order
    let words = texts(&measured["words"]);
    let regions = &measured["regions"];
    for (language, rows) in [
        ("sv", &measured["locales"]["sv_SE"]["words"]["compared"]),
        ("da", &regions["da_DK"]["compared"]),
        ("es", &regions["es_ES"]["compared"]),
        ("pl", &regions["pl_PL"]["compared"]),
    ] {
        counts.push((language, replayed(&words, rows, Letters::of(language))));
    }
    assert_eq!(counts, COUNTS);
}

/// Of each list: pairs ordered, orders in doubt, equalities in doubt.
const COUNTS: [(&str, [usize; 3]); 9] = [
    ("words", [23_451, 2_149, 1_078]),
    ("singles", [88_806, 22_750, 30_284]),
    ("more", [1_906, 1_010, 1_050]),
    ("letters", [19_694, 3_107, 2_058]),
    ("others", [287, 3_938, 3_910]),
    ("sv", [13_903, 11_697, 1_078]),
    ("da", [13_681, 11_919, 1_078]),
    ("es", [13_903, 11_697, 1_078]),
    ("pl", [13_903, 11_697, 1_078]),
];

#[test]
fn patterns_take_what_excel_counts() {
    let measured = measured();
    let texts = texts(&measured["words"]);
    let mut answered = 0;
    for (pattern, row) in measured["locales"]["en_US"]["words"]["countif_patterns"]
        .as_object()
        .unwrap()
    {
        for (text, mark) in texts.iter().zip(row.as_str().unwrap().chars()) {
            // a criterion without a wildcard is an equality
            let found = if pattern.contains(['*', '?']) {
                like(pattern, text, &mut 0)
            } else {
                equal(pattern, text)
            };
            if let Ok(found) = found {
                assert_eq!(found, mark == '1', "{text:?} like {pattern:?}");
                answered += 1;
            }
        }
    }
    assert!(answered > 9_000, "{answered}");
}

#[test]
fn names_people_filter_on_are_ordered() {
    let sorted = [
        "1",
        "10",
        "2",
        "an Haag",
        "Ängström",
        "Anna",
        "co op",
        "Coop",
        "Émile",
        "Emma",
        "Jean Luc",
        "Jeanne",
        "Müller",
        "Munster",
        "Øresund",
        "Öst",
        "Straße",
        "Straten",
        "Zoë",
        "Zöld",
        "Zwolle",
    ];
    for (i, a) in sorted.iter().enumerate() {
        for (j, b) in sorted.iter().enumerate() {
            assert_eq!(order(a, b, Letters::Plain), Ok(i.cmp(&j)), "{a} {b}");
        }
    }
}

#[test]
fn what_windows_orders_otherwise_is_a_doubt() {
    let doubt = |a, b| order(a, b, Letters::Plain).unwrap_err();
    assert_eq!(doubt("co-op", "coop"), Doubt::Hyphen);
    assert_eq!(doubt("O'Brien", "Obama"), Doubt::Hyphen);
    assert_eq!(doubt("a.b", "a/b"), Doubt::Marks);
    assert_eq!(doubt("côte", "coté"), Doubt::Accents);
    assert_eq!(doubt("æ", "ae"), Doubt::Alike);
    assert_eq!(doubt("a\u{a0}b", "a b"), Doubt::Alike);
    assert_eq!(doubt("x²", "x"), Doubt::Character('²'));
    // passed over or not, the answer is the same
    assert_eq!(order("Jean-Luc", "n", Letters::Plain), Ok(Ordering::Less));
    assert_eq!(order("co-op", "co op", Letters::Plain), Ok(Ordering::Greater));
    // a language of its own letters
    assert_eq!(order("Öst", "Zwolle", Letters::Own), Err(Doubt::Accents));
    assert_eq!(order("Öst", "Örn", Letters::Own), Ok(Ordering::Greater));
    assert_eq!(Letters::of("sv"), Letters::Own);
}
