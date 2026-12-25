//! The names in a formula typed as Excel stores them, and what one cell shows of a result of many
//! (excel/observations/function-names-excel.json: each name and text typed in Excel).

use ooxml_sheets::formula::spills::{shows, Shows};
use ooxml_sheets::formula::typed::Tables;
use ooxml_sheets::Cell;
use serde_json::Value;

fn excel() -> Value {
    serde_json::from_str(include_str!(
        "../../../ooxml-oracle/excel/observations/function-names-excel.json"
    ))
    .unwrap()
}

fn stored(text: &str) -> String {
    let at = Cell { row: 9, column: 9 };
    let done = Tables::default().stored(text, ("T", at)).unwrap();
    done.unwrap_or_else(|| text.to_owned())
}

#[test]
fn every_function_of_excels_is_stored_as_excel_stores_it() {
    let excel = excel();
    for (name, held) in excel["stored"].as_object().unwrap() {
        let held = held.as_str().unwrap();
        for typed in [name.clone(), name.to_lowercase(), held.to_owned()] {
            assert_eq!(stored(&format!("{typed}(A1)")), format!("{held}(A1)"));
        }
        assert_eq!(
            stored(&format!("{name}+1&\"{name}(\"")),
            format!("{name}+1&\"{name}(\"")
        );
    }
    for (list, told) in [("same", false), ("unknown", true)] {
        for name in excel[list].as_array().unwrap() {
            let text = format!("{}(A1)", name.as_str().unwrap());
            assert_eq!(stored(&text), text);
            assert_eq!(Tables::default().unmeasured(&text), told, "{text}");
        }
    }
    assert!(!Tables::default().unmeasured("_xlfn.LET(_xlpm.f,_xlfn.LAMBDA(_xlpm.x,_xlpm.x),_xlpm.f(1))+T!NOSUCH(1)"));
}

/// Texts stored otherwise than Excel stores them, that say the same.
/// `@` outside a function goes, as one cell is calculated without it too; inside one it stays.
const OTHERWISE: [(&str, &str); 9] = [
    ("_xlws.SORT(A1:A3)", "_xlfn._xlws.SORT(A1:A3)"), // `#NAME?` as Excel stores it
    ("@A1", "A1"),
    ("A1:A3+@A1:A3", "A1:A3+A1:A3"),
    ("@INDEX(A1:A3,2)", "INDEX(A1:A3,2)"),
    ("@rate", "rate"),
    ("ABS(@A1:A3)", "ABS(_xlfn.SINGLE(A1:A3))"),
    ("SUM(ABS(@A1:A3))", "SUM(ABS(_xlfn.SINGLE(A1:A3)))"),
    ("COUNTA(R!A1#)", "COUNTA(_xlfn.ANCHORARRAY(R!A1))"),
    ("BYROW(A1:A3,CONCAT)", "_xlfn.BYROW(A1:A3,_xleta.CONCAT)"), // the workbook's own name: not given here
];

