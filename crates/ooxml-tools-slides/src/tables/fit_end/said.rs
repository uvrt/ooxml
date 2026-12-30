//! Owns: what `fit_rows` with an `end` answers ([`answer`]): the rows' heights, where they end, what became of
//! the text, and of a table still too tall by how much and what to shorten.
//!
//! Must not: fit anything (`super::steps` did).

use super::steps::{needs, share, Found};
use super::Asked;
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_slides::EMU_PER_POINT;
use ooxml_slides_layout::fit::OneTable;
use serde_json::{json, Map, Value};

/// A length on the slide, EMU, in points to a tenth.
pub(in crate::tables) fn tenth(emu: f64) -> f64 {
    (emu / EMU_PER_POINT * 10.0).round() / 10.0
}

/// The call's data: what was `asked` of `tables` and `found`.
pub(super) fn answer(asked: &Asked, tables: &[OneTable<'_>], found: &Found<'_>) -> Map<String, Value> {
    let mut data = Map::new();
    if asked.names.len() > 1 {
        data.insert("tables".into(), json!(asked.names));
    }
    let on_slide = |emu: i64| emu as f64 * asked.scale;
    let heights: Vec<f64> = found.heights.iter().map(|height| tenth(on_slide(*height))).collect();
    data.insert("heights".into(), json!(heights));
    let Some(room) = asked.room else {
        return data;
    };
    let end = tenth(asked.top + on_slide(found.heights.iter().sum()));
    data.insert("end".into(), Value::from(end));
    if found.past > 0 {
        data.insert("past".into(), Value::from(tenth(on_slide(found.past))));
    }
    let sizes: Vec<(f64, f64)> = (tables.iter().zip(&found.smaller))
        .flat_map(|(table, smaller)| {
            let now = |size: f64| smaller.as_ref().map_or(size, |(less, _)| less.of(size));
            table.sizes().into_iter().map(move |(size, _)| (size, now(size)))
        })
        .collect();
    data.insert("text".into(), Value::from(text(&sizes, found.past > 0)));
    if found.past > 0 {
        let shorten = shorten(asked, found, room).unwrap_or_else(|| "shorten the texts of the tallest rows".into());
        let or_end = format!("or give end {}", fixed6_trimmed(end));
        let least = found.smaller.iter().flatten().map(|(less, _)| less.least).next();
        let note = match least.and_then(|least| stopped(&sizes, least)) {
            Some(stops) => format!("{stops}, {shorten}, {or_end}"),
            None => format!("{shorten}, {or_end}"),
        };
        data.insert("note".into(), Value::from(note));
    }
    data
}

/// What became of a text whose sizes, points, were and are `sizes`: `11.5 pt, 0.5 smaller`, of several `12.5,
/// 11.5 and 10 pt, each 0.5 smaller`; `lowest`: as small as it may be.
fn text(sizes: &[(f64, f64)], lowest: bool) -> String {
    let mut now: Vec<f64> = sizes.iter().map(|(_, now)| *now).collect();
    now.sort_by(|a, b| b.total_cmp(a));
    now.dedup();
    let by = |pick: fn(f64, f64) -> f64| sizes.iter().map(|(was, now)| was - now).reduce(pick).unwrap_or(0.0);
    let (least, most) = (by(f64::min), by(f64::max));
    let how = match (most > 0.0, most - least < 0.005, now.len()) {
        (false, ..) => "unchanged".to_owned(),
        (_, true, 1) => format!("{} smaller", fixed6_trimmed(most)),
        (_, true, _) => format!("each {} smaller", fixed6_trimmed(most)),
        // tables of two sizes, or text that was under the least size already
        _ => format!("up to {} smaller", fixed6_trimmed(most)),
    };
    let now: Vec<String> = now.into_iter().map(fixed6_trimmed).collect();
    let lowest = if lowest { ", the smallest allowed" } else { "" };
    format!("{} pt, {how}{lowest}", list(&now))
}

/// Which size, the `least` allowed, keeps the larger ones of a text of `sizes`, points, as they were and are,
/// from getting smaller, and what to do about that; `None` where none is larger.
fn stopped(sizes: &[(f64, f64)], least: f64) -> Option<String> {
    let larger = sizes.iter().any(|(_, now)| *now > least);
    larger.then(|| {
        let least = fixed6_trimmed(least);
        format!("the {least} pt text can get no smaller: make the larger text smaller first (ppt_format_text)")
    })
}

/// `words` as a sentence lists them: `13, 12 and 10.5`.
pub(super) fn list(words: &[String]) -> String {
    match words {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => words.concat(),
    }
}

/// The one text that can be cut for tables too tall to fit their `room`, the tallest there is, and by how much.
fn shorten(asked: &Asked, found: &Found<'_>, room: i64) -> Option<String> {
    let tables: Vec<&OneTable<'_>> = found.smaller.iter().flatten().map(|(_, table)| table).collect();
    let mut cells: Vec<_> = (tables.iter().zip(&asked.names))
        .flat_map(|(table, name)| table.fit.needs.cells.iter().map(move |cell| (table, name, cell)))
        .collect();
    cells.sort_by(|a, b| b.2.height.total_cmp(&a.2.height));
    cells.iter().find_map(|(table, name, cell)| {
        // whether it would do if that cell alone were so much lower
        let height = cell.height - found.past as f64;
        let mut lower = needs(tables.iter().copied());
        let at = lower.cells.iter_mut().find(|other| **other == **cell)?;
        at.height = height;
        share(&lower, &asked.rows, room).ok()?;
        let at = (cell.row, cell.column);
        let cut = table.room(at, table.text(at)?, height).0.ok()?.cut;
        let table = if tables.len() > 1 {
            format!("{name}/")
        } else {
            String::new()
        };
        Some(format!(
            "shorten {table}cell{},{} by {cut} characters",
            cell.row, cell.column
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_says_its_sizes_so_that_several_do_not_read_as_one() {
        let said = |sizes: &[(f64, f64)]| text(sizes, false);
        assert_eq!(said(&[(12.0, 12.0)]), "12 pt, unchanged");
        assert_eq!(said(&[(12.0, 11.5)]), "11.5 pt, 0.5 smaller");
        let several = [(13.0, 12.5), (12.0, 11.5), (10.5, 10.0)];
        assert_eq!(said(&several), "12.5, 11.5 and 10 pt, each 0.5 smaller");
        assert_eq!(said(&[(12.0, 11.0), (7.0, 7.0)]), "11 and 7 pt, up to 1 smaller");
        assert_eq!(text(&[(12.0, 10.0)], true), "10 pt, 2 smaller, the smallest allowed");
    }
}
