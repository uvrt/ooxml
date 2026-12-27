//! The search tools' answers over a folder catalogue and over an application's own.

#![allow(clippy::unwrap_used)]

use super::index::WordIndex;
use super::*;
use ooxml_tools::assets::Found;
use std::sync::Mutex;

/// (id, file, name, keywords)
type Row = (&'static str, &'static str, &'static str, &'static str);

const LINE_AND_SOLID: &[Row] = &[
    ("chart-up", "line/chart-up.svg", "Growth chart", "growth;chart;increase"),
    ("chart-bar", "line/chart-bar.svg", "Bar chart", "chart;bars"),
    ("team", "line/team.svg", "Team", "people;team"),
    ("meeting", "solid/meeting.svg", "Meeting room", "people;meeting"),
    ("globe", "solid/globe.svg", "Globe", "world"),
    ("plant", "solid/plant.svg", "Plant", "growth;leaf"),
];

fn listed(rows: &[Row]) -> Vec<(Asset, String)> {
    let asset = |(id, file, name, keywords): &Row| {
        let asset = Asset {
            id: (*id).to_owned(),
            name: (*name).to_owned(),
            keywords: keywords
                .split(';')
                .filter(|k| !k.is_empty())
                .map(str::to_owned)
                .collect(),
        };
        (asset, (*file).to_owned())
    };
    rows.iter().map(asset).collect()
}

fn wanted(queries: &[&str], style: Option<&str>, limit: usize) -> Wanted {
    Wanted {
        queries: queries.iter().map(|q| (*q).to_owned()).collect(),
        style: style.map(str::to_owned),
        limit,
        listed: limit,
    }
}

fn ask(rows: &[Row], query: &str, style: Option<&str>, limit: usize) -> (Option<String>, Found) {
    let assets = listed(rows);
    let mut answer = WordIndex::of(&assets).find(&assets, &wanted(&[query], style, limit));
    (answer.style.take(), answer.found.remove(0))
}

/// `id`, or `id:matched words` of a partial match.
fn ids(found: &Found) -> Vec<String> {
    let one = |m: &ooxml_tools::assets::Match| match &m.matched {
        Some(words) => format!("{}:{}", m.asset.id, words.join("+")),
        None => m.asset.id.clone(),
    };
    found.matches.iter().map(one).collect()
}

#[test]
fn partial_matches_follow_whole_ones_with_the_words_that_matched() {
    let (_, found) = ask(LINE_AND_SOLID, "growth chart", None, 10);
    assert_eq!(ids(&found), ["chart-up", "chart-bar:chart", "plant:growth"]);
    assert_eq!(found.more, 0);
    let (_, found) = ask(LINE_AND_SOLID, "growth chart", None, 1);
    assert_eq!((ids(&found), found.more), (vec!["chart-up".to_owned()], 2));
    // more words matched before a better match of one
    let (_, found) = ask(LINE_AND_SOLID, "people meeting world", None, 10);
    assert_eq!(ids(&found), ["meeting:people+meeting", "globe:world", "team:people"]);
}

#[test]
fn words_for_the_kind_of_file_do_not_count_against_a_match_but_raise_it() {
    let (_, found) = ask(LINE_AND_SOLID, "Growth CHART icon outline", None, 1);
    assert_eq!(ids(&found), ["chart-up"]);
    let rows: &[Row] = &[
        ("a", "a.svg", "Arrow", "arrow"),
        ("b", "b.svg", "Arrow logo", "arrow"),
        ("c", "c.svg", "Harbour logo", "harbour"),
    ];
    assert_eq!(ids(&ask(rows, "arrow logo", None, 10).1), ["b", "a"]);
    assert_eq!(
        ids(&ask(rows, "logo", None, 10).1),
        ["b", "c"],
        "a query with only such words"
    );
    // a style word raises the assets whose folder names that style
    let rows: &[Row] = &[
        ("a", "solid/a.svg", "Arrow", "arrow"),
        ("b", "outline/b.svg", "Arrow", "arrow"),
    ];
    assert_eq!(ids(&ask(rows, "arrow line", None, 10).1), ["b", "a"]);
}

