//! A derive over made-up rows, as xlsx-agent 0.1.43's `derive.py` computes it: exact sums,
//! means and medians, shares, rounding once and half away from zero, groups in the order
//! first met, sorting with blanks last, sources as ranges, and what is refused with its way
//! out.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::finish::{Derived, Order};
use super::pass::{Numeral, Read, Rows};
use super::plan::{Arguments, Columns, MeasureArgs, Stop};
use super::sources::Sourcing;
use super::{derive, Reading};
use crate::args::DeriveSort;
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::source::{Region, RegionKind, Shape};
use ooxml_sheets::{Area, Cell};
use ooxml_tools::ToolError;
use serde_json::{json, Map, Value};
use std::borrow::Cow;

/// Made-up rows of table Sales, its header in row 1 of sheet S from column A: each cell as a
/// read gives it (`t`, `v`).
struct Made {
    region: Region,
    rows: Vec<Vec<Value>>,
}

impl Columns for Made {
    fn names(&self) -> &[String] {
        &self.region.columns
    }

    fn index(&self, name: &str) -> Result<usize, ToolError> {
        let folded = ooxml_base::pystr::casefold(name);
        self.region
            .columns
            .iter()
            .position(|c| ooxml_base::pystr::casefold(c) == folded)
            .ok_or_else(|| ToolError::internal(format!("no column {name}"), "test"))
    }
}

impl Rows for Made {
    fn count(&self) -> usize {
        self.rows.len()
    }

    fn value(&self, position: usize, offset: usize) -> Result<Read, ToolError> {
        let mut json: Map<String, Value> = self.rows[position - 1][offset].as_object().cloned().unwrap_or_default();
        let row = u32::try_from(position + 1).unwrap();
        let letter = char::from(b'A' + u8::try_from(offset).unwrap());
        json.insert("a".into(), Value::from(format!("S!{letter}{row}")));
        Ok(Read {
            json,
            row,
            cleaned: false,
            unmatched: false,
            number: Numeral::Pass,
        })
    }
}

fn made(columns: &[&str], rows: Vec<Vec<Value>>) -> Made {
    let area = Area {
        first: Cell { row: 1, column: 1 },
        last: Cell {
            row: u32::try_from(rows.len() + 1).unwrap(),
            column: u32::try_from(columns.len()).unwrap(),
        },
    };
    let region = Region {
        kind: RegionKind::Table,
        name: "Sales".into(),
        scope: None,
        hidden: false,
        sheet: "S".into(),
        sheet_id: Some(1),
        area,
        header_rows: 1,
        totals_rows: 0,
        columns: columns.iter().map(|c| (*c).to_owned()).collect(),
        key: None,
        flags: Vec::new(),
        headers: Vec::new(),
        notes: Vec::new(),
        about: None,
        shape: Shape::Rows,
        capacity: None,
        derived: Vec::new(),
        span: None,
        title: None,
        fills: Vec::new(),
    };
    Made { region, rows }
}

fn n(v: f64) -> Value {
    json!({"t": "number", "v": v})
}

fn s(v: &str) -> Value {
    json!({"t": "text", "v": v})
}

fn blank() -> Value {
    json!({"t": "blank", "v": null})
}

/// Region and amount, ten rows over three regions.
fn sales() -> Made {
    let rows = [
        ("North", 0.1),
        ("South", 2.5),
        ("North", 0.2),
        ("East", -2.5),
        ("North", 0.3),
        ("South", 3.5),
        ("East", 1.0),
        ("South", 0.5),
        ("East", 2.0),
        ("East", 4.0),
    ];
    made(
        &["Region", "Amount"],
        rows.iter().map(|(r, a)| vec![s(r), n(*a)]).collect(),
    )
}

struct Call<'a> {
    group_by: Vec<String>,
    measures: Vec<MeasureArgs<'a>>,
    where_: Vec<Map<String, Value>>,
    sort: Vec<DeriveSort>,
    top: Option<i64>,
    round: Option<i64>,
    coerce: Vec<&'static str>,
    bins: Option<(&'a str, Vec<String>)>,
    pivot: Option<&'a str>,
    pivot_values: Option<Vec<String>>,
}

fn call<'a>(group_by: &[&str], measures: &[MeasureArgs<'a>]) -> Call<'a> {
    Call {
        group_by: group_by.iter().map(|g| (*g).to_owned()).collect(),
        measures: measures.to_vec(),
        where_: Vec::new(),
        sort: Vec::new(),
        top: None,
        round: None,
        coerce: Vec::new(),
        bins: None,
        pivot: None,
        pivot_values: None,
    }
}

