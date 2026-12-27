//! What a search tool's call asks, what it is refused for and what its reply says.

#![allow(clippy::unwrap_used)]

use super::*;
use serde_json::json;
use std::sync::Mutex;

/// A catalogue that finds `n` assets `a0`, `a1`... for a query that starts with `n`, and keeps
/// what it was asked.
#[derive(Default)]
struct Counted(Mutex<Option<Wanted>>);

impl Assets for Counted {
    fn find(&self, wanted: &Wanted) -> Result<Answer, ToolError> {
        *self.0.lock().unwrap() = Some(wanted.clone());
        let found = wanted.queries.iter().map(|query| {
            let all: usize = query.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
            let one = |n: usize| Match {
                asset: Asset {
                    id: format!("a{n}"),
                    name: format!("A {n}"),
                    keywords: vec!["k".to_owned()],
                },
                matched: (n > 0).then(|| vec!["k".to_owned()]),
            };
            Found {
                matches: (0..all.min(wanted.listed)).map(one).collect(),
                more: all.saturating_sub(wanted.listed),
                closest: if all == 0 { vec!["near".to_owned()] } else { Vec::new() },
                ..Found::default()
            }
        });
        Ok(Answer {
            style: wanted.style.clone(),
            found: found.collect(),
        })
    }

    fn fetch(&self, _id: &str, _field: &str, _search_tool: &str) -> Result<Fetched, ToolError> {
        unreachable!()
    }
}

fn asked(query: Option<&str>, queries: &[&str], limit: Option<i64>) -> Search {
    Search {
        query: query.map(str::to_owned),
        queries: queries.iter().map(|q| (*q).to_owned()).collect(),
        style: None,
        limit,
    }
}

fn data(search: &Search) -> (String, Value) {
    let done = found(&Counted::default(), "find", search).unwrap();
    (done.summary, done.data.unwrap().into_value())
}

#[test]
fn one_query_is_answered_as_before_with_what_it_left_out() {
    let (summary, one) = data(&asked(Some("1"), &[], None));
    assert_eq!(summary, "1 asset(s): a0");
    assert_eq!(one, json!({"assets": [{"id": "a0", "name": "A 0", "keywords": ["k"]}]}));
    let (summary, two) = data(&asked(Some("3"), &[], Some(2)));
    assert_eq!(summary, "2 asset(s): a0, a1");
    assert_eq!(two["assets"][1]["matched"], json!(["k"]));
    assert_eq!(two["more"], json!(1));
    let (summary, none) = data(&asked(Some("0"), &[], Some(0)));
    assert_eq!(summary, "0 asset(s); try other words");
    assert_eq!(none, json!({"assets": [], "closest": ["near"]}));
}

#[test]
fn several_queries_are_each_answered_under_their_own() {
    let search = Search {
        style: Some("line".to_owned()),
        ..asked(Some(""), &["7 birds", " ", "0"], None)
    };
    let (summary, many) = data(&search);
    assert_eq!(summary, "2 searches, 5 asset(s); none for '0': try other words");
    assert_eq!(many["style"], json!("line"));
    assert_eq!(many["searches"][0]["query"], json!("7 birds"));
    assert_eq!(
        many["searches"][0]["assets"].as_array().unwrap().len(),
        DEFAULT_RESULTS_EACH
    );
    assert_eq!(many["searches"][0]["more"], json!(2));
    assert_eq!(
        many["searches"][1],
        json!({"query": "0", "assets": [], "closest": ["near"]})
    );
    assert!(many.get("assets").is_none());
}

#[test]
fn a_call_lists_at_most_a_hundred_assets_and_counts_what_that_cuts() {
    let queries = vec!["50"; MAX_QUERIES];
    let (_, many) = data(&asked(None, &queries, Some(50)));
    let searches = many["searches"].as_array().unwrap();
    let listed: usize = searches.iter().map(|s| s["assets"].as_array().unwrap().len()).sum();
    assert_eq!(listed, 96);
    assert!(searches.iter().all(|s| s["more"] == json!(42)));
}

#[test]
fn neither_both_and_too_many_are_refused_with_the_call_that_works() {
    let refused = |search: &Search| {
        let error = found(&Counted::default(), "ppt_find_asset", search).unwrap_err();
        let call = error.way_out().and_then(WayOut::try_call).unwrap().clone();
        assert_eq!(call.tool, "ppt_find_asset");
        (error.message().to_owned(), error.field().map(str::to_owned), call)
    };
    let (message, field, call) = refused(&asked(None, &[" "], Some(3)));
    assert_eq!(message, "give query (one search) or queries (several)");
    assert_eq!(field.as_deref(), Some("query"));
    assert_eq!(
        Value::Object(call.arguments),
        json!({"queries": ["arrow up", "target"], "limit": 3})
    );
    assert_eq!(call.fill, ["queries"]);
    let (message, _, call) = refused(&asked(Some("a"), &["b"], None));
    assert_eq!(message, "give query or queries, not both: put every search in queries");
    assert_eq!(Value::Object(call.arguments), json!({"queries": ["a", "b"]}));
    let (message, field, call) = refused(&asked(None, &["b"; 13], None));
    assert_eq!(message, "13 queries; at most 12 a call: send the rest in another");
    assert_eq!(field.as_deref(), Some("queries"));
    assert_eq!(call.arguments["queries"].as_array().unwrap().len(), MAX_QUERIES);
}
