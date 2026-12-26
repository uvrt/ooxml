//! `SUBTOTAL` over sheets with hidden, filtered and outlined rows: every case Excel was measured
//! with (crates/ooxml-oracle/excel/observations/subtotal-excel.json: Excel for Mac, en_US,
//! probes/subtotal_probe.py), in the workbook it was measured in; and what a total tells of rows
//! hidden from the model. Every name and figure is made up.

use crate::calculated::{book, open, rows, shown, withholding, Version, FULL};
use ooxml_sheets::calculated::Value;
use ooxml_sheets::Cell;
use serde_json::Value as Json;
use std::fmt::Write as _;

/// The formula as XML text.
fn escaped(formula: &str) -> String {
    formula.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[test]
fn every_measured_subtotal_is_excels_or_listed_as_not_calculated() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../ooxml-oracle/excel/observations/subtotal-excel.json"
    );
    let measured: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases = measured["cases"].as_array().unwrap();
    let mut results =
        String::from(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#);
    for (row, case) in (1..).zip(cases) {
        let formula = escaped(case[0].as_str().unwrap());
        write!(results, r#"<row r="{row}"><c r="A{row}"><f>{formula}</f></c></row>"#).unwrap();
    }
    results += "</sheetData></worksheet>";
    let parts = measured["parts"].as_object().unwrap();
    let parts = parts.iter().map(|(name, data)| (name.as_str(), data.as_str().unwrap()));
    let version = Version::of(open(parts.chain([("xl/worksheets/sheet1.xml", results.as_str())])));
    let (mut found, mut equal, mut wrong) = (String::new(), 0, String::new());
    let asked = (1..)
        .zip(cases)
        .map(|(row, _)| (0, Cell { row, column: 1 }))
        .collect::<Vec<_>>();
    for (value, case) in version.read(&asked).iter().zip(cases) {
        let [formula, kind, expected] = [0, 1, 2].map(|i| case[i].as_str().unwrap());
        let right = match (&value.value, kind) {
            (Err(cause), _) => {
                writeln!(found, "{formula}: {} {}", cause.reason.as_str(), cause.name).unwrap();
                continue;
            }
            (Ok(Value::Number(n)), "n") => n.to_bits() == expected.parse::<f64>().unwrap().to_bits(),
            (Ok(Value::Text(t)), "str") => **t == *expected,
            (Ok(Value::Bool(b)), "b") => expected == if *b { "1" } else { "0" },
            (Ok(Value::Error(e)), "e") => e.code() == expected,
            _ => false,
        };
        equal += usize::from(right);
        if !right {
            writeln!(wrong, "{formula} is {}, Excel {kind} {expected}", shown(value)).unwrap();
        }
    }
    assert!(wrong.is_empty(), "{equal} equal, wrong:\n{wrong}");
    let found = format!("{equal} equal\n{found}");
    assert!(
        found == include_str!("../data/subtotals-not.txt"),
        "tests/data/subtotals-not.txt is out of date; found:\n{found}"
    );
}

/// A row or a sheet hidden from the model: a total that meets one is withheld, whatever stands
/// there and whatever Excel hides, and names the total's own cell.
#[test]
fn a_total_tells_nothing_of_what_is_hidden_from_the_model() {
    let made = |vault: &str| {
        let sheet = rows(&[
            "A1:=SUBTOTAL(9,Vault!A:A)",
            "B1:=SUBTOTAL(103,Vault!A1:A9)",
            "C1:=SUBTOTAL(9,Vault!C5)",
            "D1:=SUBTOTAL(12,Vault!A1)",
            "E1:=SUBTOTAL(9,F1,Vault!A1:A2)",
            "F1=:2",
            "G1:=SUBTOTAL(9,F1:F2)",
        ]);
        withholding(book(&[("S", &sheet), ("Vault", vault)], "", FULL), "Vault", false)
    };
    let filled = rows(&["A1=:77", "A2:=SUBTOTAL(9,A1)", "A3:=NOPE(1)", "A4:=1/0"]);
    let hidden = filled.replace("<row ", r#"<row hidden="1" "#);
    let filtered = format!(r#"<sheetPr filterMode="1"/>{hidden}"#);
    for vault in ["<sheetData/>", &filled, &hidden, &filtered] {
        let version = made(vault);
        for cell in ["A1", "B1", "C1", "D1", "E1"] {
            assert_eq!(version.at(cell), format!("withheld \"\" S!{cell}"), "{vault}");
        }
        assert_eq!(version.at("G1"), "2");
    }
}
