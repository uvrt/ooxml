//! Owns: a shape over the text of a table's cells as the collisions list it ([`entry`]): one entry a shape
//! and table, `other` the first cell (`256.7/cell1,0`), `cells` how many there are where more than one.
//!
//! Must not: judge what covers a cell's text (`ooxml_slides_layout::checks` does).

use super::{covered, pt};
use ooxml_slides_layout::checks::{OverCells, Overlap};
use serde_json::{Map, Value};

/// The entry of `over`, whose shape is `shape` and whose table `table`, by address.
pub(super) fn entry(over: &OverCells, shape: Value, table: Option<&String>) -> Value {
    let mut out = Map::new();
    out.insert("detail".into(), Value::from(over.detail.name()));
    out.insert("shape".into(), shape);
    let first = table.zip(over.cells.first());
    let other = first.map_or(Value::Null, |(table, (row, column))| {
        Value::from(format!("{table}/cell{row},{column}"))
    });
    out.insert("other".into(), other);
    if over.cells.len() > 1 {
        out.insert("cells".into(), Value::from(over.cells.len()));
    }
    if over.detail == Overlap::Line {
        #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
        out.insert("crossing".into(), pt(over.amount as f64));
    } else {
        out.insert("area".into(), covered::area(over.amount));
    }
    Value::Object(out)
}
