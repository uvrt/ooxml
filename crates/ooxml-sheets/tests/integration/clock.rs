//! `TODAY` and `NOW` in a workbook's readers ([`ooxml_sheets::calculated`]): which cells of a
//! workbook Excel saved last change with them and which stay (measured: today-excel.json), what
//! a cell says that cannot, and what is calculated again at another moment.

use crate::calculated::{book, rows, withholding, Never, Version, FULL, KEPT};
use ooxml_base::context::Timestamp;
use ooxml_base::LocalMoment;
use ooxml_sheets::book::{Cache, StaleReason};
use ooxml_sheets::calculated::{Limits, Seen, Serving, Unserved, Values};
use ooxml_sheets::cells::{read_cells, CellData, ReadSettings, TypedCell};
use ooxml_sheets::{Cell, Workbook};
use serde_json::Value as Json;
use std::collections::BTreeMap;

/// 24 December 2026, 08:36:07.15 where clocks show two hours more than UTC.
const NOW: LocalMoment = LocalMoment {
    day: 20_811,
    hundredths: 3_096_715,
};
const TODAY: f64 = 46_380.0;
const TOMORROW: LocalMoment = LocalMoment {
    day: 20_812,
    hundredths: 1,
};

fn at(now: Option<LocalMoment>) -> ReadSettings {
    ReadSettings {
        now,
        ..ReadSettings::default()
    }
}

/// Every cell of the first sheet as a read at `now` gives it: its value and what it is worth, or
/// why it has none; and what they rest on.
fn read(version: &Version, now: Option<LocalMoment>, limits: Limits) -> (BTreeMap<String, String>, Seen) {
    let settings = at(now);
    let mut cells: Vec<TypedCell> = Vec::new();
    read_cells(&version.book, &version.book.sheets()[0], &settings, &mut |cell| {
        cells.push(cell);
        true
    })
    .unwrap();
    let seen = Seen::default();
    let mut reading = version.reading(&Never, limits);
    reading.seen = Some(&seen);
    let why = Serving::new(reading, &settings).serve(&mut cells).unwrap();
    let mut out: BTreeMap<String, String> = cells
        .iter()
        .map(|c| {
            let value = match (&c.v, c.serial) {
                (_, Some(serial)) => serial.to_string(),
                (CellData::Integer(n), _) => n.to_string(),
                (CellData::Float(n), _) => n.to_string(),
                (CellData::Text(t), _) => t.clone(),
                (CellData::Bool(b), _) => b.to_string(),
                other => format!("{other:?}"),
            };
            let worth = match c.formula.as_ref().map(|f| f.cache) {
                None | Some(Cache::Saved) => "",
                Some(Cache::Calculated(None)) => " calculated",
                Some(Cache::Calculated(Some(_))) => " calculated of saved",
                Some(Cache::Stale(StaleReason::RestsOnClock)) => " old",
                Some(Cache::Absent) => " absent",
                other => panic!("{other:?}"),
            };
            (
                c.address.rsplit_once('!').unwrap().1.to_owned(),
                format!("{value}{worth}"),
            )
        })
        .collect();
    for (place, why) in why {
        let address = cells[place].address.rsplit_once('!').unwrap().1;
        let why = match why {
            Unserved::Limit => "limit".to_owned(),
            Unserved::Cause(cause) => format!("{} {}", cause.reason.as_str(), cause.name),
            Unserved::Outdated(why) => panic!("no edit was made: {why:?}"),
        };
        *out.get_mut(address).unwrap() += &format!(": {}", why.trim_end());
    }
    (out, seen)
}

fn told(version: &Version, now: Option<LocalMoment>) -> BTreeMap<String, String> {
    read(version, now, Limits::default()).0
}

fn expect(found: &BTreeMap<String, String>, expected: &[(&str, &str)]) {
    for (cell, expected) in expected {
        assert_eq!(found[*cell], *expected, "{cell}");
    }
}