fn run(rows: &Made, c: &Call<'_>) -> Result<Derived, Stop> {
    let given = Arguments {
        id: "result",
        where_: &c.where_,
        group_by: (!c.group_by.is_empty()).then_some(c.group_by.as_slice()),
        measures: (!c.measures.is_empty()).then(|| c.measures.clone()),
        bins: c.bins.as_ref().map(|(column, edges)| (*column, edges.as_slice(), None)),
        pivot: (c.pivot, c.pivot_values.as_deref()),
        coerce: c.coerce.clone(),
    };
    let order = Order {
        sort: &c.sort,
        top: c.top,
        round: c.round,
    };
    let reading = Reading {
        text: None,
        date1904: false,
        dataset: None,
        settings: Cow::Owned(ReadSettings::default()),
        local: None,
    };
    derive(rows, (&given, &order), &reading, |_| {
        Ok(Sourcing::Table {
            region: &rows.region,
            keyed: None,
        })
    })
    .map(|(_, d)| d)
}

fn refused(stop: Stop) -> (&'static str, &'static str, String) {
    match stop {
        Stop::Derive(e) => (e.code, e.field, e.message.clone()),
        Stop::Tool(e) => panic!("{e:?}"),
    }
}

#[test]
fn sums_and_means_are_exact_then_rounded_once() {
    let rows = sales();
    let measures = [("sum", Some("Amount"), None), ("mean", Some("Amount"), None)];
    let d = run(&rows, &call(&["Region"], &measures)).unwrap();
    assert_eq!(d.columns, ["Region", "sum Amount", "mean Amount"]);
    assert_eq!(d.types, ["text", "number", "number"]);
    // groups in the order first met; 0.1 + 0.2 + 0.3 is 0.6, not 0.6000000000000001
    assert_eq!(d.rows[0], [json!("North"), json!(0.6), json!(0.2)]);
    assert_eq!(d.rows[1], [json!("South"), json!(6.5), json!(6.5 / 3.0)]);
    assert_eq!(d.rows[2], [json!("East"), json!(4.5), json!(1.125)]);
    assert_eq!((d.matched, d.used, d.groups), (10, 10, 3));
    assert_eq!(d.address, "t:Sales");
}

#[test]
fn rounding_is_half_away_from_zero_and_the_unrounded_is_kept() {
    let rows = made(
        &["K", "V"],
        vec![vec![s("a"), n(2.5)], vec![s("b"), n(-2.5)], vec![s("c"), n(0.125)]],
    );
    let mut c = call(&["K"], &[("sum", Some("V"), None)]);
    c.round = Some(0);
    let d = run(&rows, &c).unwrap();
    let values: Vec<&Value> = d.rows.iter().map(|r| &r[1]).collect();
    assert_eq!(values, [&json!(3.0), &json!(-3.0), &json!(0.0)]);
    assert_eq!(d.unrounded[2][1], json!(0.125));
    assert_eq!(d.digits, [("sum V".to_owned(), 0)]);
    c.round = Some(2);
    assert_eq!(run(&rows, &c).unwrap().rows[2][1], json!(0.13));
}

#[test]
fn a_median_of_an_even_count_is_the_mean_of_the_middle_two() {
    let rows = made(&["V"], [4.0, 1.0, 100.0, 2.0].iter().map(|v| vec![n(*v)]).collect());
    let d = run(&rows, &call(&[], &[("median", Some("V"), None)])).unwrap();
    assert_eq!(d.rows, [vec![json!(3.0)]]);
}

#[test]
fn shares_counts_and_distinct_counts() {
    let rows = sales();
    let measures = [
        ("count", None, Some("rows")),
        ("share", None, Some("of_rows")),
        ("share", Some("Amount"), None),
        ("distinct", Some("Amount"), None),
    ];
    let d = run(&rows, &call(&["Region"], &measures)).unwrap();
    assert_eq!(d.types, ["text", "number", "percent", "percent", "number"]);
    assert_eq!(d.rows[0][1..3], [json!(3), json!(0.3)]);
    assert_eq!(d.rows[2][4], json!(4));
    // the total a share is a fraction of: 11.6 over ten cells
    let (name, total) = &d.totals[1];
    assert_eq!(
        (name.as_str(), &total.value, total.count),
        ("share Amount", &json!(11.6), 10)
    );
    assert_eq!(d.rows[0][3], json!(0.6 / 11.6));
}

