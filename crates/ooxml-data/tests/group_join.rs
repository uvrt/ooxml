//! Groups and joins of made-up exports: measures with blanks passed over and counted, exact
//! integer sums, the group cap; a child table with its parent, keys across two exports,
//! inner and left, filters after the join, typed keys and refusals with the way out; the
//! right filtered before it joins, anti joins, and a join's rows grouped.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::Scratch;
use ooxml_data::query::{
    group, join, join_group, Aggregate, Cell, Condition, Grouping, Join, JoinKind, Measure, Op, QueryError, Scan, Side,
    SortKey,
};
use ooxml_data::{CacheDir, ChunkCache, Format, Import, Limits, Store};

/// Made-up staff: ids, departments (one blank), amounts (one blank), days.
const STAFF: &str = "\
id,name,dept,amount,day
1,Ann Lee,sales,120.5,2026-01-05
2,Bo Ng,ops,80,2026-01-06
3,Cy Ito,sales,,2026-02-01
4,Di Roe,,300,2026-01-05
5,Ed Fox,hr,15.25,2025-12-31
6,Flo Kim,sales,99,2026-03-10
";

/// A made-up lookup export: each department's floor (no `hr`, an extra `legal`).
const DEPTS: &str = "\
dept,floor
sales,3
ops,1
legal,7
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

fn of(m: Measure, c: &str) -> Aggregate {
    Aggregate::Of(m, c.into())
}

fn sort(column: &str, desc: bool) -> Vec<SortKey> {
    vec![SortKey {
        column: column.into(),
        desc,
    }]
}

