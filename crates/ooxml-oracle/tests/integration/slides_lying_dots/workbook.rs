//! The workbook behind a lying dot chart: linked, its formulas giving what the chart holds, as Excel
//! saves it, and with a person's own cells beside the table.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{held, newest, Deck, DECK};
use ooxml_opc::{Limits, Package};
use ooxml_sheets::{Cell, Workbook};
use serde_json::json;
use std::sync::Arc;

#[test]
fn a_persons_cells_in_the_way_are_said_not_overwritten() {
    let deck = Deck::of(DECK);
    let id = deck.chart(json!({"connector": "range"}));
    let package = deck.saved();
    let name = newest(&package);
    let rels = package.relationships(&name).unwrap();
    let book = rels.iter().find_map(|r| r.target_part.clone()).unwrap();
    // a note under the helper columns, and one under the table: the next category needs both
    for cell in [Cell { row: 5, column: 6 }, Cell { row: 5, column: 2 }] {
        let bytes = package.read(&book).unwrap().unwrap();
        let mut writer = ooxml_sheets::WorkbookWriter::open(bytes, &Limits::default()).unwrap();
        let note = ooxml_sheets::Write::Text("my note".to_owned());
        writer.set_value("Sheet1", cell, &note, None).unwrap();
        let noted = package.with_bytes(&book, Arc::from(writer.finish().unwrap().unwrap()));
        let noted = Deck::of(&noted.save().unwrap());
        let reply = noted.edit(&id, "add_category", json!({"text": "East", "values": [1, 2]}));
        let said = reply["error"]["message"].as_str().unwrap_or_default();
        assert!(said.contains("is in the way of the chart's data growing"), "{reply:#}");
        noted.edited(&id, "set_value", json!({"series": 0, "category": 0, "value": 3}));
    }
}

struct Never;
impl ooxml_base::Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// The formulas of the chart's sheet worked out anew by our own calculator, each cell's saved
/// value taken away first (and `B2` given `first`, where told): `(cell, formula, value)`.
fn worked_out(book: &Package, first: Option<&str>) -> Vec<(String, String, f64)> {
    use ooxml_sheets::calculated::{Host, Limits as Far, Reading, Value as Worked, Values, Versions};
    const SHEET: &str = "xl/worksheets/sheet1.xml";
    let mut xml = String::from_utf8(book.read(SHEET).unwrap().unwrap().to_vec()).unwrap();
    let mut formulas = Vec::new();
    while let Some(at) = xml.find("</f><v>") {
        let from = xml[..at].rfind("<c r=\"").unwrap() + 6;
        let cell = xml[from..].split('"').next().unwrap().to_owned();
        let formula = xml[xml[..at].rfind("<f>").unwrap() + 3..at].to_owned();
        let to = at + xml[at..].find("</v>").unwrap() + 4;
        xml.replace_range(at + 4..to, "");
        formulas.push((cell, formula));
    }
    if let Some(first) = first {
        let from = xml.find("<c r=\"B2\"").unwrap();
        let (from, to) = (
            from + xml[from..].find("<v>").unwrap() + 3,
            from + xml[from..].find("</v>").unwrap(),
        );
        xml.replace_range(from..to, first);
    }
    let book = book.with_bytes(SHEET, Arc::from(xml.into_bytes())).save().unwrap();
    let workbook = Workbook::open(Arc::from(book), &Limits::default()).unwrap();
    let regions = ooxml_sheets::source::Regions::of(&workbook).unwrap();
    let (cache, versions) = (ooxml_sheets::source::SourceCache::default(), Versions::default());
    let reading = Reading {
        workbook: &workbook,
        regions: &regions,
        cache: &cache,
        versions: &versions,
        host: Host::EN_US,
        cancel: &Never,
        limits: Far::default(),
        now: None,
        seen: None,
    };
    let cells: Vec<(usize, Cell)> = formulas.iter().map(|(c, _)| (0, Cell::parse(c).unwrap())).collect();
    let values = Values::of(&cache).read(&reading, &cells).unwrap();
    let number = |value: &ooxml_sheets::calculated::Calculated| match &value.value {
        Ok(Worked::Number(n)) => *n,
        other => panic!("{:?}", other.is_ok()),
    };
    formulas
        .into_iter()
        .zip(&values)
        .map(|((cell, formula), value)| (cell, formula, number(value)))
        .collect()
}