#[test]
fn extremes_firsts_and_lasts_are_cells_values() {
    let rows = sales();
    let measures = [
        ("min", Some("Amount"), None),
        ("max", Some("Amount"), None),
        ("first", Some("Amount"), None),
        ("last", Some("Amount"), None),
    ];
    let d = run(&rows, &call(&["Region"], &measures)).unwrap();
    assert_eq!(d.rows[2][1..], [json!(-2.5), json!(4.0), json!(-2.5), json!(4.0)]);
}

#[test]
fn a_sort_puts_rows_without_a_value_last_and_keeps_ties_in_order() {
    let rows = made(
        &["K", "V"],
        vec![
            vec![s("a"), n(2.0)],
            vec![s("b"), blank()],
            vec![s("c"), n(5.0)],
            vec![s("d"), n(2.0)],
        ],
    );
    let mut c = call(&["K"], &[("sum", Some("V"), Some("total"))]);
    c.sort = vec![DeriveSort {
        column: "total".into(),
        desc: Some(true),
    }];
    let d = run(&rows, &c).unwrap();
    let keys: Vec<&Value> = d.rows.iter().map(|r| &r[0]).collect();
    assert_eq!(keys, [&json!("c"), &json!("a"), &json!("d"), &json!("b")]);
    c.top = Some(2);
    assert_eq!(run(&rows, &c).unwrap().rows.len(), 2);
}

#[test]
fn a_sort_by_an_input_column_suggests_its_measure() {
    let rows = sales();
    let mut c = call(&["Region"], &[("sum", Some("Amount"), None)]);
    c.sort = vec![DeriveSort {
        column: "Amount".into(),
        desc: None,
    }];
    let (code, field, message) = refused(run(&rows, &c).unwrap_err());
    assert_eq!((code, field), ("bad_sort", "sort"));
    assert!(message.contains("did you mean 'sum Amount', its measure?"), "{message}");
}

#[test]
fn a_measure_of_the_wrong_type_is_refused_and_text_left_out_is_counted() {
    let (code, field, _) = refused(run(&sales(), &call(&[], &[("sum", Some("Region"), None)])).unwrap_err());
    assert_eq!((code, field), ("wrong_type", "measures"));
    let rows = made(&["V"], vec![vec![n(1.0)], vec![s("n/a")], vec![n(2.0)], vec![n(4.0)]]);
    let d = run(&rows, &call(&[], &[("sum", Some("V"), None)])).unwrap();
    assert_eq!(d.rows, [vec![json!(7.0)]]);
    let (column, reasons) = &d.excluded[0];
    assert_eq!(column, "sum V");
    assert_eq!(reasons[0].1.first, ["S!A3"]);
}

#[test]
fn sources_are_ranges_of_consecutive_rows() {
    let rows = sales();
    let d = run(&rows, &call(&["Region"], &[("sum", Some("Amount"), None)])).unwrap();
    // North: rows 2, 4 and 6; its key cells the same rows of column A
    assert_eq!(d.sources[0][1], ["S!B2", "S!B4", "S!B6"]);
    assert_eq!(d.sources[0][0], ["S!A2", "S!A4", "S!A6"]);
    let d = run(&rows, &call(&[], &[("sum", Some("Amount"), None)])).unwrap();
    assert_eq!(d.sources[0][0], ["S!B2:B11"]);
}

#[test]
fn a_filter_counts_what_matched() {
    let rows = sales();
    let mut c = call(&[], &[("count", None, None)]);
    c.where_ = vec![json!({"column": "Region", "op": "eq", "value": "East"})
        .as_object()
        .cloned()
        .unwrap()];
    let d = run(&rows, &c).unwrap();
    assert_eq!((d.matched, d.used), (4, 4));
    assert_eq!(d.rows, [vec![json!(4)]]);
}

#[test]
fn too_many_rows_is_a_limit_with_top_as_the_way_out() {
    let rows = made(&["K"], (0..1001).map(|i| vec![n(f64::from(i))]).collect());
    let (code, field, _) = refused(run(&rows, &call(&["K"], &[("count", None, None)])).unwrap_err());
    assert_eq!((code, field), ("too_many_rows", "top"));
    let mut c = call(&["K"], &[("count", None, None)]);
    c.top = Some(10);
    assert_eq!(run(&rows, &c).unwrap().rows.len(), 10);
}

#[test]
fn a_blank_columns_blanks_are_left_out_not_measured() {
    let rows = made(&["K", "V"], vec![vec![s("a"), blank()], vec![s("a"), blank()]]);
    let d = run(
        &rows,
        &call(&["K"], &[("distinct", Some("V"), None), ("last", Some("V"), None)]),
    )
    .unwrap();
    assert_eq!(d.rows, [vec![json!("a"), json!(0), Value::Null]]);
    assert_eq!(d.sources[0][1], Vec::<String>::new());
    let (_, reasons) = &d.excluded[0];
    assert_eq!((reasons[0].0, reasons[0].1.count), ("blank", 2));
}

