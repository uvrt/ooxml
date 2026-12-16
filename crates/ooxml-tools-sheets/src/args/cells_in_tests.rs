//! The typed cells against the schema's walk, on made-up calls: the reader takes exactly what
//! the walk takes, and what it took writes back the walk's JSON, canonical text, shape and
//! texts; read from a call's text it is what it is read from the call's value.

use super::*;
use crate::args::XlsxSetCells;
use ooxml_tools::typed::Read;
use ooxml_tools::{validate_owned, ToolArgs};
use serde_json::json;

/// A made-up generator, the same every run.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap_or(0) % n
    }

    fn pick(&mut self, from: &[Value]) -> Value {
        from[self.next(from.len())].clone()
    }
}

/// Every kind of value, a few of each.
fn values() -> Vec<Value> {
    vec![
        json!(""),
        json!("Sheet1!A1"),
        json!("{{d:x/1/a}}"),
        json!("é \"q\"\n\u{1}"),
        json!("text"),
        json!("empty"),
        json!("Formula"),
        json!(0),
        json!(-1),
        json!(1.5),
        json!(-0.0),
        json!(2.0),
        json!(1e20),
        json!(9_007_199_254_740_993_u64),
        json!(18_446_744_073_709_551_615_u64),
        json!(true),
        json!(false),
        Value::Null,
        json!([1]),
        json!({"text": "a note"}),
        json!({"text": "a", "author": "Ann"}),
        json!({"text": "a", "author": null}),
        json!({"author": "Ann"}),
        json!({"text": 1}),
        json!({"text": "a", "colour": "red"}),
    ]
}

/// An item, most of them as the walk takes them, some not.
fn item(g: &mut Seeded, values: &[Value]) -> Value {
    let names = [
        "address",
        "text",
        "number",
        "bool",
        "date",
        "format",
        "formula",
        "blank",
        "markdown",
        "expect",
        "expect_value",
        "row",
        "comment",
        "value",
        "revision",
    ];
    match g.next(40) {
        0 => return json!("Sheet1!A1"),
        1 => return Value::Null,
        2 => return json!([]),
        _ => {}
    }
    let mut map = Map::new();
    if g.next(12) > 0 {
        map.insert("address".into(), g.pick(&values[..4]));
    }
    for _ in 0..g.next(4) {
        let among = if g.next(8) == 0 { names.len() } else { 13 };
        let name = names[g.next(among)];
        // (mostly a value of the member's kind)
        let value = match (g.next(3), name) {
            (0, _) => g.pick(values),
            (_, "number" | "row") => g.pick(&values[7..15]),
            (_, "bool" | "blank") => g.pick(&values[15..17]),
            (_, "comment") => g.pick(&values[19..25]),
            (_, "expect") => g.pick(&values[4..7]),
            _ => g.pick(&values[..5]),
        };
        map.insert(name.to_owned(), value);
    }
    Value::Object(map)
}

/// Items, now and then none or a value that is no array.
fn cells(g: &mut Seeded, values: &[Value]) -> Value {
    match g.next(40) {
        0 => json!({"address": "Sheet1!A1", "text": "a"}),
        1 => json!([]),
        _ => Value::Array((0..=g.next(4)).map(|_| item(g, values)).collect()),
    }
}