fn kept(cells: &[&str]) -> Version {
    Version::of(book(&[("S", &rows(cells))], "", KEPT))
}

#[test]
fn a_local_moment_is_cut_to_the_hundredth_and_has_the_day_its_clocks_show() {
    let at = |seconds, nanos, offset| LocalMoment::of(Timestamp { seconds, nanos }, offset);
    // 2026-12-24 06:36:07.159 UTC
    let utc = 20_811 * 86_400 + 6 * 3_600 + 36 * 60 + 7;
    assert_eq!(at(utc, 159_999_999, 7_200), NOW);
    assert_eq!(NOW.serial(false), (TODAY, TODAY + 3_096_715.0 / 8_640_000.0));
    assert_eq!(NOW.serial(true).0, TODAY - 1_462.0);
    // the same moment is another day further east or west
    assert_eq!(at(utc, 0, 18 * 3_600).day, 20_812);
    assert_eq!(at(utc, 0, -7 * 3_600).day, 20_810);
    // before 1970
    let before = at(-1, 990_000_000, 0);
    assert_eq!((before.day, before.hundredths), (-1, 8_639_999));
}

/// The workbooks Excel opened again after only their saved values, marks and mode had changed:
/// what rests on the day is as Excel then showed it; what Excel calculated though it rests on
/// neither the day nor the moment keeps its saved value here.
#[test]
fn the_cells_excel_calculates_on_open_change_where_the_day_is_behind_them() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../ooxml-oracle/excel/observations/today-excel.json"
    );
    let measured: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for question in ["kept_automatic", "kept_same_day", "kept_marks_moved", "kept_manual"] {
        let case = &measured["questions"][question];
        let (made, given) = (case["made_by_excel"].as_object().unwrap(), &case["given"]);
        let named = |list: &str, cell: &str| given[list].as_array().unwrap().iter().any(|c| c == cell);
        let mut xml = BTreeMap::from([((1, "D1".to_owned()), "<c r=\"D1\"><v>2</v></c>".to_owned())]);
        for (cell, made) in made {
            let mut text = made.as_str().unwrap().to_owned();
            if named("marks_off", cell) {
                text = text.replace(" ca=\"1\"", "");
            }
            if named("marks_on", cell) {
                text = text.replace("<f>", "<f ca=\"1\">");
            }
            if let Some(value) = given["changed"].get(cell) {
                let (before, after) = text.split_once("<v>").unwrap();
                let after = after.split_once("</v>").unwrap().1;
                text = format!("{before}<v>{value}</v>{after}");
            }
            xml.insert((cell[1..].parse().unwrap(), cell.clone()), text);
        }
        let mut sheet = String::from("<sheetData>");
        for row in 1..=4 {
            let cells = xml
                .iter()
                .filter(|((r, _), _)| *r == row)
                .map(|(_, text)| text.as_str());
            sheet += &format!("<row r=\"{row}\">{}</row>", cells.collect::<String>());
        }
        let other = "<sheetData><row r=\"1\"><c r=\"A1\"><f ca=\"1\">Calc!A1+2</f><v>104</v></c></row></sheetData>";
        let name = r#"<definedName name="Day">TODAY()</definedName>"#;
        let calc = match given["calcPr"].as_str().unwrap() {
            calc if calc.contains("manual") => KEPT.replace("<calcPr ", "<calcPr calcMode=\"manual\" "),
            _ => KEPT.to_owned(),
        };
        let version = Version::of(book(
            &[("Calc", &(sheet + "</sheetData>")), ("Other", other)],
            name,
            &calc,
        ));
        let today = case["local_time"][0].as_f64().unwrap().floor();
        #[allow(clippy::cast_possible_truncation)]
        let day = today as i64 - 25_569;
        let now = Some(LocalMoment { day, hundredths: 1 });
        if question == "kept_manual" {
            assert!(!Serving::calculates(version.book.calculation().cache()));
        }
        let mut same = 0;
        let mut own = Vec::new();
        for cell in made.keys() {
            let excel: f64 = case["shown"][cell].as_str().unwrap().replace(',', ".").parse().unwrap();
            let place = [(0, Cell::parse(cell).unwrap())];
            let mut reading = version.reading(&Never, Limits::default());
            reading.now = now;
            let found = &Values::of(&version.cache).read(&reading, &place).unwrap()[0];
            match &found.value {
                Ok(ooxml_sheets::calculated::Value::Number(n)) if *n == excel => same += 1,
                other => own.push(format!(
                    "{cell} {}",
                    other.as_ref().map_or_else(|c| c.reason.as_str(), |_| "kept")
                )),
            }
        }
        own.sort();
        let expected: (i32, &[&str]) = match question {
            "kept_manual" => (12, &[]),
            "kept_marks_moved" => (7, &["C1 kept", "E1 kept", "G1 kept", "G2 kept", "H1 reference"]),
            _ => (8, &["E1 kept", "G1 kept", "G2 kept", "H1 reference"]),
        };
        assert_eq!(
            (same, own.iter().map(String::as_str).collect::<Vec<_>>().as_slice()),
            expected,
            "{question}"
        );
    }
}

