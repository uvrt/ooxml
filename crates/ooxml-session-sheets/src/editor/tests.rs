// Tests may unwrap and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_base::NeverCancel;
use ooxml_opc::{Limits, Package};
use ooxml_session::edit_seam::Made;
use ooxml_sheets::calculated::Versions;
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
            carried: None,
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
        versions: &Versions::default(),
        cancel: &NeverCancel,
        commit: CallCommit {
            store: &store,
            caller: &caller,
            txn: None,
            made: &made,
        },
        settings: &settings,
        office: ooxml_fonts::testing::repo_office(),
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
            carried: None,
        })
    }
}

fn run(store: &Store<Book>, edit: &Edit) -> (Result<Edited, ToolError>, Option<Made<Book>>) {
    let caller = Caller::named("w");
    let made = Mutex::new(None);
    let settings = ReadSettings::default();
    let editor = CallEditor {
        versions: &Versions::default(),
        cancel: &NeverCancel,
        commit: CallCommit {
            store,
            caller: &caller,
            txn: None,
            made: &made,
        },
        settings: &settings,
        office: ooxml_fonts::testing::repo_office(),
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

/// Writes random cells into Stock as set_cells does: the head's facts read first, then
/// carried to the package made.
struct Cells(Vec<(Cell, CellWrite)>);

impl BookEdit for Cells {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        let sheet = stock(head.book);
        head.sources.facts(head.book, sheet, head.settings).unwrap();
        let mut writer = WorkbookWriter::for_edit(head.package.clone())
            .unwrap()
            .with_layouts(head.sources.layouts());
        for (cell, value) in &self.0 {
            // a shared formula's master other cells use is refused, nothing written
            let _ = writer.write("Stock", *cell, value, None);
        }
        let finished = writer.finish_written().unwrap();
        let (package, carried) = match finished {
            Some((p, writes)) => {
                let carried = head.sources.carried(writes, &p);
                (Some(p), Some(carried))
            }
            None => (None, None),
        };
        Ok(Prepared {
            out: Value::Null,
            package,
            reads: Vec::new(),
            carried,
        })
    }
}

/// Moves a cell of Stock: an edit that is no plain write, carrying nothing.
struct Moved(Cell, Cell);

impl BookEdit for Moved {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        let mut writer = WorkbookWriter::for_edit(head.package.clone()).unwrap();
        writer.move_cell("Stock", self.0, self.1).unwrap();
        Ok(Prepared {
            out: Value::Null,
            package: writer.finish_package().unwrap(),
            reads: Vec::new(),
            carried: None,
        })
    }
}

fn stock(book: &ooxml_sheets::Workbook) -> &ooxml_sheets::book::SheetEntry {
    book.sheets().iter().find(|s| s.name == "Stock").unwrap()
}

fn next(state: &mut u64, n: u64) -> u64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 33) % n
}

/// The writer's index a sheet held as its rows' pieces carries (each `sheetData` child's key
/// and mark: a row's number and its first and last columns, a text between rows 0 and 0), as
/// a fresh read of the part's tree gives it.
fn fresh_index(package: &Package, part: &str) -> Vec<(i64, Option<(u32, u32)>)> {
    let tree = package.tree(part).unwrap().unwrap();
    let data = tree
        .root()
        .children()
        .iter()
        .filter_map(|n| n.as_element())
        .find(|e| e.name().local() == "sheetData")
        .unwrap();
    data.children()
        .iter()
        .map(|node| match node.as_element() {
            None => {
                assert!(node.as_text().is_some(), "only rows and text in sheetData");
                (0, None)
            }
            Some(row) => {
                assert_eq!(row.name().local(), "row");
                let columns = row
                    .children()
                    .iter()
                    .filter_map(|n| n.as_element())
                    .map(|c| Cell::parse(c.attribute(None, "r").unwrap()).unwrap().column);
                let (first, last) = (columns.clone().min(), columns.max());
                let number = row.attribute(None, "r").unwrap().parse().unwrap();
                (number, first.zip(last))
            }
        })
        .collect()
}

