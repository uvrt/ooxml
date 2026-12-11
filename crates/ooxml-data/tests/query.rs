//! Queries of made-up exports: filters, sorts and pages, the readings an answer carries,
//! chunks skipped by their statistics, and refusals with the way out.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::Scratch;
use ooxml_data::query::{select, Cell, Condition, Matcher, Op, Query, QueryError, Scan, SortKey};
use ooxml_data::{CacheDir, CancelToken, ChunkCache, DataError, Format, Import, Limits, Store};
use std::fmt::Write as _;

/// Made-up staff: ids, names, departments (one blank), amounts, days, times in UTC, flags.
const STAFF: &str = "\
id,name,dept,amount,day,at,active
1,Ann Lee,sales,120.5,2026-01-05,2026-01-05T08:00:00Z,true
2,Bo Ng,ops,80,2026-01-06,2026-01-06T23:59:00Z,false
3,Cy Ito,sales,,2026-02-01,2026-02-01T00:00:00Z,true
4,Di Roe,,300,2026-01-05,2026-01-05T12:30:00Z,true
5,Ed Fox,hr,15.25,2025-12-31,2025-12-31T18:00:00Z,false
6,Flo Kim,sales,99,2026-03-10,2026-03-10T09:15:00Z,true
";

fn open(cache: &CacheDir, text: &str, format: Format) -> Store {
    cache
        .import_reader(text.as_bytes(), &Import::new(format))
        .unwrap()
        .store
}

fn texts(cells: &[Vec<Cell>]) -> Vec<Vec<String>> {
    cells.iter().map(|row| row.iter().map(Cell::text).collect()).collect()
}

fn query(filter: Vec<Condition>, sort: &[(&str, bool)], offset: u64, limit: usize) -> Query {
    Query {
        columns: vec!["id".into()],
        filter,
        sort: sort
            .iter()
            .map(|&(c, desc)| SortKey { column: c.into(), desc })
            .collect(),
        offset,
        limit,
    }
}

fn ids(store: &Store, filter: Vec<Condition>) -> Vec<String> {
    let cache = ChunkCache::new(1 << 20);
    let found = select(store, "root", &query(filter, &[], 0, 100), Scan::new(&cache)).unwrap();
    found.cells.iter().map(|r| r[0].text()).collect()
}

