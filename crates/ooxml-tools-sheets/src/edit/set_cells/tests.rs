// Tests may unwrap and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;

fn refused(given: &Given) -> Option<String> {
    let mut refusals = Refusals::default();
    if value_of(given, &Place::new("Stock", Cell { row: 1, column: 1 }), &mut refusals).is_some() {
        return None;
    }
    let error = refusals.error(|_, _| WayOut::one(Value::from("x"))).unwrap();
    Some(error.to_json()["details"]["code"].as_str().unwrap().to_owned())
}

#[test]
fn counts_are_grouped_by_thousands_as_python_formats_them() {
    assert_eq!(thousands(7), "7");
    assert_eq!(thousands(32_768), "32,768");
    assert_eq!(thousands(1_234_567), "1,234,567");
}

#[test]
fn values_are_checked_for_their_form_before_anything_is_written() {
    assert_eq!(refused(&Given::Inexact).as_deref(), Some("bad_number"));
    assert_eq!(refused(&Given::Text(String::new())).as_deref(), Some("bad_value"));
    assert_eq!(
        refused(&Given::Text("w".repeat(MAX_TEXT + 1))).as_deref(),
        Some("text_too_long")
    );
    // a text XML cannot carry is stored _xHHHH_-escaped, and the stored length counts
    assert_eq!(
        refused(&Given::Text("\u{1}".repeat(MAX_TEXT / 7 + 1))).as_deref(),
        Some("text_too_long")
    );
    assert_eq!(
        refused(&Given::Formula("=SUM(1".into())).as_deref(),
        Some("bad_formula")
    );
    assert_eq!(refused(&Given::Formula("=".into())).as_deref(), Some("bad_formula"));
    assert_eq!(refused(&Given::Text("=literal".into())), None);
    assert_eq!(refused(&Given::Number(42.5)), None);
    assert_eq!(refused(&Given::Blank), None);
}

#[test]
fn a_formula_problem_says_what_is_not_closed() {
    assert_eq!(
        formula_problem("=\"open").as_deref(),
        Some("a string or sheet name is not closed")
    );
    assert_eq!(formula_problem("=T[x").as_deref(), Some("a bracket is not closed"));
    assert_eq!(
        formula_problem("=(1+2))").as_deref(),
        Some("its parentheses do not pair")
    );
    assert_eq!(formula_problem("=SUM(A1:A3)*2"), None);
}

#[test]
fn an_expected_date_is_its_serial_in_either_date_system() {
    assert_eq!(iso_serial("2026-10-20", false), Some(46_315.0));
    assert_eq!(iso_serial("1904-01-02", true), Some(1.0));
    assert_eq!(iso_serial("2026-02-30", false), None);
    assert_eq!(iso_serial("20261020", false), None);
}

#[test]
fn a_held_type_is_worded_with_its_article() {
    assert_eq!(article("blank"), "nothing");
    assert_eq!(article("error"), "an error");
    assert_eq!(article("number"), "a number");
}

#[test]
fn markdown_is_rich_text_where_marked_and_plain_text_otherwise() {
    let mut refusals = Refusals::default();
    let (rich, wrap) = value_of(
        &Given::Markdown("**Total** due\n- *now*".into()),
        &Place::new("S", Cell { row: 1, column: 1 }),
        &mut refusals,
    )
    .unwrap();
    assert!(wrap);
    let Given::Rich(runs) = rich else {
        panic!("rich text expected")
    };
    assert_eq!(plain(&runs), "Total due\n\u{2022} now");
    let (text, wrap) = value_of(
        &Given::Markdown("1. one\n2. two".into()),
        &Place::new("S", Cell { row: 1, column: 1 }),
        &mut refusals,
    )
    .unwrap();
    assert_eq!((text, wrap), (Given::Text("1. one\n2. two".into()), true));
    assert_eq!(refused(&Given::Markdown("   ".into())).as_deref(), Some("bad_value"));
}

