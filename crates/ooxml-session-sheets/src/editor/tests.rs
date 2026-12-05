// Tests may unwrap and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_opc::{Limits, Package};
use ooxml_session::edit_seam::Made;
use ooxml_sheets::write::CellWrite;
use ooxml_sheets::{Cell, WorkbookWriter};
use ooxml_store::{Caller, Clock, Store, StoreConfig};
use ooxml_tools_sheets::edit::Prepared;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Three sheets: Stock (sheet1), Lists (sheet2, hidden) and Totals (sheet3).
const BOOK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/xlsx-agent/streams/inputs/155bae52529c383e3182a1a898c210ce41dc51474bfa5569ae81b2a9841f3841.xlsx"
);

struct Still;

impl Clock for Still {
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}

fn store() -> Store<Book> {
    let package = Package::open(Arc::from(BOOK), &Limits::default()).unwrap();
    Store::new(
        Book::new(package, None).unwrap(),
        StoreConfig::default(),
        Arc::new(Still),
    )
}

/// Writes a number into Stock!K1, or (`broken`) leaves a package with no workbook part.
struct Edit {
    broken: bool,
}

/// Writes text into Stock!K1, as an edit writes it.
struct Text(&'static str);

impl BookEdit for Text {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        let mut writer = WorkbookWriter::for_edit(head.package.clone()).unwrap();
        writer
            .write(
                "Stock",
                Cell { row: 1, column: 11 },
                &CellWrite::Text(self.0.into()),
                None,
            )
            .unwrap();
        Ok(Prepared {
            out: Value::Null,
            package: writer.finish_package().unwrap(),
            reads: Vec::new(),
        })
    }
}

fn has(package: &Package, part: &str, text: &str) -> bool {
    let bytes = package.read(part).unwrap().unwrap();
    String::from_utf8_lossy(&bytes).contains(text)
}

#[test]
fn an_edit_keeps_the_text_it_replaced_until_the_save_compacts_the_strings() {
    let store = store();
    let caller = Caller::named("w");
    let made = Mutex::new(None);
    let settings = ReadSettings::default();
    let editor = CallEditor {
        commit: CallCommit {
            store: &store,
            caller: &caller,
            txn: None,
            made: &made,
        },
        settings: &settings,
    };
    editor.run(&Text("zq-first-text")).unwrap();
    let before = store.snapshot();
    editor.run(&Text("zq-second-text")).unwrap();
    let after = store.snapshot();
    let (then, now) = (before.doc().package(), after.doc().package());
    // only the sheet written and the shared strings changed: no other sheet renumbered
    let mut changed = now.changed_parts(then);
    changed.sort();
    assert_eq!(changed, ["xl/sharedStrings.xml", "xl/worksheets/sheet1.xml"]);
    assert!(has(now, "xl/sharedStrings.xml", "zq-first-text"));
    let saved = ooxml_sheets::write::compact_on_save(now).unwrap().unwrap();
    assert!(!has(&saved, "xl/sharedStrings.xml", "zq-first-text"));
    assert!(has(&saved, "xl/sharedStrings.xml", "zq-second-text"));
}

#[test]
fn an_untouched_workbook_is_saved_as_it_was() {
    let store = store();
    assert!(ooxml_sheets::write::compact_on_save(store.snapshot().doc().package())
        .unwrap()
        .is_none());
}

impl BookEdit for Edit {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        let package = if self.broken {
            head.package.without("xl/workbook.xml").unwrap()
        } else {
            let mut writer = WorkbookWriter::of(head.package.clone()).unwrap();
            writer
                .write("Stock", Cell { row: 1, column: 11 }, &CellWrite::Number(7.0), None)
                .unwrap();
            writer.finish_package().unwrap().unwrap()
        };
        Ok(Prepared {
            out: Value::Null,
            package: Some(package),
            reads: Vec::new(),
        })
    }
}

fn run(store: &Store<Book>, edit: &Edit) -> (Result<Edited, ToolError>, Option<Made<Book>>) {
    let caller = Caller::named("w");
    let made = Mutex::new(None);
    let settings = ReadSettings::default();
    let editor = CallEditor {
        commit: CallCommit {
            store,
            caller: &caller,
            txn: None,
            made: &made,
        },
        settings: &settings,
    };
    let edited = editor.run(edit);
    (edited, Made::taken(made))
}

#[test]
fn the_version_a_commit_makes_is_read_once_as_it_is_prepared() {
    let store = store();
    let (edited, made) = run(&store, &Edit { broken: false });
    assert!(edited.unwrap().changed);
    let head = store.snapshot();
    assert_eq!(made.unwrap().last.seq(), head.seq());
    // read as the commit prepared it, before anything asked for it since
    assert!(head.doc().was_read());
    let (first, again) = (head.doc().read().unwrap(), head.doc().read().unwrap());
    assert!(Arc::ptr_eq(first.workbook(), again.workbook()));
}

#[test]
fn a_package_that_is_no_workbook_refuses_the_commit_and_changes_nothing() {
    let store = store();
    let before = store.snapshot();
    let (edited, made) = run(&store, &Edit { broken: true });
    assert!(edited.is_err());
    assert!(made.is_none());
    let head = store.snapshot();
    assert_eq!(head.seq(), before.seq());
    assert!(head.doc().package().has_part("xl/workbook.xml"));
}