#[test]
fn the_reader_takes_what_the_walk_takes() {
    let spec = XlsxSetCells::spec();
    let values = values();
    let mut g = Seeded(11);
    let mut taken = 0;
    for _ in 0..4_000 {
        let cells = cells(&mut g, &values);
        let call = json!({"doc": "d1", "cells": cells});
        let mut notes = Vec::new();
        let walked = validate_owned(&spec.arguments, call.clone(), &mut notes).ok();
        let read = CellsIn::of_value(&cells);
        // (a value the walk reads as another, a single item as a list, is the walk's alone)
        if let (None, Some(walked)) = (&read, &walked) {
            assert!(walked["cells"] != cells, "{cells}");
            assert!(CellsIn::of_value(&walked["cells"]).is_some(), "{cells}");
            continue;
        }
        assert_eq!(read.is_some(), walked.is_some(), "{cells}");
        let (Some(read), Some(walked)) = (read, walked) else {
            continue;
        };
        taken += 1;
        assert!(notes.is_empty(), "{cells}: {notes:?}");
        let field = &walked["cells"];
        let mut json = Vec::new();
        read.write_json(&mut json);
        assert_eq!(
            String::from_utf8(json).ok(),
            serde_json::to_string(field).ok(),
            "{cells}"
        );
        let digest = |write: &dyn Fn(&mut Canonical)| {
            let mut out = Canonical::default();
            write(&mut out);
            out.digest()
        };
        assert_eq!(
            digest(&|out| read.canonical(out)),
            digest(&|out| out.value(field)),
            "{cells}"
        );
        assert_eq!(read.shape(1), shape_at(field, 1), "{cells}");
        assert_eq!(read.holds_text("{{"), field.to_string().contains("{{"), "{cells}");
        // read from the call's text, as from its value
        let from_text = match spec.read_text(&call.to_string()) {
            Ok(Read::Apart { value, .. }) => {
                let mut out = Vec::new();
                value.write_json(&mut out);
                out
            }
            other => panic!("{other:?}"),
        };
        let mut json = Vec::new();
        read.write_json(&mut json);
        assert_eq!(from_text, json);
    }
    assert!(taken > 1_000, "{taken} taken");
}

#[test]
fn cells_given_as_their_text_are_read_as_the_walk_reads_them() {
    let spec = XlsxSetCells::spec();
    for (cells, apart) in [
        (json!("[{\"address\": \"Sheet1!A1\", \"text\": \"a\"}]"), true),
        (json!(" [{\"address\": \"Sheet1!A1\", \"number\": 1}] "), true),
        (json!("[{\"address\": \"Sheet1!A1\", \"text\": \"a\u{b}\"}]"), false),
        (json!("[{\"address\": \"Sheet1!A1\", \"text\": \"a\\vb\"}]"), true),
        (json!("[{\"address\": \"Sheet1!A1\", \"txt\": 1}]"), false),
        (json!("[]"), false),
        (json!("[{"), false),
        (json!("cells"), false),
        (json!({"address": "Sheet1!A1", "text": "a"}), false),
        (Value::Null, false),
    ] {
        let call = json!({"doc": "d1", "cells": cells});
        let read = spec.read_value(call.clone());
        assert_eq!(matches!(read, Read::Apart { .. }), apart, "{cells}");
        let from_text = spec.read_text(&call.to_string()).ok();
        assert_eq!(matches!(from_text, Some(Read::Apart { .. })), apart, "{cells}");
    }
}

/// A row is taken as the walk takes a whole number; a number exactly as given.
#[test]
fn rows_and_numbers_are_read_as_the_walk_keeps_them() {
    let read = |item: Value| CellsIn::of_value(&json!([item])).map(|c| c[0].clone());
    let row = |given: Value| read(json!({"address": "t:a/k/c", "row": given})).and_then(|i| i.row);
    assert_eq!(row(json!(3.0)), Some(Number::from(3)));
    assert_eq!(row(json!(-0.0)), Some(Number::from(0)));
    assert_eq!(row(json!(1e20)), Some(Number::from(i64::MAX)));
    assert_eq!(row(json!(u64::MAX)), Some(Number::from(u64::MAX)));
    assert_eq!(row(json!(2.5)), None);
    let number = |given: Value| read(json!({"address": "A1", "number": given})).and_then(|i| i.number);
    assert_eq!(
        number(json!(9_007_199_254_740_993_u64)),
        Some(Number::from(9_007_199_254_740_993_u64))
    );
    assert!(number(json!(2.0)).is_some_and(|n| n.is_f64()));
    assert_eq!(read(json!({"text": "a"})), None);
    assert_eq!(read(json!({"address": null, "text": "a"})), None);
    assert_eq!(
        read(json!({"address": "", "text": "a"})).map(|i| i.address),
        Some(String::new())
    );
}