/// The chart's workbook is its own, and every unseen part's formula gives the number the cell
/// and the chart hold, also with a category, a series and a value blank; a value changed there
/// moves its line.
#[test]
fn the_workbook_is_linked_and_its_formulas_give_what_the_chart_holds() {
    for data in [
        json!([{"name": "2025", "values": [12.5, 9, 4]}, {"name": "2026", "values": [8, 11, 6.5]}]),
        json!([{"name": "2025", "values": [92, null, 95.5]}, {"name": "2026", "values": [97, null, null]}]),
        json!([{"name": "2025", "values": [1, -2, 0.1]}, {"name": "2026", "values": [null, null, null]}]),
    ] {
        let deck = Deck::of(DECK);
        deck.chart(json!({"connector": "range", "data": data}));
        let package = deck.saved();
        let name = newest(&package);
        let (xml, cells) = deck.parts();
        // the chart names a relationship to a workbook inside the deck
        let id = xml
            .split("<c:externalData r:id=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        let rels = package.relationships(&name).unwrap();
        let rel = rels.get(id).unwrap();
        assert!(!rel.external && rel.rel_type.ends_with("/package"), "{rel:?}");
        let book = package.read(rel.target_part.as_deref().unwrap()).unwrap().unwrap();
        let book = Package::open(book, &Limits::default()).unwrap();
        let worked = worked_out(&book, None);
        assert_eq!(worked.len(), 9, "{worked:?}");
        for (cell, formula, value) in &worked {
            let at = Cell::parse(cell).unwrap();
            let saved = held(&cells, at.row, at.column).unwrap();
            assert!(
                (saved - value).abs() < 1e-12,
                "{cell} ={formula}: {value}, saved {saved}"
            );
            // the chart's copy of the cell, in the run of cells it names
            let column = &cell[..1];
            let run = format!("<c:f>Sheet1!${column}$2:${column}$4</c:f>");
            let copy = xml.split(&run).nth(1).unwrap_or_else(|| panic!("{run} is in no chart"));
            let point = format!("<c:pt idx=\"{}\"><c:v>", at.row - 2);
            let shown: f64 = copy
                .split(&point)
                .nth(1)
                .unwrap()
                .split('<')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            assert!(
                (shown - saved).abs() < 1e-12,
                "{cell}: the chart has {shown}, the cell {saved}"
            );
        }
    }
    let deck = Deck::of(DECK);
    deck.chart(json!({"connector": "range"}));
    let package = deck.saved();
    // for a look in PowerPoint and Excel (powerpoint/probes/chart_lying_dots_linked.py)
    if let Ok(path) = std::env::var("LYING_DOTS_OUT") {
        let shown = Deck::of(DECK);
        let below =
            json!({"chart_type": "column", "orientation": null, "box": {"x": 500, "y": 40, "w": 400, "h": 240}});
        shown.chart(below);
        let id = shown.chart(json!({"connector": "range"}));
        shown.edited(&id, "set_axis_title", json!({"axis": "value", "text": "Points"}));
        shown.edited(&id, "set_axis_title", json!({"axis": "category", "text": "Region"}));
        std::fs::write(path, shown.saved().save().unwrap()).unwrap();
    }
    let rels = package.relationships(&newest(&package)).unwrap();
    let book = package
        .read(&rels.iter().find_map(|r| r.target_part.clone()).unwrap())
        .unwrap()
        .unwrap();
    let moved = worked_out(&Package::open(book, &Limits::default()).unwrap(), Some("2"));
    let of = |cell: &str| moved.iter().find(|(c, _, _)| c == cell).unwrap().2;
    // North's 12.5 becomes 2 beside 8: its line runs from 2, 6 long; no place moves
    assert_eq!((of("F2"), of("G2"), of("E2")), (2.0, 6.0, 1.0 / 6.0), "{moved:?}");
}

/// The chart's workbook as Excel saved it (powerpoint/probes/chart_lying_dots_linked.py; its author and
/// path taken out), and the same with each column's formula filled down, which Excel holds once in
/// the first cell: the next edit still puts its own there, the places, the lines' starts and lengths.
#[test]
fn a_workbook_excel_saved_takes_the_next_edit() {
    const SAVED: &[u8] = include_bytes!("../../data/lying-dots-excel-saved.xlsx");
    let part = "xl/worksheets/sheet1.xml";
    let excel = Package::open(Arc::from(SAVED), &Limits::default()).unwrap();
    let mut xml = String::from_utf8(excel.read(part).unwrap().unwrap().to_vec()).unwrap();
    for (n, column) in ["E", "F", "G"].into_iter().enumerate() {
        for row in 2..5 {
            let from = xml.find(&format!("<c r=\"{column}{row}\">")).unwrap();
            let from = from + xml[from..].find("<f>").unwrap();
            let to = from + xml[from..].find("</f>").unwrap();
            if row == 2 {
                xml.replace_range(
                    from..from + 3,
                    &format!("<f t=\"shared\" ref=\"{column}2:{column}4\" si=\"{n}\">"),
                );
            } else {
                xml.replace_range(from..to + 4, &format!("<f t=\"shared\" si=\"{n}\"/>"));
            }
        }
    }
    let filled = excel.with_bytes(part, Arc::from(xml.into_bytes())).save().unwrap();
    let deck = Deck::of(DECK);
    let id = deck.chart(json!({"connector": "range"}));
    let package = deck.saved();
    let rels = package.relationships(&newest(&package)).unwrap();
    let book = rels.iter().find_map(|r| r.target_part.clone()).unwrap();
    for given in [SAVED.to_vec(), filled] {
        let again = Deck::of(&package.with_bytes(&book, Arc::from(given)).save().unwrap());
        again.edited(&id, "add_category", json!({"text": "East", "values": [1, 2]}));
        let (_, cells) = again.parts();
        let column = |c: u32| (2..6).map(|r| held(&cells, r, c)).collect::<Vec<_>>();
        assert_eq!(column(5), [0.125, 0.375, 0.625, 0.875].map(Some));
        assert_eq!(column(6), [8.0, 9.0, 4.0, 1.0].map(Some));
        assert_eq!(column(7), [4.5, 2.0, 2.5, 1.0].map(Some));
        let package = again.saved();
        let rels = package.relationships(&newest(&package)).unwrap();
        let book = rels.iter().find_map(|r| r.target_part.clone()).unwrap();
        let book = Package::open(package.read(&book).unwrap().unwrap(), &Limits::default()).unwrap();
        for (cell, formula, value) in worked_out(&book, None) {
            let at = Cell::parse(&cell).unwrap();
            assert_eq!(held(&cells, at.row, at.column), Some(value), "{cell} ={formula}");
        }
    }
}
