//! The AutoFilter criteria replayed against what Excel for Mac 16.106 did with them in en_US
//! (excel/observations/filter-excel.json, re-measured with the locale in effect, round 61):
//! for every run of one value list, day list or comparison, the criterion Excel wrote, read
//! back as a [`Criterion`], passes exactly the rows Excel left shown; and a comparison as
//! [`Condition::written`] writes it is what Excel wrote (a lone equality a value list).

use ooxml_sheets::filter::{bool_text, serial_day, Condition, Criterion, Day, Op, Shown};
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
                    text: ooxml_sheets::write::number_text(value),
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
            .filter(|&r| !criterion.passes(&shown(at, &rows[r][at as usize])))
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
