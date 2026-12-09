//! Cell formats derived as xlsx_format derives them (lane ph4-xf), against what xlsx-agent
//! 0.1.43's `Workbook.format` wrote on the same made-up book (`tests/data/cell-formats-0.1.json`,
//! worked out with the frozen reference, 2026-12-09): fonts, fills and borders found or
//! appended, an outline border by edge, borders and fills taken away, number formats built in
//! or added, a named cell style by its English name, alignment and protection, another cell's
//! format, a font's face changed; each `apply*` flag, and the counts.

use super::write::part;
use ooxml_opc::{Limits, Package};
use ooxml_sheets::write::{BorderLine, BorderSides, CellFormats, Edges, FormatSpec, WorkbookWriter};
use ooxml_sheets::{Area, Cell};
use ooxml_zip::{Method, NewEntry, Writer};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const RELS: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;
const T: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const SML: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.";

fn cases() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/cell-formats-0.1.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn book(styles: &str, sheet: &str) -> Vec<u8> {
    let parts = [
        (
            "[Content_Types].xml".to_owned(),
            format!(
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{SML}sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="{SML}worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="{SML}styles+xml"/></Types>"#
            ),
        ),
        (
            "_rels/.rels".to_owned(),
            format!(
                r#"<Relationships {RELS}><Relationship Id="rId1" Type="{T}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml".to_owned(),
            format!(r#"<workbook {NS}><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels".to_owned(),
            format!(
                r#"<Relationships {RELS}><Relationship Id="rId1" Type="{T}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId3" Type="{T}/styles" Target="styles.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/styles.xml".to_owned(),
            format!("<styleSheet {NS}>{styles}</styleSheet>"),
        ),
        (
            "xl/worksheets/sheet1.xml".to_owned(),
            format!("<worksheet {NS}>{sheet}</worksheet>"),
        ),
    ];
    let mut w = Writer::new();
    for (name, data) in parts {
        let entry = NewEntry {
            name,
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 0x21,
            external_attr: 0,
            create_system: 0,
        };
        w.add(&entry, data.as_bytes()).unwrap();
    }
    w.finish(b"").unwrap()
}

/// The host API's options as the writer's spec (the forms the cases use).
fn spec(writer: &mut WorkbookWriter, options: &Value) -> FormatSpec {
    let mut out = FormatSpec::default();
    let text = |v: &Value| v.as_str().unwrap().to_owned();
    let argb = |v: &Value| format!("FF{}", v.as_str().unwrap().trim_start_matches('#'));
    for (key, value) in options.as_object().unwrap() {
        match key.as_str() {
            "font" => {
                for (k, v) in value.as_object().unwrap() {
                    match k.as_str() {
                        "bold" => out.font.bold = v.as_bool(),
                        "italic" => out.font.italic = v.as_bool(),
                        "color" => out.font.color = Some(argb(v)),
                        "size" => out.font.size = v.as_f64(),
                        "name" => out.font.name = Some(text(v)),
                        other => panic!("font {other}"),
                    }
                }
            }
            "fill" => out.fill = Some(if value.is_null() { None } else { Some(argb(value)) }),
            "border" => {
                for (k, v) in value.as_object().unwrap() {
                    let sides = match k.as_str() {
                        "all" => BorderSides::All,
                        "outline" => BorderSides::Outline,
                        "bottom" => BorderSides::Side("bottom"),
                        other => panic!("border {other}"),
                    };
                    let style = if v.is_null() { "none".to_owned() } else { text(v) };
                    out.border.push((sides, BorderLine { style, color: None }));
                }
            }
            "alignment" => {
                for (k, v) in value.as_object().unwrap() {
                    match k.as_str() {
                        "horizontal" => out.horizontal = Some(text(v)),
                        "vertical" => out.vertical = Some(text(v)),
                        "wrap" => out.wrap = v.as_bool(),
                        other => panic!("alignment {other}"),
                    }
                }
            }
            "protection" => out.locked = value["locked"].as_bool(),
            "number_format" => out.number_format = Some(text(value)),
            "style" => out.style = Some(writer.cell_style(value.as_str().unwrap()).unwrap().unwrap()),
            "like" => {
                let cell = Cell::parse(value.as_str().unwrap().trim_start_matches("S!")).unwrap();
                out.like = Some(writer.style("S", cell, true).unwrap());
            }
            other => panic!("option {other}"),
        }
    }
    out
}

/// `target`'s area (`S!A1:B2`).
fn area(target: &str) -> Area {
    Area::parse(target.trim_start_matches("S!")).unwrap()
}

#[test]
fn cell_formats_are_derived_as_0_1_derives_them() {
    let all = cases();
    let given = &all["_book"];
    let input = book(given["styles"].as_str().unwrap(), given["sheet"].as_str().unwrap());
    for (name, case) in all.as_object().unwrap().iter().filter(|(k, _)| !k.starts_with('_')) {
        let mut package = Package::open(Arc::from(input.clone()), &Limits::default()).unwrap();
        for (step, done) in case["steps"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["done"].as_array().unwrap())
        {
            let mut writer = WorkbookWriter::for_edit(package.clone()).unwrap();
            let options = spec(&mut writer, &step[1]);
            let target = area(step[0].as_str().unwrap());
            let mut formats = CellFormats::default();
            let mut memo: HashMap<(u32, Edges), u32> = HashMap::new();
            let mut changed = 0;
            for cell in target.cells() {
                let edges = Edges {
                    top: cell.row == target.first.row,
                    bottom: cell.row == target.last.row,
                    left: cell.column == target.first.column,
                    right: cell.column == target.last.column,
                };
                let edges = if options.outlines() { edges } else { Edges::default() };
                let base = writer.style("S", cell, true).unwrap();
                let made = match memo.get(&(base, edges)) {
                    Some(made) => *made,
                    None => {
                        let made = formats.derive(&mut writer, base, &options, edges).unwrap();
                        memo.insert((base, edges), made);
                        made
                    }
                };
                changed += usize::from(writer.set_style("S", cell, made).unwrap());
            }
            assert_eq!(Some(changed as u64), done["changed"].as_u64(), "{name}: changed");
            assert_eq!(
                formats.added() as u64,
                done["formats_added"].as_u64().unwrap_or(0),
                "{name}: formats added"
            );
            if let Some(next) = writer.finish_package().unwrap() {
                package = next;
            }
        }
        let bytes = package.save().unwrap();
        assert_eq!(
            part(&bytes, "xl/styles.xml"),
            case["styles"].as_str().unwrap(),
            "{name}: styles"
        );
        assert_eq!(
            part(&bytes, "xl/worksheets/sheet1.xml"),
            case["sheet"].as_str().unwrap(),
            "{name}: sheet"
        );
    }
}

#[test]
fn a_cell_style_is_named_as_stored_or_by_its_english_name() {
    let all = cases();
    let given = &all["_book"];
    let input = book(given["styles"].as_str().unwrap(), given["sheet"].as_str().unwrap());
    let mut writer = WorkbookWriter::open(Arc::from(input), &Limits::default()).unwrap();
    assert_eq!(writer.cell_style("kop 2").unwrap(), Ok(1));
    assert_eq!(writer.cell_style(" Heading 2 ").unwrap(), Ok(1));
    assert_eq!(writer.cell_style("NORMAL").unwrap(), Ok(0));
    assert_eq!(
        writer.cell_style("Nope").unwrap(),
        Err("the workbook has no cell style 'Nope'; it has: Kop 2, Normal".to_owned())
    );
}
