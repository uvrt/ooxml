//! What a version keeps of the one before (its read sheets, their facts, what their cells are
//! found by): never an old answer, whatever changed; and held once, and freed with the
//! workbook. Every name and figure is made up.

use crate::common::{call, parts, read, session, sheet, zipped, Never};
use ooxml_opc::{Package, PartVersion};
use ooxml_session::{DocId, DocKind, PartChange, PartContent, Session};
use ooxml_session_sheets::Book;
use ooxml_sheets::book::HeldCells;
use ooxml_sheets::calculated::{Host, Limits, Reading, Values, Versions};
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
            now: None,
            seen: None,
            workbook: read.workbook(),
            regions: read.regions(),
            cache: read.sources(),
            versions,
            host: Host::EN_US,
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

/// An edit by the numbers `below` gives of a workbook with `sheets`, the `step`th: a tool and its
/// arguments, `doc` aside.
pub fn any_edit(below: &mut impl FnMut(u64) -> u64, sheets: &[&str], step: u32) -> (&'static str, Value) {
    let any = |n: u64| sheets[usize::try_from(n).unwrap() % sheets.len()];
    let (on, other) = (any(below(9)), any(below(9)));
    let column = &"ABCD"[usize::try_from(below(4)).unwrap()..][..1];
    let at = format!("{on}!{column}{}", 1 + below(6));
    let row = 1 + below(5);
    let write = |cell: Value| ("xlsx_set_cells", json!({"cells": [cell], "replace_formulas": true}));
    let manage = |more: Value| ("xlsx_manage_sheets", more);
    match below(16) {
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
    }
}

#[test]
fn any_edits_read_as_the_version_opened_afresh() {
    for seed in 1..=4_u64 {
        let s = session();
        let id = s
            .open(Arc::from(zipped(base())), DocKind::Xlsx, "made-up.xlsx")
            .unwrap();
        let d = id.to_string();
        let (mut state, mut done) = (seed.wrapping_mul(0x9E37_79B9_7F4A_7C15), 0);
        let (mut log, mut rows, mut of_trees) = (Vec::new(), 0, 0);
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
            let (tool, mut arguments) = any_edit(&mut below, &sheets, step);
            arguments["doc"] = json!(d);
            log.push(format!("{tool} {arguments}"));
            done += usize::from(call(&s, tool, arguments)["ok"] == json!(true));
            if below(3) == 0 {
                continue; // a version nobody reads
            }
            // the version itself: a save gives its formulas their values
            let version = s.snapshot(&id).unwrap().any().package().save().unwrap();
            let fresh = s.open(Arc::from(&*version), DocKind::Xlsx, "made-up.xlsx").unwrap();
            let (kept, again) = (all(&s, &d), all(&s, &fresh.to_string()));
            assert_eq!(kept, again, "seed {seed}: {log:#?}");
            let (part, now) = held(&s, &id);
            rows += now.kept;
            of_trees += if part == "tree" { now.kept } else { 0 };
            s.close(&fresh).unwrap();
        }
        assert!(done > 35, "{done} of 60 edits made: {log:#?}");
        assert!(rows > 20, "{rows} rows taken from the version before");
        assert!(
            of_trees > 10,
            "{of_trees} of them where the first sheet is held as a tree"
        );
    }
}

/// How sheet 1 of the head is held, and what its workbook holds of the sheets read.
fn held(s: &Session, id: &DocId) -> (&'static str, HeldCells) {
    let opened = s.snapshot(id).unwrap();
    let snapshot = opened.any().snapshot::<Book>().unwrap();
    let book = snapshot.doc();
    let part = match book.package().part("xl/worksheets/sheet1.xml") {
        Some(PartVersion::Raw(_)) => "stored",
        Some(PartVersion::Pieces(_)) => "rows",
        Some(PartVersion::Tree(_) | PartVersion::Unwritten(_)) => "tree",
        Some(PartVersion::Bytes(_)) | None => "other",
    };
    (part, book.read().unwrap().workbook().held_cells())
}

/// `S`, of 400 rows: a number, a formula of a shared group, one of its own, a text; and `T`,
/// which reads it.
fn long() -> Vec<(String, String)> {
    let mut data = String::from("<sheetData>");
    for row in 1..=400 {
        let shared = match row {
            1 => r#"<f t="shared" ref="B1:B400" si="0">A1*2</f>"#,
            _ => r#"<f t="shared" si="0"/>"#,
        };
        write!(
            data,
            r#"<row r="{row}"><c r="A{row}"><v>{row}</v></c><c r="B{row}">{shared}</c><c r="C{row}"><f>SUM(A{row}:B{row})</f></c><c r="D{row}" t="s"><v>0</v></c></row>"#
        )
        .unwrap();
    }
    parts(&[("S", data + "</sheetData>"), ("T", sheet(&[&["=S!C400"]]))], "")
}