#[test]
fn coerced_text_is_read_as_what_it_writes_out_and_counted() {
    let text = |v: &str, issue: &str| json!({"t": "text", "v": v, "issue": issue});
    let n = |v: f64| json!({"t": "number", "v": v});
    let rows = made(
        &["Day", "Amount"],
        vec![
            vec![text("2026-01-05", "date_as_text"), n(1.5)],
            vec![
                json!({"t": "date", "v": "2026-01-05", "serial": 46027.0}),
                text("1,234.5", "number_as_text"),
            ],
            vec![
                json!({"t": "date", "v": "2026-01-06", "serial": 46028.0}),
                text("12%", "number_as_text"),
            ],
            vec![json!({"t": "date", "v": "2026-01-06", "serial": 46028.0}), n(2.0)],
        ],
    );
    let measures = [("sum", Some("Amount"), None), ("max", Some("Amount"), None)];
    // without coerce: the text is left out of the sum, counted by why
    let plain = run(&rows, &call(&["Day"], &measures)).unwrap();
    assert_eq!(plain.rows[0][1], json!(1.5));
    assert!(plain.coerced.is_empty());
    let mut c = call(&["Day"], &measures);
    c.coerce = vec!["number_as_text", "date_as_text"];
    let d = run(&rows, &c).unwrap();
    // the ISO text groups with its day, shown as the date; the numbers are summed exactly
    assert_eq!(d.rows.len(), 2);
    assert_eq!(d.rows[0][0], json!("2026-01-05"));
    assert_eq!(d.rows[0][1], json!(1236.0));
    assert_eq!(d.rows[0][2], json!(1234.5));
    assert_eq!(d.rows[1][1], json!(2.12));
    let coerced: Vec<(&str, usize)> = d.coerced.iter().map(|(c, n)| (c.as_str(), n.count)).collect();
    assert_eq!(coerced, [("sum Amount", 2), ("max Amount", 2), ("Day", 1)]);
}

/// `made`'s rows as a rows table: every value as read, its source its own cell.
fn rows_of(made: &Made) -> super::rows::RowsTable {
    let width = made.region.columns.len();
    let rows: Vec<Vec<Read>> = (1..=made.rows.len())
        .map(|p| {
            (0..width)
                .map(|o| {
                    let mut read = made.value(p, o).unwrap();
                    read.row = u32::try_from(p).unwrap();
                    read
                })
                .collect()
        })
        .collect();
    let sources = rows
        .iter()
        .map(|r| r.iter().map(|v| vec![v.a().to_owned()]).collect())
        .collect();
    super::rows::RowsTable {
        columns: made.region.columns.clone(),
        rows,
        sources,
        address: "t:Sales".into(),
        keys: 0,
        date1904: false,
        formats: vec![None; width],
        marks: std::collections::HashMap::new(),
    }
}

/// A derive with `where` alone of `made`.
fn kept(made: &Made, c: &Call<'_>) -> Result<Derived, Stop> {
    kept_by(made, c, super::rows::Kept::Where)
}

/// A derive of `made`'s rows, made so by `by`.
fn kept_by(made: &Made, c: &Call<'_>, by: super::rows::Kept) -> Result<Derived, Stop> {
    let given = Arguments {
        id: "kept",
        where_: &c.where_,
        group_by: None,
        measures: None,
        bins: None,
        pivot: (None, None),
        coerce: c.coerce.clone(),
    };
    let order = Order {
        sort: &c.sort,
        top: c.top,
        round: c.round,
    };
    let reading = Reading {
        text: None,
        date1904: false,
        dataset: None,
        settings: Cow::Owned(ReadSettings::default()),
        local: None,
    };
    super::rows::filtered(made, &rows_of(made), (&given, &order), &reading, by)
}

/// What the arguments `json` of a derive make rows of, if anything.
fn made_by(json: Value) -> Option<super::rows::Kept> {
    let mut all = json!({"doc": "d1", "from": "t:Sales", "id": "x"});
    all.as_object_mut().unwrap().extend(json.as_object().cloned().unwrap());
    let (args, _) = <crate::args::XlsxDerive as ooxml_tools::ToolArgs>::accept(all, Some("xlsx")).unwrap();
    super::alone(&args)
}

