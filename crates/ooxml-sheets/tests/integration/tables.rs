//! Structured references calculated over made-up workbooks, beyond what Excel was measured with
//! (`calculated.rs` holds each measured cell to its value): what is told of a table with hidden
//! cells, which formulas an edit of a table outdates, and what is not known.

use crate::calculated::{hiding, open, parts, rows, withholding, Never, Version, FULL};
use ooxml_sheets::calculated::{Limits, Reason, Values};
use ooxml_sheets::redact::{Redaction, Rule};
use ooxml_sheets::source::SourceCache;
use ooxml_sheets::{Cell, Workbook};
use serde_json::Value as Json;
use std::fmt::Write as _;
use std::sync::Arc;

/// A table: its sheet's place, its range, its name, its columns and more attributes.
type Made<'a> = (usize, &'a str, &'a str, &'a [&'a str], &'a str);

/// A workbook of `sheets` and `tables`.
fn tabled(sheets: &[(&str, &str)], tables: &[Made<'_>], names: &str) -> Workbook {
    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let mut made = parts(sheets, names, FULL);
    let mut rels = vec![String::new(); sheets.len()];
    for (n, (sheet, area, name, columns, more)) in (1..).zip(tables) {
        let mut listed = String::new();
        for (id, column) in (1..).zip(*columns) {
            write!(listed, r#"<tableColumn id="{id}" name="{column}"/>"#).unwrap();
        }
        let table = format!(
            r#"<table xmlns="{MAIN}" id="{n}" name="{name}" displayName="{name}" ref="{area}" {more}><tableColumns>{listed}</tableColumns></table>"#
        );
        made.push((format!("xl/tables/table{n}.xml"), table));
        let rel = format!(r#"<Relationship Id="rId{n}" Type="{OFFICE}/table" Target="../tables/table{n}.xml"/>"#);
        rels[*sheet] += &rel;
    }
    for (n, rels) in (1..).zip(rels) {
        made.push((
            format!("xl/worksheets/_rels/sheet{n}.xml.rels"),
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#
            ),
        ));
    }
    open(made.iter().map(|(name, data)| (name.as_str(), data.as_str())))
}

#[test]
fn a_hidden_column_tells_of_itself_alone() {
    let main = |cost: &str| {
        rows(&[
            "A1=Item",
            "B1=Cost",
            "C1=Qty",
            "E1:=SUM(Sales[Qty])",
            "F1:=SUM(Sales[Cost])",
            "G1:=ROWS(Sales[Cost])",
            "H1:=COUNTA(Sales[])",
            "I1:=COUNTA(Sales[[Item]:[Qty]])",
            "J1:=SUM(Sales[Nope])",
            "K1:=INDIRECT(\"Sales[Nope]\")",
            "L1:=ROWS(INDIRECT(\"Sales[Cost]\"))",
            "M1:=ROWS(INDIRECT(\"Sales\"))",
            "N1:=INDIRECT(\"Nope[Cost]\")",
            "O1:=Sales[[#This Row],[Cost]]", // beside no row: not told where the rows are
            "P1:=ROWS(Spent)",
            "Q1:=INDIRECT(\"Sales[#Nope]\")",
            "R1:=SUM(INDIRECT(\"Sales[Qty]\"))",
            "S1:=COUNTIF(Sales[Item],\"Rug\")",
            "A2=Lamp",
            cost,
            "C2=:3",
            "E2:=Sales[[#This Row],[Qty]]",
            "F2:=Sales[[#This Row],[Cost]]",
            "G2:=[Cost]",
            "A3=Rug",
            "C3=:5",
        ])
    };
    let names = r#"<definedName name="Spent">Sales[Cost]</definedName>"#;
    for cost in ["B2=:40", "D2=:1"] {
        let table: Made<'_> = (0, "A1:C3", "Sales", &["Item", "Cost", "Qty"], "");
        let version = withholding(tabled(&[("S", &main(cost))], &[table], names), "None", true);
        for (cell, expected) in [
            ("E1", "8"),
            ("F1", "withheld \"\" S!F1"),
            ("G1", "withheld \"\" S!G1"),
            ("H1", "withheld \"\" S!H1"),
            ("I1", "withheld \"\" S!I1"),
            ("J1", "withheld \"\" S!J1"),
            ("K1", "withheld \"\" S!K1"),
            ("L1", "withheld \"\" S!L1"),
            ("M1", "withheld \"\" S!M1"),
            ("N1", "#REF!"),
            ("O1", "withheld \"\" S!O1"),
            ("P1", "withheld \"\" S!P1"),
            ("Q1", "#REF!"),
            ("R1", "8"),
            ("S1", "1"),
            ("E2", "3"),
            ("F2", "withheld \"\" S!F2"),
        ] {
            assert_eq!(version.at(cell), expected, "{cell}, {cost}");
        }
    }
}

/// Where the table lies counts, not the sheet a text names, and a name's constant is its sheet's.
#[test]
fn a_table_on_a_withheld_sheet_is_told_by_no_way_to_it() {
    let main = rows(&[
        "A1:=SUM(Secret[Qty])",
        "B1:=ROWS(Secret[])",
        "C1:=INDIRECT(\"S!Secret[Qty]\")",
        "D1:=INDIRECT(\"Secret[Qty]\")",
        "E1:=ROWS(INDIRECT(\"S!Secret\"))",
        "F1:=INDIRECT(\"S!Secret[Nope]\")",
        "G1:=SUM(OFFSET(Secret[Qty],0,5))",
        "H1:=ROWS(All)",
        "I1:=Vault!Rate*2",
        "J1:=Open*2",
        "K1:=Secret[[#This Row],[Qty]]",
        "L1:=ROWS(INDIRECT(\"All\"))",
        "M1:=IFERROR(Secret[Nope],1)",
    ]);
    let names = r#"<definedName name="All">Secret[]</definedName><definedName name="Open">0.21</definedName><definedName name="Rate" localSheetId="1">0.35</definedName>"#;
    for vault in [rows(&["A1=Item", "B1=Qty", "B2=:4"]), "<sheetData/>".to_owned()] {
        let table: Made<'_> = (1, "A1:B3", "Secret", &["Item", "Qty"], "");
        let made = || tabled(&[("S", &main), ("Vault", &vault)], &[table], names);
        let version = withholding(made(), "Vault", false);
        for column in 'A'..='M' {
            let cell = format!("{column}1");
            let expected = match column {
                'J' => "0.42".to_owned(),
                _ => format!("withheld \"\" S!{cell}"),
            };
            assert_eq!(version.at(&cell), expected, "{cell}");
        }
        let open = Version::of(made());
        assert_eq!(
            ["B1", "E1", "I1", "K1"].map(|c| open.at(c)),
            ["2", "2", "0.7", "#VALUE!"]
        );
    }
}

/// Whatever a structured reference is placed over, `formula_withheld` reaches: each column of
/// each measured table hidden in turn, no formula it says is open meets it.
#[test]
fn no_cell_is_placed_that_a_formulas_text_is_not_judged_by() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../ooxml-oracle/excel/observations/calculated-excel.json"
    );
    let measured: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut met = 0;
    for (name, case) in measured["books"].as_object().unwrap() {
        let parts = case["parts"].as_object().unwrap();
        let read = || open(parts.iter().map(|(name, data)| (name.as_str(), data.as_str().unwrap())));
        let tables = read().tables().unwrap();
        for (table, hidden) in tables.iter().flat_map(|t| (0..t.columns.len()).map(move |c| (t, c))) {
            let area = table.area.unwrap();
            let columns: Vec<_> = (area.first.column..).zip(0..table.columns.len()).collect();
            let columns: Vec<_> = columns.iter().map(|(column, at)| (*column, *at == hidden)).collect();
            let version = hiding(
                read(),
                "None",
                &table.sheet,
                (area.first.row.into(), area.last.row.into()),
                &columns,
            );
            for (at, sheet) in version.book.sheets().iter().enumerate() {
                let text = parts[sheet.part.as_deref().unwrap()].as_str().unwrap();
                for cell in text.split("<c r=\"").skip(1) {
                    let Some((_, formula)) = cell.split_once("<f>") else {
                        continue;
                    };
                    let formula = formula.split_once("</f>").unwrap().0;
                    let formula = formula.replace("&gt;", ">").replace("&lt;", "<").replace("&amp;", "&");
                    let place = Cell::parse(cell.split_once('"').unwrap().0).unwrap();
                    let found = &version.read(&[(at, place)])[0];
                    let here = format!("'{}'!{}", sheet.name, cell.split_once('"').unwrap().0);
                    let Err(cause) = &found.value else { continue };
                    let own = sheet.name == table.sheet && place.column == columns[hidden].0;
                    if own || cause.reason != Reason::Withheld || cause.at.replace('\'', "") != here.replace('\'', "") {
                        continue;
                    }
                    met += 1;
                    let (regions, cache) = (&version.regions, &version.cache);
                    let reached = regions.formula_withheld(&version.book, cache, &formula, &sheet.name, place, None);
                    assert!(reached, "{name} {here}: {formula}, {} hidden", table.columns[hidden]);
                }
            }
        }
    }
    assert!(met > 300, "{met}");
}