#[test]
fn an_escape_spanning_two_runs_has_its_underscore_escaped() {
    let run = |text: &str, bold| Run {
        text: text.into(),
        bold,
        ..Run::default()
    };
    let stored = rich_stored(&[run("a_x00", true), run("41_", false)]);
    assert_eq!(stored[0].text, "a_x005F_x00");
    assert_eq!(stored[1].text, "41_");
    assert_eq!(rich_stored(&[run("plain", true)])[0].text, "plain");
}

/// A made-up block's planned writes (as a block's cells come: row by row, columns in order),
/// on `Sheet1` of a new workbook with a shared-string table: texts (one with a line break,
/// wrapped), numbers, booleans, blanks, formats given, a date's format, now and then a cell in
/// a row written before or a row's cells out of order.
fn block(seed: u64) -> Vec<Planned> {
    let mut state = seed;
    let mut next = move |n: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % n
    };
    let sheet: Arc<str> = Arc::from("Sheet1");
    let part: Arc<str> = Arc::from("xl/worksheets/sheet1.xml");
    let mut out = Vec::new();
    for row in 1..=8u32 {
        let mut columns: Vec<u32> = (1..=6).filter(|_| next(3) != 0).collect();
        if next(6) == 0 {
            columns.reverse();
        }
        for column in columns {
            let (value, wrap) = match next(7) {
                0 => (Given::Blank, false),
                1 => (Given::Text("two\nlines".into()), true),
                2 | 3 => (Given::Text(format!("text {}", next(4))), false),
                4 => (Given::Bool(next(2) == 0), false),
                _ => (
                    Given::Number(f64::from(u32::try_from(next(1000)).unwrap()) / 8.0),
                    false,
                ),
            };
            let format = (next(5) == 0).then_some(NumberFormatRef::Id(SHORT_DATE));
            out.push(Planned {
                shown: Arc::from("Sheet1"),
                sheet: Arc::clone(&sheet),
                part: Arc::clone(&part),
                cell: Cell { row, column },
                value,
                old: "blank",
                style: (next(4) == 0).then(|| u32::try_from(next(2)).unwrap()),
                format,
                wrap,
                release: false,
                new_row: false,
            });
        }
    }
    out
}

/// The parts a writer finishes with, after `before` (cells written first, one at a time),
/// with `planned` written by rows or one cell at a time.
/// How many cells changed, the cells given a fixed height, and every part's bytes.
type Finished = (usize, Vec<usize>, Vec<(String, Vec<u8>)>);

fn written_by(before: &[(u32, u32)], planned: &[Planned], by_rows: bool) -> Finished {
    let bytes = ooxml_sheets::write::blank::blank(None, None, "2026-01-05T09:00:00Z").unwrap();
    let package = ooxml_opc::Package::open(Arc::from(bytes), &ooxml_opc::Limits::default()).unwrap();
    let package = ooxml_sheets::write::with_shared_strings(&package)
        .unwrap()
        .unwrap_or(package);
    let mut writer = WorkbookWriter::for_edit(package).unwrap();
    for &(row, column) in before {
        writer
            .write("Sheet1", Cell { row, column }, &CellWrite::Number(1.0), None)
            .unwrap();
    }
    let (changed, _, fixed) = write_planned(&mut writer, planned, false, by_rows).unwrap();
    let (package, _) = writer.finish_written().unwrap().unwrap();
    let mut names = package.part_names();
    names.sort();
    let parts = names
        .into_iter()
        .map(|n| {
            let bytes = package.read(&n).unwrap().unwrap().to_vec();
            (n, bytes)
        })
        .collect();
    (changed, fixed, parts)
}

#[test]
fn a_block_written_by_rows_equals_it_written_one_cell_at_a_time() {
    for seed in 0..40 {
        let planned = block(seed);
        let before: &[(u32, u32)] = if seed % 2 == 0 { &[(3, 2), (6, 5)] } else { &[] };
        let rows = written_by(before, &planned, true);
        let cells = written_by(before, &planned, false);
        assert!(rows == cells, "seed {seed}: by rows and one at a time differ");
    }
}