#[test]
fn a_filter_sorted_and_paged_gives_its_total_and_rows() {
    let scratch = Scratch::new("query-select");
    let store = open(&scratch.cache(Limits::default()), STAFF, Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let mut q = query(
        vec![Condition::new("dept", Op::Eq, &["sales"])],
        &[("amount", true)],
        1,
        1,
    );
    q.columns = vec!["name".into(), "amount".into()];
    let page = select(&store, "root", &q, Scan::new(&cache)).unwrap();
    assert_eq!(page.total, 3);
    assert_eq!(texts(&page.cells), [["Flo Kim", "99"]]);
    assert_eq!(page.rows, [5]);
    assert_eq!(page.source.table, "root");
    assert_eq!(page.source.rows, 6);
    assert_eq!(page.source.key, store.key_hex().map(str::to_owned));
    // Blanks last, ascending or descending.
    let q = query(
        vec![Condition::new("dept", Op::Eq, &["sales"])],
        &[("amount", false)],
        0,
        5,
    );
    let page = select(&store, "root", &q, Scan::new(&cache)).unwrap();
    assert_eq!(texts(&page.cells), [["6"], ["1"], ["3"]]);
    // No filter and no sort reads by position.
    let page = select(&store, "root", &query(vec![], &[], 4, 10), Scan::new(&cache)).unwrap();
    assert_eq!((page.total, page.rows.clone()), (6, vec![4, 5]));
}

#[test]
fn each_operator_reads_its_value_as_the_columns_type() {
    let scratch = Scratch::new("query-ops");
    let store = open(&scratch.cache(Limits::default()), STAFF, Format::Csv);
    let c = |column: &str, op, values: &[&str]| vec![Condition::new(column, op, values)];
    assert_eq!(ids(&store, c("amount", Op::Gte, &["99"])), ["1", "4", "6"]);
    assert_eq!(ids(&store, c("id", Op::Lte, &["2.5"])), ["1", "2"]);
    assert_eq!(ids(&store, c("id", Op::Eq, &["2.5"])), Vec::<String>::new());
    assert_eq!(
        ids(&store, c("day", Op::In, &["2026-01-05", "2025-12-31"])),
        ["1", "4", "5"]
    );
    // A day given for a timestamp column: lte takes the whole day; gte from its start.
    let range = vec![
        Condition::new("at", Op::Gte, &["2026-01-05"]),
        Condition::new("at", Op::Lte, &["2026-01-06"]),
    ];
    assert_eq!(ids(&store, range), ["1", "2", "4"]);
    assert_eq!(
        ids(&store, c("at", Op::Eq, &["2026-01-05T09:30:00+01:00"])),
        Vec::<String>::new()
    );
    assert_eq!(ids(&store, c("at", Op::Eq, &["2026-01-05T13:30:00+01:00"])), ["4"]);
    assert_eq!(ids(&store, c("name", Op::Contains, &["LEE"])), ["1"]);
    assert_eq!(ids(&store, c("name", Op::ContainsAny, &["ng", "fox"])), ["2", "5"]);
    assert_eq!(ids(&store, c("name", Op::Regex, &["^[A-C]"])), ["1", "2", "3"]);
    let mut loose = Condition::new("name", Op::Eq, &["annlee"]);
    loose.loose = true;
    assert_eq!(ids(&store, vec![loose]), ["1"]);
    assert_eq!(ids(&store, c("dept", Op::Blank, &[])), ["4"]);
    assert_eq!(ids(&store, c("amount", Op::NotBlank, &[])).len(), 5);
    assert_eq!(ids(&store, c("active", Op::IsFalse, &[])), ["2", "5"]);
}

#[test]
fn a_refusal_names_what_would_do() {
    let scratch = Scratch::new("query-refused");
    let store = open(&scratch.cache(Limits::default()), STAFF, Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let run = |table: &str, filter: Vec<Condition>| {
        select(&store, table, &query(filter, &[], 0, 10), Scan::new(&cache)).unwrap_err()
    };
    match run("staff", vec![]) {
        QueryError::NoTable { tables, .. } => assert_eq!(tables, ["root"]),
        other => panic!("{other}"),
    }
    match run("root", vec![Condition::new("department", Op::Eq, &["x"])]) {
        QueryError::NoColumn { columns, .. } => assert!(columns.contains(&"dept".to_owned())),
        other => panic!("{other}"),
    }
    let wrong = run("root", vec![Condition::new("dept", Op::Gte, &["m"])]);
    assert!(
        wrong
            .to_string()
            .contains("eq, in, contains, contains_any, regex, blank, not_blank"),
        "{wrong}"
    );
    let date = run("root", vec![Condition::new("day", Op::Eq, &["05/01/2026"])]).to_string();
    assert!(date.contains("written 2026-01-05"), "{date}");
    let many = run("root", vec![Condition::new("id", Op::Eq, &["1", "2"])]).to_string();
    assert!(many.contains("takes one value, given 2"), "{many}");
    let look = run("root", vec![Condition::new("name", Op::Regex, &["(?=A)"])]).to_string();
    assert!(look.contains("lookaround") && look.contains("linear time"), "{look}");
    let long = Matcher::regex(&"a".repeat(1001), false).unwrap_err().to_string();
    assert!(
        long.contains("max_pattern_chars is 1000, and the query has 1001"),
        "{long}"
    );
}

#[test]
fn an_answer_says_how_its_columns_were_read() {
    let scratch = Scratch::new("query-readings");
    let euro = open(
        &scratch.cache(Limits::default()),
        "id;amount\n1;1.234,5\n2;2,25\n",
        Format::Csv,
    );
    let cache = ChunkCache::new(1 << 20);
    let mut q = query(vec![Condition::new("amount", Op::Gte, &["1000"])], &[], 0, 10);
    q.columns = vec!["amount".into()];
    let page = select(&euro, "root", &q, Scan::new(&cache)).unwrap();
    assert_eq!(texts(&page.cells), [["1234.5"]]);
    let readings: Vec<(&str, Option<char>)> = page
        .source
        .readings
        .iter()
        .map(|r| (r.column.as_str(), r.decimal))
        .collect();
    assert_eq!(readings, [("amount", Some(','))]);
    // A column not given is not described.
    q.columns = vec!["id".into()];
    assert!(select(&euro, "root", &q, Scan::new(&cache))
        .unwrap()
        .source
        .readings
        .is_empty());
}

#[test]
fn chunks_ruled_out_by_their_statistics_are_not_read_and_a_cancel_stops() {
    let scratch = Scratch::new("query-chunks");
    let mut text = String::from("id,group\n");
    for i in 0..70_000 {
        let _ = writeln!(text, "{i},g{}", i % 7);
    }
    let store = open(&scratch.cache(Limits::default()), &text, Format::Csv);
    assert_eq!(store.root().chunk_rows().len(), 2);
    let cache = ChunkCache::new(64 << 20);
    let q = query(vec![Condition::new("id", Op::Gte, &["66000"])], &[("id", true)], 0, 3);
    let page = select(&store, "root", &q, Scan::new(&cache)).unwrap();
    assert_eq!((page.total, page.skipped_chunks), (4000, 1));
    assert_eq!(texts(&page.cells), [["69999"], ["69998"], ["69997"]]);
    let cancel = CancelToken::new();
    cancel.cancel();
    let scan = Scan {
        cache: &cache,
        cancel: Some(&cancel),
    };
    match select(&store, "root", &q, scan).unwrap_err() {
        QueryError::Data(DataError::Cancelled { .. }) => {}
        other => panic!("{other}"),
    }
}
