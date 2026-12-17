//! Every insert and delete Excel was measured on (crates/ooxml-oracle/excel/observations/
//! structure-excel.json, probes/structure_probe.py) replayed through `restructure` on the same
//! made-up workbook (tests/data/structure), and what it writes compared, fact by fact, with
//! what Excel saved: each cell's formula (a shared one's member worked out from its master),
//! defined names, merged areas, validations, conditional formats, hyperlinks, the
//! autofilter, tables, notes, drawing anchors, column widths, row heights, the frozen pane's
//! top left cell and the selections. A case Excel
//! refused (an error) is refused here; where Excel's step left the sheet as it was, ours
//! refuses or writes the same.
//!
//! Left out of the comparison, as Excel's own writing rather than the restructure: references
//! Excel respells on any save (`A2:XFD2` as `2:2`), style numbers (only whether a row has a
//! style), the dimension, a note's box (Excel places it in points: see objects.rs), and a
//! drawing anchored `editAs="absolute"`: Excel works its cells out again from where it shows
//! it on screen (measured, not consistent with the sheet's sizes), ours keeps its cells
//! (decisions xlsx-restructure-note-box-2026-12-11, xlsx-restructure-absolute-anchor-2026-12-11;
//! a move-only picture's `to` within a point: xlsx-restructure-onecell-to-2026-12-11).
//!
//! Moves (Excel's Cut and Insert Cut Cells, the move_* and plan_move_* cases, the latter on a
//! workbook of their own, tests/data/structure/moves.xlsx) are compared the same way, and
//! the moved cells' values too; the facts listed in [`KNOWN`] differ by a decision.

use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::Limits;
use ooxml_sheets::formula::{normalise, shift};
use ooxml_sheets::restructure::{restructure, Line, Lines};
use ooxml_sheets::{Cell, Workbook};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

const OBSERVED: &str = include_str!("../../../ooxml-oracle/excel/observations/structure-excel.json");
const GRID: &[u8] = include_bytes!("../data/structure/grid.xlsx");
const EXTRA: &[u8] = include_bytes!("../data/structure/extra.xlsx");
const REPRO: &[u8] = include_bytes!("../data/structure/repro.xlsx");
const MOVES: &[u8] = include_bytes!("../data/structure/moves.xlsx");
const RETURNED: &[u8] = include_bytes!("../data/structure/returned.xlsx");

/// A move step (`move|E:F|B:B`, Excel's Cut and Insert Cut Cells) as its lines.
fn moving(step: &str) -> Option<Lines> {
    let mut parts = step.split('|');
    let (_, range, before) = (parts.next()?, parts.next()?, parts.next()?);
    let (a, b) = range.split_once(':')?;
    let (before, _) = before.split_once(':')?;
    let (axis, n): (Line, fn(&str) -> Option<u32>) = if a.parse::<u32>().is_ok() {
        (Line::Row, |t| t.parse().ok())
    } else {
        (Line::Column, |t| ooxml_sheets::column_index(t).ok())
    };
    Some(Lines::moving(axis, n(a)?, n(b)?, n(before)?))
}

/// A case's steps as one change: the axis, insert or delete, and the blocks; or a move.
fn change(steps: &[Value]) -> Option<Lines> {
    if let [one] = steps {
        if one.as_str()?.starts_with("move|") {
            return moving(one.as_str()?);
        }
    }
    let mut blocks = Vec::new();
    let mut found: Option<(Line, bool)> = None;
    for step in steps {
        let step = step.as_str()?;
        let (kind, range) = step.split_once('|')?;
        let (axis, insert) = match kind {
            "insert_rows" => (Line::Row, true),
            "insert_columns" => (Line::Column, true),
            "delete_rows" => (Line::Row, false),
            "delete_columns" => (Line::Column, false),
            _ => return None,
        };
        found = Some((axis, insert));
        for part in range.trim_end_matches('|').split(',') {
            let (a, b) = part.split_once(':')?;
            let n = |t: &str| match axis {
                Line::Row => t.parse::<u32>().ok(),
                Line::Column => ooxml_sheets::column_index(t).ok(),
            };
            blocks.push((n(a)?, n(b)?));
        }
    }
    let (axis, insert) = found?;
    blocks.sort_unstable();
    Some(Lines::new(axis, insert, blocks))
}

