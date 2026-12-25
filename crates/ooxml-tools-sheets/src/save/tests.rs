use super::*;

struct NeverCancel;
impl Cancel for NeverCancel {
    fn is_cancelled(&self) -> bool {
        false
    }
}

const BOOK: &[u8] = include_bytes!("../../../ooxml-sheets/src/write/golden/chart_column.xlsx");
const SHEET: &str = "xl/worksheets/sheet1.xml";

fn book() -> Workbook {
    Workbook::open(Arc::from(BOOK), &Limits::default()).unwrap()
}

/// The book with its first sheet's XML changed by `edits` (each a text and its replacement).
fn edited(edits: &[(&str, &str)]) -> Workbook {
    let package = Package::open(Arc::from(BOOK), &Limits::default()).unwrap();
    let mut xml = String::from_utf8(package.read_owned(SHEET).unwrap().unwrap()).unwrap();
    for (from, to) in edits {
        assert!(xml.contains(from), "{from}");
        xml = xml.replacen(from, to, 1);
    }
    let package = package.with_bytes(SHEET, Arc::from(xml.into_bytes()));
    Workbook::from_package(package).unwrap()
}

/// How many cells changed, and those `back` holds otherwise than `head`.
fn read_back(opened: &Workbook, head: &Workbook, back: &Workbook) -> (usize, Vec<String>) {
    let changed = net_change(opened, head, &NeverCancel).unwrap();
    let other = other_cells((opened, head), &Vec::new(), back, &NeverCancel);
    (changed, other.unwrap())
}

