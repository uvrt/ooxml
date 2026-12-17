//! Owns: a deck's embedded faces and the recorded symbol tables as Rust reads and measures
//! them (`ooxml_slides_layout::faces`, `ooxml_fonts::recorded_symbol_metrics`), in the form
//! `python/frozen_faces.py` writes pptx2svg 0.3.10's in, and the comparison of the two: per
//! family and cut the decoded file's SHA-256 and length or the problem's code, and per
//! family the measure table, field by field.
//!
//! Must not: be used by any library; it is a test instrument.

use ooxml_base::sha256::sha256;
use ooxml_base::Style;
use ooxml_fonts::{recorded_symbol_metrics, OfficeFace};
use ooxml_slides::Deck;
use ooxml_slides_layout::faces::deck_faces;
use serde_json::{json, Map, Value as J};
use std::collections::BTreeMap;
use std::path::Path;

const SLOTS: [(&str, bool, bool); 4] = [
    ("regular", false, false),
    ("bold", true, false),
    ("italic", false, true),
    ("boldItalic", true, true),
];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn chars(widths: &std::collections::HashMap<char, u32>) -> J {
    let sorted: BTreeMap<u32, u32> = widths.iter().map(|(c, w)| (u32::from(*c), *w)).collect();
    J::Object(sorted.into_iter().map(|(c, w)| (format!("{c:x}"), json!(w))).collect())
}

fn pairs(found: &std::collections::HashMap<(char, char), i32>) -> J {
    let sorted: BTreeMap<(u32, u32), i32> = found
        .iter()
        .map(|((a, b), v)| ((u32::from(*a), u32::from(*b)), *v))
        .collect();
    J::Object(
        sorted
            .into_iter()
            .map(|((a, b), v)| (format!("{a:x} {b:x}"), json!(v)))
            .collect(),
    )
}

/// A measure table in the frozen form.
pub fn table(t: &OfficeFace) -> J {
    let legacy = t.legacy_pairs();
    let empty = std::collections::HashMap::new();
    let empty_widths = std::collections::HashMap::new();
    // a table with no bold cut has no bold rows (its bold is the upright's)
    let bold = t.has_bold_widths().then(|| t.widths(Style::BOLD));
    json!({
        "units_per_em": t.units_per_em, "ascender": t.ascender, "descender": t.descender,
        "line_gap": t.line_gap, "default_width": t.default_width(Style::REGULAR),
        "cjk_width": t.cjk_width(Style::REGULAR), "bold_default_width": bold.map_or(0, |_| t.default_width(Style::BOLD)),
        "bold_cjk_width": bold.map_or(0, |_| t.cjk_width(Style::BOLD)), "variable": t.variable,
        "widths": chars(t.widths(Style::REGULAR)), "bold_widths": chars(bold.unwrap_or(&empty_widths)),
        "legacy_pairs": legacy.map(|(p, _)| pairs(p)),
        "legacy_bold_pairs": legacy.map(|(_, b)| pairs(b.unwrap_or(&empty))),
    })
}

/// A deck's embedded faces in the frozen form.
pub fn deck_json(deck: &Deck) -> J {
    let found = deck_faces(deck, None);
    let fonts: Vec<J> = found
        .families
        .iter()
        .map(|f| {
            let mut slots = Map::new();
            for c in &f.cuts {
                let Some((name, ..)) = SLOTS.iter().find(|(_, b, i)| *b == c.bold && *i == c.italic) else {
                    continue;
                };
                let value = match &c.face {
                    Ok(bytes) => json!({"sha256": hex(&sha256(bytes)), "length": bytes.len()}),
                    Err(p) => json!({"error": p.code()}),
                };
                slots.insert((*name).to_owned(), value);
            }
            json!({"typeface": f.typeface, "slots": slots, "metrics": f.table.as_deref().map(table)})
        })
        .collect();
    json!({ "fonts": fonts })
}

/// The recorded symbol tables in the frozen form, for the faces `names` lists.
pub fn recorded_json(names: &[String]) -> J {
    J::Object(
        names
            .iter()
            .filter_map(|n| Some((n.clone(), table(&recorded_symbol_metrics(n)?))))
            .collect(),
    )
}

/// `value`'s field `name`, null where it has none.
fn field<'a>(value: &'a J, name: &str) -> &'a J {
    value.get(name).unwrap_or(&J::Null)
}

