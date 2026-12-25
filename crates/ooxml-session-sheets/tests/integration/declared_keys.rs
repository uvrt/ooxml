//! A declared table whose key column holds formulas: its keys are checked, as the workbook
//! opens, by the values every reader is given; one not known then is said, never refused; and
//! nothing is told of a cell hidden from the model. Every name and figure is made up.

use crate::common::{opened, parts, read, session, session_stopped_by, sheet, values, zipped, KEPT};
use crate::one_value::{declared, AtLook, STALE};
use ooxml_base::Cancel;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_session::{DocId, DocKind, Session, SessionError};
use ooxml_session_sheets::SheetsFormat;
use ooxml_tools_sheets::config::{declarations, SessionConfig};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;

fn fields() -> Value {
    json!([{"column": "A", "id": "code"}, {"column": "B", "id": "no"}])
}

/// A sheet of two columns: `keys`, and 1, 2, ...
fn keyed(keys: &[&str]) -> String {
    let numbers: Vec<String> = (1..=keys.len()).map(|n| n.to_string()).collect();
    let mut rows: Vec<Vec<&str>> = vec![vec!["Code", "No"]];
    rows.extend(keys.iter().zip(&numbers).map(|(key, n)| vec![*key, n.as_str()]));
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    sheet(&rows)
}

fn open(s: &Session, sheets: &[(&str, String)], calc: &str) -> Result<DocId, SessionError> {
    s.open(Arc::from(zipped(parts(sheets, calc))), DocKind::Xlsx, "made-up.xlsx")
}

/// The refusal of a workbook of `keys`: its code, its words from the key column on, its cells.
fn refusal(keys: &[&str], calc: &str) -> (String, String, Value) {
    let s = declared(&fields());
    let Err(SessionError::Refused(error)) = open(&s, &[("S", keyed(keys))], calc) else {
        panic!("{keys:?} opened");
    };
    assert!(s.documents().is_empty());
    let error = error.to_json();
    let said = error["message"].as_str().unwrap().split_once("'code' ").unwrap().1;
    (
        error["details"]["code"].as_str().unwrap().to_owned(),
        said.to_owned(),
        error["valid_options"].clone(),
    )
}

/// What opening a workbook of `keys` warns of.
fn warned(keys: &[&str], calc: &str) -> Vec<String> {
    let s = declared(&fields());
    let d = opened(&s, &[("S", keyed(keys))], calc);
    s.format_doc(&DocId::parse(&d).unwrap()).unwrap().opening_warnings()
}

#[test]
fn keys_without_saved_values_or_with_outdated_ones_are_checked_by_the_calculated_ones() {
    for keys in [
        ["=\"k-\"&amp;B2", "=\"k-\"&amp;B3", "k-3"],
        ["=\"k-\"&amp;B2|old", "=\"k-\"&amp;B3|old", "k-3"],
    ] {
        let s = declared(&fields());
        let d = opened(&s, &[("S", keyed(&keys))], STALE);
        let doc = s.format_doc(&DocId::parse(&d).unwrap()).unwrap();
        assert!(doc.opening_warnings().is_empty(), "{:?}", doc.opening_warnings());
        assert_eq!(values(&read(&s, &d, "t:lines/k-2", json!({}))), json!([["k-2", 2]]));
    }
    // a workbook Excel saved last keeps its saved keys, one it marked too
    assert!(warned(&["=1|a", "=!OFFSET(B3,0,0)|b", "c"], KEPT).is_empty());
}

/// These opened before: the file's saved keys are each its own.
#[test]
fn calculated_keys_known_to_be_double_or_none_are_refused_and_the_saved_ones_said_to_differ() {
    assert_eq!(
        refusal(&["=\"k\"&amp;1|a", "=\"k\"&amp;1|b", "c"], STALE),
        (
            "duplicate_key".into(),
            "is on more than one row: S!A2 and S!A3 hold the same; these are calculated values, and the file \
             has another one saved in 2 of them"
                .into(),
            json!(["S!A2", "S!A3"])
        )
    );
    assert_eq!(
        refusal(&["=IF(B2=1,\"\",B2)|a", "=B3/4", "=1/0|c", "d"], STALE),
        (
            "no_key".into(),
            "(blank, or not text or a whole number), the first at S!A2; these are calculated values, and the file \
             has another one saved in 2 of them"
                .into(),
            json!(["S!A2", "S!A3", "S!A4"])
        )
    );
    // beside a key typed in, and with the same value saved
    let (_, said, _) = refusal(&["k1", "=\"k\"&amp;1|k1"], STALE);
    assert!(
        said.ends_with("hold the same; 1 of these 2 cells have a calculated value"),
        "{said}"
    );
    // saved keys as before
    let (_, said, _) = refusal(&["=\"k\"&amp;1|a", "=\"k\"&amp;2|a"], KEPT);
    assert!(said.ends_with("hold the same"), "{said}");
}