#[test]
fn a_reference_without_a_tables_name_is_the_table_around_it() {
    let cells = rows(&[
        "A1=Qty",
        "B1=Twice",
        "D1=Qty",
        "E1=Twice",
        "A2=:3",
        "B2:=[[#This Row],[Qty]]*2",
        "D2=:7",
        "E2:=[[#This Row],[Qty]]*2",
        "A3=:4",
        "B3:=SUM([Qty])",
        "D3=:8",
        "E3:=SUM([Qty])",
        "G3:=SUM([Qty])",
    ]);
    let columns: &[&str] = &["Qty", "Twice"];
    let tables = [(0, "A1:B3", "One", columns, ""), (0, "D1:E3", "Two", columns, "")];
    let version = Version::of(tabled(&[("S", &cells)], &tables, ""));
    assert_eq!(["B2", "E2", "B3", "E3"].map(|c| version.at(c)), ["6", "14", "7", "15"]);
    assert_eq!(version.at("G3"), "reference \"[Qty]\" S!G3"); // around no table: not measured
}

/// Excel opened no file with one. What it refers to stays known, as of any not calculated.
#[test]
fn a_shared_formula_with_a_structured_reference_is_not_calculated() {
    let own = "Sales[[#This Row],[Qty]]*2";
    let cells = format!(
        r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Qty</t></is></c></row><row r="2"><c r="A2"><v>3</v></c><c r="C2"><f t="shared" ref="C2:C3" si="0">{own}</f></c></row><row r="3"><c r="A3"><v>4</v></c><c r="C3"><f t="shared" si="0"/></c></row></sheetData>"#
    );
    let version = Version::of(tabled(&[("S", &cells)], &[(0, "A1:A3", "Sales", &["Qty"], "")], ""));
    for cell in ["C2", "C3"] {
        let expected = format!("unmeasured \"shared_structured_reference\" S!{cell}");
        assert_eq!(version.at(cell), expected);
    }
}

