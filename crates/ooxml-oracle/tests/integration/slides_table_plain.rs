//! A table without a table style, or with one nobody has, as PowerPoint for Windows draws it
//! (`powerpoint/observations/windows/table-plain.json`, decision table-plain-2027-01-01), and the built-in styles that follow the master.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_drawingml::resolve::Resolved;
use ooxml_drawingml::table_styles::builtin_name;
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_slides_layout::resolve::{resolve_slide, Kind, TableLook};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// What a table is drawn with: its lines (`width colour`), its fills, its texts (`face size colour`).
struct Drawn {
    lines: HashSet<String>,
    fills: HashSet<String>,
    texts: HashSet<String>,
}

impl Drawn {
    fn of(look: &TableLook) -> Drawn {
        let (mut lines, mut fills, mut texts) = (HashSet::new(), HashSet::new(), HashSet::new());
        let solid = |fill: &Resolved| match fill {
            Resolved::Solid(colour) => colour.hex().to_uppercase(),
            other => format!("{other:?}"),
        };
        for cell in look.rows.iter().flat_map(|row| &row.cells) {
            let b = &cell.borders;
            let sides = [&b.top, &b.bottom, &b.left, &b.right].into_iter().flatten();
            for line in sides.chain(b.parts.iter().map(|part| &part.line)) {
                if line.fill.as_ref().is_some_and(|f| *f != Resolved::None) {
                    lines.insert(format!(
                        "{:.2} {}",
                        line.width / 12_700.0,
                        solid(line.fill.as_ref().unwrap())
                    ));
                }
            }
            fills.extend(cell.fill.iter().map(|paint| solid(&paint.fill)));
            let paragraphs = cell.text.iter().flat_map(|t| &t.paragraphs);
            for run in paragraphs.flat_map(|p| &p.runs) {
                let p = &run.properties;
                let style = match (p.bold, p.italic) {
                    (true, true) => "BoldItalic",
                    (true, false) => "Bold",
                    (false, true) => "Italic",
                    (false, false) => "",
                };
                let face = p.font_family.clone().unwrap();
                let dash = if style.is_empty() {
                    ""
                } else if face == "Aptos" {
                    ","
                } else {
                    "-"
                };
                let colour = p.colour.as_ref().unwrap().hex.to_uppercase();
                texts.insert(format!("{face}{dash}{style} {:.1} {colour}", p.font_size.unwrap()));
            }
        }
        Drawn { lines, fills, texts }
    }
}

/// Every table of two decks as PowerPoint for Windows draws it (`observations/windows/table-plain.json`):
/// one that names no style, or one nobody has, with flags and without, on a dark master, in a theme of
/// other colours, whatever `def` is: the width and colour of its lines, its fills, and each text's
/// face, size and colour. A style of PowerPoint's own is compared where `otherStyle` states no face.
#[test]
fn a_table_without_a_style_is_a_black_grid_as_powerpoint_draws_it() {
    let seen = include_str!("../../powerpoint/observations/windows/table-plain.json");
    let seen: Value = serde_json::from_str(seen).unwrap();
    let decks: [(&str, &[u8]); 2] = [
        (
            "table-plain.pptx",
            include_bytes!("../../powerpoint/observations/windows/table-plain.pptx"),
        ),
        (
            "table-plain-other.pptx",
            include_bytes!("../../powerpoint/observations/windows/table-plain-other.pptx"),
        ),
    ];
    let keys = |of: &Value| of.as_object().unwrap().keys().cloned().collect::<HashSet<String>>();
    let mut compared = 0;
    for (file, bytes) in decks {
        let drawn = seen["decks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["file"] == file)
            .unwrap();
        let deck = Deck::read(Package::open(Arc::from(bytes), &Limits::default()).unwrap()).unwrap();
        for entry in deck.slides() {
            let slide = resolve_slide(&deck, repo_office(), entry).unwrap().unwrap();
            for element in &slide.elements {
                let Kind::Table(look) = &element.kind else { continue };
                let name = element.info.name.as_deref().unwrap();
                let plain = name.starts_with("none") || name.starts_with("unknown") || name == "no-tblPr";
                if !plain && file == "table-plain-other.pptx" {
                    continue;
                }
                let Drawn { lines, fills, texts } = Drawn::of(look);
                let seen = &drawn["tables"][name];
                assert_eq!(lines, keys(&seen["lines"]), "{file} {name}");
                assert_eq!(fills, keys(&seen["fills"]), "{file} {name}");
                if !(name == "none-all" && file == "table-plain-other.pptx") {
                    assert_eq!(texts, keys(&seen["text"]), "{file} {name}");
                }
                compared += 1;
            }
        }
    }
    assert_eq!(compared, 12 + 8);
}

/// The built-in styles that follow the master, as PowerPoint for Windows draws them on a dark one
/// (`observations/windows/table-builtins.json`): No Style and Light Style 1, 2 and 3, plain and in an
/// accent, in the colours of their lines, fills and texts.
#[test]
fn no_style_and_light_styles_follow_a_dark_master() {
    let seen = include_str!("../../powerpoint/observations/windows/table-builtins.json");
    let seen: Value = serde_json::from_str(seen).unwrap();
    let bytes = include_bytes!("../../powerpoint/observations/windows/table-builtins-dark.pptx");
    let deck = Deck::read(Package::open(Arc::from(&bytes[..]), &Limits::default()).unwrap()).unwrap();
    let mut compared = Vec::new();
    for entry in deck.slides() {
        let slide = resolve_slide(&deck, repo_office(), entry).unwrap().unwrap();
        for element in &slide.elements {
            let Kind::Table(look) = &element.kind else { continue };
            let xml = deck.package().read(&entry.part).unwrap().unwrap();
            let xml = String::from_utf8(xml.to_vec()).unwrap();
            let id = xml.split("<a:tableStyleId>").nth(1).unwrap().split('<').next().unwrap();
            let style = builtin_name(id).unwrap();
            let drawn = Drawn::of(look);
            let table = element.info.name.as_deref().unwrap();
            for (what, ours) in [("line", drawn.lines), ("fill", drawn.fills), ("text", drawn.texts)] {
                let colour = |said: &String| said.rsplit('#').next().unwrap().to_owned();
                let ours: HashSet<String> = ours.iter().map(colour).collect();
                let theirs = seen["styles"][style][format!("{table} {what}")].as_object();
                let second = |said: &String| said.rsplit(" > ").next().unwrap().to_owned();
                let theirs: HashSet<String> = theirs.into_iter().flat_map(|t| t.keys().map(second)).collect();
                assert_eq!(ours, theirs, "{style} {table} {what}");
            }
            compared.push(style);
        }
    }
    compared.dedup();
    assert_eq!(compared.len(), 8, "{compared:?}");
}
