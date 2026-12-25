//! The opened sheet's store made from the edited one's ([`Workbook::store_before`]) against one
//! that reads the opened part whole: every row and cell of every sheet of the repo's workbooks,
//! after edits of each kind.

use super::after::told;
use super::SheetStore;
use crate::cells::ReadSettings;
use crate::source::SourceCache;
use crate::write::{CellWrite, WorkbookWriter};
use crate::{Cell, Workbook};
use ooxml_opc::{Limits, Package};
use std::path::Path;
use std::sync::Arc;

const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const INPUTS: [&str; 4] = [
    "crates/ooxml-oracle/frozen/xlsx-agent/streams/inputs",
    "crates/ooxml-oracle/host/inputs",
    "crates/ooxml-sheets/tests/data/structure",
    "crates/ooxml-session-sheets/tests/data",
];

/// `package` with `cells` of the sheet `name` written; `None` where the writer refuses it.
fn written(package: &Package, sources: &SourceCache, name: &str, cells: &[(Cell, CellWrite)]) -> Option<Package> {
    let workbook = Workbook::from_package(package.clone()).ok()?;
    let sheet = workbook.sheets().iter().find(|s| s.name == name)?;
    let mut writer = WorkbookWriter::for_edit(package.clone()).ok()?;
    let settings = ReadSettings::default();
    writer.write_facts(name, sources, &workbook, sheet, &settings).ok()?;
    for (cell, value) in cells {
        writer.write(name, *cell, value, None).ok()?;
    }
    writer.finish_package().ok()?
}

fn whole(package: &Package, part: &str) -> Option<Arc<SheetStore>> {
    let store = Workbook::from_package(package.clone()).ok()?.store(part).ok()??;
    store.decoded().ok()?;
    Some(store)
}

/// The rows taken from the store of `edited`, once what it makes is `known`, all that a whole read
/// of the opened part tells.
fn agrees(opened: &Package, edited: &Package, sources: &SourceCache, (part, known): (&str, &[String])) -> usize {
    let edited = Workbook::from_package(edited.clone()).unwrap();
    edited.store(part).unwrap().unwrap().decoded().unwrap();
    let Some(rows) = sources.rows().of(opened, part) else {
        return 0; // edited as a tree: the opened part is read whole
    };
    let workbook = Workbook::from_package(opened.clone()).unwrap();
    let made = workbook.store_before(part, &edited, &rows).unwrap().unwrap();
    assert!(told(&made) == known, "{part}");
    made.held().kept
}

#[test]
fn the_opened_sheet_told_from_an_edited_one_is_what_the_file_holds() {
    let formula = |text: &str| CellWrite::Formula {
        text: text.to_owned(),
        cached: None,
    };
    let (mut sheets, mut taken) = (0, 0);
    for folder in INPUTS {
        for file in std::fs::read_dir(Path::new(REPO).join(folder)).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|e| e != "xlsx") {
                continue;
            }
            let bytes: Arc<[u8]> = std::fs::read(&path).unwrap().into();
            let Ok(package) = Package::open(bytes, &Limits::default()) else {
                continue;
            };
            let Ok(workbook) = Workbook::from_package(package.clone()) else {
                continue;
            };
            for sheet in workbook.sheets() {
                let Some(part) = sheet.part.as_deref().filter(|_| sheet.holds_cells()) else {
                    continue;
                };
                let Some(store) = whole(&package, part) else {
                    continue;
                };
                let (known, text) = (store.decoded().unwrap(), told(&store));
                let rows = known.rows;
                let row = |k: usize| known.row(k.min(rows.saturating_sub(1))).map_or(1, |r| r.entry.number());
                let last = row(rows) + 1;
                let at = |row: u32, column: u32| Cell { row, column };
                let sources = SourceCache::default();
                let mut now = package.clone();
                // each on the one before: values over what is there, a formula, a blank, new rows
                for cells in [
                    vec![(at(row(rows / 2), 1), CellWrite::Number(7.0))],
                    vec![
                        (at(row(rows / 3), 2), formula("A1*2")),
                        (at(row(0), 1), CellWrite::Blank),
                    ],
                    vec![
                        (at(last + 3, 1), CellWrite::Text("new".into())),
                        (at(row(rows / 4) + 1, 3), CellWrite::Bool(true)),
                    ],
                    vec![
                        (at(row(rows / 3), 2), CellWrite::Number(1.0)),
                        (at(last + 3, 1), CellWrite::Blank),
                    ],
                ] {
                    let Some(next) = written(&now, &sources, &sheet.name, &cells) else {
                        continue;
                    };
                    now = next;
                    sheets += 1;
                    taken += usize::from(agrees(&package, &now, &sources, (part, &text)) > 0);
                }
            }
        }
    }
    println!("{sheets} edits, {taken} told from the edited sheet");
    assert!(taken > 100 && taken * 2 > sheets, "{taken} of {sheets}");
}