/// A column we call by its letter for want of a name of its own is not one of Excel's, and a
/// spelling no file was measured with is not taken for another.
#[test]
fn what_a_table_or_a_text_does_not_say_as_excel_does_is_not_calculated() {
    let cells = rows(&[
        "A1=Qty",
        "B1=Qty",
        "C1=Item",
        "E1:=SUM(Odd[Qty])",
        "F1:=SUM(Odd[Column A])",
        "G1:=COUNTA(Odd[Item])",
        "H1:=COUNTA(Odd[#All])",
        "I1:=SUM(Odd[Nope])",
        "J1:=COUNTA(Odd[ [Item] ])",
        "K1:=COUNTA(Odd[[#All],[#Data]])",
        "L1:=SUM(Two[Qty])",
        "M1:=SUM(None[Qty])",
        "N1:=COUNTA(INDIRECT(\"Odd[a@b]\"))",
        "A2=:3",
        "B2=:4",
        "C2=Rug",
    ]);
    let tables: [Made<'_>; 3] = [
        (0, "A1:C2", "Odd", &["Qty", "Qty", "Item"], ""),
        (0, "A1:C2", "Two", &["Qty", "B", "Item"], "headerRowCount=\"2\""),
        (0, "A1:C1", "None", &["Qty", "B", "Item"], ""),
    ];
    let version = Version::of(tabled(&[("S", &cells)], &tables, ""));
    for (cell, expected) in [
        ("E1", "unsupported \"Odd[Qty]\" S!E1"),
        ("F1", "unsupported \"Odd[Column A]\" S!F1"),
        ("G1", "1"),
        ("H1", "6"),
        ("I1", "unsupported \"Odd[Nope]\" S!I1"),
        ("J1", "unmeasured \"Odd[ [Item] ]\" S!J1"),
        ("K1", "unmeasured \"Odd[[#All],[#Data]]\" S!K1"),
        ("L1", "unsupported \"Two[Qty]\" S!L1"),
        ("M1", "unsupported \"None[Qty]\" S!M1"),
        ("N1", "unmeasured \"INDIRECT\" S!N1"),
    ] {
        assert_eq!(version.at(cell), expected, "{cell}");
    }
}