/// An edit of `S` a line: how the sheet is held after it, how many of its rows are taken from
/// the version before, and the call. 0: every row was written.
const EDITS: &str = r#"
rows 399 xlsx_set_cells {"cells": [{"address": "S!A5", "number": 9}]}
rows 399 xlsx_set_cells {"cells": [{"address": "S!D5", "text": "a string not there before"}]}
rows 399 xlsx_set_cells {"cells": [{"address": "S!D5", "blank": true}]}
rows 399 xlsx_set_cells {"cells": [{"address": "S!C5", "formula": "=A5+1"}], "replace_formulas": true}
rows 399 xlsx_set_cells {"cells": [{"address": "S!B5", "number": 1}], "replace_formulas": true}
tree 0 xlsx_set_cells {"cells": [{"address": "S!B1", "number": 1}], "replace_formulas": true}
rows 400 xlsx_set_cells {"cells": [{"address": "S!A900", "number": 1}]}
rows 398 xlsx_write_table {"at": "S!H3", "rows": [[{"number": 1}, {"text": "a"}], [{"number": 2}, {"text": "b"}]]}
tree 397 xlsx_write_table {"at": "S!H3", "headers": ["Key", "Text"], "rows": [[{"number": 1}, {"text": "a"}], [{"number": 2}, {"text": "b"}]], "table": true, "name": "Items"}
tree 399 xlsx_format {"target": ["S!A5"], "number_format": "0.00%"}
tree 314 xlsx_format {"target": ["S!A5:C90"], "bold": true}
tree 400 xlsx_format {"target": ["S!B:B"], "width": 20}
tree 0 xlsx_format {"target": ["S!B:B"], "bold": true}
tree 399 xlsx_format {"target": ["S!5:5"], "hidden": true}
tree 0 xlsx_rows_columns {"action": "insert", "sheet": "S", "lines": "390"}
tree 0 xlsx_rows_columns {"action": "delete", "sheet": "S", "lines": "390"}
tree 0 xlsx_rows_columns {"action": "insert", "sheet": "S", "lines": "B"}"#;