#[test]
fn sort_or_top_with_nothing_grouped_or_measured_is_rows_and_else_a_count_stays_one() {
    use super::rows::Kept;
    let by = json!([{"column": "Amount", "desc": true}]);
    assert_eq!(made_by(json!({"sort": by, "top": 3})), Some(Kept::Order));
    assert_eq!(made_by(json!({"top": 3})), Some(Kept::Order));
    assert_eq!(made_by(json!({"sort": by})), Some(Kept::Order));
    let filter = json!([{"column": "Region", "op": "not_blank"}]);
    assert_eq!(made_by(json!({"where": filter, "top": 3})), Some(Kept::Where));
    for counted in [
        json!({}),
        json!({"sort": []}),
        json!({"round": 1}),
        json!({"top": 3, "group_by": ["Region"]}),
        json!({"top": 3, "measures": [{"fn": "count"}]}),
    ] {
        assert_eq!(made_by(counted.clone()), None, "{counted}");
    }
}

#[test]
fn the_top_rows_by_a_column_are_whole_rows_and_a_count_is_said_how() {
    let rows = sales();
    let mut c = call(&[], &[]);
    c.sort = vec![DeriveSort {
        column: "Amount".into(),
        desc: Some(true),
    }];
    c.top = Some(2);
    let by = super::rows::Kept::Order;
    let d = kept_by(&rows, &c, by).unwrap();
    assert_eq!(d.columns, ["Region", "Amount"]);
    assert_eq!(
        d.rows,
        [vec![json!("East"), json!(4.0)], vec![json!("South"), json!(3.5)]]
    );
    assert_eq!(d.sources[0], [vec!["S!A11".to_owned()], vec!["S!B11".to_owned()]]);
    c.sort[0].column = "count".into();
    let (code, _, message) = refused(kept_by(&rows, &c, by).unwrap_err());
    assert_eq!(code, "bad_sort");
    assert!(
        message.contains("one of Region, Amount") && message.contains("measures [{fn: count}]"),
        "{message}"
    );
    c.round = Some(1);
    let (code, _, message) = refused(kept_by(&rows, &c, by).unwrap_err());
    assert_eq!(code, "bad_round");
    assert!(message.contains("sort or top"), "{message}");
}

fn test(column: &str, op: &str, value: Option<&str>) -> Map<String, Value> {
    let mut out = json!({"column": column, "op": op}).as_object().cloned().unwrap();
    if let Some(v) = value {
        out.insert("value".into(), Value::from(v));
    }
    out
}

#[test]
fn where_alone_keeps_the_rows_that_pass_every_column_with_their_own_cells() {
    let rows = made(
        &["Region", "Amount"],
        vec![
            vec![s("North"), n(1.0)],
            vec![s("South"), s("n/a")],
            vec![s("North"), blank()],
            vec![s("East"), n(4.0)],
        ],
    );
    let mut c = call(&[], &[]);
    c.where_ = vec![test("Amount", "gte", Some("0"))];
    let d = kept(&rows, &c).unwrap();
    assert_eq!(d.columns, ["Region", "Amount"]);
    assert_eq!(
        d.rows,
        [vec![json!("North"), json!(1.0)], vec![json!("East"), json!(4.0)]]
    );
    assert_eq!(d.unrounded, d.rows);
    assert_eq!(d.types, ["text", "number"]);
    assert_eq!(d.sources[1], [vec!["S!A5".to_owned()], vec!["S!B5".to_owned()]]);
    assert_eq!((d.matched, d.used, d.groups, d.key_columns), (2, 2, 2, 0));
    // text in a number column is not compared, and counted
    assert_eq!(d.not_compared[0].0, "Amount");
    assert_eq!(d.not_compared[0].1.first, ["S!B3"]);
    // nothing is rounded: the values are cells as stored
    assert!(d.digits.is_empty());
}

#[test]
fn where_alone_sorts_blanks_last_and_counts_groups_before_top() {
    let rows = made(
        &["Region", "Amount"],
        vec![
            vec![s("b"), n(2.0)],
            vec![s("A"), blank()],
            vec![s("c"), n(1.0)],
            vec![s("a"), n(3.0)],
        ],
    );
    let mut c = call(&[], &[]);
    c.where_ = vec![test("Region", "not_blank", None)];
    c.sort = vec![DeriveSort {
        column: "amount".into(),
        desc: Some(true),
    }];
    c.top = Some(3);
    let d = kept(&rows, &c).unwrap();
    let order: Vec<&Value> = d.rows.iter().map(|r| &r[0]).collect();
    assert_eq!(order, [&json!("a"), &json!("b"), &json!("c")]);
    assert_eq!(d.groups, 4);
    // text sorts by its folded text first: "a" before "A" only as written
    c.sort = vec![DeriveSort {
        column: "Region".into(),
        desc: None,
    }];
    c.top = None;
    let d = kept(&rows, &c).unwrap();
    let order: Vec<&Value> = d.rows.iter().map(|r| &r[0]).collect();
    assert_eq!(order, [&json!("A"), &json!("a"), &json!("b"), &json!("c")]);
}