#[test]
fn a_style_keeps_its_own_assets_and_says_where_it_has_none() {
    let (said, found) = ask(LINE_AND_SOLID, "people", Some("outline"), 10);
    assert_eq!((said, ids(&found)), (None, vec!["team".to_owned()]));
    assert!(!found.other_style);
    // nothing in that style: the others, said to be so
    let (_, found) = ask(LINE_AND_SOLID, "globe", Some("line"), 10);
    assert_eq!((ids(&found), found.other_style), (vec!["globe".to_owned()], true));
    // only a part of the query in that style: the whole matches in others are counted
    let (_, found) = ask(LINE_AND_SOLID, "people meeting", Some("line"), 10);
    assert_eq!(
        (ids(&found), found.full_in_other_styles),
        (vec!["team:people".to_owned()], 1)
    );
    let (said, found) = ask(LINE_AND_SOLID, "globe", Some("watercolor"), 10);
    let why = "no asset tells 'watercolor'; searched without it. Told: line 3, solid 3";
    assert_eq!((said.as_deref(), ids(&found)), (Some(why), vec!["globe".to_owned()]));
    assert!(!found.other_style);
}

#[test]
fn a_style_is_told_by_words_only_where_enough_assets_are_marked() {
    // a solid set told by its ids, with a line chart in it
    let solid: &[Row] = &[
        ("target-solid", "a.svg", "Target", "goal"),
        ("line-chart-solid", "b.svg", "Line chart", "line chart;graph"),
        ("chart-line-up-solid", "c.svg", "Rising line", "chart"),
        ("globe-solid", "d.svg", "Globe", "world"),
    ];
    let (said, found) = ask(solid, "chart", Some("line"), 10);
    let why = "no asset tells 'line'; searched without it. Told: solid 4";
    assert_eq!(said.as_deref(), Some(why));
    assert_eq!(ids(&found), ["line-chart-solid", "chart-line-up-solid"]);
    assert_eq!(ask(solid, "chart", Some("filled"), 10).0, None);
    // a set that tells none, but for one chart of lines
    let mut plain: Vec<Row> = vec![("target", "x.svg", "Target", "goal"); 19];
    plain.push(("chart-line", "y.svg", "Line chart", "chart;line"));
    let (said, found) = ask(&plain, "chart", Some("line"), 10);
    assert_eq!(
        said.as_deref(),
        Some("this catalogue tells no styles; searched without 'line'")
    );
    assert_eq!(ids(&found), ["chart-line"]);
}

#[test]
fn an_empty_answer_names_the_nearest_words_or_the_most_used() {
    let (_, found) = ask(LINE_AND_SOLID, "metting", None, 10);
    assert!(found.matches.is_empty());
    assert_eq!(found.closest.first().map(String::as_str), Some("meeting"));
    // a shared beginning, though no misspelling
    let (_, found) = ask(LINE_AND_SOLID, "leafblowers", None, 10);
    assert_eq!(found.closest, ["leaf"]);
    let (_, found) = ask(LINE_AND_SOLID, "xyzzyx", None, 10);
    assert!(found.closest.is_empty());
    assert_eq!(found.most_used.first().map(String::as_str), Some("chart"));
    assert!(found.most_used.len() <= 8);
}

#[test]
fn accents_and_capitals_are_read_as_before() {
    let rows: &[Row] = &[("cafe", "c.svg", "Café Straße", "koffie")];
    assert_eq!(ids(&ask(rows, "CAFÉ strasse", None, 10).1), ["cafe"]);
    assert_eq!(words("icon_alert-Circle2"), ["icon", "alert", "circle2"]);
}

/// An application's own catalogue: assets that have every word of the query as a keyword.
#[derive(Debug, Default)]
struct Own(Vec<Asset>, Mutex<Vec<String>>);

