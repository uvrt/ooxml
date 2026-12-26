//! A workbook's formulas calculated ([`ooxml_sheets::calculated`]) over made-up workbooks: each
//! value Excel's (calculated-excel.json) or not calculated and listed; what is taken as input,
//! what is told of a cell withheld, and the same answer in any order, on any thread, after any
//! stop.

use ooxml_base::{CacheBudget, Cancel};
use ooxml_numfmt::{Locale, EN_US};
use ooxml_opc::Limits as PackageLimits;
use ooxml_sheets::book::Cache;
use ooxml_sheets::calculated::{
    saved_values, CalculateError, Calculated, Host, Limits, Reading, Reason, Serving, Stopped, Unserved, Value, Values,
    Versions,
};
use ooxml_sheets::cells::{read_cells, CellData, Issue, ReadSettings};
use ooxml_sheets::config::{FieldSpec, HiddenSheets, TableSpec, TableType};
use ooxml_sheets::declare::declare_tables;
use ooxml_sheets::redact::{Redaction, Rule};
use ooxml_sheets::source::{Regions, SourceCache};
use ooxml_sheets::{Cell, Workbook};
use ooxml_zip::{Method, NewEntry, Writer};
use serde_json::Value as Json;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// What a current Excel writes, so that it keeps the values it saved.
pub(crate) const KEPT: &str = r#"<calcPr calcId="191029"/><extLst><ext uri="{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}" xmlns:x="http://schemas.microsoft.com/office/spreadsheetml/2018/calcfeatures"><x:calcFeatures/></ext></extLst>"#;
pub(crate) const FULL: &str = r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#;

/// A workbook of these parts.
pub(crate) fn open<'p>(parts: impl IntoIterator<Item = (&'p str, &'p str)>) -> Workbook {
    let mut writer = Writer::new();
    for (name, data) in parts {
        let entry = NewEntry {
            name: name.into(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 0x21,
            external_attr: 0,
            create_system: 0,
        };
        writer.add(&entry, data.as_bytes()).unwrap();
    }
    Workbook::open(Arc::from(writer.finish(b"").unwrap()), &PackageLimits::default()).unwrap()
}

/// A workbook of `sheets` (a name, and what its root holds), `names` and `calc` in its main part.
pub(crate) fn book(sheets: &[(&str, &str)], names: &str, calc: &str) -> Workbook {
    let parts = parts(sheets, names, calc);
    open(parts.iter().map(|(name, data)| (name.as_str(), data.as_str())))
}

