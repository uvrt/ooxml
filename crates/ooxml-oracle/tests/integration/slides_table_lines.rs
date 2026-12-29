//! A table's lines: drawn as PowerPoint draws them (`powerpoint/observations/table-lines.json`,
//! decision table-lines-2026-12-29), written by `ppt_edit_table` so that it draws them, and told by
//! `check` where it does not.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_host::session;
use crate::slides_tiles::{ok, part, DECK};
use ooxml_drawingml::resolve::{Resolved, ResolvedOutline};
use ooxml_fonts::testing::repo_office;
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_session::DocId;
use ooxml_slides::table::format::Side;
use ooxml_slides::Deck;
use ooxml_slides_layout::resolve::{Kind, TableLook};
use ooxml_slides_layout::resolve_slide;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

const SAMPLE: &[u8] = include_bytes!("../../frozen/pptx2svg/decks/vrt/sample.pptx");
const NO_GRID: &str = "{2D5ABB26-0587-4C30-8999-92F81FD0307C}";
const TABLE_GRID: &str = "{5940675A-B579-460E-94D1-54222C63F5DA}";
const OWN_STYLE: &str = "{11111111-2222-4333-8444-555555555555}";

/// The lines drawn: between rows or columns, which, beside which column (row): the colour.
type Drawn = BTreeMap<(String, usize, usize), String>;

/// The tables of the slide in `part` of the deck `bytes`, as they are drawn.
fn looks(bytes: &[u8], part: &str) -> Vec<TableLook> {
    let deck = Deck::read(Package::open(Arc::from(bytes), &Limits::default()).unwrap()).unwrap();
    let entry = deck.slides().iter().find(|e| e.part.ends_with(part)).unwrap();
    let slide = resolve_slide(&deck, repo_office(), entry).unwrap().unwrap();
    let tables = slide.elements.into_iter().filter_map(|e| match e.kind {
        Kind::Table(look) => Some(*look),
        _ => None,
    });
    tables.collect()
}

/// The colour a line is drawn in; none for no line, and for one of width 0.
fn ink(line: Option<&ResolvedOutline>) -> Option<String> {
    let line = line.filter(|line| line.width > 0.0)?;
    match line.fill.as_ref()? {
        Resolved::Solid(colour) => Some(colour.hex().to_uppercase()),
        _ => None,
    }
}

/// The lines of `look`: the cells on both sides of an edge draw the same one.
fn drawn(look: &TableLook) -> Drawn {
    let mut out: BTreeMap<(String, usize, usize), Option<String>> = BTreeMap::new();
    for (r, row) in look.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate().filter(|(_, c)| !c.h_merge && !c.v_merge) {
            let (rows, columns) = (cell.row_span as usize, cell.grid_span as usize);
            let b = &cell.borders;
            for (side, whole, axis, line, along) in [
                (Side::Top, &b.top, "rows", r, c..c + columns),
                (Side::Bottom, &b.bottom, "rows", r + rows, c..c + columns),
                (Side::Left, &b.left, "columns", c, r..r + rows),
                (Side::Right, &b.right, "columns", c + columns, r..r + rows),
            ] {
                for at in along {
                    let part = b.parts.iter().find(|p| p.side == side && p.at == at);
                    let ink = ink(whole.as_ref().or(part.map(|p| &p.line)));
                    let known = out.entry((axis.to_owned(), line, at)).or_insert_with(|| ink.clone());
                    assert_eq!(*known, ink, "{axis} {line} beside {at}, by {r},{c}");
                }
            }
        }
    }
    out.into_iter().filter_map(|(at, ink)| Some((at, ink?))).collect()
}