impl AssetCatalogue for Own {
    fn search(&self, query: &str, limit: usize) -> Vec<Asset> {
        self.1.lock().unwrap().push(query.to_owned());
        let has = |a: &&Asset| words(query).iter().all(|w| a.keywords.contains(w));
        self.0.iter().filter(has).take(limit).cloned().collect()
    }

    fn get(&self, _id: &str) -> Result<(Vec<u8>, String), CatalogueError> {
        Err(CatalogueError::Missing)
    }
}

#[test]
fn an_application_s_own_catalogue_gets_what_its_search_can_give() {
    let made = || {
        Own(
            listed(LINE_AND_SOLID).into_iter().map(|(a, _)| a).collect(),
            Mutex::default(),
        )
    };
    let own = made();
    let answer = own.find(&wanted(&["growth chart icon", "nothing"], None, 5));
    assert_eq!(ids(&answer.found[0]), ["chart-up", "plant:growth", "chart-bar:chart"]);
    assert_eq!(answer.found[1], Found::default(), "it tells no nearest words");
    let asked = own.1.lock().unwrap().clone();
    assert_eq!(
        asked,
        ["growth chart icon", "growth chart", "growth", "chart", "nothing"]
    );
    // an answer that is full asks nothing more
    let own = made();
    own.find(&wanted(&["growth chart"], None, 1));
    assert_eq!(own.1.lock().unwrap().len(), 1);
    // a style, from the ids and keywords found
    let own = made();
    let answer = own.find(&wanted(&["growth"], Some("line"), 5));
    let why = "no asset found tells 'line'; searched without it";
    assert_eq!(answer.style.as_deref(), Some(why));
    assert_eq!(answer.found[0].matches.len(), 2);
    let marked: &[Row] = &[("up-line", "", "Up", "up"), ("up-solid", "", "Up", "up")];
    let own = Own(listed(marked).into_iter().map(|(a, _)| a).collect(), Mutex::default());
    let answer = own.find(&wanted(&["up"], Some("solid"), 5));
    assert_eq!(
        (answer.style, ids(&answer.found[0])),
        (None, vec!["up-solid".to_owned()])
    );
}

/// Ten thousand made-up assets: what the index and six queries cost, printed
/// (`cargo test --release -p ooxml-session --lib assets_cost -- --ignored --nocapture`).
#[test]
#[ignore = "a measurement"]
fn assets_cost() {
    let part = |n: usize| ["ba", "ce", "di", "fo", "gu", "ka", "le", "mi", "no", "pu"][n % 10];
    let word = |n: usize| format!("{}{}{}{}", part(n), part(n / 10), part(n / 100), part(n / 1000));
    let assets: Vec<(Asset, String)> = (0..10_000)
        .map(|n| {
            let keywords: Vec<String> = (1..6).map(|k| word(n * k * 7 % 6000)).collect();
            let asset = Asset {
                id: format!("{}-{n}", word(n % 6000)),
                name: format!("{} {}", word(n % 6000), word(n * 3 % 6000)),
                keywords,
            };
            (asset, format!("line/{n}.svg"))
        })
        .collect();
    let start = std::time::Instant::now();
    let index = WordIndex::of(&assets);
    println!("index {:?}", start.elapsed());
    let queries = [
        "baceba dice",
        "people meeting",
        "gukale mino",
        "target",
        "fogu puba",
        "idea",
    ];
    // the least of several: what it costs with the processor to itself
    let least = |queries: &[&str]| {
        let wanted = wanted(queries, None, 5);
        let once = |_| {
            let start = std::time::Instant::now();
            assert_eq!(index.find(&assets, &wanted).found.len(), queries.len());
            start.elapsed()
        };
        (0..50).map(once).min().unwrap()
    };
    println!("six queries {:?}", least(&queries));
    for query in queries {
        println!("{query}: {:?}", least(&[query]));
    }
}