/// A reference as Excel respells it on any save: whole rows and columns.
fn respelled(text: &str) -> String {
    let mut out = String::new();
    for token in ooxml_sheets::formula::tokens(text).unwrap_or_default() {
        let body = token.body();
        let mut spelled = token.text.clone();
        if token.kind == ooxml_sheets::formula::TokenKind::Ref {
            if let Some((a, b)) = body.split_once(':') {
                let strip = |s: &str| s.replace('$', "");
                let (sa, sb) = (strip(a), strip(b));
                let letters = |s: &str| s.chars().take_while(char::is_ascii_alphabetic).collect::<String>();
                let digits = |s: &str| s.chars().skip_while(char::is_ascii_alphabetic).collect::<String>();
                if letters(&sa) == "A" && letters(&sb) == "XFD" && !digits(&sa).is_empty() {
                    let row = |s: &str| {
                        s.trim_start_matches('$')
                            .trim_start_matches(char::is_alphabetic)
                            .to_owned()
                    };
                    spelled = format!("{}{}:{}", token.sheet, row(a), row(b));
                } else if digits(&sa) == "1" && digits(&sb) == "1048576" {
                    let col = |s: &str| {
                        s.chars()
                            .take_while(|c| *c == '$' || c.is_ascii_alphabetic())
                            .collect::<String>()
                    };
                    spelled = format!("{}{}:{}", token.sheet, col(a), col(b));
                }
            }
        }
        out.push_str(&spelled);
    }
    normalise(&out)
}

