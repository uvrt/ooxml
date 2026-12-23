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
        &["$0", "=B!A1*2", "=LEN(A1)", "{2}=B!A1", "=Rate+1"],
        &["=SUM(B!A1:A2)", "=G9&\"x\"", "=B!B1", "=C!A1"],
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

#[test]
fn a_sheet_kept_tells_nothing_of_the_version_before_whatever_changed() {
    let book = "xl/workbook.xml";
    let strings = "xl/sharedStrings.xml";
    let sheet = |n: u32, name: &str| format!(r#"<sheet name="{name}" sheetId="{n}" r:id="rId{n}"/>"#);
    let (two, three) = (sheet(2, "B"), sheet(3, "C"));
    let first = Package::open(Arc::from(zipped(base())), &ooxml_opc::Limits::default()).unwrap();
    for (what, part, from, to) in [
        (
            "a cell another sheet reads",
            "xl/worksheets/sheet2.xml",
            "<v>5</v>",
            "<v>50</v>",
        ),
        ("a string", strings, "alpha", "al"),
        ("a string emptied", strings, "<t>alpha</t>", "<t></t>"),
        (
            "a string gone",
            strings,
            "<si><t>alpha</t></si><si><t>beta</t></si>",
            "",
        ),
        ("a string added", strings, "</sst>", "<si><t>new</t></si></sst>"),
        (
            "a number format",
            "xl/styles.xml",
            r#"<xf numFmtId="14"/>"#,
            r#"<xf numFmtId="10"/>"#,
        ),
        ("a name", book, "B!$A$1<", "B!$A$2<"),
        ("a sheet renamed", book, r#"name="B""#, r#"name="Q""#),
        (
            "two sheets' names changed over",
            book,
            &format!("{two}{three}"),
            &(sheet(2, "C") + &sheet(3, "B")),
        ),
        ("sheets moved", book, &format!("{two}{three}"), &format!("{three}{two}")),
        (
            "a sheet put first",
            book,
            "<sheets>",
            &format!("<sheets>{}", sheet(2, "New").replace("rId2", "rId3")),
        ),
        ("a sheet deleted", book, &two, ""),
        ("a sheet hidden", book, r#"name="B""#, r#"name="B" state="hidden""#),
        (
            "the date system",
            book,
            "<sheets>",
            r#"<workbookPr date1904="1"/><sheets>"#,
        ),
        (
            "the calculation",
            book,
            "</workbook>",
            r#"<calcPr calcMode="manual" fullCalcOnLoad="1"/></workbook>"#,
        ),
    ] {
        let mut made = base();
        let changed = made.iter_mut().find(|(name, _)| name == part).unwrap();
        assert!(changed.1.contains(from), "{what}");
        changed.1 = changed.1.replacen(from, to, 1);
        let after = Package::open(Arc::from(zipped(made)), &ooxml_opc::Limits::default()).unwrap();
        let fresh = told(&Book::new(after.clone(), None).unwrap(), &Versions::default());

        let (mut kept, versions) = (Book::new(first.clone(), None).unwrap(), Versions::default());
        let before = told(&kept, &versions);
        let to = |from: &Package| PartChange::Put {
            part: part.to_owned(),
            content: PartContent::Bytes(from.read(part).unwrap().unwrap()),
        };
        for (step, package, expected) in [
            ("changed", &after, &fresh),
            ("back", &first, &before),
            ("again", &after, &fresh),
        ] {
            kept.apply(&to(package)).unwrap();
            assert_eq!(&told(&kept, &versions), expected, "{what} {step}");
        }
        // over a version nobody read
        kept.apply(&to(&first)).unwrap();
        kept.apply(&to(&after)).unwrap();
        assert_eq!(told(&kept, &versions), fresh, "{what}, a version unread");
    }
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
            let sheets: Vec<&str> = sheets
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["name"].as_str().unwrap())
                .collect();
            let any = |n: u64| sheets[usize::try_from(n).unwrap() % sheets.len()];
            let (on, other) = (any(below(9)), any(below(9)));
            let at = format!(
                "{on}!{}{}",
                ["A", "B", "C", "D"][usize::try_from(below(4)).unwrap()],
                1 + below(6)
            );
            let row = 1 + below(5);
            let write = |cell: Value| ("xlsx_set_cells", json!({"cells": [cell], "replace_formulas": true}));
            let manage = |more: Value| ("xlsx_manage_sheets", more);
            let (tool, mut arguments) = match below(16) {
                0..=2 => write(json!({"address": at, "number": below(100)})),
                3 => write(json!({"address": at, "text": format!("t{}", below(5))})),
                4 | 5 => write(json!({"address": at, "formula": format!("={other}!A{row}+1")})),
                6 => write(json!({"address": at, "formula": format!("=SUM({other}!A1:B3)&A{row}")})),
                7 => write(json!({"address": at, "blank": true})),
                8 => (
                    "xlsx_rows_columns",
                    json!({"action": "insert", "sheet": on, "lines": row.to_string()}),
                ),
                9 => (
                    "xlsx_rows_columns",
                    json!({"action": "delete", "sheet": on, "lines": row.to_string()}),
                ),
                10 => ("xlsx_format", json!({"target": [at], "number_format": "0.00%"})),
                11 => (
                    "xlsx_format",
                    json!({"target": [format!("{on}!{row}:{row}")], "hidden": below(2) == 0}),
                ),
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