#[test]
fn an_edit_leaves_the_rows_it_did_not_write_as_they_were_read() {
    for edit in EDITS.lines().skip(1) {
        let fields: Vec<&str> = edit.splitn(4, ' ').collect();
        let s = session();
        let id = s.open(Arc::from(zipped(long())), DocKind::Xlsx, "m.xlsx").unwrap();
        let d = id.to_string();
        let cells = |d: &str| {
            let more = || json!({"formulas": true, "formats": true});
            [
                read(&s, d, "S!A1:E9", more()),
                read(&s, d, "S!A386:E402", more()),
                read(&s, d, "T!A1", more()),
            ]
        };
        let first = cells(&d);
        let make = |tool: &str, arguments: &str| {
            let mut arguments: Value = serde_json::from_str(arguments).unwrap();
            arguments["doc"] = json!(d);
            let out = call(&s, tool, arguments);
            assert_eq!(out["ok"], json!(true), "{edit}: {out}");
        };
        let afresh = || {
            let saved = Arc::from(&*s.save(&id).unwrap());
            let fresh = s.open(saved, DocKind::Xlsx, "m.xlsx").unwrap();
            cells(&fresh.to_string())
        };
        make(fields[2], fields[3]);
        assert_eq!(cells(&d), afresh(), "{edit}");
        let (part, now) = held(&s, &id);
        assert_eq!((part, now.kept.to_string().as_str()), (fields[0], fields[1]), "{edit}");
        assert_eq!(now.older, 0, "{edit}: the version before's let go of");
        // and an edit after it, of whatever the first left
        make("xlsx_set_cells", r#"{"cells": [{"address": "S!A7", "number": 5}]}"#);
        assert_eq!(cells(&d), afresh(), "{edit}, and one more");
        assert!(held(&s, &id).1.kept >= 398, "{edit}, and one more");
        make("undo", "{}");
        make("undo", "{}");
        assert_eq!(cells(&d), first, "{edit}, undone");
    }
}

#[test]
fn edits_nobody_reads_hold_one_store_of_the_sheet_before_them() {
    let s = session();
    let id = s.open(Arc::from(zipped(long())), DocKind::Xlsx, "m.xlsx").unwrap();
    let d = id.to_string();
    read(&s, &d, "S!C400", json!({}));
    for n in 1..=12 {
        let cells = json!([{"address": format!("S!A{n}"), "number": 1000}]);
        assert_eq!(
            call(&s, "xlsx_set_cells", json!({"doc": d, "cells": cells}))["ok"],
            json!(true)
        );
        let (_, now) = held(&s, &id);
        assert_eq!((now.older, now.cells), (1, 0), "after {n} edits");
    }
    // the rows of all twelve are read, no other
    read(&s, &d, "S!C400", json!({}));
    let (_, now) = held(&s, &id);
    assert_eq!((now.older, now.kept), (0, 388));
}

/// `reply` without the old values of formulas not calculated, or of `B2` and `B3`, which one
/// fills: opened afresh, a workbook does not tell which of them an edit outdated.
fn without_old_values(mut reply: Value) -> Value {
    match &mut reply {
        Value::Array(items) => items.iter_mut().for_each(|v| *v = without_old_values(v.take())),
        Value::Object(fields) => {
            fields.retain(|name, _| name != "old_values" && name != "outdated");
            if fields.get("name") == Some(&json!("array_formula")) {
                fields.remove("count"); // with those it fills, where they are outdated
            }
            let is = |name: &str, of: [&str; 2]| of.iter().any(|v| fields.get(name) == Some(&json!(v)));
            if is("cache", ["invalidated", "absent"]) || is("a", ["S!B2", "S!B3"]) {
                fields.retain(|name, _| !["v", "t", "cache", "issue"].contains(&name.as_str()));
            }
            fields.values_mut().for_each(|v| *v = without_old_values(v.take()));
        }
        _ => {}
    }
    reply
}

#[test]
fn saved_values_count_after_an_edit_as_in_the_workbook_opened_afresh() {
    // values no formula gives, in an array block and beside it: what is read tells whether the
    // saved ones count
    let block = r#"<sheetData><row r="1"><c r="A1"><v>2</v></c><c r="B1"><f t="array" ref="B1:B3">A1:A3*2</f><v>70</v></c><c r="C1"><f>B1+B3</f><v>71</v></c></row><row r="2"><c r="A2"><v>3</v></c><c r="B2"><v>72</v></c></row><row r="3"><c r="A3"><v>4</v></c><c r="B3"><v>73</v></c></row><row r="4"><c r="A4"><f>SUM(B1:B3)</f><v>74</v></c></row></sheetData>"#;
    let without = block.replace("<v>72</v>", "");
    for calc in [
        "",
        r#"<calcPr calcMode="manual"/>"#,
        r#"<calcPr fullCalcOnLoad="1"/>"#,
        r#"<calcPr calcMode="manual" fullCalcOnLoad="1"/>"#,
    ] {
        for block in [block, &without] {
            let sheets = [("S", block.to_owned()), ("T", sheet(&[&["=S!B3+S!C1"]]))];
            let s = session();
            let id = s
                .open(Arc::from(zipped(parts(&sheets, calc))), DocKind::Xlsx, "m.xlsx")
                .unwrap();
            let d = id.to_string();
            let first = all(&s, &d);
            for (tool, arguments) in [
                ("xlsx_set_cells", json!({"cells": [{"address": "S!A9", "number": 1}]})),
                ("undo", json!({})),
                ("xlsx_set_cells", json!({"cells": [{"address": "S!A2", "number": 8}]})),
                ("xlsx_set_cells", json!({"cells": [{"address": "T!B1", "number": 8}]})),
                ("undo", json!({})),
                ("undo", json!({})),
            ] {
                let mut arguments = arguments;
                arguments["doc"] = json!(d);
                assert_eq!(
                    call(&s, tool, arguments.clone())["ok"],
                    json!(true),
                    "{calc} {arguments}"
                );
                let fresh = s
                    .open(Arc::from(&*s.save(&id).unwrap()), DocKind::Xlsx, "m.xlsx")
                    .unwrap();
                let shown = |d: &str| without_old_values(all(&s, d));
                assert_eq!(shown(&d), shown(&fresh.to_string()), "{calc} {tool} {arguments}");
            }
            assert_eq!(all(&s, &d), first, "{calc}: every edit undone");
        }
    }
}
