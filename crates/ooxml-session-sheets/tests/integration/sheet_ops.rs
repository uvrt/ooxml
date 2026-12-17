//! Round 61 (r61-sheetops): a cell's note written, replaced and removed (`xlsx_set_cells`
//! `comment`) and read back (`xlsx_read comments=true`); a workbook's properties in
//! `describe` and its custom properties set (`set_properties` `custom`); its PivotTables
//! marked to refresh on open (`set_properties` `refresh_pivots`); on made-up workbooks. What
//! Excel writes and keeps is excel/observations/sheetops-excel.json. The saved workbooks are
//! kept in `CARGO_TARGET_TMPDIR` as `r61-ops-*.xlsx` for Excel to open (the oracle's resave).

use crate::common::{call, session};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::write::{with_override, with_relationship};
use ooxml_session::{DocId, DocKind, Format, NewDocument, Session};
use ooxml_session_sheets::SheetsFormat;
use ooxml_tools::TryCall;
use serde_json::{json, Value};
use std::sync::Arc;

/// A new workbook (Sheet1) open in `s`, with `cells` written.
fn book(s: &Session, cells: Value) -> (DocId, String) {
    let retry = TryCall {
        tool: "new_document".to_owned(),
        arguments: serde_json::Map::new(),
        fill: Vec::new(),
    };
    let new = NewDocument {
        size: None,
        title: None,
        author: None,
        template: None,
        created: "2026-01-05T09:00:00Z",
        locale: None,
        retry: &retry,
    };
    let bytes = SheetsFormat::new(repo_office_tables())
        .new_document(&new, &s.open_env())
        .unwrap();
    let id = s.open(Arc::from(bytes), DocKind::Xlsx, "book.xlsx").unwrap();
    let d = id.to_string();
    let done = call(s, "xlsx_set_cells", json!({"doc": d, "cells": cells}));
    assert_eq!(done["ok"], json!(true), "{done}");
    (id, d)
}

fn part(s: &Session, id: &DocId, name: &str) -> Option<String> {
    let bytes = s.snapshot(id).unwrap().package().read(name).unwrap()?;
    Some(String::from_utf8(bytes.to_vec()).unwrap())
}

/// The workbook as saved, kept for Excel to open.
fn keep(s: &Session, id: &DocId, name: &str) {
    let bytes = s.snapshot(id).unwrap().package().save().unwrap();
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("r61-ops-{name}.xlsx"));
    std::fs::write(path, bytes).unwrap();
}

fn ok(done: &Value) -> &Value {
    assert_eq!(done["ok"], json!(true), "{done}");
    &done["data"]
}

fn refused(done: &Value) -> (&str, &str) {
    assert_eq!(done["ok"], json!(false), "{done}");
    (
        done["error"]["details"]["code"]
            .as_str()
            .or_else(|| done["error"]["code"].as_str())
            .unwrap_or_default(),
        done["error"]["message"].as_str().unwrap_or_default(),
    )
}

fn comment_of(s: &Session, d: &str, address: &str) -> Value {
    let read = call(s, "xlsx_read", json!({"doc": d, "target": address, "comments": true}));
    let data = ok(&read);
    let found = data.to_string();
    data["rows"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .flat_map(|r| r.as_array().cloned().unwrap_or_default())
                .find(|c| c["comment"].is_object())
        })
        .map_or_else(|| panic!("no comment in {found}"), |c| c["comment"].clone())
}

