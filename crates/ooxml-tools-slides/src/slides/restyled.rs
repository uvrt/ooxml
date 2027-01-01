//! Owns: what a reply says of tables from another deck that took another style
//! (`ooxml_slides::table_style_import`): each style with how many tables, and how many of their cells
//! keep a format of their own.
//!
//! Must not: choose a style.

use ooxml_slides::table_style_import::Restyled;
use serde_json::{Map, Value};

/// The reply's member for the styles tables from another deck took, each with how many.
pub(super) const TABLE_STYLES: &str = "table_styles";
/// The reply's member for how many cells of those tables keep a fill or a line of their own.
pub(super) const OWN_FORMAT_CELLS: &str = "own_format_cells";

/// What `restyled` comes to, in the reply `data`: nothing where no table took another style.
pub(super) fn tell_styles(data: &mut Map<String, Value>, restyled: &[Restyled]) {
    if restyled.is_empty() {
        return;
    }
    let mut styles: Vec<(&str, usize)> = Vec::new();
    for table in restyled {
        match styles.iter_mut().find(|(style, _)| *style == table.style) {
            Some((_, count)) => *count += 1,
            None => styles.push((&table.style, 1)),
        }
    }
    let styles: Map<String, Value> = styles
        .into_iter()
        .map(|(s, n)| (s.to_owned(), Value::from(n)))
        .collect();
    data.insert(TABLE_STYLES.into(), Value::Object(styles));
    let own: usize = restyled.iter().map(|table| table.own_format_cells).sum();
    if own > 0 {
        data.insert(OWN_FORMAT_CELLS.into(), Value::from(own));
    }
}
