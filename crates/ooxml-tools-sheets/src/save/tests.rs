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
    (
        changed,
        other_cells((opened, head), &Vec::new(), back, &NeverCancel).unwrap(),
    )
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