/// The first place two values differ, as a path and the two values.
pub fn first_difference(path: &str, a: &J, b: &J) -> Option<(String, J, J)> {
    match (a, b) {
        (J::Object(x), J::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                let (u, v) = (x.get(k).unwrap_or(&J::Null), y.get(k).unwrap_or(&J::Null));
                if let Some(d) = first_difference(&format!("{path}.{k}"), u, v) {
                    return Some(d);
                }
            }
            None
        }
        (J::Array(x), J::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .enumerate()
            .find_map(|(i, (u, v))| first_difference(&format!("{path}.{i}"), u, v)),
        (J::Number(x), J::Number(y)) if x.as_f64() == y.as_f64() => None,
        _ if a == b => None,
        _ => Some((path.to_owned(), a.clone(), b.clone())),
    }
}

/// What comparing a folder of frozen faces gave: per deck the faces compared and equal,
/// and each difference.
#[derive(Debug, Default)]
pub struct Summary {
    /// Cuts compared, cuts equal, tables compared, tables equal.
    pub counts: [usize; 4],
    /// `(deck, path, python, rust)`.
    pub differences: Vec<(String, String, J, J)>,
    /// Decks not compared, with why.
    pub skipped: Vec<(String, String)>,
}

/// Every frozen deck below `frozen` compared with the deck of the same name below `decks`,
/// and `frozen/recorded.json` with Rust's recorded tables.
pub fn compare_tree(frozen: &Path, decks: &Path) -> Summary {
    let mut summary = Summary::default();
    let mut found = Vec::new();
    crate::slides_model::models_below(frozen, &mut found);
    for path in found {
        let name = path.strip_prefix(frozen).unwrap_or(&path).with_extension("");
        let name = name.to_string_lossy().into_owned();
        let Ok(Ok(python)) = std::fs::read_to_string(&path).map(|t| serde_json::from_str::<J>(&t)) else {
            summary.skipped.push((name, "unreadable".into()));
            continue;
        };
        if name == "recorded" {
            let names: Vec<String> = python
                .as_object()
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default();
            let rust = recorded_json(&names);
            for n in &names {
                summary.counts[2] += 1;
                match first_difference(&format!("recorded.{n}"), field(&python, n), field(&rust, n)) {
                    None => summary.counts[3] += 1,
                    Some((p, a, b)) => summary.differences.push((name.clone(), p, a, b)),
                }
            }
            continue;
        }
        if let Some(e) = python.get("error") {
            summary.skipped.push((name, format!("0.3.10: {e}")));
            continue;
        }
        let rust = std::fs::read(decks.join(format!("{name}.pptx")))
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                let package = ooxml_opc::Package::open(std::sync::Arc::from(bytes), &ooxml_opc::Limits::default())
                    .map_err(|e| e.to_string())?;
                Deck::read(package).map_err(|e| e.to_string())
            });
        let deck = match rust {
            Ok(d) => d,
            Err(e) => {
                summary.skipped.push((name, format!("Rust: {e}")));
                continue;
            }
        };
        let rust = deck_json(&deck);
        let empty = Vec::new();
        let (py_fonts, rs_fonts) = (
            field(&python, "fonts").as_array().unwrap_or(&empty),
            field(&rust, "fonts").as_array().unwrap_or(&empty),
        );
        if py_fonts.len() != rs_fonts.len() {
            summary.differences.push((
                name.clone(),
                "fonts".into(),
                json!(py_fonts.len()),
                json!(rs_fonts.len()),
            ));
        }
        for (i, (p, r)) in py_fonts.iter().zip(rs_fonts).enumerate() {
            let at = format!("fonts.{i}({})", field(p, "typeface").as_str().unwrap_or(""));
            let none = Map::new();
            for (slot, value) in field(p, "slots").as_object().unwrap_or(&none) {
                summary.counts[0] += 1;
                // 0.3.10 says why in a message too; the code is what is compared
                let wanted = match value.get("error") {
                    Some(code) => json!({"error": code}),
                    None => value.clone(),
                };
                match first_difference(&format!("{at}.{slot}"), &wanted, field(field(r, "slots"), slot)) {
                    None => summary.counts[1] += 1,
                    Some((path, a, b)) => summary.differences.push((name.clone(), path, a, b)),
                }
            }
            summary.counts[2] += 1;
            match first_difference(&format!("{at}.metrics"), field(p, "metrics"), field(r, "metrics")) {
                None => summary.counts[3] += 1,
                Some((path, a, b)) => summary.differences.push((name.clone(), path, a, b)),
            }
        }
    }
    summary
}
