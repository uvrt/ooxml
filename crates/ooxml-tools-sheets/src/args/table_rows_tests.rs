//! The typed rows against the schema's walk, on made-up calls: the reader takes exactly what
//! the walk takes, and what it took writes back the walk's JSON, canonical text, shape and
//! texts; read from a call's text it is what it is read from the call's value.

use super::*;
use crate::args::XlsxWriteTable;
use ooxml_tools::typed::Read;
use ooxml_tools::{validate_owned, ToolArgs};
use serde_json::{json, Map};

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

/// A cell, most of them as the walk takes them, some not.
fn cell(g: &mut Seeded) -> Value {
    let names = [
        "text",
        "number",
        "bool",
        "date",
        "formula",
        "markdown",
        "blank",
        "txt",
        "overwrite",
    ];
    let values = [
        json!(""),
        json!("a"),
        json!("{{d:x/1/a}}"),
        json!("é \"q\"\n\u{1}"),
        json!(0),
        json!(-1),
        json!(1.5),
        json!(-0.0),
        json!(2.0),
        json!(9_007_199_254_740_993_u64),
        json!(1e300),
        json!(true),
        json!(false),
        Value::Null,
        json!([1]),
        json!({"a": 1}),
    ];
    match g.next(40) {
        0 => return json!("cell"),
        1 => return Value::Null,
        2 => return json!([]),
        _ => {}
    }
    let mut map = Map::new();
    for _ in 0..g.next(4) {
        let among = if g.next(8) == 0 { names.len() } else { 7 };
        let name = names[g.next(among)];
        // (mostly a value of the member's kind)
        let value = match (g.next(3), name) {
            (0, _) => g.pick(&values),
            (_, "number") => g.pick(&values[4..11]),
            (_, "bool" | "blank") => g.pick(&values[11..13]),
            _ => g.pick(&values[..4]),
        };
        map.insert(name.to_owned(), value);
    }
    Value::Object(map)
}

/// Rows of cells, now and then a row that is no array.
fn rows(g: &mut Seeded) -> Value {
    let rows: Vec<Value> = (0..g.next(4))
        .map(|_| match g.next(30) {
            0 => json!({"text": "a"}),
            _ => Value::Array((0..g.next(4)).map(|_| cell(g)).collect()),
        })
        .collect();
    Value::Array(rows)
}

#[test]
fn the_reader_takes_what_the_walk_takes() {
    let spec = XlsxWriteTable::spec();
    let mut g = Seeded(7);
    let mut taken = 0;
    for _ in 0..4_000 {
        let rows = rows(&mut g);
        let call = json!({"doc": "d1", "at": "Sheet1!A1", "rows": rows});
        let walked = validate_owned(&spec.arguments, call.clone(), &mut Vec::new()).ok();
        let read = TableRows::of_value(&rows);
        assert_eq!(read.is_some(), walked.is_some(), "{rows}");
        let (Some(read), Some(walked)) = (read, walked) else {
            continue;
        };
        taken += 1;
        let field = &walked["rows"];
        let mut json = Vec::new();
        read.write_json(&mut json);
        assert_eq!(
            String::from_utf8(json).ok(),
            serde_json::to_string(field).ok(),
            "{rows}"
        );
        let digest = |write: &dyn Fn(&mut Canonical)| {
            let mut out = Canonical::default();
            write(&mut out);
            out.digest()
        };
        assert_eq!(
            digest(&|out| read.canonical(out)),
            digest(&|out| out.value(field)),
            "{rows}"
        );
        assert_eq!(read.shape(1), shape_at(field, 1), "{rows}");
        assert_eq!(read.holds_text("{{"), field.to_string().contains("{{"), "{rows}");
        // read from the call's text, as from its value
        let text = call.to_string();
        let from_text = match spec.read_text(&text) {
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
fn rows_given_as_their_text_are_read_as_the_walk_reads_them() {
    let spec = XlsxWriteTable::spec();
    for (rows, apart) in [
        (json!("[[{\"text\": \"a\"}]]"), true),
        (json!(" [[{\"number\": 1}]] "), true),
        (json!("[[{\"text\": \"a\u{b}\"}]]"), false),
        (json!("[[{\"text\": \"a\\vb\"}]]"), true),
        (json!("[[{\"txt\": 1}]]"), false),
        (json!("[[{"), false),
        (json!("rows"), false),
        (Value::Null, false),
    ] {
        let call = json!({"doc": "d1", "at": "Sheet1!A1", "rows": rows});
        let read = spec.read_value(call.clone());
        assert_eq!(matches!(read, Read::Apart { .. }), apart, "{rows}");
        let from_text = spec.read_text(&call.to_string()).ok();
        assert_eq!(matches!(from_text, Some(Read::Apart { .. })), apart, "{rows}");
    }
}
