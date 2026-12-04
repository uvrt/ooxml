//! A derive over made-up rows, as xlsx-agent 0.1.43's `derive.py` computes it: exact sums,
//! means and medians, shares, rounding once and half away from zero, groups in the order
//! first met, sorting with blanks last, sources as ranges, and what is refused with its way
//! out.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::finish::{Derived, Order};
use super::pass::{Read, Rows};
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
    }
}

fn run(rows: &Made, c: &Call<'_>) -> Result<Derived, Stop> {
    let given = Arguments {
        id: "result",
        where_: &c.where_,
        group_by: (!c.group_by.is_empty()).then_some(c.group_by.as_slice()),
        measures: (!c.measures.is_empty()).then(|| c.measures.clone()),
        coerce: c.coerce.clone(),
    };
    let order = Order {
        sort: &c.sort,
        top: c.top,
        round: c.round,
    };
    let reading = Reading {
        date1904: false,
        dataset: None,
        settings: Cow::Owned(ReadSettings::default()),
        local: None,
    };
    derive(rows, (&given, &order), &reading, |_| Sourcing::Table {
        region: &rows.region,
        keyed: None,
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