#[test]
fn groups_give_measures_with_blanks_passed_over_and_counted() {
    let scratch = Scratch::new("group-measures");
    let store = open(&scratch.cache(Limits::default()), STAFF, Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let grouping = Grouping {
        by: vec!["dept".into()],
        measures: vec![
            Aggregate::Rows,
            of(Measure::Count, "amount"),
            of(Measure::Sum, "amount"),
            of(Measure::Mean, "amount"),
            of(Measure::Min, "day"),
            of(Measure::Max, "name"),
        ],
        ..Grouping::default()
    };
    let found = group(&store, "root", &grouping, Scan::new(&cache)).unwrap();
    assert_eq!(
        found.measures,
        [
            "count",
            "count(amount)",
            "sum(amount)",
            "mean(amount)",
            "min(day)",
            "max(name)"
        ]
    );
    // No sort: the largest group first, then by the key, ascending; the blank department is
    // a group of its own, last among its size.
    let rows: Vec<Vec<String>> = found
        .groups
        .iter()
        .map(|g| g.keys.iter().chain(&g.values).map(Cell::text).collect())
        .collect();
    assert_eq!(
        rows,
        [
            ["sales", "3", "2", "219.5", "109.75", "2026-01-05", "Flo Kim"],
            ["hr", "1", "1", "15.25", "15.25", "2025-12-31", "Ed Fox"],
            ["ops", "1", "1", "80", "80", "2026-01-06", "Bo Ng"],
            ["", "1", "1", "300", "300", "2026-01-05", "Di Roe"],
        ]
    );
    assert_eq!((found.total, found.rows), (4, 6));
    assert_eq!(found.blanks, [0, 1, 1, 1, 0, 0]);

    // Sorted by a measure, paged, filtered first; the total is the groups before the page.
    let grouping = Grouping {
        filter: vec![Condition::new("day", Op::Gte, &["2026-01-01"])],
        sort: sort("sum(amount)", true),
        offset: 1,
        limit: 1,
        ..grouping
    };
    let found = group(&store, "root", &grouping, Scan::new(&cache)).unwrap();
    assert_eq!((found.total, found.rows), (3, 5));
    assert_eq!(found.groups.len(), 1);
    assert_eq!(found.groups[0].keys[0].text(), "sales");
    // Every column read is described: amount's reading is there, the filter's day too.
    let read: Vec<&str> = found.source.readings.iter().map(|r| r.column.as_str()).collect();
    assert!(
        read.iter().all(|c| ["dept", "amount", "day", "name"].contains(c)),
        "{read:?}"
    );

    // No `by`: one group of every row.
    let all = Grouping {
        measures: vec![Aggregate::Rows, of(Measure::Max, "amount")],
        ..Grouping::default()
    };
    let found = group(&store, "root", &all, Scan::new(&cache)).unwrap();
    assert_eq!(texts(&[found.groups[0].values.clone()]), [["6", "300"]]);
}

#[test]
fn integer_sums_are_exact_past_64_bits_and_then_floats() {
    let scratch = Scratch::new("group-sums");
    let big = "k,n\na,9000000000000000000\na,9000000000000000000\na,-9000000000000000000\nb,9000000000000000000\nb,9000000000000000000\n";
    let store = open(&scratch.cache(Limits::default()), big, Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let grouping = Grouping {
        by: vec!["k".into()],
        measures: vec![of(Measure::Sum, "n"), of(Measure::Mean, "n")],
        ..Grouping::default()
    };
    let found = group(&store, "root", &grouping, Scan::new(&cache)).unwrap();
    // a: past i64 on the way, exact at the end; b: past i64, a float.
    assert!(matches!(
        found.groups[0].values[0],
        Cell::Int(9_000_000_000_000_000_000)
    ));
    assert!(matches!(found.groups[0].values[1], Cell::Float(x) if x == 3e18));
    assert!(matches!(found.groups[1].values[0], Cell::Float(x) if x == 1.8e19));
}

#[test]
fn a_grouping_past_its_cap_or_a_measure_its_column_lacks_is_refused_with_the_way_out() {
    let scratch = Scratch::new("group-refusals");
    let store = open(&scratch.cache(Limits::default()), STAFF, Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let grouping = Grouping {
        by: vec!["name".into()],
        measures: vec![Aggregate::Rows],
        max_groups: 3,
        ..Grouping::default()
    };
    let err = group(&store, "root", &grouping, Scan::new(&cache)).unwrap_err();
    let text = err.to_string();
    assert!(
        text.contains("max_groups is 3") && text.contains("where") && text.contains("fewer columns"),
        "{text}"
    );
    let grouping = Grouping {
        by: vec!["dept".into()],
        measures: vec![of(Measure::Sum, "name")],
        ..Grouping::default()
    };
    let err = group(&store, "root", &grouping, Scan::new(&cache)).unwrap_err();
    assert!(
        matches!(&err, QueryError::WrongOp { op: "sum", ops, .. } if ops == &["count", "count_distinct", "min", "max"]),
        "{err}"
    );
    let grouping = Grouping {
        sort: sort("total", false),
        ..grouping
    };
    let grouping = Grouping {
        measures: vec![Aggregate::Rows],
        ..grouping
    };
    let err = group(&store, "root", &grouping, Scan::new(&cache)).unwrap_err();
    assert!(
        matches!(&err, QueryError::NoColumn { columns, .. } if columns == &["dept", "count"]),
        "{err}"
    );
}

/// Made-up network groups: rules as a child table; `b` has none, `d` has no array.
const GROUPS: &str = r#"{"name":"a","rules":[{"port":443,"access":"Allow"},{"port":22,"access":"Deny"}]}
{"name":"b","rules":[]}
{"name":"c","rules":[{"port":80,"access":"Allow"}]}
{"name":"d"}
"#;

fn pairs(rows: &[(u64, Option<u64>)]) -> Vec<(u64, Option<u64>)> {
    rows.to_vec()
}

#[test]
fn a_child_table_joins_its_parent_by_its_key() {
    let scratch = Scratch::new("join-child");
    let store = open(&scratch.cache(Limits::default()), GROUPS, Format::Json);
    let cache = ChunkCache::new(1 << 20);
    let (parent, child) = (
        Side {
            store: &store,
            table: "root",
        },
        Side {
            store: &store,
            table: "root.rules",
        },
    );
    let mut j = Join {
        columns: vec!["name".into(), "port".into()],
        ..Join::default()
    };
    let found = join(parent, child, &j, Scan::new(&cache)).unwrap();
    assert_eq!(found.on, [("#row".to_owned(), "#parent".to_owned())]);
    assert_eq!(pairs(&found.rows), [(0, Some(0)), (0, Some(1)), (2, Some(2))]);
    assert_eq!(texts(&found.cells), [["a", "443"], ["a", "22"], ["c", "80"]]);
    assert_eq!(
        (found.total, found.left.table.as_str(), found.right.table.as_str()),
        (3, "root", "root.rules")
    );

    // Left: the parents without children too, blank on the right.
    j.kind = JoinKind::Left;
    let found = join(parent, child, &j, Scan::new(&cache)).unwrap();
    assert_eq!(
        pairs(&found.rows),
        [(0, Some(0)), (0, Some(1)), (1, None), (2, Some(2)), (3, None)]
    );
    // A filter on the right after a left join: a parent whose rules all fail is gone, one
    // without rules passes only a blank test.
    j.filter = vec![Condition::new("access", Op::Eq, &["Allow"])];
    let found = join(parent, child, &j, Scan::new(&cache)).unwrap();
    assert_eq!(pairs(&found.rows), [(0, Some(0)), (2, Some(2))]);
    j.filter = vec![Condition::new("access", Op::Blank, &[])];
    let found = join(parent, child, &j, Scan::new(&cache)).unwrap();
    assert_eq!(pairs(&found.rows), [(1, None), (3, None)]);

    // The child on the left: each row with its parent; sorted and paged after the join.
    let j = Join {
        columns: vec!["port".into(), "name".into()],
        sort: sort("port", false),
        limit: 2,
        ..Join::default()
    };
    let found = join(child, parent, &j, Scan::new(&cache)).unwrap();
    assert_eq!(found.on, [("#parent".to_owned(), "#row".to_owned())]);
    assert_eq!(texts(&found.cells), [["22", "a"], ["80", "c"]]);
    assert_eq!(found.total, 3);

    // Two tables that are not parent and child: the way out names the children.
    let err = join(child, child, &Join::default(), Scan::new(&cache)).unwrap_err();
    assert!(matches!(err, QueryError::NoRelation { .. }), "{err}");
    let other = open(&scratch.cache(Limits::default()), STAFF, Format::Csv);
    let err = join(
        Side {
            store: &other,
            table: "root",
        },
        parent,
        &Join::default(),
        Scan::new(&cache),
    )
    .unwrap_err();
    assert!(err.to_string().contains("two exports"), "{err}");
}

#[test]
fn keys_join_two_exports_inner_and_left_from_either_side() {
    let scratch = Scratch::new("join-keys");
    let dir = scratch.cache(Limits::default());
    let (staff, depts) = (open(&dir, STAFF, Format::Csv), open(&dir, DEPTS, Format::Csv));
    let cache = ChunkCache::new(1 << 20);
    let (s, d) = (
        Side {
            store: &staff,
            table: "root",
        },
        Side {
            store: &depts,
            table: "root",
        },
    );
    let mut j = Join {
        on: vec![("dept".into(), "dept".into())],
        columns: vec!["name".into(), "dept".into(), "floor".into()],
        ..Join::default()
    };
    // The right is the smaller: it is hashed.
    let found = join(s, d, &j, Scan::new(&cache)).unwrap();
    assert_eq!(
        texts(&found.cells),
        [
            ["Ann Lee", "sales", "3"],
            ["Bo Ng", "ops", "1"],
            ["Cy Ito", "sales", "3"],
            ["Flo Kim", "sales", "3"]
        ]
    );
    assert_eq!(pairs(&found.rows)[1], (1, Some(1)));
    assert!(found.left.key.is_some() && found.left.key != found.right.key);
    // Left: Di Roe's blank department matches nothing, hr has no floor.
    j.kind = JoinKind::Left;
    let found = join(s, d, &j, Scan::new(&cache)).unwrap();
    assert_eq!(found.total, 6);
    assert_eq!(texts(&found.cells)[3], ["Di Roe", "", ""]);
    // The left is the smaller (filtered to two rows): it is hashed, and the answer is the
    // same, in the left's order.
    j.filter = vec![Condition::new("id", Op::In, &["2", "5"])];
    let found = join(s, d, &j, Scan::new(&cache)).unwrap();
    assert_eq!(texts(&found.cells), [["Bo Ng", "ops", "1"], ["Ed Fox", "hr", ""]]);
    assert_eq!(pairs(&found.rows), [(1, Some(1)), (4, None)]);
    j.kind = JoinKind::Inner;
    let found = join(s, d, &j, Scan::new(&cache)).unwrap();
    assert_eq!(pairs(&found.rows), [(1, Some(1))]);

    // Every column by default: a name both sides have, qualified.
    let found = join(
        s,
        d,
        &Join {
            on: vec![("dept".into(), "dept".into())],
            limit: 1,
            ..Join::default()
        },
        Scan::new(&cache),
    )
    .unwrap();
    let names: Vec<&str> = found.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        ["id", "name", "left.dept", "amount", "day", "right.dept", "floor"]
    );
}

#[test]
fn keys_compare_by_type_and_refusals_name_the_way_out() {
    let scratch = Scratch::new("join-types");
    let dir = scratch.cache(Limits::default());
    let staff = open(&dir, STAFF, Format::Csv);
    let rates = open(&dir, "code,rate,name\n1.0,0.5,x\n2.5,0.7,y\n6,0.9,z\n", Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let (s, r) = (
        Side {
            store: &staff,
            table: "root",
        },
        Side {
            store: &rates,
            table: "root",
        },
    );
    // An int key with a float key, by value: 1 = 1.0, 6 = 6, nothing = 2.5.
    let j = Join {
        on: vec![("id".into(), "code".into())],
        columns: vec!["id".into(), "rate".into()],
        ..Join::default()
    };
    let found = join(s, r, &j, Scan::new(&cache)).unwrap();
    assert_eq!(texts(&found.cells), [["1", "0.5"], ["6", "0.9"]]);
    // Text with a number: refused with both types.
    let j = Join {
        on: vec![("dept".into(), "code".into())],
        ..Join::default()
    };
    let err = join(s, r, &j, Scan::new(&cache)).unwrap_err();
    assert!(
        matches!(
            &err,
            QueryError::KeyTypes {
                left_kind: "text",
                right_kind: "float",
                ..
            }
        ),
        "{err}"
    );
    // A bare name both sides have, not joined on: the two names that would do.
    let j = Join {
        on: vec![("id".into(), "code".into())],
        columns: vec!["name".into()],
        ..Join::default()
    };
    let err = join(s, r, &j, Scan::new(&cache)).unwrap_err();
    assert!(
        matches!(&err, QueryError::Ambiguous { choices, .. } if choices == &["left.name", "right.name"]),
        "{err}"
    );
    let j = Join {
        columns: vec!["left.name".into(), "right.name".into()],
        ..j
    };
    assert_eq!(
        texts(&join(s, r, &j, Scan::new(&cache)).unwrap().cells),
        [["Ann Lee", "x"], ["Flo Kim", "z"]]
    );
    // Past the row cap: refused, naming it.
    let j = Join { max_rows: 1, ..j };
    let err = join(s, r, &j, Scan::new(&cache)).unwrap_err();
    assert!(err.to_string().contains("max_rows is 1"), "{err}");
}

/// Made-up accounts: departments, enabled or not.
const USERS: &str = "\
user_id,dept,enabled
1,sales,true
2,sales,true
3,ops,true
4,ops,false
5,hr,true
";

/// Made-up sign-in methods of the accounts (9 is no account's).
const METHODS: &str = "\
user_id,method
1,fido2
1,password
2,password
3,fido2
3,phone
4,password
9,fido2
";

/// Fewer methods than accounts: the right is hashed.
const FEW_METHODS: &str = "\
user_id,method
1,fido2
1,password
3,fido2
4,password
";

#[test]
fn the_right_is_filtered_before_it_joins_and_anti_gives_the_left_rows_without_a_match() {
    let scratch = Scratch::new("join-anti");
    let dir = scratch.cache(Limits::default());
    let users = open(&dir, USERS, Format::Csv);
    let cache = ChunkCache::new(1 << 20);
    let u = Side {
        store: &users,
        table: "root",
    };
    for (text, hashed) in [(METHODS, "left"), (FEW_METHODS, "right")] {
        let methods = open(&dir, text, Format::Csv);
        let m = Side {
            store: &methods,
            table: "root",
        };
        let fido2 = vec![Condition::new("method", Op::Eq, &["fido2"])];
        let mut j = Join {
            on: vec![("user_id".into(), "user_id".into())],
            kind: JoinKind::Left,
            right_filter: fido2.clone(),
            ..Join::default()
        };
        // Left: every account, matched only with its fido2 method.
        let found = join(u, m, &j, Scan::new(&cache)).unwrap();
        let matched: Vec<Option<u64>> = found.rows.iter().map(|(_, r)| *r).collect();
        assert_eq!(
            matched.iter().map(Option::is_some).collect::<Vec<_>>(),
            [true, false, true, false, false],
            "{hashed} hashed"
        );
        // Anti: the enabled accounts without one, the left's columns alone.
        j.kind = JoinKind::Anti;
        j.filter = vec![Condition::new("enabled", Op::IsTrue, &[])];
        let found = join(u, m, &j, Scan::new(&cache)).unwrap();
        assert_eq!(pairs(&found.rows), [(1, None), (4, None)], "{hashed} hashed");
        let names: Vec<&str> = found.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["user_id", "dept", "enabled"]);
        // An anti join has no right columns: one named is no column of it.
        j.columns = vec!["method".into()];
        let err = join(u, m, &j, Scan::new(&cache)).unwrap_err();
        assert!(
            matches!(&err, QueryError::NoColumn { columns, .. } if columns.len() == 3),
            "{err}"
        );
        j.columns = Vec::new();

        // Grouped: per department, the enabled accounts without fido2.
        let grouping = Grouping {
            by: vec!["dept".into()],
            measures: vec![Aggregate::Rows],
            sort: sort("dept", false),
            ..Grouping::default()
        };
        let found = join_group(u, m, &j, &grouping, Scan::new(&cache)).unwrap();
        let rows: Vec<Vec<Cell>> = found
            .groups
            .iter()
            .map(|g| g.keys.iter().chain(&g.values).cloned().collect())
            .collect();
        assert_eq!(texts(&rows), [["hr", "1"], ["sales", "1"]], "{hashed} hashed");
        assert_eq!((found.total, found.rows), (2, 2));
    }
}

#[test]
fn a_joins_rows_are_grouped_with_distinct_counts_and_paged() {
    let scratch = Scratch::new("join-group");
    let dir = scratch.cache(Limits::default());
    let (users, methods) = (open(&dir, USERS, Format::Csv), open(&dir, METHODS, Format::Csv));
    let cache = ChunkCache::new(1 << 20);
    let (u, m) = (
        Side {
            store: &users,
            table: "root",
        },
        Side {
            store: &methods,
            table: "root",
        },
    );
    // The accounts with a method other than a password: three joined rows, two accounts.
    let j = Join {
        on: vec![("user_id".into(), "user_id".into())],
        right_filter: vec![Condition::new("method", Op::Ne, &["password"])],
        ..Join::default()
    };
    let grouping = Grouping {
        measures: vec![
            Aggregate::Rows,
            of(Measure::CountDistinct, "user_id"),
            of(Measure::CountDistinct, "method"),
        ],
        ..Grouping::default()
    };
    let found = join_group(u, m, &j, &grouping, Scan::new(&cache)).unwrap();
    assert_eq!(
        found.measures,
        ["count", "count_distinct(user_id)", "count_distinct(method)"]
    );
    assert_eq!(texts(&[found.groups[0].values.clone()]), [["3", "2", "2"]]);
    assert_eq!((found.total, found.rows), (1, 3));
    assert_eq!(found.right.rows, 7);

    // By a right column, paged; a measure its column lacks is refused by the join's name.
    let grouping = Grouping {
        by: vec!["method".into()],
        measures: vec![of(Measure::CountDistinct, "dept")],
        limit: 1,
        offset: 1,
        sort: sort("method", false),
        ..Grouping::default()
    };
    let found = join_group(u, m, &j, &grouping, Scan::new(&cache)).unwrap();
    assert_eq!(found.keys[0].name, "method");
    let rows: Vec<Vec<Cell>> = found
        .groups
        .iter()
        .map(|g| g.keys.iter().chain(&g.values).cloned().collect())
        .collect();
    assert_eq!(texts(&rows), [["phone", "1"]]);
    assert_eq!(found.total, 2);
    let grouping = Grouping {
        measures: vec![of(Measure::Sum, "method")],
        ..Grouping::default()
    };
    let err = join_group(u, m, &j, &grouping, Scan::new(&cache)).unwrap_err();
    assert!(
        matches!(&err, QueryError::WrongOp { column, .. } if column == "method"),
        "{err}"
    );
    let grouping = Grouping {
        by: vec!["user_id".into()],
        max_groups: 1,
        ..Grouping::default()
    };
    let err = join_group(u, m, &j, &grouping, Scan::new(&cache)).unwrap_err();
    assert!(err.to_string().contains("max_groups is 1"), "{err}");
}

#[test]
fn a_child_table_filtered_before_it_joins_its_parent_and_anti_from_either_side() {
    let scratch = Scratch::new("join-child-anti");
    let store = open(&scratch.cache(Limits::default()), GROUPS, Format::Json);
    let cache = ChunkCache::new(1 << 20);
    let (parent, child) = (
        Side {
            store: &store,
            table: "root",
        },
        Side {
            store: &store,
            table: "root.rules",
        },
    );
    let allow = vec![Condition::new("access", Op::Eq, &["Allow"])];
    // The groups without an Allow rule: b (no rules) and d (none at all); a has one.
    let j = Join {
        kind: JoinKind::Anti,
        right_filter: allow.clone(),
        ..Join::default()
    };
    let found = join(parent, child, &j, Scan::new(&cache)).unwrap();
    assert_eq!(pairs(&found.rows), [(1, None), (3, None)]);
    // Left: every group, each with its Allow rules alone.
    let j = Join {
        kind: JoinKind::Left,
        right_filter: allow,
        ..Join::default()
    };
    let found = join(parent, child, &j, Scan::new(&cache)).unwrap();
    assert_eq!(pairs(&found.rows), [(0, Some(0)), (1, None), (2, Some(2)), (3, None)]);
    // The child on the left, the right filtered to group a: the rules of the other groups
    // (anti), and every rule with a for a parent (left).
    let only_a = vec![Condition::new("name", Op::Eq, &["a"])];
    let j = Join {
        kind: JoinKind::Anti,
        right_filter: only_a.clone(),
        ..Join::default()
    };
    let found = join(child, parent, &j, Scan::new(&cache)).unwrap();
    assert_eq!(pairs(&found.rows), [(2, None)]);
    let j = Join {
        kind: JoinKind::Left,
        right_filter: only_a,
        ..Join::default()
    };
    let found = join(child, parent, &j, Scan::new(&cache)).unwrap();
    assert_eq!(pairs(&found.rows), [(0, Some(0)), (1, Some(0)), (2, None)]);
}
