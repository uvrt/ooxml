//! xlsx-agent 0.1's address tests (test_address, test_sheet_quoting, test_canonical_address)
//! as data: every address they read, built or formatted, with the frozen reference's answer
//! (tests/data/addresses.jsonl, recorded by crates/ooxml-oracle/python/freeze_addresses.py).
//! Each case is run through the port and its answer compared field by field: the address's
//! fields, kind and text, or the refusal's message, position and valid options.

use ooxml_sheets::address::{
    canonical_address, format_cell, format_range, format_sheet, is_address_name, is_name, needs_quotes, parse_address,
    quote_sheet, Address, Column, DatasetAddress, InvalidAddress, RangeAddress, RefAddress, Row, Selection, SheetRef,
    Span, TableAddress, TableBase,
};
use ooxml_sheets::{Area, Cell};
use serde_json::{json, Value};

const CASES: &str = include_str!("../data/addresses.jsonl");

fn area_json(area: Area) -> Value {
    json!([area.first.row, area.first.column, area.last.row, area.last.column])
}

fn sheet_json(sheet: &SheetRef) -> Value {
    match sheet {
        SheetRef::Name(name) => json!({ "name": name }),
        SheetRef::Id(id) => json!({ "id": id }),
    }
}

fn range_json(range: &RangeAddress) -> Value {
    json!({ "class": "range", "sheet": sheet_json(range.sheet()), "area": area_json(range.area()), "span": range.span().as_str() })
}

/// A selection as 0.1's fields hold it.
fn selection_json(selection: &Selection) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    let (mut key, mut position, mut keys, mut any_row, mut row_range) =
        (Value::Null, Value::Null, Value::Null, false, Value::Null);
    match selection.row() {
        Some(Row::Key(k)) => key = json!(k),
        Some(Row::Position(p)) => position = json!(p),
        Some(Row::Keys(ks)) => keys = json!(ks),
        Some(Row::Every) => any_row = true,
        Some(Row::Range { first, last }) => row_range = json!([first, last]),
        None => {}
    }
    let (column, any_column) = match selection.column() {
        Some(Column::Name(name)) => (json!(name), false),
        Some(Column::Every) => (Value::Null, true),
        None => (Value::Null, false),
    };
    out.insert("column".into(), column);
    out.insert("key".into(), key);
    out.insert("position".into(), position);
    out.insert("keys".into(), keys);
    out.insert("any_row".into(), json!(any_row));
    out.insert("any_column".into(), json!(any_column));
    out.insert("row_range".into(), row_range);
    out
}

fn fields(address: &Address) -> Value {
    match address {
        Address::Range(range) => range_json(range),
        Address::Ref(reference) => json!({ "class": "ref", "name": reference.name(), "rest": reference.rest() }),
        Address::Dataset(dataset) => {
            let mut out = selection_json(dataset.selection());
            out.insert("class".into(), json!("dataset"));
            out.insert("id".into(), json!(dataset.id()));
            Value::Object(out)
        }
        Address::Table(table) => {
            let mut out = selection_json(table.selection());
            out.insert("class".into(), json!("table"));
            let (name, region, scope) = match table.base() {
                TableBase::Named { name, scope } => {
                    (json!(name), Value::Null, scope.as_ref().map_or(Value::Null, sheet_json))
                }
                TableBase::Region(region) => (Value::Null, range_json(region), Value::Null),
            };
            out.insert("name".into(), name);
            out.insert("region".into(), region);
            out.insert("scope".into(), scope);
            Value::Object(out)
        }
    }
}

fn read_json(address: &Address) -> Value {
    json!({ "fields": fields(address), "kind": address.kind().as_str(), "text": address.to_string() })
}

fn refusal_json(error: &InvalidAddress) -> Value {
    json!({ "message": error.message, "position": error.position, "valid_options": error.valid_options })
}

/// The answer as the case writes it: `{"ok": ...}` or `{"error": ...}`.
fn answer<T, E>(result: Result<T, E>, ok: impl Fn(T) -> Value, error: impl Fn(E) -> Value) -> Value {
    match result {
        Ok(value) => json!({ "ok": ok(value) }),
        Err(refused) => json!({ "error": error(refused) }),
    }
}

fn parsed(result: Result<Address, InvalidAddress>) -> Value {
    answer(result, |a| read_json(&a), |e| refusal_json(&e))
}