#[test]
fn a_marked_cell_says_nothing_new_unless_the_clock_is_behind_it() {
    let version = kept(&[
        "A1:=!TODAY()|1",
        "B1:=!A1+1|2",
        "C1:=!OFFSET(D1,0,0)|3",
        "D1=:7",
        "E1:=!C1+1|4",
        "F1:=!C1+A1|5",
        "G1:=!FILTER(A1:A1,TRUE)|6",
        "H1:=D1*2|8", // unmarked: saved, whatever it is worth
        "I1:=A1|9",
        "J1:=!B1+1", // no saved value: calculated in any workbook
        "K1:=!RAND()|10",
        "L1:=!SUM(Due[Left])|11",
    ]);
    expect(
        &told(&version, Some(NOW)),
        &[
            ("A1", "46380 calculated"),
            ("B1", "46381 calculated"),
            ("C1", "3"),
            ("E1", "4"),
            ("F1", "46383 calculated of saved"),
            ("G1", "6 old: unknown_function FILTER"),
            ("H1", "8"),
            ("I1", "9"),
            ("J1", "46382 calculated"),
            ("K1", "10"),
            ("L1", "11"),
        ],
    );
    let without = told(&version, None);
    expect(
        &without,
        &[
            ("A1", "1 old: time_zone TODAY"),
            ("B1", "2 old: time_zone TODAY"),
            ("C1", "3"),
            ("E1", "4"),
            ("F1", "5 old: time_zone TODAY"),
            ("G1", "6 old: unknown_function FILTER"),
            ("J1", "(Blank, None) absent: time_zone TODAY"),
        ],
    );
    // a limit before it is known what is behind it: the old value too
    let few = Limits {
        cells: 1,
        ..Limits::default()
    };
    let version = kept(&["A1:=!SUM(B1:B9)|5", "B1:=!TODAY()|1", "B2=:1", "B3=:1"]);
    expect(&read(&version, Some(NOW), few).0, &[("A1", "5 old: limit")]);
}

#[test]
fn an_array_formula_or_a_table_the_day_is_behind_keeps_its_old_value_and_says_so() {
    let array = |text: &str| {
        format!(
            r#"<sheetData><row r="1"><c r="A1"><f t="array" ref="A1:A2" ca="1">{text}</f><v>1</v></c><c r="B1"><f ca="1">SUM(A1:A2)</f><v>2</v></c><c r="C1"><f ca="1">TODAY()</f><v>3</v></c></row><row r="2"><c r="A2"><v>1</v></c></row></sheetData>"#
        )
    };
    for (text, cells) in [
        (
            "TODAY()+D1:D2",
            ["1 old: unsupported array_formula", "2 old: unsupported array_formula"],
        ),
        ("OFFSET(D1,0,0,2)", ["1", "2"]),
    ] {
        let version = Version::of(book(&[("S", &array(text))], "", KEPT));
        expect(
            &told(&version, Some(NOW)),
            &[("A1", cells[0]), ("B1", cells[1]), ("C1", "46380 calculated")],
        );
    }
    let one = array("SUM(C1:C1)").replace("A1:A2\" ca", "A1\" ca");
    let version = Version::of(book(&[("S", &one)], "", KEPT));
    expect(
        &told(&version, Some(NOW)),
        &[("A1", "1 old: unsupported array_formula")],
    );
}

