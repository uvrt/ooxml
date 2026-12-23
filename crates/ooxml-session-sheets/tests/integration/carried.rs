//! What a version keeps of the one before (its read sheets, their facts, what their cells are
//! found by): never an old answer, whatever changed; and held once, and freed with the
//! workbook. Every name and figure is made up.

use crate::common::{call, parts, read, session, sheet, zipped, Never};
use ooxml_opc::Package;
use ooxml_session::{DocKind, PartChange, PartContent, Session};
use ooxml_session_sheets::Book;
use ooxml_sheets::calculated::{Limits, Reading, Values, Versions};
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::Cell;
use ooxml_store::DocModel;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::sync::Arc;

/// `A`, whose cells rest on every input a sheet has outside its part; and `B`, `C`.
fn base() -> Vec<(String, String)> {
    let shared = r#"<row r="4"><c r="A4"><f t="shared" ref="A4:B4" si="0">B!A1+COLUMN(A1)</f></c><c r="B4"><f t="shared" si="0"/></c></row><row r="9"><c r="F9" t="s"><v>0</v></c><c r="G9" t="s"><v>2</v></c></row></sheetData>"#;
    let a = sheet(&[
        &["$0", "=B!A1*2", "=LEN(A1)", "{2}=B!A1", "=Rate+1", "=YEAR(B!A1)"],
        &["=SUM(B!A1:A2)", "=G9&amp;\"x\"", "=B!B1", "=C!A1"],
    ]);
    let a = a.replace("</sheetData>", shared);
    let sheets = [
        ("A", a),
        ("B", sheet(&[&["5", "$1"], &["6"]])),
        ("C", sheet(&[&["7", "=A!B1"]])),
    ];
    let names = r#"<definedNames><definedName name="Rate">B!$A$1</definedName></definedNames>"#;
    parts(&sheets, names)
}

/// All a reader is told of each sheet: its name, its facts, and every cell's value.
fn told(book: &Book, versions: &Versions) -> String {
    let read = book.read().unwrap();
    let mut out = String::new();
    for (n, sheet) in read.workbook().sheets().iter().enumerate() {
        let facts = read.sources().facts(read.workbook(), sheet, &ReadSettings::default());
        let reading = Reading {
            workbook: read.workbook(),
            regions: read.regions(),
            cache: read.sources(),
            versions,
            point: true,
            cancel: &Never,
            limits: Limits::default(),
        };
        let cells: Vec<_> = (1..=9)
            .flat_map(|row| (1..=7).map(move |column| (n, Cell { row, column })))
            .collect();
        let found = Values::of(read.sources()).read(&reading, &cells);
        writeln!(out, "{} {facts:?} {found:?}", sheet.name).unwrap();
    }
    out
}

/// What changes, in which part, from what and to what: every input of a sheet outside its part.
const CHANGES: &str = r#"
a cell another sheet reads | xl/worksheets/sheet2.xml | <v>5</v> | <v>50</v>
a string | xl/sharedStrings.xml | alpha | al
a string emptied | xl/sharedStrings.xml | <t>alpha</t> | <t></t>
a string gone | xl/sharedStrings.xml | <si><t>alpha</t></si><si><t>beta</t></si> |
a string added | xl/sharedStrings.xml | </sst> | <si><t>new</t></si></sst>
a number format | xl/styles.xml | <xf numFmtId="14"/> | <xf numFmtId="10"/>
a name | xl/workbook.xml | B!$A$1< | B!$A$2<
a sheet renamed | xl/workbook.xml | name="B" | name="Q"
two names changed over | xl/workbook.xml | B" sheetId="2" r:id="rId2"/><sheet name="C" | C" sheetId="2" r:id="rId2"/><sheet name="B"
two sheets moved | xl/workbook.xml | B" sheetId="2" r:id="rId2"/><sheet name="C" sheetId="3" r:id="rId3" | C" sheetId="3" r:id="rId3"/><sheet name="B" sheetId="2" r:id="rId2"
a sheet put first | xl/workbook.xml | <sheets> | <sheets><sheet name="New" sheetId="9" r:id="rId3"/>
a sheet deleted | xl/workbook.xml | <sheet name="B" sheetId="2" r:id="rId2"/> |
a sheet hidden | xl/workbook.xml | name="B" | name="B" state="hidden"
the date system | xl/workbook.xml | <sheets> | <workbookPr date1904="1"/><sheets>
the calculation | xl/workbook.xml | </workbook> | <calcPr calcMode="manual" fullCalcOnLoad="1"/></workbook>"#;

