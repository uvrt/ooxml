//! The AutoFilter criteria replayed against what Excel for Mac 16.106 did with them in en_US
//! (excel/observations/filter-excel.json, re-measured with the locale in effect, round 61):
//! for every run of one value list, day list or comparison, the criterion Excel wrote, read
//! back as a [`Criterion`], passes exactly the rows Excel left shown; and a comparison as
//! [`Condition::written`] writes it is what Excel wrote (a lone equality a value list).

use ooxml_sheets::filter::{bool_text, serial_day, Condition, Criterion, Day, Letters, Op, Shown};
use serde_json::Value;

const OBSERVED: &str = include_str!("../../../ooxml-oracle/excel/observations/filter-excel.json");

/// The attribute `name` of the start tag at the head of `tag`.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let head = format!(" {}", tag.split('>').next()?);
    let start = head.find(&format!(" {name}=\""))? + name.len() + 3;
    let rest = tag.get(start - 1..)?;
    Some(&rest[..rest.find('"')?])
}

/// Every start tag named `name` in `xml`, from its name on.
fn tags<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    xml.split(&format!("<{name} "))
        .skip(1)
        .chain(xml.split(&format!("<{name}>")).skip(1))
        .collect()
}

fn op_of(operator: Option<&str>) -> Op {
    match operator {
        None | Some("equal") => Op::Eq,
        Some("notEqual") => Op::Ne,
        Some("greaterThan") => Op::Gt,
        Some("greaterThanOrEqual") => Op::Gte,
        Some("lessThan") => Op::Lt,
        Some("lessThanOrEqual") => Op::Lte,
        Some(other) => panic!("operator {other}"),
    }
}

/// The criterion of the one `filterColumn` Excel wrote, and its column (from 0).
fn written(filter: &str) -> (u32, Criterion) {
    let column = tags(filter, "filterColumn")[0];
    let at = attribute(column, "colId").unwrap().parse().unwrap();
    let customs = tags(column, "customFilter");
    if !customs.is_empty() {
        let mut conditions = customs.iter().map(|c| Condition {
            op: op_of(attribute(c, "operator")),
            value: attribute(c, "val").unwrap().to_owned(),
        });
        let first = conditions.next().unwrap();
        let second = conditions.next();
        let and = tags(column, "customFilters").first().and_then(|c| attribute(c, "and")) == Some("1");
        return (
            at,
            Criterion::Custom {
                first,
                second,
                or: !and,
            },
        );
    }
    let texts = tags(column, "filter")
        .iter()
        .map(|f| attribute(f, "val").unwrap().to_owned())
        .collect();
    let days = tags(column, "dateGroupItem")
        .iter()
        .map(|d| Day {
            year: attribute(d, "year").unwrap().parse().unwrap(),
            month: attribute(d, "month").unwrap().parse().unwrap(),
            day: attribute(d, "day").unwrap().parse().unwrap(),
        })
        .collect();
    let blanks = tags(column, "filters").first().and_then(|f| attribute(f, "blank")) == Some("1");
    (at, Criterion::Values { texts, blanks, days })
}

/// What the sheet's cell shows the filter: Qty General, Price `0.00`, Signed `m/d/yyyy`.
fn shown(column: u32, cell: &Value) -> Shown {
    match cell {
        Value::Null => Shown::Blank,
        Value::String(text) => Shown::Text(text.clone()),
        Value::Bool(value) => Shown::Bool(*value),
        Value::Number(number) => {
            let value = number.as_f64().unwrap();
            match column {
                2 => Shown::Number {
                    value,
                    text: format!("{value:.2}"),
                    day: None,
                },
                3 => {
                    let day = serial_day(value).unwrap();
                    Shown::Number {
                        value,
                        text: format!("{}/{}/{}", day.month, day.day, day.year),
                        day: Some(day),
                    }
                }
                _ => Shown::Number {
                    value,
                    text: ooxml_base::pyfmt::number_text(value),
                    day: None,
                },
            }
        }
        other => panic!("cell {other}"),
    }
}