/// A workbook another application saved last shows its saved values until it is edited, the
/// day's too.
#[test]
fn a_workbook_another_application_saved_keeps_its_saved_day() {
    let cells = rows(&["A1:=TODAY()|1", "B1:=!A1+1|2"]);
    let version = |calc| Version::of(book(&[("S", &cells)], "", calc));
    for calc in [
        "",
        r#"<calcPr calcId="124519"/>"#,
        r#"<calcPr calcId="191029" calcMode="manual"/>"#,
    ] {
        let version = version(calc);
        let place = [(0, Cell::parse("B1").unwrap())];
        let mut reading = version.reading(&Never, Limits::default());
        reading.now = Some(NOW);
        let found = &Values::of(&version.cache).read(&reading, &place).unwrap()[0];
        assert_eq!(found.value, Ok(ooxml_sheets::calculated::Value::Number(2.0)), "{calc}");
    }
    let edited = version(FULL); // what any edit makes of it
    expect(
        &told(&edited, Some(NOW)),
        &[("A1", "46380 calculated"), ("B1", "46381 calculated")],
    );
}

#[test]
fn both_functions_count_from_the_year_the_workbook_says() {
    let calc = format!(r#"<workbookPr date1904="1"/>{FULL}"#);
    let cells = rows(&["A1:=TODAY()", "B1:=NOW()-TODAY()", "C1:=INT(NOW())=TODAY()"]);
    let found = told(&Version::of(book(&[("S", &cells)], "", &calc)), Some(NOW));
    expect(&found, &[("A1", "44918 calculated"), ("C1", "true calculated")]);
}

/// How many cells the calculation of `cells` at `now` reads: none for a value kept.
fn spent(version: &Version, now: LocalMoment, cells: &[&str]) -> u64 {
    let places: Vec<_> = cells.iter().map(|c| (0, Cell::parse(c).unwrap())).collect();
    let mut reading = version.reading(&Never, Limits::default());
    reading.now = Some(now);
    Values::of(&version.cache).read_each(&reading, &places).unwrap().1
}

#[test]
fn a_new_moment_leaves_what_does_not_rest_on_it() {
    let cells = rows(&[
        "A1=:2",
        "B1:=SUM(A1:A1)*3",
        "C1:=TODAY()+B1",
        "D1:=NOW()+B1",
        "E1:=B1+1",
    ]);
    let version = Version::of(book(&[("S", &cells)], "", FULL));
    let all = ["B1", "C1", "D1", "E1"];
    let first = spent(&version, NOW, &all);
    let again = spent(&version, NOW, &all);
    let mut later = NOW;
    let (mut counts, mut days) = (Vec::new(), Vec::new());
    for _ in 0..3 {
        later.hundredths += 1;
        counts.push(spent(&version, later, &all));
        days.push(spent(&version, later, &["B1", "C1", "E1"]));
    }
    let tomorrow = spent(&version, TOMORROW, &all);
    // what a new moment makes of D1 (it reads B1), and a new day of C1 too
    assert_eq!((again, counts, days, tomorrow), (0, vec![2; 3], vec![0; 3], 4));
    assert!(first > tomorrow, "{first}");
}

#[test]
fn two_threads_at_two_moments_each_read_their_own() {
    let cells = rows(&["A1:=TODAY()", "B1:=A1+1", "C1:=NOW()*1", "D1:=B1+C1"]);
    let version = Version::of(book(&[("S", &cells)], "", FULL));
    let alone = |now| told(&Version::of(book(&[("S", &cells)], "", FULL)), Some(now));
    std::thread::scope(|scope| {
        for now in [NOW, TOMORROW] {
            let (version, expected) = (&version, alone(now));
            scope.spawn(move || (0..200).for_each(|_| assert_eq!(told(version, Some(now)), expected)));
        }
    });
}

#[test]
fn an_answer_says_what_it_rests_on() {
    let cells = rows(&["A1=:2", "B1:=A1*3", "C1:=TODAY()", "D1:=NOW()"]);
    let version = Version::of(book(&[("S", &cells)], "", FULL));
    let resting = |cells: &[&str]| {
        let seen = Seen::default();
        let places: Vec<_> = cells.iter().map(|c| (0, Cell::parse(c).unwrap())).collect();
        let mut reading = version.reading(&Never, Limits::default());
        (reading.now, reading.seen) = (Some(NOW), Some(&seen));
        Values::of(&version.cache).read(&reading, &places).unwrap();
        seen.resting(Some(NOW))
    };
    let later = LocalMoment { hundredths: 1, ..NOW };
    let holds = |cells: &[&str]| [NOW, later, TOMORROW].map(|now| resting(cells).holds(Some(now)));
    assert_eq!(holds(&["B1"]), [true, true, true]);
    assert_eq!(holds(&["B1", "C1"]), [true, true, false]);
    assert_eq!(holds(&["C1", "D1"]), [true, false, false]);
    assert!(!resting(&["C1"]).holds(None));
}

/// A visible cell that reads a hidden one says `withheld`, whatever that one holds.
#[test]
fn a_hidden_cell_that_asks_for_the_day_is_told_of_by_nothing() {
    let sheet = rows(&[
        "A1:=!Vault!A1|1",
        "B1:=!A1+1|2",
        "C1:=!OFFSET(Vault!A1,0,0)|3",
        "D1:=!TODAY()+Vault!A1|4",
        "E1:=!SUM(Vault!A1:B2)|5",
        "F1:=!OFFSET(H1,0,0)|6",
        "G1:=!TODAY()|7",
    ]);
    let made = |calc: &str, vault: &str| -> Workbook { book(&[("S", &sheet), ("Vault", vault)], "", calc) };
    let hidden = [
        "A1:=!TODAY()|1",
        "A1:=!OFFSET(B9,0,0)|1",
        "A1:=!NOW()|1",
        "A1:=!RAND()|1",
        "B2=:3",
        "A1:=!S!G1|1",
    ];
    for calc in [KEPT, FULL] {
        for now in [None, Some(NOW), Some(TOMORROW)] {
            let mut told_of: Vec<BTreeMap<String, String>> = Vec::new();
            for vault in hidden {
                let version = withholding(made(calc, &rows(&[vault])), "Vault", false);
                let settings = at(now);
                let mut cells = Vec::new();
                read_cells(&version.book, &version.book.sheets()[0], &settings, &mut |cell| {
                    cells.push(cell);
                    true
                })
                .unwrap();
                let reading = version.reading(&Never, Limits::default());
                let why = Serving::new(reading, &settings).serve(&mut cells).unwrap();
                let mut said: BTreeMap<String, String> = cells
                    .iter()
                    .map(|c| (c.address.clone(), format!("{:?}", (&c.v, &c.formula))))
                    .collect();
                for (place, why) in why {
                    said.insert(format!("{} why", cells[place].address), format!("{why:?}"));
                }
                for cell in ["A1", "B1", "E1"] {
                    let why = &said[&format!("S!{cell} why")];
                    assert!(
                        why.contains("Withheld") && !why.contains("Vault"),
                        "{vault} {cell}: {why}"
                    );
                }
                assert!(!said.values().any(|v| v.contains("TimeZone")) || now.is_none());
                told_of.push(said);
            }
            assert!(told_of.windows(2).all(|two| two[0] == two[1]), "{calc} {now:?}");
        }
    }
}