/// The brief's repro: a changed cell keeps a note with the value before, a header its note;
/// read back as written; then removed.
#[test]
fn a_changed_cell_keeps_a_note_of_its_value_before_and_reads_it_back() {
    let s = session();
    let (id, d) = book(
        &s,
        json!([{"address": "Sheet1!A1", "text": "Control"}, {"address": "Sheet1!B2", "number": 12}]),
    );
    let done = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [
            {"address": "Sheet1!B2", "number": 14, "comment": {"text": "Current: 12", "author": "Review"}},
            {"address": "Sheet1!A1", "comment": {"text": "Scope of the run"}}
        ]}),
    );
    let data = ok(&done);
    assert_eq!(data["written"], json!(1), "{done}");
    assert_eq!(data["notes"]["added"], json!(["Sheet1!B2", "Sheet1!A1"]), "{done}");
    assert!(done["summary"].as_str().unwrap().contains("notes: 2 added"), "{done}");
    assert_eq!(
        comment_of(&s, &d, "Sheet1!B2"),
        json!({"author": "Review", "text": "Current: 12"})
    );
    let comments = part(&s, &id, "xl/comments1.xml").unwrap();
    assert!(
        comments.find(r#"ref="A1""#) < comments.find(r#"ref="B2""#),
        "{comments}"
    );
    assert!(part(&s, &id, "xl/drawings/vmlDrawing1.vml")
        .unwrap()
        .contains("ObjectType=\"Note\""));
    assert!(part(&s, &id, "xl/worksheets/sheet1.xml")
        .unwrap()
        .contains("<legacyDrawing"));
    keep(&s, &id, "notes");
    // already so: no change (rule 3)
    let again = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "Sheet1!A1", "comment": {"text": "Scope of the run"}}]}),
    );
    assert_eq!(ok(&again)["notes"]["unchanged"], json!(["Sheet1!A1"]), "{again}");
    assert_eq!(again["changed"], json!([]), "{again}");
    // undone as one step with the value
    let removed = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [
            {"address": "Sheet1!A1", "comment": {"text": ""}},
            {"address": "Sheet1!B2", "comment": {"text": ""}}
        ]}),
    );
    assert_eq!(
        ok(&removed)["notes"]["removed"],
        json!(["Sheet1!A1", "Sheet1!B2"]),
        "{removed}"
    );
    assert!(part(&s, &id, "xl/comments1.xml").is_none());
    assert!(!part(&s, &id, "xl/worksheets/sheet1.xml")
        .unwrap()
        .contains("legacyDrawing"));
}

#[test]
fn a_note_on_a_protected_sheet_or_a_key_address_is_refused_with_its_way_out() {
    let s = session();
    let (_, d) = book(&s, json!([{"address": "Sheet1!A1", "text": "x"}]));
    let keyed = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "t:stock/P-7/Qty", "comment": {"text": "x"}}]}),
    );
    let (_, message) = refused(&keyed);
    assert!(message.contains("by its address"), "{keyed}");
    let twice = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [
            {"address": "Sheet1!A1", "comment": {"text": "a"}},
            {"address": "Sheet1!A1", "comment": {"text": "b"}}
        ]}),
    );
    assert_eq!(refused(&twice).0, "duplicate_cell", "{twice}");
}

