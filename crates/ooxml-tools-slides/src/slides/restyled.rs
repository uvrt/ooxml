//! Owns: what a reply says of what came from another deck and looks otherwise here: of tables that took
//! another style (`ooxml_slides::table_style_import`) each style with how many tables, and how many of
//! their cells keep a format of their own; of shapes that took a look of this deck's
//! (`crate::looks::arrive`) each look with how many.
//!
//! Must not: choose a style or a look.

use ooxml_slides::table_style_import::Restyled;
use serde_json::{Map, Value};

/// The reply's member for the styles tables from another deck took, each with how many.
pub(super) const TABLE_STYLES: &str = "table_styles";
/// The reply's member for how many cells of those tables keep a fill or a line of their own.
pub(super) const OWN_FORMAT_CELLS: &str = "own_format_cells";

/// The reply's member for the looks shapes from another deck took, each with how many.
pub(super) const LOOKS: &str = "looks";

/// `names`, each with how often it is there, in the order they come.
fn counted<'n>(names: impl Iterator<Item = &'n str>) -> Value {
    let mut counts: Map<String, Value> = Map::new();
    for name in names {
        let before = counts.get(name).and_then(Value::as_u64).unwrap_or_default();
        counts.insert(name.to_owned(), Value::from(before + 1));
    }
    Value::Object(counts)
}

/// The looks shapes took (`dressed`), in the reply `data`: nothing where none did.
pub(super) fn tell_looks(data: &mut Map<String, Value>, dressed: &[String]) {
    if !dressed.is_empty() {
        data.insert(LOOKS.into(), counted(dressed.iter().map(String::as_str)));
    }
}

/// What `restyled` comes to, in the reply `data`: nothing where no table took another style.
pub(super) fn tell_styles(data: &mut Map<String, Value>, restyled: &[Restyled]) {
    if restyled.is_empty() {
        return;
    }
    let styles = counted(restyled.iter().map(|table| table.style.as_str()));
    data.insert(TABLE_STYLES.into(), styles);
    let own: usize = restyled.iter().map(|table| table.own_format_cells).sum();
    if own > 0 {
        data.insert(OWN_FORMAT_CELLS.into(), Value::from(own));
    }
}