fn area_of(value: &Value) -> Option<Area> {
    let n = |k: usize| value.get(k)?.as_u64().and_then(|n| u32::try_from(n).ok());
    Some(Area {
        first: Cell {
            row: n(0)?,
            column: n(1)?,
        },
        last: Cell {
            row: n(2)?,
            column: n(3)?,
        },
    })
}

fn span_of(value: &Value) -> Span {
    match value.as_str() {
        Some("columns") => Span::Columns,
        Some("rows") => Span::Rows,
        Some("sheet") => Span::Sheet,
        _ => Span::Cells,
    }
}

/// A value the port's types cannot hold (0.1 takes any Python value and refuses it when it
/// checks): two row forms at once, a column beside `*`, a sheet id that is not a `u32`, a
/// row range that is not a pair of numbers.
struct Unrepresentable;

type Built = Result<Result<String, String>, Unrepresentable>;

fn sheet_of(value: &Value) -> Result<Result<SheetRef, String>, Unrepresentable> {
    match (
        value.get("name").filter(|v| !v.is_null()),
        value.get("id").filter(|v| !v.is_null()),
    ) {
        (Some(name), None) => Ok(SheetRef::named(name.as_str().ok_or(Unrepresentable)?).map_err(|e| e.0)),
        (None, Some(id)) => Ok(Ok(SheetRef::Id(
            id.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or(Unrepresentable)?,
        ))),
        _ => Err(Unrepresentable),
    }
}

fn range_of(value: &Value) -> Result<Result<RangeAddress, String>, Unrepresentable> {
    let sheet = match sheet_of(&value["sheet"])? {
        Ok(sheet) => sheet,
        Err(error) => return Ok(Err(error)),
    };
    let area = area_of(&value["area"]).ok_or(Unrepresentable)?;
    Ok(RangeAddress::new(sheet, area, span_of(&value["span"])).map_err(|e| e.0))
}

