//! Owns: `ppt_read_slides` geometry's `symbols` (round 66 T2; symbol-write-2026-12-15): each
//! symbol a shape's or a table's cells draw -- a private-use character U+F020-U+F0FF in a run
//! whose `a:sym` names a face, the only characters PowerPoint draws in that face
//! (`powerpoint/observations/symbol-font.json`) -- as `{font, char, as}` (its code as Insert
//! Symbol shows it, the Unicode it stands for where the face's map says), once per cell, face
//! and code, at most [`SYMBOLS_LISTED`] (`symbols_left_out` counts the rest).
//!
//! Must not: change the outline's text (it keeps the raw character), or resolve a run's face
//! (the resolver's).

use crate::text::symbol::as_unicode;
use ooxml_slides_layout::resolve::{Element as Resolution, Kind};
use ooxml_slides_layout::text::ResolvedBody;
use serde_json::{Map, Value};

/// At most this many `symbols` a shape lists.
pub(crate) const SYMBOLS_LISTED: usize = 20;

/// One symbol drawn: its cell (`1,2`, a table's), face and character.
type Found = (Option<String>, String, char);

/// `symbols` and `symbols_left_out` of a shape or table `resolved`, into `data`.
pub(crate) fn add_symbols(resolved: &Resolution, data: &mut Map<String, Value>) {
    let mut found: Vec<Found> = Vec::new();
    match &resolved.kind {
        Kind::Shape(look) => {
            if let Some(body) = &look.text {
                body_symbols(None, body, &mut found);
            }
        }
        Kind::Table(look) => {
            for (r, row) in look.rows.iter().enumerate() {
                for (c, cell) in row.cells.iter().enumerate() {
                    if let (Some(body), false) = (&cell.text, cell.h_merge || cell.v_merge) {
                        body_symbols(Some(format!("{r},{c}")), body, &mut found);
                    }
                }
            }
        }
        _ => {}
    }
    if found.is_empty() {
        return;
    }
    let left_out = found.len().saturating_sub(SYMBOLS_LISTED);
    let listed = found.into_iter().take(SYMBOLS_LISTED).map(|(cell, font, ch)| {
        let mut out = Map::new();
        if let Some(cell) = cell {
            out.insert("cell".into(), Value::from(cell));
        }
        out.insert("char".into(), Value::from(format!("{:04X}", u32::from(ch))));
        if let Some(text) = as_unicode(&font, ch) {
            out.insert("as".into(), Value::from(text));
        }
        out.insert("font".into(), Value::from(font));
        Value::Object(out)
    });
    data.insert("symbols".into(), Value::Array(listed.collect()));
    if left_out > 0 {
        data.insert("symbols_left_out".into(), Value::from(left_out));
    }
}

fn body_symbols(cell: Option<String>, body: &ResolvedBody, out: &mut Vec<Found>) {
    for run in body.paragraphs.iter().flat_map(|p| &p.runs) {
        let Some(face) = run.properties.font_family_sym.as_deref().filter(|f| !f.is_empty()) else {
            continue;
        };
        for ch in run.text.chars().filter(|c| ('\u{f020}'..='\u{f0ff}').contains(c)) {
            let item = (cell.clone(), face.to_owned(), ch);
            if !out.contains(&item) {
                out.push(item);
            }
        }
    }
}