/// A list's items (none for a fact not there).
fn items(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

/// A sheet's formulas by cell, a shared one's member worked out from its master.
fn formulas_of(sheet: &Value) -> Map<String, Value> {
    let cells = sheet["cells"].as_object().cloned().unwrap_or_default();
    let mut masters: BTreeMap<String, (Cell, String)> = BTreeMap::new();
    for (at, cell) in &cells {
        if let (Some("shared"), Some(_), Some(si)) = (cell["t"].as_str(), cell["ref"].as_str(), cell["si"].as_str()) {
            masters.insert(
                si.to_owned(),
                (
                    Cell::parse(at).unwrap(),
                    cell["f"].as_str().unwrap_or_default().to_owned(),
                ),
            );
        }
    }
    let mut formulas = Map::new();
    for (at, cell) in &cells {
        let Some(f) = cell["f"].as_str() else { continue };
        let text = match (cell["t"].as_str(), cell["si"].as_str().and_then(|si| masters.get(si))) {
            (Some("shared"), Some((master, text))) => {
                let here = Cell::parse(at).unwrap();
                shift(
                    text,
                    i64::from(here.row) - i64::from(master.row),
                    i64::from(here.column) - i64::from(master.column),
                )
                .unwrap_or_default()
            }
            _ => f.to_owned(),
        };
        let mut one = respelled(&text);
        if cell["t"].as_str() == Some("array") {
            one = format!("{{{one}}} {}", cell["ref"].as_str().unwrap_or_default());
        }
        formulas.insert(at.clone(), Value::from(one));
    }
    formulas
}

/// A rule's ranges as the cells they cover, in order (Excel writes a move's ranges in an
/// order of its own: `E3:E4 E5:E6 E1`); as written where they cover many.
fn cells_of(sqref: &str) -> String {
    let areas: Vec<ooxml_sheets::Area> = sqref
        .split_whitespace()
        .filter_map(|r| ooxml_sheets::Area::parse_lenient(r).ok())
        .collect();
    let size: u64 = areas
        .iter()
        .map(|a| u64::from(a.last.row - a.first.row + 1) * u64::from(a.last.column - a.first.column + 1))
        .sum();
    if size > 10_000 {
        return sqref.to_owned();
    }
    let mut cells: Vec<(u32, u32)> = areas
        .iter()
        .flat_map(|a| {
            (a.first.row..=a.last.row).flat_map(move |r| (a.first.column..=a.last.column).map(move |c| (r, c)))
        })
        .collect();
    cells.sort_unstable();
    cells.dedup();
    cells
        .into_iter()
        .map(|(row, column)| Cell { row, column }.reference().unwrap_or_default())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The facts compared, from a sheet's facts as the probe writes them.
fn project(sheet: &Value) -> Value {
    let sorted = |v: &Value| {
        let mut all = items(v);
        all.sort_by_key(ToString::to_string);
        Value::from(all)
    };
    let rules = |v: &Value| {
        let mut all: Vec<Value> = items(v)
            .into_iter()
            .map(|r| {
                let r = r.as_array().cloned().unwrap_or_default();
                Value::from(
                    r.iter()
                        .enumerate()
                        .map(|(i, x)| match (i, x.as_str()) {
                            (0, Some(sqref)) => Value::from(cells_of(sqref)),
                            (0, _) | (_, None) => x.clone(),
                            (_, Some(f)) => Value::from(respelled(f)),
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        all.sort_by_key(ToString::to_string);
        Value::from(all)
    };
    let tables: Vec<Value> = items(&sheet["tables"])
        .into_iter()
        .map(|t| {
            let columns: Vec<Value> = items(&t["columns"])
                .into_iter()
                .map(|c| Value::from(c[1].as_str().unwrap_or_default().replace("Kolom", "Column")))
                .collect();
            json!({"name": t["name"], "ref": t["ref"], "autofilter": t["autofilter"], "columns": columns})
        })
        .collect();
    let notes: Vec<Value> = items(&sheet["notes"])
        .into_iter()
        .map(|n| json!([n[0], n[1]]))
        .collect();
    let comments: Vec<Value> = items(&sheet["comments"]).into_iter().map(|c| c[0].clone()).collect();
    let drawing: Vec<Value> = items(&sheet["drawing"])
        .into_iter()
        .filter(|d| d["editAs"] != json!("absolute"))
        .map(|d| json!({"name": d["name"], "from": d["from"], "to": d["to"]}))
        .collect();
    let cols: Vec<Value> = items(&sheet["cols"])
        .into_iter()
        .map(|c| json!([c["min"], c["max"], c["width"]]))
        .collect();
    let rows: Map<String, Value> = sheet["rows"]
        .as_object()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(r, a)| {
            let ht = a["customHeight"].as_str().and(a["ht"].as_str());
            let styled = a["s"].as_str().is_some();
            (ht.is_some() || styled).then(|| (r, json!([ht, styled])))
        })
        .collect();
    json!({
        "formulas": formulas_of(sheet),
        "merges": sorted(&sheet["merges"]),
        "validations": rules(&sheet["validations"]),
        "conditional": rules(&sheet["conditional"]),
        "hyperlinks": sorted(&sheet["hyperlinks"]),
        "autofilter": sheet["autofilter"],
        "tables": tables,
        "comments": sorted(&Value::from(comments)),
        "notes": sorted(&Value::from(notes)),
        "drawing": sorted(&Value::from(drawing)),
        "cols": cols,
        "rows": rows,
        "panes": sheet["panes"],
        "selections": sheet["selections"],
    })
}

fn names(facts: &Value) -> Value {
    let mut out = Map::new();
    for n in facts["names"].as_array().cloned().unwrap_or_default() {
        out.insert(
            n[0].as_str().unwrap_or_default().to_owned(),
            Value::from(respelled(n[2].as_str().unwrap_or_default())),
        );
    }
    Value::Object(out)
}

// -- the facts of a package, as the probe reads them ----------------------------------------

fn kids<'e>(e: &'e Element, name: &'e str) -> impl Iterator<Item = &'e Arc<Element>> + 'e {
    e.child_elements().filter(move |c| c.name().local() == name)
}

fn all<'e>(e: &'e Element, name: &str, out: &mut Vec<&'e Element>) {
    for c in e.child_elements() {
        if c.name().local() == name {
            out.push(c);
        }
        all(c, name, out);
    }
}

fn attr(e: &Element, name: &str) -> Value {
    e.attribute(None, name).map_or(Value::Null, Value::from)
}

fn text(e: &Element) -> String {
    e.text_content()
}

/// Each formula cell's formula: its text, `t`, `ref` and `si`.
fn cell_facts(root: &Element) -> Map<String, Value> {
    let mut cells = Map::new();
    let mut found = Vec::new();
    all(root, "c", &mut found);
    for c in found {
        let mut one = Map::new();
        if let Some(s) = c.attribute(None, "s").filter(|s| *s != "0") {
            one.insert("s".into(), Value::from(s));
        }
        let Some(f) = kids(c, "f").next() else {
            let mut inline = Vec::new();
            all(c, "t", &mut inline);
            let value = match c.attribute(None, "t") {
                Some("inlineStr") => Some(inline.iter().map(|t| text(t)).collect::<String>()),
                _ => kids(c, "v").next().map(|v| text(v)),
            };
            if let Some(v) = value {
                one.insert("v".into(), Value::from(v));
            }
            if !one.is_empty() {
                cells.insert(c.attribute(None, "r").unwrap().to_owned(), Value::Object(one));
            }
            continue;
        };
        one.insert("f".into(), Value::from(text(f)));
        for k in ["t", "ref", "si"] {
            if let Some(v) = f.attribute(None, k) {
                one.insert(k.into(), Value::from(v));
            }
        }
        cells.insert(c.attribute(None, "r").unwrap().to_owned(), Value::Object(one));
    }
    cells
}

/// Each row with a height or a style: `ht`, `customHeight`, `s`.
fn row_facts(root: &Element) -> Map<String, Value> {
    let mut rows = Map::new();
    for r in kids(root, "sheetData").flat_map(|d| kids(d, "row")) {
        if r.attribute(None, "ht").is_some() || r.attribute(None, "s").is_some() {
            let mut a = Map::new();
            for k in ["ht", "customHeight", "s"] {
                if let Some(v) = r.attribute(None, k) {
                    a.insert(k.into(), Value::from(v));
                }
            }
            rows.insert(r.attribute(None, "r").unwrap().to_owned(), Value::Object(a));
        }
    }
    rows
}

/// The view: each pane's split and top left cell, each selection (Excel asks to repair a
/// frozen pane whose top left cell is in its frozen lines).
fn view_facts(root: &Element) -> (Vec<Value>, Vec<Value>) {
    let panes = {
        let mut out = Vec::new();
        all(root, "pane", &mut out);
        out.into_iter()
            .map(|p| {
                json!({"xSplit": attr(p, "xSplit"), "ySplit": attr(p, "ySplit"),
                       "topLeftCell": attr(p, "topLeftCell"), "state": attr(p, "state")})
            })
            .collect()
    };
    let selections = {
        let mut out = Vec::new();
        all(root, "selection", &mut out);
        out.into_iter()
            .map(|e| json!([attr(e, "pane"), attr(e, "activeCell"), attr(e, "sqref")]))
            .collect()
    };
    (panes, selections)
}

fn sheet_facts(package: &ooxml_opc::Package, part: &str) -> Value {
    let tree = package.tree(part).unwrap().unwrap();
    let root = tree.root();
    let cells = cell_facts(root);
    let list = |name: &str, a: &str| {
        let mut out = Vec::new();
        all(root, name, &mut out);
        out.into_iter().map(|e| attr(e, a)).collect::<Vec<_>>()
    };
    let mut validations = Vec::new();
    let mut found = Vec::new();
    all(root, "dataValidation", &mut found);
    for d in found {
        let f = |n: &str| kids(d, n).next().map_or(Value::Null, |e| Value::from(text(e)));
        validations.push(json!([attr(d, "sqref"), f("formula1"), f("formula2")]));
    }
    let mut conditional = Vec::new();
    for c in kids(root, "conditionalFormatting") {
        let mut formulas = vec![attr(c, "sqref")];
        let mut found = Vec::new();
        all(c, "formula", &mut found);
        formulas.extend(found.into_iter().map(|f| Value::from(text(f))));
        conditional.push(Value::from(formulas));
    }
    let hyperlinks: Vec<Value> = {
        let mut out = Vec::new();
        all(root, "hyperlink", &mut out);
        out.into_iter()
            .map(|h| json!([attr(h, "ref"), attr(h, "location")]))
            .collect()
    };
    let cols: Vec<Value> = {
        let mut out = Vec::new();
        all(root, "col", &mut out);
        out.into_iter()
            .map(|c| json!({"min": attr(c, "min"), "max": attr(c, "max"), "width": attr(c, "width")}))
            .collect()
    };
    let rows = row_facts(root);
    let (panes, selections) = view_facts(root);
    let mut out = json!({
        "cells": cells,
        "merges": list("mergeCell", "ref"),
        "validations": validations,
        "conditional": conditional,
        "hyperlinks": hyperlinks,
        "autofilter": kids(root, "autoFilter").next().map_or(Value::Null, |a| attr(a, "ref")),
        "cols": cols,
        "rows": rows,
        "panes": panes,
        "selections": selections,
    });
    for rel in package.relationships(part).unwrap().iter() {
        let Some(target) = rel.target_part.as_deref().filter(|t| package.has_part(t)) else {
            continue;
        };
        match rel.rel_type.rsplit('/').next().unwrap_or_default() {
            "table" => {
                let mut tables = items(&out["tables"]);
                tables.push(table_facts(package, target));
                out["tables"] = Value::from(tables);
            }
            "comments" => {
                let c = package.tree(target).unwrap().unwrap();
                let mut found = Vec::new();
                all(c.root(), "comment", &mut found);
                out["comments"] = Value::from(found.into_iter().map(|m| json!([attr(m, "ref")])).collect::<Vec<_>>());
            }
            "vmlDrawing" => out["notes"] = note_facts(package, target),
            "drawing" => out["drawing"] = drawing_facts(package, target),
            _ => {}
        }
    }
    out
}

fn table_facts(package: &ooxml_opc::Package, part: &str) -> Value {
    let t = package.tree(part).unwrap().unwrap();
    let t = t.root();
    let columns: Vec<Value> = kids(t, "tableColumns")
        .flat_map(|c| kids(c, "tableColumn"))
        .map(|c| json!([attr(c, "id"), attr(c, "name")]))
        .collect();
    json!({"name": attr(t, "name"), "ref": attr(t, "ref"),
        "autofilter": kids(t, "autoFilter").next().map_or(Value::Null, |a| attr(a, "ref")),
        "columns": columns})
}

/// Each note shape's row and column, as the VML gives them.
fn note_facts(package: &ooxml_opc::Package, part: &str) -> Value {
    let data = package.read(part).unwrap().unwrap();
    let text = String::from_utf8_lossy(&data).into_owned();
    let grab = |s: &str, tag: &str| {
        let open = format!("<x:{tag}>");
        s.find(&open).map(|i| {
            let rest = &s[i + open.len()..];
            Value::from(rest[..rest.find('<').unwrap()].trim().to_owned())
        })
    };
    Value::from(
        text.split("<v:shape ")
            .skip(1)
            .filter_map(|s| Some(json!([grab(s, "Row")?, grab(s, "Column")?])))
            .collect::<Vec<_>>(),
    )
}

/// Each anchor's name, kind of editing and markers (`[col, colOff, row, rowOff]`).
fn drawing_facts(package: &ooxml_opc::Package, part: &str) -> Value {
    let d = package.tree(part).unwrap().unwrap();
    let mut anchors = Vec::new();
    for a in d.root().child_elements() {
        let mut names = Vec::new();
        all(a, "cNvPr", &mut names);
        let marker = |tag: &str| {
            kids(a, tag).next().map(|m| {
                Value::from(
                    ["col", "colOff", "row", "rowOff"]
                        .iter()
                        .map(|k| Value::from(text(kids(m, k).next().unwrap()).trim().parse::<i64>().unwrap()))
                        .collect::<Vec<_>>(),
                )
            })
        };
        anchors.push(json!({"name": names.first().map_or(Value::Null, |n| attr(n, "name")),
            "editAs": attr(a, "editAs"), "from": marker("from"), "to": marker("to")}));
    }
    Value::from(anchors)
}

fn facts(package: &ooxml_opc::Package) -> Value {
    let book = Workbook::from_package(package.clone()).unwrap();
    let mut out = Map::new();
    let wb = package.tree(book.part()).unwrap().unwrap();
    let mut found = Vec::new();
    all(wb.root(), "definedName", &mut found);
    out.insert(
        "names".into(),
        Value::from(
            found
                .into_iter()
                .map(|n| json!([attr(n, "name"), attr(n, "localSheetId"), text(n)]))
                .collect::<Vec<_>>(),
        ),
    );
    for sheet in book.sheets() {
        out.insert(sheet.name.clone(), sheet_facts(package, sheet.part.as_deref().unwrap()));
    }
    Value::Object(out)
}

/// Anchors the same but for their `to` offset by at most a point: Excel's, where a
/// move-only picture's `from` line is deleted (its offset set to 0), is a point short of the
/// size the picture had (a known difference, PR notes).
fn within_a_point(excel: &Value, ours: &Value) -> bool {
    let (Some(a), Some(b)) = (excel.as_array(), ours.as_array()) else {
        return false;
    };
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x["name"] == y["name"]
                && x["from"] == y["from"]
                && match (x["to"].as_array(), y["to"].as_array()) {
                    (Some(p), Some(q)) => {
                        let n = |v: &[Value], i: usize| v[i].as_i64().unwrap_or_default();
                        (0..4).all(|i| n(p, i) == n(q, i) || (i % 2 == 1 && (n(p, i) - n(q, i)).abs() <= 12_700))
                    }
                    _ => x["to"] == y["to"],
                }
        })
}

/// A move's cells' values that differ (not formulas', nor an array formula's other cells,
/// which Excel calculates): the moved cells are where Excel put them.
fn value_differences(case: &str, observed: &Value, ours: &Value, sheets: &[&str]) -> Vec<String> {
    let values = |sheet: &Value| -> Map<String, Value> {
        let cells = sheet["cells"].as_object().cloned().unwrap_or_default();
        let arrays: Vec<ooxml_sheets::Area> = cells
            .values()
            .filter(|c| c["t"] == json!("array"))
            .filter_map(|c| ooxml_sheets::Area::parse(c["ref"].as_str()?).ok())
            .collect();
        cells
            .into_iter()
            .filter(|(at, c)| {
                let at = Cell::parse(at).unwrap();
                c["f"].is_null()
                    && c["v"].is_string()
                    && !arrays.iter().any(|a| {
                        (a.first.row..=a.last.row).contains(&at.row)
                            && (a.first.column..=a.last.column).contains(&at.column)
                    })
            })
            .map(|(at, c)| (at, c["v"].clone()))
            .collect()
    };
    sheets
        .iter()
        .filter_map(|sheet| {
            let (a, b) = (values(&observed[*sheet]), values(&ours[*sheet]));
            (a != b).then(|| format!("{case} {sheet} values: excel {a:?} != ours {b:?}"))
        })
        .collect()
}

/// Facts of move cases where ours differs from Excel by a registered decision
/// (crates/ooxml-oracle/decisions.toml): case, sheet, fact.
const KNOWN: [(&str, &str, &str); 4] = [
    // xlsx-move-drawing-2026-12-11: Excel's own placement of a picture partly on a moved
    // line, of a one-cell anchor, and its offset reset for a move to where the lines are
    ("plan_move_column_D_before_C", "Plan", "drawing"),
    ("plan_move_column_C_before_D", "Plan", "drawing"),
    ("move_rows_3_4_before_2", "Grid", "drawing"),
    // xlsx-move-filter-header-2026-12-11: the filter's header row moved into it; Excel's
    // filter ends a row lower than its own _FilterDatabase name, which ours matches
    ("plan_move_row_1_before_4", "Plan", "autofilter"),
];

/// The facts of `observed` and `ours` that differ, each as `key: excel != ours`.
fn differences(case: &str, observed: &Value, ours: &Value, sheets: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    if names(observed) != names(ours) {
        out.push(format!(
            "{case} names: excel {} != ours {}",
            names(observed),
            names(ours)
        ));
    }
    for sheet in sheets {
        let (a, b) = (project(&observed[*sheet]), project(&ours[*sheet]));
        for key in a.as_object().unwrap().keys() {
            let known = KNOWN.contains(&(case, *sheet, key.as_str()));
            if a[key] != b[key] && !known && !(key == "drawing" && within_a_point(&a[key], &b[key])) {
                out.push(format!("{case} {sheet} {key}: excel {} != ours {}", a[key], b[key]));
            }
        }
    }
    out
}

#[test]
fn every_measured_insert_and_delete_writes_what_excel_writes() {
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    let mut problems = Vec::new();
    let mut compared = 0;
    for (case, entry) in observed["cases"].as_object().unwrap() {
        let Some(lines) = change(entry["steps"].as_array().unwrap()) else {
            continue;
        };
        let (bytes, sheet, sheets, before) = if case.starts_with("plan_") {
            (MOVES, "Plan", vec!["Plan", "Look"], &observed["move_input_saved"])
        } else if case.starts_with("extra_") {
            (EXTRA, "Data", vec!["Data"], &observed["extra_input_saved"])
        } else {
            (GRID, "Grid", vec!["Grid", "Refs", "Tail"], &observed["input_saved"])
        };
        let book = Workbook::open(Arc::from(bytes), &Limits::default()).unwrap();
        let which = book.sheets().iter().position(|s| s.name == sheet).unwrap();
        let moved = lines.moved.is_some();
        let ours = restructure(&book, which, lines, None, &repo_office_tables());
        let saved = &entry["saved"];
        let refused = entry["outcome"] != json!("ok") || saved.is_null();
        // Excel's step left the sheet as it was: ours refuses, or does what leaves it the same
        let unchanged = !refused && saved[sheet] == before[sheet];
        match entry["outcome"].as_str() {
            Some("hang" | "error") if !entry["detail"].as_str().unwrap_or_default().contains("-50") => continue,
            _ => {}
        }
        match (refused, ours) {
            (true, Ok(_)) => problems.push(format!("{case}: Excel refused, ours did it")),
            (true, Err(_)) => {}
            (false, Err(_)) if unchanged => {}
            (false, Err(e)) => problems.push(format!("{case}: ours refused: {e:?}")),
            (false, Ok(done)) => {
                compared += 1;
                // the outputs, for Excel to open (probes/structure_probe.py --roundtrip DIR)
                if let Some(dir) = std::env::var_os("STRUCTURE_OUT") {
                    let bytes = done.package.save().unwrap();
                    std::fs::write(std::path::Path::new(&dir).join(format!("{case}.xlsx")), bytes).unwrap();
                }
                let ours = facts(&done.package);
                problems.extend(differences(case, saved, &ours, &sheets));
                if moved {
                    problems.extend(value_differences(case, saved, &ours, &sheets));
                }
            }
        }
    }
    assert!(compared >= 30, "only {compared} cases compared");
    assert!(
        problems.is_empty(),
        "{} difference(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}

#[test]
fn the_repro_follows_the_score_column() {
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    let book = Workbook::open(Arc::from(REPRO), &Limits::default()).unwrap();
    let done = restructure(
        &book,
        0,
        Lines::new(Line::Column, false, vec![(2, 2)]),
        None,
        &repo_office_tables(),
    )
    .unwrap();
    let ours = facts(&done.package);
    assert_eq!(ours["Summary"]["cells"]["A1"]["f"], json!("AVERAGE(Controls!B2:B3)"));
    assert!(done.broken.is_empty());
    if observed["repro"]["outcome"] == json!("ok") {
        assert!(differences("repro", &observed["repro"]["saved"], &ours, &["Controls", "Summary"]).is_empty());
    }
}

/// The move lane's repro: a returned sheet's columns moved back to the template's order
/// (Id before Note, then Score before Note), as Excel did it.
#[test]
fn a_returned_sheet_moved_back_writes_what_excel_writes() {
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    let mut book = Workbook::open(Arc::from(RETURNED), &Limits::default()).unwrap();
    for step in observed["returned"]["steps"].as_array().unwrap() {
        let step = step.as_str().unwrap().replacen("|Controls", "", 1);
        let done = restructure(&book, 0, moving(&step).unwrap(), None, &repo_office_tables()).unwrap();
        book = Workbook::from_package(done.package).unwrap();
    }
    if let Some(dir) = std::env::var_os("STRUCTURE_OUT") {
        let bytes = book.package().save().unwrap();
        std::fs::write(std::path::Path::new(&dir).join("returned.xlsx"), bytes).unwrap();
    }
    let ours = facts(book.package());
    let saved = &observed["returned"]["saved"];
    let mut problems = differences("returned", saved, &ours, &["Controls", "Summary"]);
    problems.extend(value_differences("returned", saved, &ours, &["Controls"]));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Excel asks to repair a sheet whose frozen pane starts inside its frozen lines (measured:
/// our delete of row 1, rows 1:5, column A and columns A:E, opened in Excel, with the pane
/// moved to B1 or A2; structure-roundtrip-excel.json). Grid is frozen at B2: deletes leave
/// the pane where it is, an insert inside the frozen lines grows it and moves it on.
#[test]
fn a_frozen_pane_never_starts_inside_its_frozen_lines() {
    let book = Workbook::open(Arc::from(GRID), &Limits::default()).unwrap();
    let pane = |axis: Line, insert: bool, blocks: Vec<(u32, u32)>| {
        let done = restructure(&book, 0, Lines::new(axis, insert, blocks), None, &repo_office_tables()).unwrap();
        let grid = &facts(&done.package)["Grid"];
        let p = &grid["panes"][0];
        (
            json!([p["xSplit"], p["ySplit"], p["topLeftCell"]]),
            grid["selections"][2].clone(),
        )
    };
    let kept = (json!(["1", "1", "B2"]), json!(["bottomRight", "C3", "C3"]));
    assert_eq!(pane(Line::Row, false, vec![(1, 1)]), kept);
    assert_eq!(pane(Line::Row, false, vec![(1, 5)]), kept);
    assert_eq!(pane(Line::Column, false, vec![(1, 1)]), kept);
    assert_eq!(pane(Line::Column, false, vec![(1, 5)]), kept);
    assert_eq!(pane(Line::Row, true, vec![(2, 2)]), kept);
    assert_eq!(pane(Line::Row, true, vec![(1, 1)]).0, json!(["1", "2", "B3"]));
    assert_eq!(pane(Line::Column, true, vec![(1, 1)]).0, json!(["2", "1", "C2"]));
}