#[test]
fn where_alone_refuses_round_first_and_a_sort_by_no_column_with_the_columns() {
    let rows = sales();
    let mut c = call(&[], &[]);
    c.where_ = vec![test("Nope", "not_blank", None)];
    c.round = Some(1);
    let (code, field, message) = refused(kept(&rows, &c).unwrap_err());
    assert_eq!((code, field), ("bad_round", "round"));
    assert!(message.contains("rows' cells as stored"), "{message}");
    c.round = None;
    c.where_ = vec![test("Region", "not_blank", None)];
    c.sort = vec![DeriveSort {
        column: "Amont".into(),
        desc: None,
    }];
    match kept(&rows, &c).unwrap_err() {
        Stop::Derive(e) => {
            assert_eq!(e.code, "bad_sort");
            assert_eq!(e.options, ["Region", "Amount"]);
            assert!(e.message.contains("did you mean 'Amount'?"), "{}", e.message);
        }
        Stop::Tool(e) => panic!("{e:?}"),
    }
}

#[test]
fn where_alone_past_a_result_s_rows_names_the_count_as_the_way_out() {
    let rows = made(&["Amount"], (0..1001).map(|i| vec![n(f64::from(i))]).collect());
    let mut c = call(&[], &[]);
    c.where_ = vec![test("Amount", "gte", Some("0"))];
    let (code, field, message) = refused(kept(&rows, &c).unwrap_err());
    assert_eq!((code, field), ("too_many_rows", "top"));
    assert!(message.ends_with("or count them: measures [{fn: count}]"), "{message}");
    c.top = Some(1000);
    assert_eq!(kept(&rows, &c).unwrap().rows.len(), 1000);
}

#[test]
fn where_alone_keeps_a_list_as_its_items_one_per_line() {
    let rows = made(
        &["Ref", "Tags"],
        vec![
            vec![s("I-2"), json!({"t": "list", "v": ["b", "c"]})],
            vec![s("I-1"), json!({"t": "list", "v": ["a", "z"]})],
        ],
    );
    let mut c = call(&[], &[]);
    c.where_ = vec![test("Ref", "not_blank", None)];
    c.sort = vec![DeriveSort {
        column: "Tags".into(),
        desc: None,
    }];
    let d = kept(&rows, &c).unwrap();
    assert_eq!(d.rows[0][0], json!("I-1"));
    assert_eq!(d.types[1], "list");
    let dataset = super::dataset(&d, None, None).unwrap();
    assert_eq!(dataset.rows()[0][1], ooxml_tools::sources::Cell::Text("a\nz".into()));
    let table = crate::dataset::DatasetTable::new("kept", &dataset);
    assert_eq!(table.value(1, 1, None).t, "list");
}

fn binned<'a>(group_by: &[&str], column: &'a str, edges: &[&str]) -> Call<'a> {
    let mut c = call(group_by, &[]);
    c.bins = Some((column, edges.iter().map(|e| (*e).to_owned()).collect()));
    c
}

#[test]
fn bins_list_every_bin_of_every_group_the_last_closed() {
    let rows = sales();
    let d = run(&rows, &binned(&["Region"], "Amount", &["0", "1", "4"])).unwrap();
    assert_eq!(d.columns, ["Region", "Amount", "count"]);
    assert_eq!(d.types, ["text", "text", "number"]);
    assert_eq!(d.key_columns, 2);
    let rows_of: Vec<(Value, Value, Value)> = d
        .rows
        .iter()
        .map(|r| (r[0].clone(), r[1].clone(), r[2].clone()))
        .collect();
    assert_eq!(
        rows_of,
        [
            (json!("North"), json!("[0, 1)"), json!(3)),
            (json!("North"), json!("[1, 4]"), json!(0)),
            (json!("South"), json!("[0, 1)"), json!(1)),
            (json!("South"), json!("[1, 4]"), json!(2)),
            (json!("East"), json!("[0, 1)"), json!(0)),
            (json!("East"), json!("[1, 4]"), json!(3)),
        ]
    );
    // an empty bin names no cells; -2.5 lies outside every bin and is left out, counted
    assert!(d.sources[1][1].is_empty() && d.sources[1][0].is_empty());
    assert_eq!(d.left_out[0].0, "Amount");
    assert_eq!(d.left_out[0].1[0].0, "outside_bins");
    assert_eq!((d.matched, d.used, d.groups), (10, 9, 6));
}