/// The parts of [`book`]'s workbook.
pub(crate) fn parts(sheets: &[(&str, &str)], names: &str, calc: &str) -> Vec<(String, String)> {
    let (mut listed, mut rels) = (String::new(), String::new());
    let mut parts = Vec::new();
    for (n, (name, inside)) in (1..).zip(sheets) {
        write!(listed, r#"<sheet name="{name}" sheetId="{n}" r:id="rId{n}"/>"#).unwrap();
        write!(
            rels,
            r#"<Relationship Id="rId{n}" Type="{OFFICE}/worksheet" Target="worksheets/sheet{n}.xml"/>"#
        )
        .unwrap();
        parts.push((
            format!("xl/worksheets/sheet{n}.xml"),
            format!(r#"<worksheet xmlns="{MAIN}">{inside}</worksheet>"#),
        ));
    }
    let relationships = |inside: &str| {
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{inside}</Relationships>"#
        )
    };
    parts.push(("xl/workbook.xml".into(), format!(
        r#"<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><fileVersion appName="xl"/><sheets>{listed}</sheets><definedNames>{names}</definedNames>{calc}</workbook>"#
    )));
    parts.push(("xl/_rels/workbook.xml.rels".into(), relationships(&rels)));
    let main = format!(r#"<Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="xl/workbook.xml"/>"#);
    parts.push(("_rels/.rels".into(), relationships(&main)));
    parts
}

/// `cells` (`A1=text`, `A1=:3` for a number, `A1:=B1*2` a formula, `A1:=B1*2|5` with its saved
/// value, `A1:=!B1*2|5` one Excel marked) as a sheet's rows, each row's cells one after the other.
pub(crate) fn rows(cells: &[&str]) -> String {
    let mut out = String::from("<sheetData>");
    let mut row = "";
    for cell in cells {
        let (at, holds) = cell.split_once('=').unwrap();
        let at_only = at.trim_end_matches(':');
        let number = at_only.trim_start_matches(|c: char| c.is_ascii_uppercase());
        if number != row {
            write!(
                out,
                "{}<row r=\"{number}\">",
                if row.is_empty() { "" } else { "</row>" }
            )
            .unwrap();
            row = number;
        }
        let marked = holds.strip_prefix('!').filter(|_| at.ends_with(':'));
        let mark = if marked.is_some() { r#" ca="1""# } else { "" };
        let holds = marked.unwrap_or(holds);
        match (at.ends_with(':'), holds.strip_prefix(':'), holds.split_once('|')) {
            (true, _, Some((text, saved))) => {
                write!(out, r#"<c r="{at_only}"><f{mark}>{text}</f><v>{saved}</v></c>"#)
            }
            (true, _, None) => write!(out, r#"<c r="{at_only}"><f{mark}>{holds}</f></c>"#),
            (_, Some(n), _) => write!(out, r#"<c r="{at}"><v>{n}</v></c>"#),
            _ => write!(out, r#"<c r="{at}" t="inlineStr"><is><t>{holds}</t></is></c>"#),
        }
        .unwrap();
    }
    out + "</row></sheetData>"
}

pub(crate) struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// Cancelled at the look after `0` others.
struct After(AtomicUsize);
impl Cancel for After {
    fn is_cancelled(&self) -> bool {
        self.0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
            .is_err()
    }
}

/// A version: what reading it needs.
pub(crate) struct Version {
    pub(crate) book: Workbook,
    pub(crate) regions: Regions,
    pub(crate) cache: SourceCache,
    pub(crate) versions: Versions,
}

impl Version {
    pub(crate) fn of(book: Workbook) -> Version {
        let regions = Regions::of(&book).unwrap();
        Version {
            book,
            regions,
            cache: SourceCache::default(),
            versions: Versions::default(),
        }
    }

    pub(crate) fn reading<'a>(&'a self, cancel: &'a dyn Cancel, limits: Limits) -> Reading<'a> {
        Reading {
            now: None,
            seen: None,
            workbook: &self.book,
            regions: &self.regions,
            cache: &self.cache,
            versions: &self.versions,
            host: Host::EN_US,
            cancel,
            limits,
        }
    }

    pub(crate) fn read(&self, cells: &[(usize, Cell)]) -> Vec<Calculated> {
        Values::of(&self.cache)
            .read(&self.reading(&Never, Limits::default()), cells)
            .unwrap()
    }

    /// The value of a cell of the first sheet, as [`shown`].
    pub(crate) fn at(&self, cell: &str) -> String {
        shown(&self.read(&[(0, Cell::parse(cell).unwrap())])[0])
    }
}

/// A value as a test writes it, `~` before one that is unverified; else the cause.
pub(crate) fn shown(found: &Calculated) -> String {
    let value = match &found.value {
        Ok(Value::Number(n)) => n.to_string(),
        Ok(Value::Text(t)) => format!("{t:?}"),
        Ok(Value::Bool(b)) => b.to_string(),
        Ok(Value::Error(e)) => e.code().to_owned(),
        Ok(other) => format!("{other:?}"),
        Err(cause) => format!("{} {:?} {}", cause.reason.as_str(), cause.name, cause.at),
    };
    if found.unverified {
        format!("~{value}")
    } else {
        value
    }
}

#[test]
fn every_measured_cell_is_excels_or_listed_as_not_calculated() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../ooxml-oracle/excel/observations/calculated-excel.json"
    );
    let measured: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (mut found, mut equal) = (String::new(), 0);
    for (name, case) in measured["books"].as_object().unwrap() {
        let parts = case["parts"].as_object().unwrap();
        let version = Version::of(open(
            parts.iter().map(|(name, data)| (name.as_str(), data.as_str().unwrap())),
        ));
        for (sheet, cells) in case["values"].as_object().unwrap() {
            let place = version.book.sheets().iter().position(|s| s.name == *sheet).unwrap();
            for (cell, excel) in cells.as_object().unwrap() {
                let value = &version.read(&[(place, Cell::parse(cell).unwrap())])[0];
                let (kind, expected) = (excel[0].as_str().unwrap(), excel[1].as_str().unwrap());
                let right = match (&value.value, kind) {
                    (Err(_), _) => {
                        writeln!(found, "{name} {sheet}!{cell}: {}", shown(value)).unwrap();
                        continue;
                    }
                    (Ok(Value::Number(n)), "n") => n.to_bits() == expected.parse::<f64>().unwrap().to_bits(),
                    (Ok(Value::Text(t)), "str") => **t == *expected,
                    (Ok(Value::Bool(b)), "b") => expected == if *b { "1" } else { "0" },
                    (Ok(Value::Error(e)), "e") => e.code() == expected,
                    _ => false,
                };
                assert!(
                    right,
                    "{name} {sheet}!{cell} is {}, Excel {kind} {expected}",
                    shown(value)
                );
                equal += 1;
            }
        }
    }
    let found = format!("{equal} equal\n{found}");
    assert!(
        found == include_str!("../data/calculated-not.txt"),
        "tests/data/calculated-not.txt is out of date; found:\n{found}"
    );
}

#[test]
fn a_saved_value_is_an_input_where_excel_or_every_read_keeps_it() {
    let cells = rows(&[
        "A1=:2",
        "B1:=A1*10|7",
        "C1:=B1+1",
        "D1:=SUM(A1:C1)",
        "E1:=A1&amp;\"\"",
        "F1:=C1/0",
    ]);
    let with = |calc| Version::of(book(&[("S", &cells)], "", calc));
    let all = |v: &Version| ["A1", "B1", "C1", "D1", "E1", "F1"].map(|c| v.at(c));
    // B1's saved 7 is not what its formula gives: which was taken shows
    let kept = with(KEPT);
    assert_eq!(kept.book.calculation().cache(), Cache::Saved);
    assert_eq!(all(&kept), ["2", "7", "8", "17", "\"2\"", "#DIV/0!"]);
    for calc in [
        r#"<calcPr calcId="191029" calcMode="manual"/>"#,
        r#"<calcPr calcId="124519"/>"#,
    ] {
        assert_eq!(
            all(&with(calc)),
            ["2", "~7", "~8", "~17", "\"2\"", "~#DIV/0!"],
            "{calc}"
        );
    }
    assert_eq!(all(&with(FULL)), ["2", "20", "21", "43", "\"2\"", "#DIV/0!"]);
}

#[test]
fn dates_count_from_the_year_the_workbook_says() {
    let cells = rows(&["A1:=DATE(2026,1,5)", "B1:=YEAR(0)"]);
    for (from, expected) in [("0", ["46027", "1900"]), ("1", ["44565", "1904"])] {
        let calc = format!(r#"<workbookPr date1904="{from}"/>{FULL}"#);
        let version = Version::of(book(&[("S", &cells)], "", &calc));
        assert_eq!(["A1", "B1"].map(|c| version.at(c)), expected);
    }
}

#[test]
fn what_is_not_measured_or_not_one_area_is_not_calculated() {
    let main = rows(&[
        "A1=:2",
        "B1:=[1]Stock!A1",
        "C1:=SUM(S:T!A1)",
        "D1:=Nowhere!A1",
        "E1:=Sales[Qty]",
        "F1:=Sales",
        "G1:=IFERROR(Nope,1)",
        "H1:=T!A1",
        "I1:=T!B1",
        "J1:=IF(TRUE,A1,Nope)",
        "K1:=#N/A",
        "L1:=(A1",
    ]);
    let odd = r#"<sheetData><row r="1"><c r="A1" t="d"><v>2026-01-05</v></c><c r="B1" t="e"><v>#SPILL!</v></c></row></sheetData>"#;
    let version = Version::of(book(&[("S", &main), ("T", odd)], "", FULL));
    for (cell, expected) in [
        ("B1", "unsupported \"[1]Stock\" S!B1"),
        ("C1", "unsupported \"S:T\" S!C1"),
        ("D1", "reference \"Nowhere\" S!D1"),
        ("E1", "#REF!"), // there is no table, as Excel says it
        ("F1", "reference \"Sales\" S!F1"),
        ("G1", "reference \"Nope\" S!G1"),
        ("H1", "unmeasured \"iso_date\" T!A1"),
        ("I1", "unsupported \"#SPILL!\" T!B1"),
        ("J1", "2"),
        ("K1", "#N/A"),
        ("L1", "unreadable \"formula\" S!L1"),
    ] {
        assert_eq!(version.at(cell), expected, "{cell}");
    }
    let cells = rows(&["A1=:2", "B1:=A1+1"]);
    let displayed = r#"<calcPr calcId="191029" fullCalcOnLoad="1" fullPrecision="0"/>"#;
    let displayed = Version::of(book(&[("S", &cells)], "", displayed));
    assert_eq!(displayed.at("B1"), "unsupported \"precision_as_displayed\" S!B1");
    let lotus = format!(r#"<sheetPr transitionEvaluation="1"/>{cells}"#);
    assert_eq!(
        Version::of(book(&[("S", &lotus)], "", FULL)).at("B1"),
        "unsupported \"transition_evaluation\" S!B1"
    );
}

/// Array formulas over `A:B` of each of `rows` rows, a value beside each, and sums of them;
/// the second cell of block `gap` has no saved value.
fn arrays(count: u32, gap: u32) -> String {
    let mut out = String::from("<sheetData>");
    for row in 1..=count {
        let second = if row == gap { "" } else { "<v>2</v>" };
        write!(
            out,
            r#"<row r="{row}"><c r="A{row}"><f t="array" ref="A{row}:B{row}">C{row}:D{row}</f><v>1</v></c><c r="B{row}">{second}</c><c r="C{row}"><v>5</v></c><c r="E{row}"><f>C{row}+1</f></c><c r="F{row}"><f>SUM(A{row}:C{row})</f></c></row>"#
        )
        .unwrap();
    }
    out + "</sheetData>"
}

#[test]
fn the_cells_an_array_formula_fills_are_taken_as_saved_or_not_at_all() {
    let sheet = arrays(5_000, 4_000);
    let kept = Version::of(book(&[("S", &sheet)], "", KEPT));
    assert_eq!(["B7", "E7", "F7", "F5000"].map(|c| kept.at(c)), ["2", "6", "8", "8"]);
    // a block with a cell not saved: none of it, not even the one that is
    assert_eq!(kept.at("F4000"), "unsupported \"array_formula\" S!A4000");
    assert_eq!(kept.at("B4000"), "unsupported \"array_formula\" S!B4000");
    let stale = Version::of(book(&[("S", &sheet)], "", r#"<calcPr calcId="1"/>"#));
    assert_eq!(["B7", "C7", "E7", "F7"].map(|c| stale.at(c)), ["~2", "5", "6", "~8"]);
    let full = Version::of(book(&[("S", &sheet)], "", FULL));
    assert_eq!(full.at("F7"), "unsupported \"array_formula\" S!A7");
    assert_eq!(full.at("E7"), "6");
}

#[test]
fn a_sheet_out_of_order_is_read_as_every_read_reads_it() {
    // rows and cells out of order, a cell twice (the later is kept), one in another's row
    let sheet = r#"<sheetData><row r="3"><c r="B3"><v>30</v></c><c r="A3"><v>3</v></c><c r="C1"><f>SUM(A1:B3)</f></c></row>
<row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>10</v></c><c r="A1"><v>2</v></c></row></sheetData>"#;
    let version = Version::of(book(&[("S", sheet)], "", FULL));
    assert_eq!(["A1", "B1", "C1", "A3"].map(|c| version.at(c)), ["2", "10", "45", "3"]);
}

/// Three sheets of shared and plain formulas that read each other, a circle, and what is not
/// calculated; and every cell of theirs.
fn tangled() -> (Version, Vec<(usize, Cell)>) {
    let mut first = String::from("<sheetData>");
    for row in 1..=300u32 {
        let shared = if row == 1 { r#" ref="B1:B300">A1*2+T!$A$1"# } else { ">" };
        write!(
            first,
            r#"<row r="{row}"><c r="A{row}"><v>{row}</v></c><c r="B{row}"><f t="shared" si="0"{shared}</f></c><c r="C{row}"><f>SUM(B$1:B{row})</f></c><c r="D{row}"><f>IF(A{row}&gt;5,C{row},NOPE(1))&amp;"x"</f></c></row>"#
        )
        .unwrap();
    }
    first.push_str("</sheetData>");
    let second = rows(&[
        "A1:=S!A300",
        "B1:=C1+1",
        "C1:=B1+1",
        "D1:=S!D300",
        "A2:=S!D1",
        "B2:=SUM(S!B1:B300,A1)",
    ]);
    let version = Version::of(book(&[("S", &first), ("T", &second)], "", FULL));
    let mut cells: Vec<_> = (1..=300)
        .flat_map(|row| (1..=4).map(move |column| (0, Cell { row, column })))
        .collect();
    cells.extend((1..=2).flat_map(|row| (1..=4).map(move |column| (1, Cell { row, column }))));
    (version, cells)
}

#[test]
fn a_cell_has_one_value_in_any_order_on_any_thread_and_after_any_stop() {
    let (version, cells) = tangled();
    let all = version.read(&cells);
    assert!(all.iter().filter(|c| c.value.is_ok()).count() > 1_000);
    let again = tangled().0;
    for (at, expected) in cells.iter().zip(&all).rev() {
        assert_eq!(again.read(&[*at]), std::slice::from_ref(expected), "{at:?}");
    }
    let shared = tangled().0;
    std::thread::scope(|scope| {
        for step in [7, 11] {
            let (shared, cells, all) = (&shared, &cells, &all);
            scope.spawn(move || {
                for k in (0..cells.len()).map(|k| k * step % cells.len()) {
                    assert_eq!(shared.read(&[cells[k]])[0], all[k], "{:?}", cells[k]);
                }
            });
        }
    });
    // stopped at each look, also while a sheet is read, then gone on with
    let (stopped, _) = tangled();
    let values = Values::of(&stopped.cache);
    let mut stops = 0;
    for looks in 0.. {
        let cancel = After(AtomicUsize::new(looks));
        match values.read(&stopped.reading(&cancel, Limits::default()), &cells) {
            Err(CalculateError::Stopped(Stopped::Cancelled)) => stops += 1,
            read => {
                assert_eq!(read.unwrap(), all);
                break;
            }
        }
        let at = looks * 37 % cells.len();
        assert_eq!(stopped.read(&[cells[at]])[0], all[at]);
    }
    assert!(stops > 1, "{stops}");
    // no room, or few cells: the same value or the limit, whatever was kept before
    let (small, _) = tangled();
    let values = Values::of(&small.cache);
    let mut limited = 0;
    for (bytes, count) in [(0, u64::MAX), (9_000, u64::MAX), (20_000, 200), (usize::MAX, 50)] {
        for (at, expected) in cells.iter().zip(&all) {
            match values.read(&small.reading(&Never, Limits { cells: count, bytes }), &[*at]) {
                Ok(found) => assert_eq!(found[0], *expected, "{at:?}"),
                Err(why) => {
                    assert_eq!(why, CalculateError::Stopped(Stopped::Limit));
                    limited += 1;
                }
            }
        }
    }
    assert!((1..cells.len() * 4 - 300).contains(&limited), "{limited}");
}

/// Says at its first look that it was reached, then waits to be told, and stops, panics or
/// goes on.
struct Gate {
    reached: mpsc::Sender<()>,
    told: Mutex<mpsc::Receiver<bool>>,
}
impl Cancel for Gate {
    fn is_cancelled(&self) -> bool {
        self.reached.send(()).ok();
        self.told
            .lock()
            .unwrap()
            .recv()
            .map_or(true, |panics| if panics { panic!("made to") } else { true })
    }
}

#[test]
fn a_caller_that_waits_is_let_go_by_a_stop_a_panic_or_its_own_cancel() {
    for panics in [false, true] {
        let (version, cells) = tangled();
        let (reached, at) = mpsc::channel();
        let (tell, told) = mpsc::channel();
        std::thread::scope(|scope| {
            let (version, cells) = (&version, &cells);
            let first = scope.spawn(move || {
                let gate = Gate {
                    reached,
                    told: Mutex::new(told),
                };
                Values::of(&version.cache).read(&version.reading(&gate, Limits::default()), cells)
            });
            at.recv().unwrap(); // the first calculates
            let cancelled = After(AtomicUsize::new(2));
            let waited = Values::of(&version.cache).read(&version.reading(&cancelled, Limits::default()), &cells[..1]);
            assert_eq!(waited, Err(CalculateError::Stopped(Stopped::Cancelled)));
            // while it does, the workbook is read as ever
            assert!(version.book.sheet("S").unwrap().is_some());
            let second = scope.spawn(move || version.read(cells));
            tell.send(panics).unwrap();
            assert_eq!(first.join().is_err(), panics);
            assert_eq!(second.join().unwrap(), tangled().0.read(cells));
        });
    }
}

/// `books`' version with `hidden` sheets withheld and the column `Cost` of `S!A1:B9` hidden.
pub(crate) fn withholding(book: Workbook, hidden: &str, column: bool) -> Version {
    let columns: &[_] = if column { &[(1, false), (2, true)] } else { &[] };
    hiding(book, hidden, "S", (1, 3), columns)
}

/// `book`'s version with `withheld` sheets, and of the table on `sheet` whose header row and last
/// row are `rows` these columns, side by side, hidden or not.
pub(crate) fn hiding(
    book: Workbook,
    withheld: &str,
    sheet: &str,
    rows: (i64, i64),
    columns: &[(u32, bool)],
) -> Version {
    let field = |&(column, hidden): &(u32, bool)| FieldSpec {
        path: String::new(),
        header: None,
        column: Some(column),
        id: None,
        description: None,
        hidden,
        clean: None,
        from_field: None,
    };
    let table = TableSpec {
        path: String::new(),
        name: "Costs".into(),
        sheets: vec![sheet.to_owned()],
        kind: TableType::Rows,
        header_row: rows.0,
        first_row: None,
        last_row: Some(rows.1),
        columns: columns.first().zip(columns.last()).map(|(a, b)| (a.0, b.0)),
        key: None,
        description: None,
        fields: columns.iter().map(field).collect(),
        optional: false,
        header_match: Vec::new(),
        header_within: None,
        capacity: None,
    };
    let sheets = HiddenSheets {
        path: String::new(),
        sheets: vec![withheld.to_owned()],
        optional: true,
    };
    let tables = if columns.is_empty() { Vec::new() } else { vec![table] };
    let (cache, versions) = (SourceCache::default(), Versions::default());
    let on = (&ReadSettings::default(), &cache);
    let made = declare_tables(&book, &tables, &[sheets], on, &versions, &ooxml_base::NeverCancel).unwrap();
    Version {
        book,
        regions: made.regions,
        cache,
        versions,
    }
}

#[test]
fn nothing_is_told_of_a_cell_withheld() {
    let sheet = |cost: &str| {
        rows(&[
            "A1=Item",
            "B1=Cost",
            "D1:=Vault!A1",
            "E1:=D1+1",
            "F1:=E1*2",
            "G1:=SUM(Vault!A1:B2)",
            "H1:=Safe*2",
            "I1:=NOPE(Vault!A1)",
            "J1:=IF(FALSE,Vault!A1,4)",
            "K1:=J1+NOPE(1)",
            "A2=Lamp",
            cost,
            "D2:=B2",
            "E2:=D2&amp;\"\"",
            "F2:=SUM(A2:C2)",
            "G2:=SUM(A2:A3)",
            "H2:=IF(B2=\"\",1,2)",
        ])
    };
    let name = r#"<definedName name="Safe">Vault!$A$1</definedName>"#;
    let made = |cost: &str, vault: &str| {
        let book = book(&[("S", &sheet(cost)), ("Vault", vault)], name, FULL);
        withholding(book, "Vault", true)
    };
    let filled = made("B2=:40", &rows(&["A1=:77", "B1:=S!A1"]));
    let blank = made("C2=:1", "<sheetData/>");
    for version in [&filled, &blank] {
        for (cell, expected) in [
            ("D1", "withheld \"\" S!D1"),
            ("E1", "withheld \"\" S!D1"),
            ("F1", "withheld \"\" S!D1"), // two steps away: the first that reads it, never it
            ("G1", "withheld \"\" S!G1"),
            ("H1", "withheld \"\" S!H1"),
            ("I1", "unknown_function \"\" S!I1"), // its text names the sheet: no name from it
            ("J1", "4"),
            ("K1", "unknown_function \"NOPE\" S!K1"),
            ("B2", "withheld \"\" S!B2"),
            ("D2", "withheld \"\" S!D2"),
            ("E2", "withheld \"\" S!D2"),
            ("F2", "withheld \"\" S!F2"), // an area that meets the column, blank or not
            ("G2", "0"),
            ("H2", "withheld \"\" S!H2"),
        ] {
            assert_eq!(version.at(cell), expected, "{cell}");
        }
    }
}

/// A name's formula and a text are a direct reference's equal in what they tell of a sheet
/// withheld: that it is there, and nothing in it. The cause is the name the cell says.
#[test]
fn a_name_or_a_text_tells_of_a_withheld_sheet_what_a_reference_does() {
    let main = rows(&[
        "A1:=Vault!A1",
        "B1:=INDIRECT(\"Vault!A1\")",
        "C1:=INDIRECT(\"Safe\")",
        "D1:=SUM(Dyn)",
        "E1:=IFERROR(INDIRECT(\"Vault!A\"&amp;ROW()),0)",
        "F1:=Nowhere!A1",
        "G1:=INDIRECT(\"Nowhere!A1\")",
        "H1:=ROW(INDIRECT(\"Vault!A1\"))",
        "I1:=SUM(Odd)",
        "J1:=SUM(Round)",
        "K1:=SUM(Local)",
        "L1=:3",
        "M1:=SUM(Alias)",
        "N1:=SUM(Far)",
    ]);
    let names = "<definedName name=\"Safe\" hidden=\"1\">Vault!$A$1</definedName>\
        <definedName name=\"Dyn\">OFFSET(Vault!$A$1,0,0,2)</definedName>\
        <definedName name=\"Odd\">OFFSET(Vault!$A$1,NOPE(Vault!$A$1),0)</definedName>\
        <definedName name=\"Round\">OFFSET(Round,0,0)</definedName>\
        <definedName name=\"One\">S!$L$1</definedName><definedName name=\"One\" localSheetId=\"0\">S!$A$9</definedName>\
        <definedName name=\"Far\">OFFSET(S!$L$1,NOPE(1),0)</definedName><definedName name=\"Local\">OFFSET(One,0,0)</definedName>\
        <definedName name=\"Alias\">Beside</definedName><definedName name=\"Beside\">OFFSET(S!$K$1,0,1)</definedName>";
    for vault in [rows(&["A1=:77", "A2:=S!A1"]), "<sheetData/>".to_owned()] {
        let made = book(&[("S", &main), ("Vault", &vault)], names, FULL);
        let version = withholding(made, "Vault", false);
        for (cell, expected) in [
            ("A1", "withheld \"\" S!A1"),
            ("B1", "withheld \"\" S!B1"),
            ("C1", "withheld \"\" S!C1"),
            ("D1", "withheld \"\" S!D1"),
            ("E1", "withheld \"\" S!E1"),
            ("F1", "reference \"Nowhere\" S!F1"),
            ("G1", "#REF!"),
            ("H1", "1"),
            ("I1", "unknown_function \"\" S!I1"),
            ("J1", "unreadable \"\" S!J1"),
            ("K1", "reference \"\" S!K1"), // whose `One` it means is not known
            ("M1", "3"),
        ] {
            assert_eq!(version.at(cell), expected, "{cell}");
        }
    }
    let version = Version::of(book(&[("S", &main), ("Vault", "<sheetData/>")], names, FULL));
    for (cell, expected) in [
        ("I1", "unknown_function \"Odd\" S!I1"),
        ("J1", "unreadable \"Round\" S!J1"),
        ("K1", "reference \"Local\" S!K1"),
        ("N1", "unknown_function \"Far\" S!N1"),
    ] {
        assert_eq!(version.at(cell), expected, "{cell}");
    }
}

#[test]
fn a_limit_or_a_cancel_tells_no_hidden_blank_cell_from_a_filled_one() {
    let sheet = |cost: &str| {
        rows(&[
            "A1=Item",
            "B1=Cost",
            "C1:=Vault!A1",
            "D1:=SUM(Vault!A1:B9)",
            "E1:=C1+D1",
            "A2=Lamp",
            cost,
            "C2:=B2",
            "D2:=SUM(A2:C2)",
            "E2:=IF(B2=\"\",1,2)",
            "D3:=COUNTIF(Vault!A1:B9,77)",
            "E3:=COUNTBLANK(B1:B9)",
            "D4:=MATCH(40,B1:B9,0)",
            "E4:=VLOOKUP(\"Lamp\",A1:B9,2,FALSE)",
            "D5:=SUMIF(A1:A9,\"Lamp\",B1)",
            "E5:=ISBLANK(INDEX(A1:B9,2,2))",
            "F9:=SUM(C8:C10)+COUNTBLANK(A8:B8)",
            "C6:=SUMPRODUCT((A1:A9=\"Lamp\")*B1:B9)",
            "D6:=SUMPRODUCT(Vault!A1:B9,Vault!A1:B9)",
            "E6:=MATCH(40,INDEX(B1:B9*1,0),0)",
            "D7:=ROWS(B1:B9*1)",
        ])
    };
    // the row before the last: of a hidden cell alone, of none, or not there
    let last = |sheet: String, row: &str| sheet.replace("<row r=\"9\"", &format!("{row}<row r=\"9\""));
    let filled = r#"<row r="8"><c r="B8"><v>3</v></c></row>"#;
    let hidden = [
        (last(sheet("B2=:40"), filled), rows(&["A1=:77", "B1:=S!A1"])),
        (last(sheet("B2:=A2"), r#"<row r="8"/>"#), rows(&["A1:=B1", "B1=x"])),
        (sheet("B2="), "<sheetData/>".to_owned()),
        (
            last(sheet("B2="), r#"<row r="8"/>"#),
            r#"<sheetData><row r="1"/><row r="5"/></sheetData>"#.to_owned(),
        ),
    ];
    for cell in [
        "C1", "D1", "E1", "B2", "C2", "D2", "E2", "D3", "E3", "D4", "E4", "D5", "E5", "C6", "D6", "E6", "D7", "F9",
    ] {
        // the outcome under each limit: the least that is enough is the count of cells read
        let least = |outcome: &dyn Fn(u64, usize) -> bool| (0..50).find(|n| outcome(*n, usize::try_from(*n).unwrap()));
        let counts = hidden.each_ref().map(|(sheet, vault)| {
            let made = || withholding(book(&[("S", sheet), ("Vault", vault)], "", FULL), "Vault", true);
            let read = |cells: u64, looks: usize| {
                let (version, cancel) = (made(), After(AtomicUsize::new(looks)));
                let limits = Limits {
                    cells,
                    ..Limits::default()
                };
                let asked = [(0, Cell::parse(cell).unwrap())];
                let found = Values::of(&version.cache).read(&version.reading(&cancel, limits), &asked);
                found
                    .map(|f| assert!(shown(&f[0]).starts_with("withheld"), "{cell}"))
                    .is_ok()
            };
            (least(&|n, _| read(n, usize::MAX)), least(&|_, n| read(u64::MAX, n)))
        });
        assert!(counts[0].0.is_some_and(|n| n > 0 || cell == "B2"), "{cell} {counts:?}");
        assert!(counts[0].1.is_some(), "{cell} {counts:?}");
        assert_eq!(counts, [counts[0]; 4], "{cell}");
    }
}

#[test]
fn a_range_over_what_is_not_there_costs_no_walk_over_what_is_beside_it() {
    // each formula's range is longer than the last's and empty: over filled rows, over rows of
    // no cell, and over filled rows with one row out of order
    let count = 10_000;
    let formula = |row: u32| match row % 3 {
        0 => format!("SUM(Z$1:Z{row})"),
        1 => format!("COUNTIF(Y$1:AB{row},1)"),
        _ => format!("Z{row}+COUNTA(XFD$1:XFD{row})"),
    };
    for kind in ["filled", "empty", "tangled"] {
        let mut data = String::from("<sheetData>");
        if kind == "tangled" {
            write!(data, r#"<row r="{}"/>"#, 2 * count + 1).unwrap();
        }
        for row in 1..=count {
            match kind {
                "empty" => write!(data, r#"<row r="{row}"/>"#),
                _ => write!(data, r#"<row r="{row}"><c r="A{row}"><v>{row}</v></c></row>"#),
            }
            .unwrap();
        }
        for row in count + 1..=2 * count {
            let formula = formula(row);
            write!(data, r#"<row r="{row}"><c r="B{row}"><f>{formula}</f></c></row>"#).unwrap();
        }
        let version = Version::of(book(&[("S", &(data + "</sheetData>"))], "", ""));
        let asked: Vec<_> = (count + 1..=2 * count)
            .map(|row| (0, Cell { row, column: 2 }))
            .collect();
        let found = version.read(&asked);
        assert!(found.iter().all(|c| c.value == Ok(Value::Number(0.0))), "{kind}");
    }
}

#[test]
fn a_redacted_term_is_told_by_no_value_and_no_name() {
    let cells = rows(&[
        "A1=Project Heron",
        "B1=Project",
        "C1:=A1",
        "D1:=C1=\"x\"",
        "E1:=B1&amp;\" Heron\"",
        "F1:=B1&amp;\" Her\"&amp;\"on\"",
        "G1:=HERON(1)",
        "H1:=OTHER(1)",
        "I1:=LEN&amp;1",
        "J1:=COUNTA(A1:B1)",
        "K1:=IF(A1=\"Project Her\"&amp;\"on\",1,0)",
    ]);
    let redaction = Redaction::new(vec![Rule::new(&["Heron".to_owned()], "[x]", false).unwrap()]);
    let book = book(&[("S", &cells)], "", FULL).with_redaction(Some(Arc::new(redaction)));
    let version = Version::of(book);
    for (cell, expected) in [
        ("A1", "withheld \"\" S!A1"),
        ("C1", "withheld \"\" S!C1"),
        ("D1", "withheld \"\" S!C1"),
        ("E1", "withheld \"\" S!E1"),
        ("F1", "withheld \"\" S!F1"), // made by the formula
        ("G1", "unknown_function \"\" S!G1"),
        ("H1", "unknown_function \"OTHER\" S!H1"),
        ("J1", "withheld \"\" S!J1"),
        ("K1", "withheld \"\" S!K1"), // the term guessed in pieces is not told right or wrong
    ] {
        assert_eq!(version.at(cell), expected, "{cell}");
    }
    assert!(version.read(&[(0, Cell::parse("C1").unwrap())])[0]
        .value
        .as_ref()
        .is_err_and(|c| c.reason == Reason::Withheld));
}

#[test]
fn two_threads_with_other_decimal_signs_each_read_their_own_answer() {
    let cells = rows(&["A1=:1.5", "B1:=A1&amp;\"x\"", "C1:=B1&amp;\"y\""]);
    let version = Version::of(book(&[("S", &cells)], "", FULL));
    let asked = ["C1", "B1"].map(|c| (0, Cell::parse(c).unwrap()));
    let read = |point| {
        let reading = Reading {
            now: None,
            seen: None,
            host: Host::of(&Locale {
                decimal_separator: if point { '.' } else { ',' },
                ..EN_US
            }),
            ..version.reading(&Never, Limits::default())
        };
        Values::of(&version.cache)
            .read(&reading, &asked)
            .unwrap()
            .iter()
            .map(shown)
            .collect::<Vec<_>>()
    };
    let (with_point, with_comma) = (read(true), read(false));
    assert_eq!(with_point, ["\"1.5xy\"", "\"1.5x\""]);
    assert!(with_comma.iter().all(|v| v.ends_with("S!B1")), "{with_comma:?}");
    std::thread::scope(|scope| {
        for point in [true, false, true, false] {
            let (read, expected) = (&read, if point { &with_point } else { &with_comma });
            scope.spawn(move || (0..200).for_each(|_| assert_eq!(&read(point), expected)));
        }
    });
}

/// A session's budget of so many bytes, and those taken.
struct Budget(usize, AtomicUsize);
impl CacheBudget for Budget {
    fn reserve(&self, bytes: usize) -> bool {
        let more = |used: usize| used.checked_add(bytes).filter(|n| *n <= self.0);
        self.1.try_update(Ordering::Relaxed, Ordering::Relaxed, more).is_ok()
    }
    fn release(&self, bytes: usize) {
        self.1.fetch_sub(bytes, Ordering::Relaxed);
    }
    fn used(&self) -> usize {
        self.1.load(Ordering::Relaxed)
    }
}

#[test]
fn what_there_is_no_room_for_is_let_go_the_oldest_first_and_made_again_the_same() {
    let cells: Vec<String> = (1..=2_000).map(|r| format!("A{r}:=ROW()*{r}")).collect();
    let cells = rows(&cells.iter().map(String::as_str).collect::<Vec<_>>());
    let asked: Vec<_> = (1..=2_000).map(|row| (0, Cell { row, column: 1 })).collect();
    let made = |version: &Version, versions: &Versions, cells| {
        let limits = Limits {
            cells,
            ..Limits::default()
        };
        let reading = Reading {
            now: None,
            seen: None,
            versions,
            ..version.reading(&Never, limits)
        };
        Values::of(&version.cache).read(&reading, &asked)
    };
    let version = || Version::of(book(&[("S", &cells)], "", FULL));
    let kept = |v: &Version, versions: &Versions| made(v, versions, 0).is_ok();
    let one = Arc::new(Budget(usize::MAX, AtomicUsize::new(0)));
    let first = version();
    let expected = made(&first, &Versions::within(one.clone()), 1 << 20).unwrap();
    let bytes = one.used();
    assert!(bytes > 16_000, "{bytes}");
    drop(first);
    assert_eq!(one.used(), 0, "given back");

    // room for two of three, by the session's budget or by the workbook's own limit
    let budget = Arc::new(Budget(bytes * 5 / 2, AtomicUsize::new(0)));
    for versions in [
        Versions::within(budget.clone()),
        Versions::default().at_most(bytes * 5 / 2),
    ] {
        let all = [version(), version(), version()];
        for v in &all {
            assert_eq!(made(v, &versions, 1 << 20).unwrap(), expected);
        }
        assert_eq!([&all[1], &all[2]].map(|v| kept(v, &versions)), [true, true]);
        assert!(!kept(&all[0], &versions), "the oldest is let go");
        assert_eq!(made(&all[0], &versions, 1 << 20).unwrap(), expected, "made again");
    }
    assert_eq!(budget.used(), 0);
    // room for none: every read its own
    let versions = Versions::within(Arc::new(Budget(100, AtomicUsize::new(0))));
    let v = version();
    assert_eq!(made(&v, &versions, 1 << 20).unwrap(), expected);
    assert!(!kept(&v, &versions));
}

#[test]
fn a_read_past_its_limit_serves_those_it_finished() {
    let version = Version::of(book(
        &[(
            "S",
            &rows(&[
                "A1=:2",
                "B1:=A1+1",
                "C1:=SUM(A2:A9)",
                "A2=:1",
                "A3=:1",
                "A4=:1",
                "A5=:1",
            ]),
        )],
        "",
        FULL,
    ));
    let settings = ReadSettings::default();
    let limits = Limits {
        cells: 3,
        ..Limits::default()
    };
    let mut serving = Serving::new(version.reading(&Never, limits), &settings);
    let mut cells = Vec::new();
    let mut keep = |cell| {
        cells.push(cell);
        true
    };
    read_cells(&version.book, &version.book.sheets()[0], &settings, &mut keep).unwrap();
    let mut asked: Vec<_> = cells.iter_mut().filter(|c| Serving::wants(c)).collect();
    let found = serving.serve(asked.iter_mut().map(|c| &mut **c)).unwrap();
    assert_eq!(found, [(1, Unserved::Limit)]);
    assert_eq!(
        (cells[2].issue, &cells[1].v),
        (Some(Issue::NoCachedValue), &CellData::Integer(3))
    );
}

/// The values `version` serves `cells` of [`tangled`], renewing `limits`: each as text.
fn served(version: &Version, limits: Limits, cells: &[(usize, Cell)]) -> Vec<String> {
    let settings = ReadSettings::default();
    let mut read = std::collections::HashMap::new();
    for (place, sheet) in version.book.sheets().iter().enumerate() {
        let mut keep = |cell: ooxml_sheets::cells::TypedCell| {
            read.insert((place, cell.cell), cell);
            true
        };
        read_cells(&version.book, sheet, &settings, &mut keep).unwrap();
    }
    let mut asked: Vec<_> = cells.iter().map(|at| read[at].clone()).collect();
    let mut serving = Serving::new(version.reading(&Never, limits), &settings).renewing();
    let why = serving.serve(&mut asked).unwrap();
    let mut out: Vec<_> = asked.iter().map(|c| format!("{:?}", c.v)).collect();
    for (place, why) in why {
        out[place] = format!("{why:?}");
    }
    out
}

/// Whatever its limits, a renewed read gives a cell what it gives it alone in a version nothing
/// was read of: read first, last or among others, and after others were kept.
#[test]
fn a_renewed_limit_does_not_depend_on_the_other_cells_or_on_what_was_read_before() {
    let cells: Vec<_> = tangled()
        .1
        .into_iter()
        .filter(|(sheet, c)| *sheet == 0 && c.column > 1 && c.row % 7 == 6)
        .collect();
    let few = |cells: u64, bytes| Limits { cells, bytes };
    let mut limited = Vec::new();
    for limits in [
        few(40, 96 << 20),
        few(5_000, 20_000),
        few(u64::MAX, 30_000),
        few(40, 9_000),
    ] {
        let together = served(&tangled().0, limits, &cells);
        let (kept, mut backwards) = (tangled().0, cells.clone());
        backwards.reverse();
        let mut found = served(&kept, limits, &backwards);
        found.reverse();
        assert_eq!(found, together);
        assert_eq!(served(&kept, limits, &cells), together, "again");
        for k in (0..cells.len()).step_by(17).chain([cells.len() - 1]) {
            let alone = served(&tangled().0, limits, &cells[k..=k]);
            assert_eq!(alone[0], together[k], "{:?} {limits:?}", cells[k]);
            assert_eq!(served(&kept, limits, &cells[k..=k])[0], together[k], "{:?}", cells[k]);
        }
        limited.push(together.iter().filter(|v| *v == "Limit").count());
    }
    // cells alone never limit; room does, for some
    assert_eq!(limited[0], 0, "{limited:?}");
    assert!((1..cells.len()).contains(&limited[1]), "{limited:?}");
}

/// A save past its limit leaves out the values it did not reach, the outdated ones taken out, and
/// one cancelled is an error; neither is kept for the next.
#[test]
fn a_save_past_its_limit_has_no_old_value_and_a_cancelled_one_is_none() {
    let cells = |n: u32| {
        let each: Vec<_> = (1..=200)
            .flat_map(|r| [format!("A{r}=:{}", r * n), format!("B{r}:=A{r}*2|{}", r * 2)])
            .collect();
        rows(&each.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let opened = Arc::new(book(&[("S", &cells(1))], "", KEPT));
    let version = Version::of(book(&[("S", &cells(3))], "", FULL));
    version.versions.opened_as(&opened, &SourceCache::default());
    let stored = |package: &ooxml_opc::Package| {
        let read = Workbook::from_package(package.clone()).unwrap();
        let cells = read.stored_cells("xl/worksheets/sheet1.xml").unwrap();
        let of = |cell: &str| cells[&Cell::parse(cell).unwrap()].value.clone();
        (of("B1"), of("B200"))
    };
    for looks in [0, 1, 3] {
        let stopped = saved_values(&version.reading(&After(AtomicUsize::new(looks)), Limits::default()));
        assert!(
            matches!(stopped, Err(CalculateError::Stopped(Stopped::Cancelled))),
            "{stopped:?}"
        );
    }
    let few = Limits {
        cells: 100,
        ..Limits::default()
    };
    let part = saved_values(&version.reading(&Never, few)).unwrap();
    let (first, last) = stored(&part.package.unwrap());
    assert_eq!((first.is_some(), last), (true, None), "never the 400 it held");
    assert_eq!((part.why.entries[0].reason, part.why.old()), ("limit", 0));
    let version = Version::of(book(&[("S", &cells(3))], "", FULL));
    version.versions.opened_as(&opened, &SourceCache::default());
    let whole = saved_values(&version.reading(&Never, Limits::default())).unwrap();
    assert_eq!(whole.why.cells(), 0);
    let shown = |value: Option<ooxml_sheets::Value>| format!("{:?}", value.unwrap());
    let (first, last) = stored(whole.package.as_ref().unwrap());
    assert_eq!(
        (shown(first), shown(last)),
        ("Integer(6.0)".into(), "Integer(1200.0)".into())
    );
    let again = saved_values(&version.reading(&Never, Limits::default())).unwrap();
    assert!(again.package.unwrap().same_parts(whole.package.as_ref().unwrap()));
}
