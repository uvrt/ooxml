//! The plain pass against the token pass ([`super::quick::agree`]): the same rows, or declined,
//! on made-up sheets written as Excel writes them, as our writer writes them, each form it
//! declines, and random mixes of them.

use super::quick::agree;
use ooxml_xml::Limits;

const ROOT: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="x14ac xr xr2 xr3" xmlns:x14ac="http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac" xmlns:xr="http://schemas.microsoft.com/office/spreadsheetml/2014/revision" xr:uid="{00000000-0001-0000-0000-000000000000}">"#;

/// A made-up sheet part with `rows` between `sheetData`'s tags, written as Excel writes one.
fn sheet(rows: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
{ROOT}<dimension ref="A1:D4"/><sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15" x14ac:dyDescent="0.25"/><cols><col min="1" max="1" width="12.7109375" customWidth="1"/></cols><sheetData>{rows}</sheetData><sheetProtection sheet="1" objects="1"/><mergeCells count="1"><mergeCell ref="C1:D1"/></mergeCells><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#
    )
}

/// Made-up rows as Excel writes them: shared strings, styles, spans, a formula, an array
/// formula and its block, an inline string, an empty styled cell.
const EXCEL_ROWS: &str = concat!(
    r#"<row r="1" spans="1:4" x14ac:dyDescent="0.25"><c r="A1" s="1" t="s"><v>0</v></c><c r="B1" s="1" t="s"><v>1</v></c><c r="C1" s="2"/></row>"#,
    r#"<row r="2" spans="1:4" ht="18" customHeight="1" x14ac:dyDescent="0.3"><c r="A2" t="s"><v>2</v></c><c r="B2"><v>12.5</v></c><c r="C2"><f>B2*2</f><v>25</v></c></row>"#,
    r#"<row r="3" spans="1:4" x14ac:dyDescent="0.25"><c r="A3" t="inlineStr"><is><t>made-up &amp; &lt;item&gt; "q"</t></is></c><c r="D3"><f t="array" ref="D3:D4">TRANSPOSE(B2:C2)</f><v>12.5</v></c></row>"#,
    r#"<row r="4" spans="1:4" x14ac:dyDescent="0.25"><c r="D4"><v>25</v></c><c r="E4" t="str"><f t="shared" ref="E4:E5" si="0">D4&amp;"x"</f><v>25x</v></c></row>"#,
    r#"<row r="7" spans="1:4" hidden="1" x14ac:dyDescent="0.25"/>"#,
);

