//! Queries of made-up exports: filters, sorts and pages, distinct values, profiles, a
//! search across tables, chunks skipped by their statistics, and refusals with the way out.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::Scratch;
use ooxml_data::query::{
    distinct, profile, search, select, Cell, Condition, Count, Matcher, Op, Query, QueryError, Scan, SortKey,
};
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
            .contains("eq, in, ne, not_in, contains, contains_any, not_contains, regex, blank, not_blank"),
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
fn distinct_values_count_and_past_their_cap_give_the_most_frequent() {
    let scratch = Scratch::new("query-distinct");
    let store = open(&scratch.cache(Limits::default()), STAFF, Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let found = distinct(&store, "root", "dept", &[], (2, 100), Scan::new(&cache)).unwrap();
    let values: Vec<(String, u64)> = found.values.iter().map(|(c, n)| (c.text(), *n)).collect();
    assert_eq!(values, [("sales".to_owned(), 3), ("hr".to_owned(), 1)]);
    assert_eq!((found.distinct, found.rows, found.blanks), (3, 6, 1));
    let active = [Condition::new("active", Op::IsTrue, &[])];
    let found = distinct(&store, "root", "dept", &active, (10, 100), Scan::new(&cache)).unwrap();
    assert_eq!((found.distinct, found.rows, found.blanks), (1, 4, 1));
    // Past the cap: a lower bound, and the frequent values still, counted exactly.
    let found = distinct(&store, "root", "name", &[], (10, 3), Scan::new(&cache)).unwrap();
    assert!(found.at_least && found.distinct >= 4, "{found:?}");
    assert!(found.values.iter().all(|(_, n)| *n == 1), "{found:?}");
    let mut skewed = String::from("v\n");
    for i in 0..400 {
        // "often" in every fourth row, the rest each once.
        if i % 4 == 0 {
            skewed.push_str("often\n");
        } else {
            skewed.push_str(&format!("once {i}\n"));
        }
    }
    let skewed = open(&scratch.cache(Limits::default()), &skewed, Format::Csv);
    let found = distinct(&skewed, "root", "v", &[], (3, 20), Scan::new(&cache)).unwrap();
    assert!(found.at_least, "{found:?}");
    assert_eq!(
        found.values.first().map(|(c, n)| (c.text(), *n)),
        Some(("often".into(), 100))
    );
    assert_eq!((found.rows, found.listed_above), (400, 400 / 21));
}

#[test]
fn a_profile_gives_types_blanks_distinct_and_readings() {
    let scratch = Scratch::new("query-profile");
    let cache_dir = scratch.cache(Limits::default());
    let store = open(&cache_dir, STAFF, Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let found = profile(&store, "root", &[], 4, Scan::new(&cache)).unwrap();
    let row = |name: &str| found.columns.iter().find(|c| c.column.name == name).unwrap();
    assert_eq!(row("amount").column.kind.label(), "float");
    assert_eq!(
        (row("amount").blanks, row("amount").min.text(), row("amount").max.text()),
        (1, "15.25".into(), "300".into())
    );
    assert_eq!(row("dept").distinct, Count::Exact(3));
    let top: Vec<(String, u64)> = row("dept").top.iter().map(|(c, n)| (c.text(), *n)).collect();
    assert_eq!(
        top,
        [("sales".into(), 3), ("hr".into(), 1), ("ops".into(), 1)],
        "blanks apart"
    );
    assert_eq!(row("dept").top_above, 0);
    assert_eq!(row("name").distinct, Count::Over(4));
    assert_eq!(row("at").max.text(), "2026-03-10T09:15:00Z");
    // Negative numbers keep their order; -0 and 0 are one value.
    let signed = open(&cache_dir, "f,n\n-2.5,-7\n-0,3\n0,-7\n3,0\n", Format::Csv);
    let found = profile(&signed, "root", &[], 10, Scan::new(&cache)).unwrap();
    let got: Vec<(String, String, Count)> = found
        .columns
        .iter()
        .map(|c| (c.min.text(), c.max.text(), c.distinct))
        .collect();
    assert_eq!(
        got,
        [
            ("-2.5".into(), "3".into(), Count::Exact(3)),
            ("-7".into(), "3".into(), Count::Exact(3))
        ]
    );
    // A column read with a decimal comma says so.
    let euro = open(&cache_dir, "id;amount\n1;1.234,5\n2;2,25\n", Format::Csv);
    let found = profile(&euro, "root", &["amount".into()], 10, Scan::new(&cache)).unwrap();
    let reading = found.columns[0].reading.clone().unwrap();
    assert_eq!(reading.decimal, Some(','));
    assert_eq!(found.columns[0].max.text(), "1234.5");
    assert_eq!(found.source.readings, [reading]);
}

#[test]
fn a_search_finds_text_in_every_table_but_the_keys() {
    let scratch = Scratch::new("query-search");
    let nested = r#"{"name":"vnet-a","rules":[{"port":443,"note":"web"},{"port":22,"note":"ssh to web"}]}
{"name":"web-b","rules":[]}
{"name":"vnet-c","rules":[{"port":1443,"note":"db"}]}
"#;
    let store = open(&scratch.cache(Limits::default()), nested, Format::Json);
    let cache = ChunkCache::new(1 << 20);
    let found = search(&store, &Matcher::contains(&["WEB".into()], false), 2, Scan::new(&cache)).unwrap();
    assert_eq!(found.total, 3);
    assert_eq!(found.by_table, [("root".to_owned(), 1), ("root.rules".to_owned(), 2)]);
    let hits: Vec<(String, u64, String)> = found
        .hits
        .iter()
        .map(|h| (h.table.clone(), h.row, h.column.clone()))
        .collect();
    assert_eq!(
        hits,
        [
            ("root".into(), 1, "name".into()),
            ("root.rules".into(), 0, "note".into())
        ]
    );
    // Numbers are compared by value, not as text: 443 is not in 1443, and 443.0 is 443.
    // The child's key columns are not searched.
    for text in ["443", "443.0", " 4.43e2 "] {
        let found = search(&store, &Matcher::contains(&[text.into()], false), 10, Scan::new(&cache)).unwrap();
        assert_eq!(found.by_table, [("root.rules".to_owned(), 1)], "{text}");
        assert_eq!((found.hits[0].row, found.hits[0].column.as_str()), (0, "port"));
    }
    let found = search(&store, &Matcher::contains(&["44".into()], false), 10, Scan::new(&cache)).unwrap();
    assert_eq!(found.total, 0);
    let found = search(&store, &Matcher::regex("^0$", false).unwrap(), 10, Scan::new(&cache)).unwrap();
    assert_eq!(found.total, 0);
}

#[test]
fn a_search_reads_its_text_as_numbers_dates_and_timestamps() {
    let scratch = Scratch::new("query-search-typed");
    let store = open(&scratch.cache(Limits::default()), STAFF, Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let find = |texts: &[&str]| {
        let texts: Vec<String> = texts.iter().map(|t| (*t).to_owned()).collect();
        let found = search(&store, &Matcher::contains(&texts, false), 20, Scan::new(&cache)).unwrap();
        let hits: Vec<(u64, String, String)> = found
            .hits
            .iter()
            .map(|h| (h.row, h.column.clone(), h.cell.text()))
            .collect();
        (found.total, hits)
    };
    // A day finds the date column's day and the timestamp column's times that day.
    let (total, hits) = find(&["2026-01-05"]);
    assert_eq!(total, 4);
    let at = |row: u64, column: &str, text: &str| (row, column.to_owned(), text.to_owned());
    assert_eq!(
        hits,
        [
            at(0, "day", "2026-01-05"),
            at(0, "at", "2026-01-05T08:00:00Z"),
            at(3, "day", "2026-01-05"),
            at(3, "at", "2026-01-05T12:30:00Z")
        ]
    );
    // A time finds that instant; a whole number finds an amount of that value; any text
    // given counts.
    let (total, hits) = find(&["2026-03-10T09:15:00Z", "300", "ann"]);
    assert_eq!(total, 3, "{hits:?}");
    assert!(hits.iter().any(|h| h.1 == "amount" && h.2 == "300"), "{hits:?}");
    // A bool column holds true and false only; a text that reads as nothing typed only
    // searches text.
    assert_eq!(find(&["TRUE"]).0, 4);
    assert_eq!(find(&["15.2"]).0, 0);
    // A regular expression searches text columns only.
    let found = search(&store, &Matcher::regex("^300$", false).unwrap(), 10, Scan::new(&cache)).unwrap();
    assert_eq!(found.total, 0);
}

#[test]
fn times_of_day_filter_sort_count_profile_and_search() {
    let scratch = Scratch::new("query-times");
    let shifts = "id,start\n1,10:30\n2,09:05:07\n3,\n4,23:59\n5,10:30\n";
    let store = open(&scratch.cache(Limits::default()), shifts, Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let scan = Scan::new(&cache);
    let query = |filter: Vec<Condition>, desc: bool| Query {
        columns: vec!["id".into(), "start".into()],
        filter,
        sort: vec![SortKey {
            column: "start".into(),
            desc,
        }],
        offset: 0,
        limit: 10,
    };
    let ids = |q: Query| -> Vec<String> {
        let found = select(&store, "root", &q, scan).unwrap();
        found.cells.iter().map(|r| r[0].text()).collect()
    };
    // Sorted by time of day, blanks last.
    assert_eq!(ids(query(vec![], false)), ["2", "1", "5", "4", "3"]);
    let after = vec![Condition::new("start", Op::Gte, &["10:00"])];
    assert_eq!(ids(query(after, true)), ["4", "1", "5"]);
    let exact = vec![Condition::new("start", Op::In, &["9:05:07", "23:59:00"])];
    assert_eq!(ids(query(exact, false)), ["2", "4"]);
    let err = select(
        &store,
        "root",
        &query(vec![Condition::new("start", Op::Eq, &["half past ten"])], false),
        scan,
    )
    .unwrap_err();
    assert!(err.to_string().contains("write 10:30"), "{err}");
    // Distinct values and the profile.
    let found = distinct(&store, "root", "start", &[], (10, 100), scan).unwrap();
    assert_eq!(found.column.kind.label(), "time");
    assert_eq!((found.values[0].0.text(), found.values[0].1), ("10:30:00".into(), 2));
    let found = profile(&store, "root", &["start".into()], 10, scan).unwrap();
    let start = &found.columns[0];
    assert_eq!(
        (start.blanks, start.distinct, start.min.text(), start.max.text()),
        (1, Count::Exact(3), "09:05:07".into(), "23:59:00".into())
    );
    // A search reads its text as a time of day too.
    let found = search(&store, &Matcher::contains(&["10:30".into()], false), 10, scan).unwrap();
    assert_eq!(found.total, 2);
}

#[test]
fn currency_and_date_hints_are_in_the_readings() {
    let scratch = Scratch::new("query-hints");
    let text = "id,price,day\n1,$12.50,20260105\n2,$3.00,20251231\n";
    let store = open(&scratch.cache(Limits::default()), text, Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let found = profile(&store, "root", &[], 10, Scan::new(&cache)).unwrap();
    let reading = |name: &str| {
        found
            .columns
            .iter()
            .find(|c| c.column.name == name)
            .and_then(|c| c.reading.clone())
            .unwrap_or_else(|| panic!("{name} has no reading: {:?}", found.source.readings))
    };
    assert_eq!(reading("price").currency.as_deref(), Some("$"));
    assert!(reading("day").date_hint.is_some());
    assert_eq!(found.source.readings.len(), 2);
    let price = found.columns.iter().find(|c| c.column.name == "price").unwrap();
    assert_eq!(price.max.text(), "12.5");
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

#[test]
fn a_profile_past_its_cap_gives_the_values_in_over_a_twentieth_of_rows() {
    let scratch = Scratch::new("query-profile-top");
    let cache = ChunkCache::new(1 << 20);
    let mut text = String::from("v,id,n\n");
    for i in 0..400 {
        let v = if i % 4 == 0 {
            "often".to_owned()
        } else {
            format!("once {i}")
        };
        // n: 7 in every eighth row, else unique.
        let n = if i % 8 == 0 { 7 } else { 1000 + i };
        text.push_str(&format!("{v},{i},{n}\n"));
    }
    let store = open(&scratch.cache(Limits::default()), &text, Format::Csv);
    let found = profile(&store, "root", &[], 20, Scan::new(&cache)).unwrap();
    let row = |name: &str| found.columns.iter().find(|c| c.column.name == name).unwrap();
    let top = |name: &str| -> Vec<(String, u64)> { row(name).top.iter().map(|(c, n)| (c.text(), *n)).collect() };
    assert_eq!(row("v").distinct, Count::Over(20));
    assert_eq!(top("v"), [("often".into(), 100)]);
    assert_eq!(row("v").top_above, 20);
    assert_eq!(top("n"), [("7".into(), 50)]);
    // Every value once: none is frequent (the chunks' counts say so unread).
    assert_eq!(top("id"), Vec::<(String, u64)>::new());
    assert_eq!((row("id").min.text(), row("id").max.text()), ("0".into(), "399".into()));
}

#[test]
fn a_profile_without_chunk_statistics_reads_its_bounds() {
    use arrow_array::{ArrayRef, Int64Array, StringArray};
    use arrow_schema::{DataType, Field, Schema};
    use std::sync::Arc;
    let scratch = Scratch::new("query-profile-plain");
    let cache_dir = scratch.cache(Limits::default());
    let built = cache_dir
        .get_or_build(&crate::common::key("plain"), "csv", |w| {
            w.begin(Schema::new(vec![
                Field::new("n", DataType::Int64, true),
                Field::new("t", DataType::Utf8, true),
            ]))?;
            let n: ArrayRef = Arc::new(Int64Array::from(vec![Some(3), None, Some(-1), Some(3)]));
            let t: ArrayRef = Arc::new(StringArray::from(vec![Some("b"), Some("a"), None, Some("b")]));
            w.push_chunk(vec![n, t])
        })
        .unwrap();
    let store = built.store;
    let cache = ChunkCache::new(1 << 20);
    let found = profile(&store, "root", &[], 10, Scan::new(&cache)).unwrap();
    type Row = (u64, String, String, Vec<(String, u64)>);
    let got: Vec<Row> = found
        .columns
        .iter()
        .map(|c| {
            (
                c.blanks,
                c.min.text(),
                c.max.text(),
                c.top.iter().map(|(v, n)| (v.text(), *n)).collect(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (1, "-1".into(), "3".into(), vec![("3".into(), 2), ("-1".into(), 1)]),
            (1, "a".into(), "b".into(), vec![("b".into(), 2), ("a".into(), 1)]),
        ]
    );
}