#[test]
fn bins_without_rows_or_groups_are_listed_once_and_edges_written_as_excel_writes_them() {
    let rows = made(&["Amount"], vec![vec![n(0.5)], vec![n(2.0)]]);
    let d = run(&rows, &binned(&[], "Amount", &["0.0", "1e0", "2.50"])).unwrap();
    assert_eq!(
        d.rows,
        [vec![json!("[0, 1)"), json!(1)], vec![json!("[1, 2.5]"), json!(1)]]
    );
    let mut c = binned(&[], "Amount", &["0", "1"]);
    c.where_ = vec![test("Amount", "gte", Some("10"))];
    let d = run(&rows, &c).unwrap();
    assert_eq!(d.rows, [vec![json!("[0, 1]"), json!(0)]]);
}

#[test]
fn bins_refuse_edges_that_do_not_increase_or_are_not_of_the_type() {
    let rows = sales();
    let (code, field, message) = refused(run(&rows, &binned(&[], "Amount", &["1", "1"])).unwrap_err());
    assert_eq!(
        (code, field, message.as_str()),
        ("bad_bins", "bins", "bins' edges are to increase strictly")
    );
    let (code, _, message) = refused(run(&rows, &binned(&[], "Amount", &["1", "x"])).unwrap_err());
    assert_eq!(code, "wrong_type");
    assert!(message.starts_with("Amount is a number column: each edge"), "{message}");
    let (code, _, message) = refused(run(&rows, &binned(&[], "Region", &["1", "2"])).unwrap_err());
    assert_eq!(code, "wrong_type");
    assert!(message.contains("bins take a number, percent, date"), "{message}");
    let (code, _, _) = refused(run(&rows, &binned(&["Amount"], "Amount", &["1", "2"])).unwrap_err());
    assert_eq!(code, "bad_bins");
    let (code, _, _) = refused(run(&rows, &binned(&[], "Amount", &["1"])).unwrap_err());
    assert_eq!(code, "bad_bins");
}