#[test]
fn excel_rows_take_the_plain_pass_and_find_what_the_token_pass_finds() {
    let text = sheet(EXCEL_ROWS);
    assert_eq!(agree(text.as_bytes(), &Limits::default(), 4), Ok(true));
    // the same with a byte-order mark, text between the rows and no declaration
    let spaced = format!(
        "\u{feff}{}",
        sheet(&EXCEL_ROWS.replace("</row>", "</row>\n")).replacen(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n",
            "",
            1
        )
    );
    assert_eq!(agree(spaced.as_bytes(), &Limits::default(), 4), Ok(true));
    // a cell without its r, and an empty sheetData written with an end tag
    let unnumbered =
        sheet(r#"<row r="1"><c><v>1</v></c><c t="s"><v>0</v></c><c r="F1"><f t="array">1</f><v>1</v></c></row>"#);
    assert_eq!(agree(unnumbered.as_bytes(), &Limits::default(), 4), Ok(true));
    assert_eq!(agree(sheet("").as_bytes(), &Limits::default(), 4), Ok(true));
}

/// The store the plain pass makes of `rows`'s cells: how many cells, or `None`.
fn filled(rows: &str) -> Option<usize> {
    let text: std::sync::Arc<[u8]> = sheet(rows).into_bytes().into();
    assert_eq!(agree(&text, &Limits::default(), 4), Ok(true), "{rows}");
    let source = Box::new(std::io::Cursor::new(std::sync::Arc::clone(&text)));
    let backing = super::rows::Backing::Held(text);
    let (_, store) = super::quick::rows(source, backing, &Limits::default(), Some("sheet")).unwrap();
    store.map(|store| store.held().cells)
}

#[test]
fn the_plain_pass_keeps_the_cells_a_read_finds() {
    assert_eq!(filled(EXCEL_ROWS), Some(10));
    assert_eq!(filled(""), Some(0));
    // written less plainly than Excel does, and still plain
    let odd = [
        r#"<row r="02" ht="0" customHeight="1"><c><v/></c><c t="inlineStr"><is/></c><c r="$D$3" s="-1" t="n"/></row>"#,
        r#"<row r="8" hidden="true"><c r="A8" s="99999999999"><v>1</v><v>a &amp; b</v></c></row>"#,
        r#"<row r="9"><other><c r="B9"><v>7</v></c></other><c t="inlineStr"><v>1</v><is><t xml:space="preserve"> x </t></is><extLst><ext><v>2</v></ext></extLst></c></row>"#,
        r#"<row r="10"><c r="B10"><f ca="1" t="dataTable" ref="B10:C11" r1="A1" dt2D="1"/><v>3</v></c><c r="C10"><f>1</f><f t="shared" si="4"/></c></row>"#,
    ];
    for row in odd {
        assert!(filled(row).is_some(), "{row}");
    }
    assert_eq!(filled(&odd.concat()), Some(7));
    // over several blocks, each of other cells than the last
    let many: String = (1..=3_000)
        .map(|r| match r % 5 {
            0 => format!(r#"<row r="{r}"/>"#),
            1 => format!(
                r#"<row r="{r}"><c r="A{r}" t="s"><v>{}</v></c><c r="C{r}"><f>A{r}*2</f><v>{r}</v></c></row>"#,
                r % 3
            ),
            _ => format!(r#"<row r="{r}"><c r="B{r}" t="str"><f>"&lt;{r}&gt;"</f><v>&lt;{r}&gt;</v></c></row>"#),
        })
        .collect();
    assert_eq!(filled(&many), Some(3_000));
}

#[test]
fn the_plain_pass_keeps_no_cells_it_would_read_another_way() {
    for cell in [
        r#"<c r="A1" t="inlineStr"><is><r><t>a</t></r><r><t>b</t></r></is></c>"#,
        r#"<c r="A1" t="inlineStr"><is><t>a</t><t>b</t></is></c>"#,
        r#"<c r="A1" t="inlineStr"><is>a</is></c>"#,
        r#"<c r="A1"><v><b/></v></c>"#,
        r#"<c r="A1"><f><b/></f></c>"#,
        r#"<c r="A1" s="&amp;1"/>"#,
        r#"<c r="A1"><f t="shared" si="&quot;1"/></c>"#,
    ] {
        assert_eq!(filled(&format!(r#"<row r="1">{cell}</row>"#)), None, "{cell}");
    }
    assert_eq!(filled(r#"<row r="1" ht="&amp;"/>"#), None);
}

#[test]
fn our_writers_rows_take_the_plain_pass() {
    let book = crate::NewBook {
        sheet: "Stock".into(),
        rows: (1..=50)
            .map(|r| {
                let text = crate::NewCell {
                    column: 1,
                    value: crate::NewValue::Text(format!("made-up item {r} & co")),
                    style: 0,
                };
                let number = crate::NewCell {
                    column: 3,
                    value: crate::NewValue::Number(f64::from(r) / 4.0),
                    style: 0,
                };
                (r, vec![text, number])
            })
            .collect(),
        dimension: "A1:C50".into(),
        formats: Vec::new(),
    }
    .write()
    .unwrap();
    let package = ooxml_opc::Package::open(std::sync::Arc::from(book), &ooxml_opc::Limits::default()).unwrap();
    let part = package
        .part_names()
        .into_iter()
        .find(|p| p.contains("worksheets/"))
        .unwrap();
    let text = package.read_saved(&part).unwrap().unwrap();
    assert_eq!(agree(&text, &Limits::default(), 4), Ok(true));
}

/// Rows the plain pass declines, each still read by the token pass as today.
const DECLINED: [&str; 18] = [
    r#"<row r='1'><c r="A1"><v>1</v></c></row>"#,
    r#"<row r="1"><c r="A1"><v><![CDATA[1]]></v></c></row>"#,
    r#"<row r="1"><c r="A1"><v>&#49;</v></c></row>"#,
    r#"<row r="1"><c r="A1"></c></row>"#,
    r#"<row r="1"> <c r="A1"><v>1</v></c></row>"#,
    r#"<row r="1"/><!-- a note --><row r="2"/>"#,
    r#"<row r="1"><x14ac:c r="A1"/></row>"#,
    r#"<row r="1" zz:a="1"><c r="A1"/></row>"#,
    r#"<row r="1" xmlns:q="u"><c r="A1"/></row>"#,
    r#"<row r="2"/><row r="1"/>"#,
    r#"<row/>"#,
    r#"<row r="1"><c r="1A"><v>1</v></c></row>"#,
    r#"<row r="&#49;"><c r="A1"/></row>"#,
    r#"<row r="1"><c r="A1" /></row>"#,
    r#"<other/>"#,
    r#"<row r="1"><c r="A1"><v>1&gt;0</v><v>2</v></c><c r="A1" r="A1"/></row>"#,
    "<row r=\"1\"><c r=\"A1\"><v>1\r\n</v></c></row>",
    r#"<row r="1"><c r="A1"><is><t>a</t>b</is></c></row>"#,
];

#[test]
fn what_is_not_plain_is_declined() {
    for rows in DECLINED {
        assert_eq!(
            agree(sheet(rows).as_bytes(), &Limits::default(), 4),
            Ok(false),
            "{rows}"
        );
    }
    let long = format!(r#"<row r="1"/>{}<row r="2"/>"#, " ".repeat(5000));
    let around = [
        format!(r#"{ROOT}<sheetData/></worksheet>"#),
        format!(r#"{ROOT}<sheetData x="1"><row r="1"/></sheetData></worksheet>"#),
        format!(r#"{ROOT}<!-- <sheetData> --><sheetData><row r="1"/></sheetData></worksheet>"#),
        format!(r#"{ROOT}<extLst><sheetData><row r="1"/></sheetData></extLst><sheetData/></worksheet>"#),
        format!(r#"<?xml version="1.0" encoding="US-ASCII"?>{ROOT}<sheetData><row r="1"/></sheetData></worksheet>"#),
        sheet(&long),
    ];
    for text in around {
        assert_eq!(agree(text.as_bytes(), &Limits::default(), 4), Ok(false), "{text}");
    }
    // within limits tighter than the part needs: declined, the token pass's to refuse
    let tight = Limits {
        max_nodes: 40,
        ..Limits::default()
    };
    assert_eq!(agree(sheet(EXCEL_ROWS).as_bytes(), &tight, 4), Ok(false));
}

/// The plain pass counts the part's nodes as the scanner does: at every node limit around the
/// part's count, it declines or finds what the token pass finds (never a part the token pass
/// refuses as too large).
#[test]
fn near_the_node_limit_the_passes_agree_or_decline() {
    let text = sheet(EXCEL_ROWS);
    let (mut took, mut declined) = (0, 0);
    for max_nodes in 1..240 {
        let limits = Limits {
            max_nodes,
            ..Limits::default()
        };
        match agree(text.as_bytes(), &limits, 4) {
            Ok(true) => took += 1,
            Ok(false) => declined += 1,
            Err(difference) => panic!("max_nodes {max_nodes}: {difference}"),
        }
    }
    assert!(took > 0 && declined > 0, "{took} {declined}");
}

/// Made-up rows of cells whose values a whole pass weighs for the used range and the missing
/// strings: each kind with and without a value, shared strings past a short table's end or
/// naming none, escapes in values, cells off the grid or without `r`, `v` and `is` twice.
const CELLS: &[&str] = &[
    r#"<row r="1"><c r="A1" t="b"><v>true</v></c><c r="B1" t="b"><v>2</v></c><c r="C1" t="e"><v> </v></c><c r="D1" t="e"><v>#N/A</v></c></row>"#,
    r#"<row r="2"><c r="F2" t="d"><v>2026-12-21</v></c><c r="G2" t="d"><v>made-up</v></c><c r="H2"><v></v></c><c r="I2"><v/></c></row>"#,
    r#"<row r="3"><c r="B3" t="s"><v>7</v></c><c r="C3" t="s"><v>x</v></c><c r="D3" t="s"><f>A1</f><v>9</v></c><c r="E3" t="s"/></row>"#,
    r#"<row r="4"><c t="inlineStr"/><c t="inlineStr"><v>1</v></c><c t="inlineStr"><is><t>a</t></is></c><c r="Q4" t="str"/></row>"#,
    r#"<row r="5"><c r="C5"><v>&#13;12&#13;</v></c><c r="D5" t="str"><v>&amp;</v></c><c r="E5"><v>1</v><v>x</v></c></row>"#,
    r#"<row r="6"><c r="XFE6"><v>1</v></c><c r="A1048577"><v>1</v></c><c r="B6" t=""><v>3</v></c><c r="C6" t="s"><v> 2 </v></c></row>"#,
    r#"<row r="8"><c r="K8"><x><v>1</v></x></c><c r="L8"><is/><v>1</v></c><c r="M8" t="inlineStr"><v>1</v><is/></c></row>"#,
    r#"<row r="11"><c r="AA11" t="s"><v>0</v></c></row>"#,
];

#[test]
fn random_mixes_agree_or_decline() {
    let blocks: Vec<&str> = EXCEL_ROWS
        .split_inclusive("</row>")
        .chain(DECLINED.iter().copied())
        .chain([
            "\n",
            " ",
            "<row r=\"9\"><c r=\"Z9\"><f t=\"array\" ref=\"Z9:Z12\">1</f></c></row>",
        ])
        .chain(CELLS.iter().copied())
        .collect();
    let mut seed: u64 = 0x5eed;
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(seed >> 33).unwrap_or(0) % n
    };
    let (mut took, mut declined) = (0, 0);
    for _ in 0..400 {
        let count = next(6);
        let mut rows = String::new();
        let mut number = 0;
        for _ in 0..count {
            number += 1 + next(3);
            let block = blocks[next(blocks.len())];
            // renumber a row so most mixes stay ascending
            rows.push_str(&block.replacen(" r=\"", &format!(" r=\"{number}\" x=\""), usize::from(next(2) == 0)));
        }
        match agree(sheet(&rows).as_bytes(), &Limits::default(), next(8)) {
            Ok(true) => took += 1,
            Ok(false) => declined += 1,
            Err(difference) => panic!("{rows}\n{difference}"),
        }
    }
    assert!(took > 20 && declined > 20, "{took} {declined}");
}

/// A made-up one-sheet book whose sheet part is `text`, as stored (opened from its bytes).
fn stored_book(text: &str) -> (ooxml_opc::Package, String) {
    let made = crate::NewBook {
        sheet: "Data".into(),
        rows: vec![(1, Vec::new())],
        dimension: String::new(),
        formats: Vec::new(),
    }
    .write()
    .unwrap();
    let limits = ooxml_opc::Limits::default();
    let package = ooxml_opc::Package::open(std::sync::Arc::from(made), &limits).unwrap();
    let part = package
        .part_names()
        .into_iter()
        .find(|p| p.contains("worksheets/"))
        .unwrap();
    let put = package.with_bytes(&part, std::sync::Arc::from(text.as_bytes()));
    let stored = ooxml_opc::Package::open(std::sync::Arc::from(put.save().unwrap()), &limits).unwrap();
    (stored, part)
}

#[test]
fn a_writer_reads_its_write_facts_from_the_skeleton_and_the_pass() {
    use crate::cells::ReadSettings;
    use crate::source::SourceCache;
    use crate::write::{WorkbookWriter, WriteFacts};
    let (package, part) = stored_book(&sheet(EXCEL_ROWS));
    let workbook = crate::Workbook::from_package(package.clone()).unwrap();
    let entry = &workbook.sheets()[0];
    let settings = ReadSettings::default();
    let whole = crate::cells::sheet_facts(&workbook, entry, &settings).unwrap();
    assert!(whole.protected && !whole.merges.is_empty() && !whole.arrays.is_empty());
    let sources = SourceCache::default();
    let mut writer = WorkbookWriter::for_edit(package.clone()).unwrap();
    let facts = writer
        .write_facts(&entry.name, &sources, &workbook, entry, &settings)
        .unwrap();
    // the facts a whole pass gives, though no whole pass ran: the rows kept; the whole facts
    // not told (the book has no shared strings: cells name items past the table's end)
    assert_eq!(facts, WriteFacts::of(&whole));
    assert!(whole.strings_missing && sources.facts_kept(entry).is_none());
    assert!(sources.rows().of(workbook.package(), &part).is_some());
    // a second writer of the version (a call refused after the pass) opens from the rows kept
    let mut again = WorkbookWriter::for_edit(package).unwrap();
    let rows = sources.rows().of(workbook.package(), &part).unwrap();
    assert_eq!(
        again
            .write_facts(&entry.name, &sources, &workbook, entry, &settings)
            .unwrap(),
        facts
    );
    assert!(sources
        .rows()
        .of(workbook.package(), &part)
        .unwrap()
        .children
        .ptr_eq(&rows.children));
}

#[test]
fn a_writer_tells_the_whole_facts_from_the_pass_and_keeps_them() {
    use crate::cells::ReadSettings;
    use crate::source::SourceCache;
    use crate::write::{WorkbookWriter, WriteFacts};
    let rows = EXCEL_ROWS.replace(r#" t="s""#, "")
        + r#"<row r="20"><c r="A20" t="b"><v>true</v></c><c r="F20" t="e"><v>#N/A</v></c></row>"#;
    let more: String = (21..=2_000)
        .map(|r| format!(r#"<row r="{r}"><c r="A{r}"/></row>"#))
        .collect();
    let rows = rows + &more;
    let (package, part) = stored_book(&sheet(&rows));
    let workbook = crate::Workbook::from_package(package.clone()).unwrap();
    let entry = &workbook.sheets()[0];
    let settings = ReadSettings::default();
    let whole = crate::cells::sheet_facts(&workbook, entry, &settings).unwrap();
    assert!(whole.used.is_some() && !whole.strings_missing);
    let sources = SourceCache::default();
    let first = workbook.store(&part).unwrap().unwrap();
    first.items_from(0, false, &mut |_| false).unwrap();
    assert!(workbook.lacks_store(workbook.package(), &part));
    let mut writer = WorkbookWriter::for_edit(package).unwrap();
    let facts = writer
        .write_facts(&entry.name, &sources, &workbook, entry, &settings)
        .unwrap();
    // and the cells, for the version a write makes; a store read in part gives way to them
    assert!(!workbook.lacks_store(workbook.package(), &part));
    assert_eq!(workbook.held_cells().cells, 12 + 1_980);
    // told from the pass that found the rows, and kept: for the version's reads, and to carry
    // to the version a write makes
    assert_eq!(facts, WriteFacts::of(&whole));
    assert_eq!(sources.facts_kept(entry).as_deref(), Some(&whole));
    assert!(sources.rows().of(workbook.package(), &part).is_some());
}