/// A slide with the 3 x 3 table of an observed case.
fn slide(case: &Value) -> String {
    let (mut spans, mut lines) = (BTreeMap::new(), BTreeMap::<_, String>::new());
    for m in case["merges"].as_array().unwrap() {
        let [top, left, bottom, right] = [0, 1, 2, 3].map(|i| m[i].as_u64().unwrap());
        for (r, c) in (top..=bottom).flat_map(|r| (left..=right).map(move |c| (r, c))) {
            let first = (r, c) == (top, left);
            let mut said = String::new();
            if first && bottom > top {
                said += &format!(r#" rowSpan="{}""#, bottom - top + 1);
            }
            if first && right > left {
                said += &format!(r#" gridSpan="{}""#, right - left + 1);
            }
            said += if c > left { r#" hMerge="1""# } else { "" };
            said += if r > top { r#" vMerge="1""# } else { "" };
            spans.insert((r, c), said);
        }
    }
    for tag in ["L", "R", "T", "B"] {
        for s in case["states"].as_array().unwrap() {
            if s[2].as_str().unwrap()[..1].to_uppercase() == tag {
                let fill = match s[4].as_str() {
                    None => String::new(),
                    Some("none") => "<a:noFill/>".into(),
                    Some(hex) => format!(r#"<a:solidFill><a:srgbClr val="{hex}"/></a:solidFill>"#),
                };
                let width = s[3].as_f64().unwrap() * 12_700.0;
                *lines
                    .entry((s[0].as_u64().unwrap(), s[1].as_u64().unwrap()))
                    .or_default() += &format!(r#"<a:ln{tag} w="{width}">{fill}</a:ln{tag}>"#);
            }
        }
    }
    let mut rows = String::new();
    for r in 0..3 {
        rows += r#"<a:tr h="558800">"#;
        for c in 0..3 {
            let span = spans.get(&(r, c)).map_or("", String::as_str);
            let own = lines.get(&(r, c)).map_or("", String::as_str);
            rows += &format!(
                "<a:tc{span}><a:txBody><a:bodyPr/><a:lstStyle/><a:p/></a:txBody><a:tcPr>{own}</a:tcPr></a:tc>"
            );
        }
        rows += "</a:tr>";
    }
    // a header is on in the deck's own style, whose id the observation's style states
    let (flag, style) = match &case["grid"] {
        Value::String(header) => (format!(r#" {header}="1""#), OWN_STYLE),
        Value::Bool(true) => (String::new(), TABLE_GRID),
        _ => (String::new(), NO_GRID),
    };
    let grid = r#"<a:gridCol w="1397000"/>"#.repeat(3);
    format!(
        r#"<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="889000" y="2540000"/><a:ext cx="4191000" cy="1676400"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr{flag}><a:tableStyleId>{style}</a:tableStyleId></a:tblPr><a:tblGrid>{grid}</a:tblGrid>{rows}</a:tbl></a:graphicData></a:graphic></p:graphicFrame></p:spTree></p:cSld></p:sld>"#
    )
}

#[test]
fn every_measured_table_has_the_lines_powerpoint_draws() {
    let seen: Value = serde_json::from_str(include_str!("../../powerpoint/observations/table-lines.json")).unwrap();
    let cases = seen["cases"].as_object().unwrap();
    assert_eq!(cases.len(), 86);
    let sample = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let styles = String::from_utf8(sample.read("ppt/tableStyles.xml").unwrap().unwrap().to_vec()).unwrap();
    let own = format!("\">{}</a:tblStyleLst>", seen["own_style"].as_str().unwrap());
    let sample = sample.with_bytes(
        "ppt/tableStyles.xml",
        Arc::from(styles.replace("\"/>", &own).into_bytes()),
    );
    for (name, case) in cases {
        let package = sample.with_bytes("ppt/slides/slide1.xml", Arc::from(slide(case).into_bytes()));
        let deck = Deck::read(package).unwrap();
        let shown = resolve_slide(&deck, repo_office(), &deck.slides()[0]).unwrap().unwrap();
        let look = shown.elements.iter().find_map(|e| match &e.kind {
            Kind::Table(look) => Some(look),
            _ => None,
        });
        let hex = |ink: &str| match ink {
            "red" => "#C00000",
            "blue" => "#0000C0",
            "green" => "#008000",
            _ => "#000000",
        };
        let wanted = case["drawn"].as_array().unwrap().iter().map(|d| {
            let at = |i: usize| d[i].as_u64().unwrap() as usize;
            let axis = d[0].as_str().unwrap().to_owned();
            ((axis, at(1), at(2)), hex(d[3].as_str().unwrap()).to_owned())
        });
        assert_eq!(drawn(look.unwrap()), wanted.collect::<Drawn>(), "{name}");
    }
}

/// A session with a slide `$s` and the table `$t`, a header and three rows of three columns, its
/// style without lines.
fn made() -> (HostSession, Value) {
    let s = session(DECK);
    let slide = ok(&s, "ppt_add_slide", json!({"doc": "d1", "layout": "Blank"}))["data"]["slide"].clone();
    let data = [
        ["Crate", "Bay", "Due"],
        ["Pears", "4", "Mon"],
        ["Plums", "4", "Tue"],
        ["Figs", "7", "Wed"],
    ];
    let table = json!({"doc": "d1", "slide": slide, "box": {"x": 80, "y": 80, "w": 360, "h": 120}, "data": data, "style": NO_GRID});
    let table = ok(&s, "ppt_add_table", table)["data"]["address"].clone();
    (s, table)
}

/// `ppt_edit_table` of `table` with `more`; its reply.
fn edit(s: &HostSession, table: &Value, mut more: Value) -> Value {
    more["doc"] = json!("d1");
    more["target"] = table.clone();
    ok(s, "ppt_edit_table", more)
}

/// The lines of the one table of the deck's last slide.
fn lines(s: &HostSession, slide: &Value) -> Drawn {
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap();
    let deck = Deck::read(Package::open(Arc::from(saved.data.as_slice()), &Limits::default()).unwrap()).unwrap();
    let id = slide.as_str().unwrap().split('.').next().unwrap();
    let entry = deck.slides().iter().find(|e| e.id.to_string() == id).unwrap();
    drawn(&looks(&saved.data, &entry.part)[0])
}

#[test]
fn width_0_writes_no_fill_and_a_width_alone_a_colour() {
    let (s, t) = made();
    let below = |border: Value| json!({"action": "format_cells", "rows": [1], "columns": [0], "borders": [border]});
    edit(&s, &t, below(json!({"side": "bottom", "width": 2})));
    let own = |tag: &str, inner: &str| format!(r#"<a:{tag} w="25400">{inner}</a:{tag}>"#);
    let text = r#"<a:solidFill><a:schemeClr val="tx1"/></a:solidFill>"#;
    let xml = part(&s, "slides/slide");
    assert!(
        xml.contains(&own("lnB", text)) && xml.contains(&own("lnT", text)),
        "{xml}"
    );
    edit(&s, &t, below(json!({"side": "bottom", "width": 0, "color": "C00000"})));
    let xml = part(&s, "slides/slide");
    assert!(
        xml.contains(&own("lnB", "<a:noFill/>")) && xml.contains(&own("lnT", "<a:noFill/>")),
        "{xml}"
    );
    assert!(lines(&s, &t).is_empty());
}

#[test]
fn check_names_a_line_on_a_covered_cell_and_its_fix_draws_it() {
    let (s, t) = made();
    edit(
        &s,
        &t,
        json!({"action": "merge", "span": {"row": 2, "col": 0, "to_row": 3, "to_col": 0}}),
    );
    // as another program left it: the line on the covered cell alone
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap();
    let package = Package::open(Arc::from(saved.data.as_slice()), &Limits::default()).unwrap();
    let names = package.part_names();
    let read = |name: &str| String::from_utf8(package.read(name).unwrap().unwrap().to_vec()).unwrap();
    let name = names
        .iter()
        .find(|n| n.contains("slides/slide") && !n.contains("_rels") && read(n).contains("vMerge"));
    let name = name.unwrap().to_string();
    let xml = read(&name);
    let covered = xml.find("vMerge").unwrap();
    let line = r#"<a:lnB w="12700"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:lnB>"#;
    let (head, tail) = xml.split_at(covered);
    let tail = match tail.find("<a:tcPr/>").filter(|at| *at < tail.find("</a:tc>").unwrap()) {
        Some(_) => tail.replacen("<a:tcPr/>", &format!("<a:tcPr>{line}</a:tcPr>"), 1),
        None => tail.replacen("</a:tc>", &format!("<a:tcPr>{line}</a:tcPr></a:tc>"), 1),
    };
    let deck = package.with_bytes(&name, Arc::from(format!("{head}{tail}").into_bytes()));
    let s = session(&deck.save().unwrap());

    let check = || ok(&s, "check", json!({"doc": "d1"}))["data"].clone();
    let told = check()["hidden_lines"].clone();
    let fix = json!({"tool": "ppt_edit_table", "target": t, "action": "format_cells", "rows": [3], "columns": [0],
                     "borders": [{"side": "bottom", "width": 1.0, "color": "#C00000"}]});
    assert_eq!(told, json!([{"shape": t, "cell": "3,0", "side": "bottom", "fix": fix}]));
    assert!(lines(&s, &t).is_empty());
    let mut call = fix;
    call.as_object_mut().unwrap().remove("tool");
    edit(&s, &t, call);
    assert_eq!(lines(&s, &t).len(), 1);
    assert!(check().get("hidden_lines").is_none());
}