#[test]
fn each_criterion_excel_wrote_keeps_the_rows_excel_kept() {
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    assert_eq!(observed["locale"], "en_US");
    let rows = observed["rows"]["cells"].as_array().unwrap();
    let mut replayed = 0;
    for run in observed["runs"].as_array().unwrap() {
        let steps = run["steps"].as_array().map(Vec::as_slice).unwrap_or_default();
        let after = &run["after"];
        let filter = after["autoFilter"].as_str().or(after["table_autoFilter"].as_str());
        let ([step], Some(filter)) = (steps, filter) else {
            continue;
        };
        if !step.as_str().unwrap().split('|').nth(3).is_some_and(|f| !f.is_empty()) {
            continue; // buttons only
        }
        assert_eq!(run["outcome"], "ok", "{run}");
        let (at, criterion) = written(filter);
        let hidden: Vec<u64> = (0..rows.len())
            .filter(|&r| criterion.passes(&shown(at, &rows[r][at as usize]), Letters::Plain) != Ok(true))
            .map(|r| r as u64 + 2)
            .collect();
        let excel: Vec<u64> = after["hidden_rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_u64().unwrap())
            .collect();
        assert_eq!(hidden, excel, "{}: {criterion:?}", run["run"]);
        replayed += 1;
    }
    assert!(replayed >= 39, "{replayed} runs replayed");
}

#[test]
fn a_comparison_is_written_as_excel_wrote_it() {
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    let mut compared = 0;
    for run in observed["runs"].as_array().unwrap() {
        let steps = run["steps"].as_array().map(Vec::as_slice).unwrap_or_default();
        let [step] = steps else { continue };
        let parts: Vec<&str> = step.as_str().unwrap().split('|').collect();
        let ("custom", Some(given), None) = (parts[0], parts.get(4), parts.get(5)) else {
            continue;
        };
        let (op, value) = [
            (">=", Op::Gte),
            ("<=", Op::Lte),
            ("<>", Op::Ne),
            (">", Op::Gt),
            ("<", Op::Lt),
            ("=", Op::Eq),
        ]
        .into_iter()
        .find_map(|(sign, op)| given.strip_prefix(sign).map(|v| (op, v)))
        .unwrap();
        let condition = Condition {
            op,
            value: value.to_owned(),
        };
        let after = &run["after"];
        let filter = after["autoFilter"]
            .as_str()
            .or(after["table_autoFilter"].as_str())
            .unwrap();
        let (_, excel) = written(filter);
        if condition.is_value() && !value.is_empty() {
            // a lone equality Excel writes as a one-value list, its text as given
            assert_eq!(
                excel,
                Criterion::Values {
                    texts: vec![value.to_owned()],
                    blanks: false,
                    days: Vec::new()
                },
                "{}",
                run["run"]
            );
        } else if let Criterion::Custom {
            first, second: None, ..
        } = &excel
        {
            let (operator, val) = condition.written();
            assert_eq!(
                (operator.unwrap_or("equal"), val.as_str()),
                (
                    attribute(tags(filter, "customFilter")[0], "operator").unwrap_or("equal"),
                    first.value.as_str()
                ),
                "{}",
                run["run"]
            );
        } else {
            // "=" alone: Excel writes the blank cells as a value list
            assert!(
                matches!(excel, Criterion::Values { blanks: true, .. }),
                "{}",
                run["run"]
            );
        }
        compared += 1;
    }
    assert!(compared >= 20, "{compared} comparisons");
    assert_eq!(bool_text(true), "TRUE");
}

const TEXTS: &str = include_str!("../../../ooxml-oracle/excel/observations/text-order-excel.json");

/// What a cell of the probe's list shows: no value, a formula's empty text, or a value.
fn cell_of(value: &Value) -> Shown {
    match value {
        Value::Null => Shown::Blank,
        Value::Bool(b) => Shown::Bool(*b),
        Value::Number(n) => Shown::Number {
            value: n.as_f64().unwrap(),
            text: n.to_string(),
            day: None,
        },
        Value::String(t) if t == "=\"\"" => Shown::Text(String::new()),
        Value::String(t) => Shown::Text(t.clone()),
        other => panic!("cell {other}"),
    }
}

/// The criterion of a step of the probe: `values <text>` or `custom <mark><value>`.
fn step(text: &str) -> Criterion {
    if let Some(value) = text.strip_prefix("values ") {
        let blanks = value.trim().is_empty() || value == "=";
        return Criterion::Values {
            texts: if blanks { Vec::new() } else { vec![value.to_owned()] },
            blanks,
            days: Vec::new(),
        };
    }
    let given = text.strip_prefix("custom ").unwrap();
    let marks = [
        (">=", Op::Gte),
        ("<=", Op::Lte),
        ("<>", Op::Ne),
        (">", Op::Gt),
        ("<", Op::Lt),
        ("=", Op::Eq),
    ];
    let (mark, op) = marks.into_iter().find(|(mark, _)| given.starts_with(mark)).unwrap();
    Criterion::Custom {
        first: Condition {
            op,
            value: given[mark.len()..].to_owned(),
        },
        second: None,
        or: false,
    }
}

#[test]
fn texts_are_kept_as_excel_keeps_them_or_in_doubt() {
    let observed: Value = serde_json::from_str(TEXTS).unwrap();
    let run = &observed["locales"]["en_US"];
    let (mut counts, mut wrong) = (Vec::new(), Vec::new());
    for (list, steps) in [
        ("words", &run["words"]["filters"]),
        ("singles", &run["singles"]["filters"]),
        ("more", &run["more"]["filters"]),
        ("others", &run["others"]["filters"]),
        ("edges", &run["edges"]),
    ] {
        let cells: Vec<Shown> = observed[list].as_array().unwrap().iter().map(cell_of).collect();
        let (mut known, mut doubt) = (0, 0);
        for (given, shown) in steps.as_object().unwrap() {
            let criterion = step(given);
            for (cell, mark) in cells.iter().zip(shown.as_str().unwrap().chars()) {
                if matches!(cell, Shown::Bool(_)) && given.starts_with("custom") {
                    continue; // refused by the callers
                }
                match criterion.passes(cell, Letters::Plain) {
                    Ok(passes) => {
                        if passes != (mark == '1') {
                            wrong.push(format!("{list}: {given:?} on {cell:?}"));
                        }
                        known += 1;
                    }
                    Err(_) => doubt += 1,
                }
            }
        }
        counts.push((list, known, doubt));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(counts, KEPT);
}

/// Of each list, the cells known to pass or not, and those in doubt.
const KEPT: [(&str, u32, u32); 5] = [
    ("words", 128_147, 4_653),
    ("singles", 12_126, 3_572),
    ("more", 289, 89),
    ("others", 11_887, 203),
    ("edges", 1_016, 13),
];