/// One random step on `store`: a cell of Stock moved, an undo, or a few cells of Stock
/// written; whether the writes changed the book.
fn random_step(editor: &CallEditor<'_>, store: &Store<Book>, state: &mut u64) -> bool {
    let kind = next(state, 10);
    let cell = |state: &mut u64| Cell {
        row: u32::try_from(next(state, 40) + 1).unwrap(),
        column: u32::try_from(next(state, 12) + 1).unwrap(),
    };
    match kind {
        0 => {
            let (from, to) = (cell(state), cell(state));
            editor.run(&Moved(from, to)).unwrap();
            false
        }
        1 | 2 => {
            let _ = store.undo();
            false
        }
        _ => {
            let writes = (0..=next(state, 8))
                .map(|_| {
                    let value = match next(state, 4) {
                        0 => CellWrite::Blank,
                        1 => CellWrite::Text(format!("v{}", next(state, 5))),
                        _ => CellWrite::Number(f64::from(u32::try_from(next(state, 99)).unwrap())),
                    };
                    (cell(state), value)
                })
                .collect();
            editor.run(&Cells(writes)).unwrap().changed
        }
    }
}

/// The facts and the writer's index each version holds, after random writes, moves and
/// undos: what a fresh read of the version gives. `as_tree`: the opened sheet's tree read
/// first, so every write is a tree's and carries a [`ooxml_sheets::write::SheetLayout`];
/// else the sheet is held as its rows' pieces (efficiency step E3), which are the next
/// writer's index in place of a layout.
fn facts_and_index_held_are_a_fresh_read(as_tree: bool) {
    const PART: &str = "xl/worksheets/sheet1.xml";
    let package = Package::open(Arc::from(BOOK), &Limits::default()).unwrap();
    if as_tree {
        package.tree(PART).unwrap();
    }
    let store = Store::new(
        Book::new(package, None).unwrap(),
        StoreConfig::default(),
        Arc::new(Still),
    );
    let caller = Caller::named("w");
    let made = Mutex::new(None);
    let settings = ReadSettings::default();
    let editor = CallEditor {
        versions: &Versions::default(),
        cancel: &NeverCancel,
        commit: CallCommit {
            store: &store,
            caller: &caller,
            txn: None,
            made: &made,
        },
        settings: &settings,
        office: ooxml_fonts::testing::repo_office(),
    };
    let (mut state, mut carried, mut fresh, mut layouts, mut pieces) = (7u64, 0, 0, 0, 0);
    for step in 0..120 {
        let carries = random_step(&editor, &store, &mut state);
        let head = store.snapshot();
        let package = head.doc().package();
        // the index first: the reads below may parse the pieces' tree
        if let Some(ooxml_opc::PartVersion::Pieces(held)) = package.part(PART) {
            assert!(!as_tree, "step {step}: a tree's write made pieces");
            let index: Vec<(i64, Option<(u32, u32)>)> = held.iter().map(|p| (p.key(), p.span())).collect();
            let fresh = Package::open(Arc::from(package.save().unwrap()), &Limits::default()).unwrap();
            assert_eq!(index, fresh_index(&fresh, PART), "step {step}");
            pieces += 1;
        }
        let read = head.doc().read().unwrap();
        match read.sources().facts_held(PART) {
            // a version not made by a plain write may hold facts too: one an undo left as
            // it was, read since -- equal to a fresh read all the same
            Some(held) => {
                let again =
                    ooxml_sheets::cells::read_cells(read.workbook(), stock(read.workbook()), &settings, &mut |_| true)
                        .unwrap();
                assert_eq!(*held, again, "step {step}");
                carried += usize::from(carries);
            }
            None => fresh += 1,
        }
        if let Some(layout) = read.sources().layout(PART) {
            let again = ooxml_sheets::write::SheetLayout::read(package, PART).unwrap().unwrap();
            assert!(layout.agrees(&again), "step {step}");
            layouts += 1;
        }
    }
    let indexed = if as_tree { layouts } else { pieces };
    assert!(
        carried > 40 && fresh > 5 && indexed > 40,
        "{carried} carried, {fresh} fresh, {layouts} layouts, {pieces} held as pieces"
    );
}

#[test]
fn the_facts_a_version_holds_are_a_fresh_read_of_it_whatever_made_it() {
    facts_and_index_held_are_a_fresh_read(true);
}

#[test]
fn the_facts_and_rows_a_held_sheet_carries_are_a_fresh_read_of_it_whatever_made_it() {
    facts_and_index_held_are_a_fresh_read(false);
}