#[test]
fn a_key_that_is_not_known_is_no_blank_and_no_double_and_is_said() {
    assert_eq!(
        warned(&["=NOPE(1)|a", "=NOPE(1)|a", "=NOPE(1)", "=\"k\"&amp;4", "a"], STALE),
        [
            "t:lines: 3 of 5 keys in column 'code' were not checked for blanks and doubles: \
          not calculated: unknown_function NOPE at S!A2 (3 cells)"
        ]
    );
    // on the clock, where every formula is calculated and where Excel marked it; no zone is asked for
    for (key, calc) in [("=TODAY()*0+1|7", STALE), ("=!TODAY()*0+1|7", KEPT)] {
        assert_eq!(
            warned(&[key, key, key, key, "7"], calc),
            [
                "t:lines: 4 of 5 keys in column 'code' were not checked for blanks and doubles: \
              resting on TODAY or NOW, so another day may give others: S!A2, S!A3, S!A4 and 1 more"
            ]
        );
    }
    // on a value another program saved, which Excel would calculate again
    assert_eq!(
        warned(&["=1+1|5", "=A2+0", "=A2+0", "=NOPE(1)"], ""),
        [
            "t:lines: 3 of 4 keys in column 'code' were not checked for blanks and doubles: \
          not calculated: unknown_function NOPE at S!A5; \
          calculated from saved values that may be out of date: S!A3, S!A4"
        ]
    );
    // the others are checked all the same
    let (code, _, cells) = refusal(&["=NOPE(1)|x", "=\"x\"", "=\"x\""], STALE);
    assert_eq!((code.as_str(), cells), ("duplicate_key", json!(["S!A3", "S!A4"])));
}

/// `s` with `tables` declared.
fn declaring(s: Session, tables: &Value) -> Session {
    let config = SessionConfig {
        tables: Some(declarations(tables).unwrap()),
        policies: Vec::new(),
    };
    s.format_settings().set(DocKind::Xlsx, Arc::new(config));
    s
}

#[test]
fn keys_over_several_sheets_are_checked_together() {
    let lines = json!({"name": "lines", "sheets": "Area *", "header_row": 1, "key": "Code"});
    let s = declaring(session(), &lines);
    let sheets = [
        ("Area 1", keyed(&["=\"k\"&amp;1", "=\"k\"&amp;2"])),
        ("Area 2", keyed(&["=\"k\"&amp;2"])),
    ];
    let Err(SessionError::Refused(error)) = open(&s, &sheets, STALE) else {
        panic!("a double key opened");
    };
    assert_eq!(error.to_json()["valid_options"], json!(["'Area 1'!A3", "'Area 2'!A2"]));
}

/// Whatever a hidden cell holds, and whichever table that hides it is declared first, a key that
/// reads it is not known, and the same is said.
#[test]
fn opening_tells_nothing_of_a_hidden_cell_a_key_reads() {
    let lines = json!({"name": "lines", "sheets": "S", "header_row": 1, "key": "Code"});
    let costs = json!({"name": "costs", "sheets": "Costs", "header_row": 1, "key": "No",
        "fields": [{"header": "Code", "hidden": true}]});
    for (mark, calc) in [("", STALE), ("!", KEPT)] {
        let mut told = Vec::new();
        for tables in [json!([lines, costs]), json!([costs, lines])] {
            for hidden in ["a", "", "7", "=1/0", "=NOPE(1)", "=TODAY()", "=!TODAY()|2"] {
                for own in ["k3", "=\"k\"&amp;2"] {
                    let s = declaring(session(), &json!({"tables": tables}));
                    let first = [format!("={mark}Costs!A2|k"), format!("={mark}IFERROR(Costs!A2,1)|k")];
                    let keys = keyed(&[&first[0], &first[1], "=\"k\"&amp;2", own]);
                    let said = match open(&s, &[("S", keys), ("Costs", keyed(&[hidden, "b"]))], calc) {
                        Ok(d) => format!("{:?}", s.format_doc(&d).unwrap().opening_warnings()),
                        Err(error) => {
                            error.to_tool_error().to_json()["message"].to_string()
                                + &error.to_tool_error().to_json()["details"].to_string()
                        }
                    };
                    told.push(said.replace("tables[1]", "tables[0]")); // its own place, as declared
                }
            }
        }
        assert!(
            told[0].contains("2 of 4 keys") && told[0].contains("withheld at S!A2 (2 cells)"),
            "{}",
            told[0]
        );
        assert!(
            told[1].contains("duplicate_key") && !told[1].contains("Costs"),
            "{}",
            told[1]
        );
        for (n, other) in told.iter().enumerate() {
            assert_eq!(other, &told[n % 2], "{calc}");
        }
    }
}

#[test]
fn an_opening_stopped_while_keys_are_calculated_leaves_nothing_open() {
    let at = Arc::new(AtLook::default());
    let stop = Arc::clone(&at) as Arc<dyn Cancel>;
    let lines = json!({"name": "lines", "sheets": "S", "header_row": 1, "key": "Code"});
    let s = declaring(
        session_stopped_by(SheetsFormat::new(repo_office_tables()), stop),
        &lines,
    );
    let keys: Vec<String> = (2..=9).map(|r| format!("=\"k\"&amp;SUM(B$2:B{r})")).collect();
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    let mut stopped = 0;
    for look in 1.. {
        at.0.store(look, Ordering::SeqCst);
        let found = open(&s, &[("S", keyed(&keys))], STALE);
        at.0.store(0, Ordering::SeqCst);
        match found {
            // the first id, as if nothing had been opened before
            Ok(id) => {
                assert_eq!(id.to_string(), "d1");
                break;
            }
            Err(error) => assert_eq!(error.to_tool_error().to_json()["code"], json!("timeout"), "{error:?}"),
        }
        assert!(s.documents().is_empty());
        stopped += 1;
    }
    assert!(stopped > 1, "stopped {stopped} times");
}
