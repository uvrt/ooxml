//! Owns: a deck's own table styles as `describe` lists them (`theme.table_styles`): each with its
//! look in words, region by region as `ppt_set_theme` names them
//! (`header: fill accent2; text bg1 bold | whole: inside_h #C9D6CD 0.75`), the default first, at
//! most [`MOST`] and how many more.
//!
//! Must not: word a fill, a line or a text (`ooxml_drawingml::look_words`), or draw a style.

use ooxml_drawingml::look_words::{edge, fill, joined, text};
use ooxml_drawingml::table_styles::{Border, Region, RegionStyle, TableStyle};
use ooxml_slides::table_styles::TableStyleEntry;
use ooxml_slides::{Deck, SlidesError};
use serde_json::{json, Map, Value};

/// How many styles are listed with their looks.
const MOST: usize = 8;
/// Each region's name: `ppt_set_theme`'s, and for a part that tool has none for, one like it.
const REGIONS: [(Region, &str); Region::COUNT] = [
    (Region::WholeTable, "whole"),
    (Region::FirstRow, "header"),
    (Region::LastRow, "total"),
    (Region::FirstCol, "first_column"),
    (Region::LastCol, "last_column"),
    (Region::Band1H, "band"),
    (Region::Band2H, "second_band"),
    (Region::Band1V, "band_columns"),
    (Region::Band2V, "second_band_columns"),
    (Region::NwCell, "top_left"),
    (Region::NeCell, "top_right"),
    (Region::SwCell, "bottom_left"),
    (Region::SeCell, "bottom_right"),
];

/// The deck's own styles, `entries` (`Design`'s), into `out`: `own`, and `more` where there are more than are listed.
///
/// # Errors
/// The package's error for a part it cannot read.
pub(super) fn insert_own(
    deck: &Deck,
    mut entries: Vec<TableStyleEntry>,
    out: &mut Map<String, Value>,
) -> Result<(), SlidesError> {
    entries.sort_by_key(|entry| !entry.default);
    // the styles are read only where the deck has one of its own
    let list = match entries.is_empty() {
        true => None,
        false => deck.table_style_list()?,
    };
    let said = |entry: &TableStyleEntry| {
        let twins = entries.iter().filter(|e| e.name.eq_ignore_ascii_case(&entry.name));
        let by_id = entry.name.is_empty() || twins.count() > 1;
        let mut said = Map::new();
        if !entry.name.is_empty() {
            said.insert("style".into(), json!(entry.name));
        }
        if by_id {
            said.insert("id".into(), json!(entry.id));
        }
        let style = list.as_ref().and_then(|list| list.get(&entry.id));
        said.insert("look".into(), json!(style.map(|style| look(style)).unwrap_or_default()));
        Value::Object(said)
    };
    out.insert("own".into(), entries.iter().take(MOST).map(said).collect());
    if entries.len() > MOST {
        out.insert("more".into(), json!(entries.len() - MOST));
    }
    Ok(())
}

/// What `style` looks like: each region that states something, ` | ` between two.
fn look(style: &TableStyle) -> String {
    let region = |(region, name): &(Region, &str)| {
        let pieces = pieces(style.region(*region)?, *region == Region::WholeTable);
        (!pieces.is_empty()).then(|| format!("{name}: {}", joined(&pieces)))
    };
    REGIONS.iter().filter_map(region).collect::<Vec<_>>().join(" | ")
}

/// A region's fill, text and edges. `whole` says an edge it leaves out as PowerPoint draws it, 1 pt
/// black, and leaves out one without a line, which shows nothing.
fn pieces(stated: &RegionStyle, whole: bool) -> Vec<String> {
    let mut out = Vec::new();
    match (&stated.fill, &stated.fill_ref) {
        (Some(stated), _) => out.push(fill(stated)),
        (None, Some(reference)) if reference.idx != 0 => out.push("fill theme".to_owned()),
        _ => {}
    }
    if let Some(stated) = &stated.text {
        out.extend(text(stated.colour.as_ref(), None, stated.bold, stated.italic));
    }
    let b = &stated.borders;
    let edges = [
        ("top", &b.top),
        ("bottom", &b.bottom),
        ("left", &b.left),
        ("right", &b.right),
        ("inside_h", &b.inside_h),
        ("inside_v", &b.inside_v),
    ];
    let said = |side: &str, border: &Option<Border>| match border {
        Some(border) => Some(edge(side, border)),
        None => whole.then(|| format!("{side} #000000 1")),
    };
    let all = edges.first().and_then(|(_, border)| said("all", border));
    let same = all.is_some() && edges.iter().all(|(_, border)| said("all", border) == all);
    let lines: Vec<String> = match all {
        Some(all) if same => vec![all],
        _ => edges.iter().filter_map(|(side, border)| said(side, border)).collect(),
    };
    out.extend(lines.into_iter().filter(|line| !(whole && line.ends_with(" none"))));
    out
}

#[cfg(test)]
mod tests;