/// A column's redacted name is not the one a formula says: that it is not found is not told. A
/// table keeps its own.
#[test]
fn a_redacted_columns_name_is_not_said_to_be_none() {
    let cells = rows(&[
        "A1=Heron",
        "B1=Qty",
        "D1:=SUM(Sales[Heron])",
        "E1:=INDIRECT(\"Sales[Her\"&amp;\"on]\")",
        "F1:=INDIRECT(\"Sales[Nope]\")",
        "G1:=SUM(Sales[Qty])",
        "H1:=SUM(Heron[Qty])",
        "I1:=INDIRECT(\"Her\"&amp;\"on[Qty]\")",
        "J1:=SUM(None[Qty])",
        "A2=:3",
        "B2=:4",
        "A5=Qty",
        "A6=:9",
    ]);
    let redaction = Redaction::new(vec![Rule::new(&["Heron".to_owned()], "[x]", false).unwrap()]);
    let tables: [Made<'_>; 2] = [
        (0, "A1:B2", "Sales", &["Heron", "Qty"], ""),
        (0, "A5:A6", "Heron", &["Qty"], ""),
    ];
    let book = tabled(&[("S", &cells)], &tables, "");
    let version = Version::of(book.with_redaction(Some(Arc::new(redaction))));
    for (cell, expected) in [
        ("D1", "withheld \"\" S!D1"),
        ("E1", "withheld \"\" S!E1"),
        ("F1", "withheld \"\" S!F1"),
        ("G1", "4"),
        ("H1", "9"),
        ("I1", "withheld \"\" S!I1"),
        ("J1", "#REF!"),
    ] {
        assert_eq!(version.at(cell), expected, "{cell}");
    }
}

/// Which formulas an edit of a table may have outdated: those whose cells are others now, or hold
/// something else; not what names another column, or the same cells.
#[test]
fn an_edit_of_a_table_outdates_what_names_other_cells_than_before() {
    let sheet = |qty: &str, note: &str, more: &[&str]| {
        let mut cells = vec![
            "A1=Item",
            "B1=Qty",
            note,
            "E1:=NOPE(Sales[Qty])",
            "F1:=NOPE(Sales[#Headers])",
            "G1:=NOPE(Sales[Note])",
            "H1:=NOPE(Sales[[#Headers],[Qty]])",
            "I1:=NOPE(Sales[[#This Row],[Qty]])",
            "J1:=NOPE(Sales[Gone])",
            "A2=a",
            qty,
            "E2:=NOPE(Sales[[#This Row],[Qty]])",
            "A3=b",
            "B3=:2",
            "C3:=NOPE([[#This Row],[Qty]])",
            "I3:=NOPE(Sales[@Qty])",
        ];
        cells.extend(more);
        rows(&cells)
    };
    let made = |cells: &str, area: &str, note: &str| {
        tabled(&[("S", cells)], &[(0, area, "Sales", &["Item", "Qty", note], "")], "")
    };
    let plain = sheet("B2=:1", "C1=Note", &[]);
    let opened = Arc::new(made(&plain, "A1:C3", "Note"));
    let asked = ["E1", "F1", "G1", "H1", "I1", "J1", "E2", "C3"];
    let outdated = |edited: Workbook| {
        let version = Version::of(edited);
        version.versions.opened_as(&opened, &SourceCache::default());
        let cells = asked.map(|cell| (0, Cell::parse(cell).unwrap()));
        let reading = version.reading(&Never, Limits::default());
        let found = Values::of(&version.cache).outdated(&reading, &cells).unwrap();
        let found = asked.iter().zip(found).filter(|(_, outdated)| *outdated);
        found.map(|(cell, _)| *cell).collect::<Vec<_>>()
    };
    // (what names no column is always in doubt)
    let value = made(&sheet("B2=:9", "C1=Note", &[]), "A1:C3", "Note");
    assert_eq!(outdated(value), ["E1", "J1", "E2"]);
    let row = made(&sheet("B2=:1", "C1=Note", &["A4=c", "B4=:3"]), "A1:C4", "Note");
    assert_eq!(outdated(row), ["E1", "G1", "J1"]);
    let renamed = made(&sheet("B2=:1", "C1=Remark", &[]), "A1:C3", "Remark");
    assert_eq!(outdated(renamed), ["F1", "G1", "J1"]);
    // smaller by the row a formula of its own stands in
    let fewer = made(&plain.replace("<v>1</v>", "<v>1</v>  "), "A1:C2", "Note");
    assert_eq!(outdated(fewer), ["E1", "G1", "J1", "C3"]);
}