#[test]
fn every_text_is_stored_as_excel_stores_it() {
    let same = |text: &str| text.replace(' ', "").to_lowercase();
    let mut wrong = Vec::new();
    for case in excel()["texts"].as_array().unwrap() {
        let typed = case["typed"].as_str().unwrap();
        let Some(held) = case["stored"].as_str() else {
            continue; // Excel takes no such text
        };
        let ours = stored(typed);
        let wanted = OTHERWISE.iter().find(|(t, _)| *t == typed).map_or(held, |(_, o)| o);
        if same(&ours) != same(wanted) {
            wrong.push(format!("{typed}: Excel {held}, here {ours}"));
        }
        assert_eq!(stored(&ours), ours, "what a read gives is written back as it is");
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// Texts one cell shows less of, that nothing is said about: what they come to does not stand in
/// the text, or `E9#` is of a cell that spills nothing in a file (`#REF!`).
#[rustfmt::skip]
const UNTOLD: [&str; 26] = [
    "XLOOKUP(\"Rug\",B1:B3,A1:B3)", "XLOOKUP(\"Lamp\",B1:B3,A1:B3)", "XLOOKUP(B1:B3,B1:B3,A1:A3)",
    "SUM(XLOOKUP(B1:B2,B1:B3,A1:A3))", "IFS(A1:A3>1,1,TRUE,0)", "IFS(A1>1,A1:A3,TRUE,0)",
    "SUM(IFS(A1:A3>1,1,TRUE,0))", "LET(x,A1:A3,SUM(x*2))", "LET(x,A1:A3,x)", "LEN(B1:B3)", "INDEX(A1:B3,0,1)",
    "INDEX(A1:B3,2,0)", "OFFSET(A1,0,0,3,1)", "CHOOSE(1,A1:A3)", "SUM(SUMIFS(A1:A3,B1:B3,B1:B2))",
    "SUM(VLOOKUP(A1:A3,A1:B3,1,FALSE))", "ROW(A1:A3)", "COLUMN(A1:C1)", "SUM(--ISNUMBER(MATCH(A1:A3,A1:A2,0)))",
    "SUMIF(A1:A3,\"<\"&A1:A3)",
    "SUM(Z1#)", "SUM($Z$1#)", "SUM(Z1#*2)", "LET(x,Z1#,SUM(x))", "SUM(@Z1#)", "SUM(T!$Z$1#)",
];
/// Texts told to show one value of many, whose example comes to one cell or an error.
#[rustfmt::skip]
const ONE_HERE: [&str; 11] = [
    "_xlws.SORT(A1:A3)", "FILTER(A1:A3,(B1:B3=\"Rug\")*(A1:A3>2))", "VSTACK(A1:A3,A1:A3)", "TOROW(A1:B3)",
    "BYCOL(A1:A3,LAMBDA(c,SUM(c)))", "PIVOTBY(B1:B3,B1:B3,A1:A3,SUM)", "MMULT(A1:A2,A1:B1)", "A:A*2",
    "BYROW(A1:A3,CONCAT)", "BYROW(A1:A3,PERCENTOF)", "BYROW(A1:A3,TEXTJOIN)",
];

/// A formula said to show one value of many, or another value, does so in Excel; one that says
/// nothing shows what the same text typed there does.
#[test]
fn what_one_cell_does_not_show_is_told() {
    let mut wrong = Vec::new();
    for case in excel()["texts"].as_array().unwrap() {
        let typed = case["typed"].as_str().unwrap();
        let Some(held) = case["stored"].as_str().filter(|_| !typed.contains('@')) else {
            continue; // `@` asks for one value
        };
        let many = case["area"].as_str().is_some_and(|a| a.contains(':'));
        let other = case["value"] != case["stored_in_file"];
        let excel = match (many, other) {
            _ if ONE_HERE.contains(&typed) => Some(Shows::One),
            _ if UNTOLD.contains(&typed) => None,
            (true, _) => Some(Shows::One),
            (false, true) => Some(Shows::Another),
            (false, false) => None,
        };
        let ours = shows(held);
        if ours != excel {
            wrong.push(format!("{typed}: Excel {excel:?}, here {ours:?}"));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// Texts Excel was not asked.
#[test]
fn a_name_given_is_no_function_of_its_spelling() {
    let year = "LET(year,YEAR(A1),next,YEAR(A2),next-year)";
    let held = "_xlfn.LET(_xlpm.year,YEAR(A1),_xlpm.next,YEAR(A2),_xlpm.next-_xlpm.year)";
    assert_eq!(stored(year), held);
    assert_eq!(stored("T!x+LET(x,1,T!x+x)"), "T!x+_xlfn.LET(_xlpm.x,1,T!x+_xlpm.x)");
    let deep = "(".repeat(8000);
    for function in ["SUM", ""] {
        assert_eq!(shows(&format!("{function}{deep}A1:A3*2{}", ")".repeat(8000))), None);
    }
}