/// B2's value, B3's format and C4 removed, D4 added as a formula: four cells differ.
const CHANGES: [(&str, &str); 4] = [
    (r#"<c r="B2" s="1"><v>1</v></c>"#, r#"<c r="B2" s="1"><v>9</v></c>"#),
    (r#"<c r="B3" s="1">"#, r#"<c r="B3">"#),
    (
        r#"<c r="C4" s="1"><v>5</v></c>"#,
        r#"<c r="D4"><f>B2*2</f><v>18</v></c>"#,
    ),
    ("<dimension ref=\"A1:C4\"/>", "<dimension ref=\"A1:D4\"/>"),
];

#[test]
fn the_net_change_is_every_cell_added_changed_or_removed_and_each_must_read_back() {
    let (opened, head) = (book(), edited(&CHANGES));
    let back = edited(&CHANGES);
    assert_eq!(read_back(&opened, &head, &back), (4, Vec::new()));
    // a file that kept none of them lists each, in cell order
    let (verified, wrong) = read_back(&opened, &head, &book());
    assert_eq!(
        (verified, wrong),
        (
            4,
            vec![
                "Sheet1!B2".into(),
                "Sheet1!B3".into(),
                "Sheet1!C4".into(),
                "Sheet1!D4".into()
            ]
        )
    );
    // one value not as written
    let off = edited(&[CHANGES[0], CHANGES[1], CHANGES[2], (r#"<v>9</v>"#, r#"<v>8</v>"#)]);
    assert_eq!(read_back(&opened, &head, &off), (4, vec!["Sheet1!B2".to_owned()]));
    // nothing changed: nothing to read back
    assert_eq!(read_back(&opened, &book(), &book()), (0, Vec::new()));
}

#[test]
fn sizes_are_grouped_as_python_groups_them() {
    assert_eq!(grouped(7), "7");
    assert_eq!(grouped(2_346), "2,346");
    assert_eq!(grouped(1_234_567), "1,234,567");
}

/// A save of a version edited so that a formula has another value and a shared string goes, checked;
/// then a file with one fault in it, as a writer that errs would make it.
#[test]
fn a_file_not_as_the_version_and_the_calculation_have_it_fails_the_save() {
    let formula = |b2: &'static str, saved: &'static str| {
        [
            (r#"<c r="B2" s="1"><v>1</v></c>"#, b2),
            (r#"<v>3</v></c></row><row r="3">"#, saved),
        ]
    };
    let asks = |book: &Workbook| {
        let package = book.package();
        let text = |part: &str| String::from_utf8(package.read_owned(part).unwrap().unwrap()).unwrap();
        let main = text("xl/workbook.xml").replace("</sheets>", r#"</sheets><calcPr fullCalcOnLoad="1"/>"#);
        let strings = text("xl/sharedStrings.xml"); // put in place, as an edit does
        let package = package.with_bytes("xl/workbook.xml", main.into_bytes().into());
        let package = package.with_bytes("xl/sharedStrings.xml", strings.into_bytes().into());
        Arc::new(Workbook::from_package(package).unwrap())
    };
    const D2: &str = r#"<v>3</v></c><c r="D2" t="s"><f>B2*2</f><v>1</v></c></row><row r="3">"#;
    let before = formula(r#"<c r="B2" s="1"><v>1</v></c>"#, D2);
    let mut after = formula(r#"<c r="B2" s="1"><v>9</v></c>"#, D2).to_vec();
    after.push((r#"<c r="B1" t="s"><v>0</v></c>"#, r#"<c r="B1"><v>7</v></c>"#));
    let (opened, head) = (asks(&edited(&before)), asks(&edited(&after)));
    let regions = ooxml_sheets::source::Regions::of(&head).unwrap();
    let versions = ooxml_sheets::calculated::Versions::default();
    let sources = ooxml_sheets::source::SourceCache::default();
    versions.opened_as(&opened, &sources);
    let call = BookCall {
        book: &head,
        regions: &regions,
        sources: &ooxml_sheets::source::SourceCache::default(),
        versions: &versions,
        cancel: &NeverCancel,
        seen: &ooxml_sheets::calculated::Seen::default(),
        settings: &ooxml_sheets::cells::ReadSettings::default(),
        limits: &ooxml_tools::Limits::DEFAULT,
        noted: &crate::Noted::default(),
        doc: "d1",
        version: 1,
        name: "book.xlsx",
        policies: &[],
        tool: "save_document",
        arguments: &Map::new(),
        datasets: None,
        others: &[],
        editor: None,
        opened: Some(&opened),
        office: ooxml_fonts::testing::repo_office(),
    };
    let saved = call.tables().saved().unwrap();
    let written = saved.package.clone().unwrap();
    let sheet = String::from_utf8(written.read_owned(SHEET).unwrap().unwrap()).unwrap();
    // the string of B1 gone, so every other index one less; the formula's cell no string
    assert!(sheet.contains(r#"<c r="D2"><f>B2*2</f><v>18</v></c>"#), "{sheet}");
    let checked = |sheet: &str| {
        let package = written.with_bytes(SHEET, Arc::from(sheet.as_bytes()));
        verify(&call, &saved, &package.save().unwrap(), "xlsx")
    };
    assert_eq!(checked(&sheet).unwrap(), 2);
    let c1 = r#"<c r="C1" t="s"><v>0</v></c>"#;
    let row = &sheet[sheet.find(r#"<row r="3">"#).unwrap()..sheet.find(r#"<row r="4">"#).unwrap()];
    for (from, to, cell) in [
        ("<v>18</v>", "<v>19</v>", "Sheet1!D2"),
        ("<v>18</v>", "", "Sheet1!D2"),
        ("<f>B2*2</f>", "<f>B2*3</f>", "Sheet1!D2"),
        (c1, r#"<c r="C1" t="s"><v>1</v></c>"#, "Sheet1!C1"),
        (row, "", "Sheet1!A3"),
    ] {
        assert!(sheet.contains(from), "{from}: {sheet}");
        let error = format!("{:?}", checked(&sheet.replacen(from, to, 1)).unwrap_err());
        assert!(error.contains("readback") && error.contains(cell), "{error}");
    }
}