#[test]
fn a_sheet_kept_tells_nothing_of_the_version_before_whatever_changed() {
    let first = Package::open(Arc::from(zipped(base())), &ooxml_opc::Limits::default()).unwrap();
    let mut unseen = Vec::new();
    for change in CHANGES.lines().skip(1) {
        let fields: Vec<&str> = change.split('|').map(str::trim).collect();
        let [what, part, from, to] = fields[..] else {
            panic!("{change}")
        };
        let mut made = base();
        let changed = made.iter_mut().find(|(name, _)| name == part).unwrap();
        assert!(changed.1.contains(from), "{what}");
        changed.1 = changed.1.replacen(from, to, 1);
        let after = Package::open(Arc::from(zipped(made)), &ooxml_opc::Limits::default()).unwrap();
        let fresh = told(&Book::new(after.clone(), None).unwrap(), &Versions::default());

        let (mut kept, versions) = (Book::new(first.clone(), None).unwrap(), Versions::default());
        let before = told(&kept, &versions);
        if before == fresh {
            unseen.push(what);
        }
        let to = |from: &Package| PartChange::Put {
            part: part.to_owned(),
            content: PartContent::Bytes(from.read(part).unwrap().unwrap()),
        };
        for (package, expected) in [(&after, &fresh), (&first, &before), (&after, &fresh)] {
            kept.apply(&to(package)).unwrap();
            assert_eq!(&told(&kept, &versions), expected, "{what}");
        }
        // over a version nobody read
        kept.apply(&to(&first)).unwrap();
        kept.apply(&to(&after)).unwrap();
        assert_eq!(told(&kept, &versions), fresh, "{what}, a version unread");
    }
    // these a reader takes from the workbook, which every version reads itself
    assert_eq!(unseen, ["a number format", "a sheet hidden", "the calculation"]);
}

/// Every sheet's cells and what `describe` says, of the workbook `d` in `s`.
fn all(s: &Session, d: &str) -> Value {
    let described = call(s, "describe", json!({"doc": d}))["data"].clone();
    let sheets = described["sheets"].as_array().unwrap();
    let cells: Vec<Value> = sheets
        .iter()
        .map(|sheet| {
            let target = format!("'{}'!", sheet["name"].as_str().unwrap());
            let more = json!({"formulas": true, "formats": true, "validations": true});
            read(s, d, &target, more)
        })
        .collect();
    json!([described["sheets"], described["regions"], described["names"], cells])
}

#[test]
fn any_edits_read_as_the_workbook_saved_and_opened_afresh() {
    for seed in 1..=4_u64 {
        let s = session();
        let id = s
            .open(Arc::from(zipped(base())), DocKind::Xlsx, "made-up.xlsx")
            .unwrap();
        let d = id.to_string();
        let (mut state, mut done) = (seed.wrapping_mul(0x9E37_79B9_7F4A_7C15), 0);
        let mut log = Vec::new();
        for step in 0..60 {
            let mut below = |n: u64| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 20) % n
            };
            let sheets = call(&s, "describe", json!({"doc": d}))["data"]["sheets"].clone();
            let names = sheets.as_array().unwrap().iter();
            let sheets: Vec<&str> = names.map(|s| s["name"].as_str().unwrap()).collect();
            let any = |n: u64| sheets[usize::try_from(n).unwrap() % sheets.len()];
            let (on, other) = (any(below(9)), any(below(9)));
            let column = &"ABCD"[usize::try_from(below(4)).unwrap()..][..1];
            let at = format!("{on}!{column}{}", 1 + below(6));
            let row = 1 + below(5);
            let write = |cell: Value| ("xlsx_set_cells", json!({"cells": [cell], "replace_formulas": true}));
            let manage = |more: Value| ("xlsx_manage_sheets", more);
            let (tool, mut arguments) = match below(16) {
                0..=2 => write(json!({"address": at, "number": below(100)})),
                3 => write(json!({"address": at, "text": format!("t{}", below(5))})),
                4 => {
                    let over = [
                        "COUNTIF(#A1:C6,\">3\")",
                        "SUMIF(#A1:A6,\">3\",#B1:B6)",
                        "VLOOKUP(A1,#A1:C6,2,FALSE)",
                    ];
                    let formula = over[usize::try_from(below(3)).unwrap()].replace('#', &format!("{other}!"));
                    write(json!({"address": at, "formula": format!("={formula}")}))
                }
                5 => write(json!({"address": at, "formula": format!("={other}!A{row}+1")})),
                6 => write(json!({"address": at, "formula": format!("=SUM({other}!A1:B3)&A{row}")})),
                7 => write(json!({"address": at, "blank": true})),
                8 | 9 => {
                    let action = ["insert", "delete"][usize::try_from(below(2)).unwrap()];
                    (
                        "xlsx_rows_columns",
                        json!({"action": action, "sheet": on, "lines": row.to_string()}),
                    )
                }
                10 => ("xlsx_format", json!({"target": [at], "number_format": "0.00%"})),
                11 => {
                    let rows = format!("{on}!{row}:{row}");
                    ("xlsx_format", json!({"target": [rows], "hidden": below(2) == 0}))
                }
                12 => manage(json!({"action": "rename", "sheet": on, "name": format!("Tab{step}")})),
                13 if sheets.len() > 2 => manage(json!({"action": "delete", "sheet": on, "force": true})),
                13 => manage(json!({"action": "add", "name": format!("New{step}"), "position": 1})),
                14 => ("undo", json!({"redo": below(3) == 0})),
                _ => ("undo", json!({"scope": on})),
            };
            arguments["doc"] = json!(d);
            log.push(format!("{tool} {arguments}"));
            done += usize::from(call(&s, tool, arguments)["ok"] == json!(true));
            if below(3) == 0 {
                continue; // a version nobody reads
            }
            let saved = s.save(&id).unwrap();
            let fresh = s.open(Arc::from(&*saved), DocKind::Xlsx, "made-up.xlsx").unwrap();
            let (kept, again) = (all(&s, &d), all(&s, &fresh.to_string()));
            assert_eq!(kept, again, "seed {seed}: {log:#?}");
            s.close(&fresh).unwrap();
        }
        assert!(done > 35, "{done} of 60 edits made: {log:#?}");
    }
}