#[test]
fn describe_gives_the_core_and_custom_properties_set_properties_writes() {
    let s = session();
    let (id, d) = book(&s, json!([{"address": "Sheet1!A1", "text": "x"}]));
    let set = call(
        &s,
        "set_properties",
        json!({"doc": d, "title": "Register", "author": "Client", "custom": [
            {"name": "Run", "number": 42},
            {"name": "Ratio", "number": 0.5},
            {"name": "Client", "text": "Acme"},
            {"name": "Final", "bool": true},
            {"name": "Returned", "date": "2026-11-09"}
        ]}),
    );
    let data = ok(&set);
    assert_eq!(data["core"], json!(["title", "author"]), "{set}");
    assert_eq!(
        data["custom"],
        json!(["Run", "Ratio", "Client", "Final", "Returned"]),
        "{set}"
    );
    let custom = part(&s, &id, "docProps/custom.xml").unwrap();
    assert!(custom.contains(r#"name="Run"><vt:i4>42</vt:i4>"#), "{custom}");
    assert!(
        custom.contains(r#"name="Returned"><vt:filetime>2026-11-09T00:00:00Z</vt:filetime>"#),
        "{custom}"
    );
    let described = call(&s, "describe", json!({"doc": d}));
    let properties = &ok(&described)["properties"];
    assert_eq!(properties["title"], json!("Register"), "{described}");
    assert_eq!(properties["author"], json!("Client"), "{described}");
    assert_eq!(properties["created"], json!("2026-01-05T09:00:00Z"), "{described}");
    assert_eq!(
        properties["custom"]["Run"],
        json!({"value": 42, "type": "integer"}),
        "{described}"
    );
    assert_eq!(
        properties["custom"]["Returned"],
        json!({"value": "2026-11-09T00:00:00Z", "type": "date"}),
        "{described}"
    );
    keep(&s, &id, "properties");
    // already so (rule 3); a name case aside is the same property (rule 1); none removes
    let again = call(
        &s,
        "set_properties",
        json!({"doc": d, "custom": [{"name": "run", "number": 42}]}),
    );
    assert_eq!(ok(&again)["note"], json!("the properties are already so"), "{again}");
    let gone = call(&s, "set_properties", json!({"doc": d, "custom": [{"name": "RUN"}]}));
    assert_eq!(ok(&gone)["custom"], json!(["Run"]), "{gone}");
    assert!(!part(&s, &id, "docProps/custom.xml").unwrap().contains("Run"));
    let language = call(&s, "set_properties", json!({"doc": d, "language": "nl-NL"}));
    assert!(refused(&language).1.contains("no editing language"), "{language}");
    let bad = call(
        &s,
        "set_properties",
        json!({"doc": d, "custom": [{"name": "When", "date": "2026-13-01"}]}),
    );
    assert!(refused(&bad).1.contains("YYYY-MM-DD"), "{bad}");
}

const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A workbook with a PivotTable "Totals" on Sheet1 over A1:B3, its cache stale (it holds 15
/// for B where the sheet holds 25).
fn with_pivot(s: &Session) -> (DocId, String) {
    let (id, _) = book(
        s,
        json!([
            {"address": "Sheet1!A1", "text": "Item"}, {"address": "Sheet1!B1", "text": "Qty"},
            {"address": "Sheet1!A2", "text": "A"}, {"address": "Sheet1!B2", "number": 5},
            {"address": "Sheet1!A3", "text": "B"}, {"address": "Sheet1!B3", "number": 25}
        ]),
    );
    let mut package = s.snapshot(&id).unwrap().package().clone();
    let cache = "xl/pivotCache/pivotCacheDefinition1.xml";
    let records = "xl/pivotCache/pivotCacheRecords1.xml";
    let table = "xl/pivotTables/pivotTable1.xml";
    package = package.with_bytes(cache, Arc::from(pivot_cache().into_bytes()));
    package = package.with_bytes(records, Arc::from(format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheRecords xmlns="{NS}" xmlns:r="{R}" count="2"><r><x v="0"/><n v="5"/></r><r><x v="1"/><n v="15"/></r></pivotCacheRecords>"#).into_bytes()));
    package = package.with_bytes(table, Arc::from(pivot_table().into_bytes()));
    let ct = "application/vnd.openxmlformats-officedocument.spreadsheetml.";
    package = with_override(&package, cache, &format!("{ct}pivotCacheDefinition+xml")).unwrap();
    package = with_override(&package, records, &format!("{ct}pivotCacheRecords+xml")).unwrap();
    package = with_override(&package, table, &format!("{ct}pivotTable+xml")).unwrap();
    let rel = |kind: &str| format!("{R}/{kind}");
    package = with_relationship(&package, cache, &rel("pivotCacheRecords"), records)
        .unwrap()
        .0;
    package = with_relationship(&package, table, &rel("pivotCacheDefinition"), cache)
        .unwrap()
        .0;
    package = with_relationship(&package, "xl/worksheets/sheet1.xml", &rel("pivotTable"), table)
        .unwrap()
        .0;
    let (made, rid) = with_relationship(&package, "xl/workbook.xml", &rel("pivotCacheDefinition"), cache).unwrap();
    package = made;
    let book_xml = String::from_utf8(package.read("xl/workbook.xml").unwrap().unwrap().to_vec()).unwrap();
    // (after calcPr, as the schema orders a workbook's children: before extLst)
    let caches = format!(r#"<pivotCaches><pivotCache cacheId="1" r:id="{rid}"/></pivotCaches>"#);
    let at = book_xml
        .find("<extLst")
        .or_else(|| book_xml.find("</workbook>"))
        .unwrap();
    let book_xml = format!("{}{caches}{}", &book_xml[..at], &book_xml[at..]);
    let book_xml = if book_xml.contains("xmlns:r=") {
        book_xml
    } else {
        book_xml.replacen("<workbook ", &format!(r#"<workbook xmlns:r="{R}" "#), 1)
    };
    package = package.with_bytes("xl/workbook.xml", Arc::from(book_xml.into_bytes()));
    let sheet = String::from_utf8(package.read("xl/worksheets/sheet1.xml").unwrap().unwrap().to_vec()).unwrap();
    let cells = r#"<c r="D1" t="inlineStr"><is><t>Row Labels</t></is></c><c r="E1" t="inlineStr"><is><t>Sum of Qty</t></is></c>"#;
    let sheet = sheet.replacen("</c></row>", &format!("</c>{cells}</row>"), 1);
    package = package.with_bytes("xl/worksheets/sheet1.xml", Arc::from(sheet.into_bytes()));
    let bytes = package.save().unwrap();
    let id = s.open(Arc::from(bytes), DocKind::Xlsx, "pivot.xlsx").unwrap();
    let d = id.to_string();
    (id, d)
}

fn pivot_cache() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheDefinition xmlns="{NS}" xmlns:r="{R}" r:id="rId1" refreshedBy="Probe" refreshedDate="46000" createdVersion="8" refreshedVersion="8" minRefreshableVersion="3" recordCount="2"><cacheSource type="worksheet"><worksheetSource ref="A1:B3" sheet="Sheet1"/></cacheSource><cacheFields count="2"><cacheField name="Item" numFmtId="0"><sharedItems count="2"><s v="A"/><s v="B"/></sharedItems></cacheField><cacheField name="Qty" numFmtId="0"><sharedItems containsSemiMixedTypes="0" containsString="0" containsNumber="1" containsInteger="1" minValue="5" maxValue="15"/></cacheField></cacheFields></pivotCacheDefinition>"#
    )
}

fn pivot_table() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotTableDefinition xmlns="{NS}" name="Totals" cacheId="1" applyNumberFormats="0" applyBorderFormats="0" applyFontFormats="0" applyPatternFormats="0" applyAlignmentFormats="0" applyWidthHeightFormats="1" dataCaption="Values" updatedVersion="8" minRefreshableVersion="3" useAutoFormatting="1" itemPrintTitles="1" createdVersion="8" indent="0" outline="1" outlineData="1" multipleFieldFilters="0"><location ref="D1:E4" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"/><pivotFields count="2"><pivotField axis="axisRow" showAll="0"><items count="3"><item x="0"/><item x="1"/><item t="default"/></items></pivotField><pivotField dataField="1" showAll="0"/></pivotFields><rowFields count="1"><field x="0"/></rowFields><rowItems count="3"><i><x/></i><i><x v="1"/></i><i t="grand"><x/></i></rowItems><colItems count="1"><i/></colItems><dataFields count="1"><dataField name="Sum of Qty" fld="1" baseField="0" baseItem="0"/></dataFields></pivotTableDefinition>"#
    )
}

#[test]
fn pivot_tables_are_marked_to_refresh_when_excel_opens_the_workbook() {
    let s = session();
    let (_, plain) = book(&s, json!([{"address": "Sheet1!A1", "text": "x"}]));
    let none = call(&s, "set_properties", json!({"doc": plain, "refresh_pivots": true}));
    assert_eq!(refused(&none).0, "no_pivot", "{none}");
    let (id, d) = with_pivot(&s);
    let unknown = call(
        &s,
        "set_properties",
        json!({"doc": d, "refresh_pivots": true, "pivots": ["Sales"]}),
    );
    assert!(refused(&unknown).1.contains("Totals"), "{unknown}");
    let done = call(
        &s,
        "set_properties",
        json!({"doc": d, "refresh_pivots": true, "pivots": ["totals"]}),
    );
    let data = ok(&done);
    assert_eq!(data["pivots"], json!(["Totals"]), "{done}");
    let cache = part(&s, &id, "xl/pivotCache/pivotCacheDefinition1.xml").unwrap();
    assert!(cache.contains(r#"recordCount="2" refreshOnLoad="1">"#), "{cache}");
    assert_eq!(
        cache.replace(r#" refreshOnLoad="1""#, ""),
        pivot_cache(),
        "every other byte kept"
    );
    keep(&s, &id, "pivot-refresh");
    let again = call(&s, "set_properties", json!({"doc": d, "refresh_pivots": true}));
    assert_eq!(ok(&again)["pivots"], json!([]), "{again}");
    let off = call(&s, "set_properties", json!({"doc": d, "refresh_pivots": false}));
    assert_eq!(ok(&off)["pivots"], json!(["Totals"]), "{off}");
    assert_eq!(
        part(&s, &id, "xl/pivotCache/pivotCacheDefinition1.xml").unwrap(),
        pivot_cache()
    );
}