fn selection_of(value: &Value) -> Result<Result<Selection, String>, Unrepresentable> {
    let text = |k: &str| value[k].as_str().map(str::to_owned);
    let mut rows = Vec::new();
    if let Some(key) = text("key") {
        rows.push(Row::Key(key));
    }
    if !value["position"].is_null() {
        let position = value["position"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or(Unrepresentable)?;
        rows.push(Row::Position(position));
    }
    if let Some(keys) = value["keys"].as_array() {
        rows.push(Row::Keys(
            keys.iter()
                .map(|k| k.as_str().map(str::to_owned).ok_or(Unrepresentable))
                .collect::<Result<_, _>>()?,
        ));
    }
    if value["any_row"] == json!(true) {
        rows.push(Row::Every);
    }
    if let Some(range) = value["row_range"].as_array() {
        let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or(Unrepresentable);
        let [first, last] = range.as_slice() else {
            return Err(Unrepresentable);
        };
        let last = if last.is_null() { None } else { Some(number(last)?) };
        rows.push(Row::Range {
            first: number(first)?,
            last,
        });
    }
    if rows.len() > 1 {
        return Err(Unrepresentable);
    }
    let column = match (text("column"), value["any_column"] == json!(true)) {
        (Some(_), true) => return Err(Unrepresentable),
        (Some(name), false) => Some(Column::Name(name)),
        (None, true) => Some(Column::Every),
        (None, false) => None,
    };
    Ok(Selection::new(rows.pop(), column).map_err(|e| e.0))
}

/// An address built from 0.1's fields, and the text it writes.
fn build(value: &Value) -> Built {
    macro_rules! take {
        ($e:expr) => {
            match $e? {
                Ok(v) => v,
                Err(error) => return Ok(Err(error)),
            }
        };
    }
    let text = match value["class"].as_str() {
        Some("sheet") => take!(sheet_of(value)).to_string(),
        Some("range") => take!(range_of(value)).to_string(),
        Some("ref") => {
            let name = value["name"].as_str().ok_or(Unrepresentable)?;
            take!(Ok(
                RefAddress::new(name, value["rest"].as_str().unwrap_or("")).map_err(|e| e.0)
            ))
            .to_string()
        }
        Some("dataset") => {
            let selection = take!(selection_of(value));
            let id = value["id"].as_str().ok_or(Unrepresentable)?;
            take!(Ok(DatasetAddress::new(id, selection).map_err(|e| e.0))).to_string()
        }
        Some("table") => {
            let base = match (value["name"].as_str(), value["region"].is_null()) {
                (Some(name), true) => {
                    let scope = if value["scope"].is_null() {
                        None
                    } else {
                        Some(take!(sheet_of(&value["scope"])))
                    };
                    TableBase::Named {
                        name: name.to_owned(),
                        scope,
                    }
                }
                (None, false) => TableBase::Region(take!(range_of(&value["region"]))),
                _ => return Err(Unrepresentable),
            };
            let selection = take!(selection_of(value));
            take!(Ok(TableAddress::new(base, selection).map_err(|e| e.0))).to_string()
        }
        _ => return Err(Unrepresentable),
    };
    Ok(Ok(text))
}

/// What the port answers to `case`; `None` for a build it cannot represent.
fn port(case: &Value) -> Option<Value> {
    let text = |k: &str| case[k].as_str().unwrap_or_default();
    Some(match text("op") {
        "parse" => parsed(parse_address(text("text"))),
        "parse_as" => {
            let input = text("text");
            match text("class") {
                "range" => parsed(RangeAddress::parse(input).map(Address::Range)),
                "table" => parsed(TableAddress::parse(input).map(Address::Table)),
                "dataset" => parsed(DatasetAddress::parse(input).map(Address::Dataset)),
                _ => parsed(RefAddress::parse(input).map(Address::Ref)),
            }
        }
        "canonical" => {
            let sheets: Option<Vec<&str>> = case["sheets"]
                .as_array()
                .map(|s| s.iter().filter_map(Value::as_str).collect());
            answer(canonical_address(text("text"), sheets.as_deref()), Value::from, |e| {
                refusal_json(&e)
            })
        }
        "needs_quotes" => json!({ "ok": needs_quotes(text("name")) }),
        "is_name" => json!({ "ok": is_name(text("name")) }),
        "is_address_name" => json!({ "ok": is_address_name(text("name")) }),
        "quote_sheet" => answer(quote_sheet(text("name")), Value::from, |e| json!({ "message": e.0 })),
        "format_sheet" => {
            let id = case["id"].as_u64().map(|n| u32::try_from(n).unwrap());
            answer(
                format_sheet(case["name"].as_str(), id),
                Value::from,
                |e| json!({ "message": e.0 }),
            )
        }
        "format_cell" => {
            let n = |k: &str| u32::try_from(case[k].as_u64().unwrap()).unwrap();
            json!({ "ok": format_cell(text("sheet"), n("row"), n("column")) })
        }
        "format_range" => json!({ "ok": format_range(text("sheet"), area_of(&case["area"]), span_of(&case["span"])) }),
        "clipped" => {
            let Ok(Address::Range(range)) = parse_address(text("address")) else {
                panic!("a clipped case is a range: {case}");
            };
            json!({ "ok": range.clipped(area_of(&case["used"])).map(area_json) })
        }
        "build" => match build(&case["address"]) {
            Err(Unrepresentable) => return None,
            Ok(Ok(text)) => json!({ "ok": text }),
            Ok(Err(message)) => json!({ "error": { "message": message } }),
        },
        other => panic!("an op the cases do not have: {other}"),
    })
}

#[test]
fn every_frozen_address_case_is_answered_as_the_reference_answers_it() {
    let (mut checked, mut unrepresentable) = (0, 0);
    let mut differences = Vec::new();
    for line in CASES.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let expected = json!({ "ok": case.get("ok"), "error": case.get("error") });
        match port(&case) {
            None => {
                assert!(
                    case.get("error").is_some(),
                    "the reference refused what the port cannot hold: {line}"
                );
                unrepresentable += 1;
            }
            Some(actual) => {
                let actual = json!({ "ok": actual.get("ok"), "error": actual.get("error") });
                if actual != expected {
                    differences.push(format!("{line}\n   port: {actual}"));
                }
                checked += 1;
            }
        }
    }
    assert!(
        differences.is_empty(),
        "{} of {checked} cases differ:\n{}",
        differences.len(),
        differences.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
    );
    assert!(checked > 5000, "{checked} cases checked");
    assert!(unrepresentable < 15, "{unrepresentable} cases the types cannot hold");
}

#[test]
fn a_canonical_address_formats_back_to_itself() {
    for line in CASES.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        if case["op"] == "parse" {
            if let Some(text) = case["ok"]["text"].as_str() {
                let again = parse_address(text).unwrap();
                assert_eq!(again.to_string(), text);
                assert_eq!(parse_address(&again.to_string()).unwrap(), again);
            }
        }
    }
}