fn pivoted<'a>(group_by: &[&str], pivot: &'a str, measures: &[MeasureArgs<'a>], values: Option<&[&str]>) -> Call<'a> {
    let mut c = call(group_by, measures);
    c.pivot = Some(pivot);
    c.pivot_values = values.map(|v| v.iter().map(|x| (*x).to_owned()).collect());
    c
}

/// Kind, region and amount: kinds a, b, c; region North twice in kind c only.
fn kinds() -> Made {
    let rows = [
        ("a", "East", 1.0),
        ("b", "South", 2.0),
        ("a", "South", 0.25),
        ("c", "North", 4.0),
        ("a", "East", 2.0),
        ("c", "North", 1.0),
    ];
    made(
        &["Kind", "Region", "Amount"],
        rows.iter().map(|(k, r, a)| vec![s(k), s(r), n(*a)]).collect(),
    )
}

#[test]
fn a_pivot_spreads_each_measure_over_the_values_in_the_order_met() {
    let rows = kinds();
    let d = run(&rows, &pivoted(&["Kind"], "Region", &[], None)).unwrap();
    assert_eq!(d.columns, ["Kind", "East", "South", "North"]);
    assert_eq!(d.types, ["text", "number", "number", "number"]);
    assert_eq!(d.key_columns, 1);
    assert_eq!(d.rows[0], [json!("a"), json!(2), json!(1), json!(0)]);
    assert_eq!(d.rows[2], [json!("c"), json!(0), json!(0), json!(2)]);
    // a count's sources are its cell's own rows (in the first group column); the key's, every
    // row of the group
    assert_eq!(d.sources[0][1], ["S!A2", "S!A6"]);
    assert_eq!(d.sources[0][0], ["S!A2", "S!A4", "S!A6"]);
    assert!(d.sources[0][3].is_empty());
    assert_eq!(d.pivot_columns[2].0, "North");
    assert_eq!(d.pivot_columns[2].1.measure, "count");

    let measures = [("count", None, None), ("sum", Some("Amount"), Some("total"))];
    let mut c = pivoted(&[], "Region", &measures, None);
    c.round = Some(0);
    let d = run(&rows, &c).unwrap();
    assert_eq!(
        d.columns,
        [
            "East count",
            "East total",
            "South count",
            "South total",
            "North count",
            "North total"
        ]
    );
    assert_eq!(d.rows[0][3], json!(2.0));
    assert_eq!(d.unrounded[0][3], json!(2.25));
    // the digits are the measure's, by its name; each of its columns is rounded alike
    assert_eq!(d.digits, [("total".to_owned(), 0)]);
}

#[test]
fn listed_pivot_values_fix_the_columns_and_name_what_was_not_listed() {
    let rows = kinds();
    let measures = [("count", None, None), ("sum", Some("Amount"), None)];
    let d = run(
        &rows,
        &pivoted(&["Kind"], "Region", &measures, Some(&["South", "West", ""])),
    )
    .unwrap();
    assert_eq!(
        d.columns,
        [
            "Kind",
            "South count",
            "South sum Amount",
            "West count",
            "West sum Amount",
            "(blank) count",
            "(blank) sum Amount"
        ]
    );
    // a value without rows has count 0 and no other value; a group of unlisted rows only is a row
    assert_eq!(d.rows[1][3..5], [json!(0), Value::Null]);
    assert_eq!(
        d.rows[2],
        [
            json!("c"),
            json!(0),
            Value::Null,
            json!(0),
            Value::Null,
            json!(0),
            Value::Null
        ]
    );
    assert_eq!((d.matched, d.used, d.groups), (6, 2, 3));
    assert_eq!(d.left_out[0].0, "Region");
    assert_eq!(d.left_out[0].1[0].0, "not_listed");
    assert_eq!(d.left_out[0].1[0].1.count, 4);
    let unlisted: Vec<(&str, usize)> = d.pivot_unlisted.iter().map(|u| (u.name.as_str(), u.rows)).collect();
    assert_eq!(unlisted, [("East", 2), ("North", 2)]);
}

#[test]
fn pivot_columns_named_alike_get_their_type_the_blank_cells_never() {
    let rows = made(
        &["P"],
        vec![
            vec![s("1")],
            vec![n(1.0)],
            vec![s("(blank)")],
            vec![blank()],
            vec![s("")],
            vec![json!({"t": "bool", "v": true})],
            vec![s("1 (text)")],
        ],
    );
    let d = run(&rows, &pivoted(&[], "P", &[], None)).unwrap();
    assert_eq!(
        d.columns,
        [
            "1",
            "1 (number)",
            "(blank) (text)",
            "(blank)",
            "(empty text)",
            "true",
            "1 (text)"
        ]
    );
    let d = run(&rows, &pivoted(&[], "P", &[], Some(&["(blank)", "", "1 (text)", "1"]))).unwrap();
    assert_eq!(d.columns, ["(blank) (text)", "(blank)", "1 (text)", "1"]);
}

#[test]
fn a_pivot_refuses_a_grouped_column_repeated_or_mistyped_values_and_too_many() {
    let rows = kinds();
    let refusal = |c: &Call<'_>| refused(run(&rows, c).unwrap_err());
    assert_eq!(
        refusal(&pivoted(&["Kind"], "kind", &[], None)),
        (
            "bad_pivot",
            "pivot",
            "Kind is grouped already; a pivot column is another".to_owned()
        )
    );
    let mut c = call(&["Kind"], &[]);
    c.pivot_values = Some(vec!["a".into()]);
    assert_eq!(refusal(&c).0, "bad_pivot");
    assert_eq!(
        refusal(&pivoted(&[], "Amount", &[], Some(&["1", "1.0"]))),
        (
            "bad_pivot",
            "pivot_values",
            "pivot_values[1] repeats pivot_values[0] (as its number column reads them): list each value once"
                .to_owned()
        )
    );
    let (code, field, message) = refusal(&pivoted(&[], "Amount", &[], Some(&["", "x"])));
    assert_eq!((code, field), ("wrong_type", "pivot_values"));
    assert!(
        message.starts_with("pivot_values[1] is not a number: Amount is a number column"),
        "{message}"
    );
    let many: Vec<String> = (0..101).map(|i| i.to_string()).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(refusal(&pivoted(&[], "Amount", &[], Some(&many))).0, "bad_pivot");
    let measures = [("count", None, Some("n")), ("sum", Some("Amount"), Some("N"))];
    assert_eq!(refusal(&pivoted(&[], "Region", &measures, None)).0, "duplicate_name");
    let mut c = pivoted(&["Kind"], "Region", &[], None);
    c.sort = vec![DeriveSort {
        column: "Amount".into(),
        desc: None,
    }];
    let (code, _, message) = refusal(&c);
    assert_eq!(code, "bad_sort");
    assert!(
        message.contains("one of Kind, count or a pivot's (see pivot_columns)"),
        "{message}"
    );

    let wide = made(&["V"], (0..101).map(|i| vec![n(f64::from(i))]).collect());
    let (code, field, _) = refused(run(&wide, &pivoted(&[], "V", &[], None)).unwrap_err());
    assert_eq!((code, field), ("too_many_columns", "pivot"));
}
