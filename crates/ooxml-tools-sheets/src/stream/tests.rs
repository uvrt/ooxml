//! The workbook stream on made-up workbooks, made here: chunks and whole reading agree; values
//! shown as the readers show them; the header row; merged areas; hidden sheets labelled; a
//! wider window starting a new table; runs of identical rows written once; pictures and charts listed with their records; the
//! descriptions answered in order and out of order; the package's refusals.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::expect_used)]

use super::*;
use ooxml_base::supply::Request;
use ooxml_numfmt::EN_US;
use ooxml_opc::{Limits, CONTENT_TYPES_PART};
use ooxml_sheets::cells::read_cells;
use ooxml_zip::{InMemory, Method, NewEntry, Writer};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Styles: 0 General, 1 a date (14), 2 a percent (10), 3 currency (164), 4 text (49).
const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="2"><numFmt numFmtId="164" formatCode="&quot;$&quot;#,##0.00"/><numFmt numFmtId="165" formatCode="?/????????????????????????????????????????????????????????????????"/></numFmts><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="6"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="10" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="49" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="165" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs></styleSheet>"#;

const CHART: &str = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Sales</c:v></c:tx><c:cat><c:strRef><c:f>Data!$A$2:$A$3</c:f><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt></c:strCache></c:strRef></c:cat></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;

/// A made-up sheet: its name, state, `dimension`, rows (`sheetData`'s children), what follows
/// `sheetData`, and its drawing.
#[derive(Default, Clone)]
struct Spec {
    name: &'static str,
    state: Option<&'static str>,
    dimension: Option<String>,
    rows: String,
    after: &'static str,
    drawing: Option<String>,
}

/// A row of inline-string and number cells (`"=5"`: the number 5; `"s:3"`: shared string 3).
fn row(number: u32, cells: &[&str]) -> String {
    let mut out = format!(r#"<row r="{number}">"#);
    for (k, value) in cells.iter().enumerate() {
        let at = format!("{}{number}", column_letters(u32::try_from(k).unwrap() + 1).unwrap());
        match *value {
            "" => {}
            v if v.starts_with('=') => out.push_str(&format!(r#"<c r="{at}"><v>{}</v></c>"#, &v[1..])),
            v if v.starts_with("s:") => out.push_str(&format!(r#"<c r="{at}" t="s"><v>{}</v></c>"#, &v[2..])),
            v => out.push_str(&format!(r#"<c r="{at}" t="inlineStr"><is><t>{v}</t></is></c>"#)),
        }
    }
    out + "</row>"
}

fn book(sheets: &[Spec], strings: &[&str]) -> Vec<u8> {
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut types = String::from(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#,
    );
    let (mut list, mut rels) = (String::new(), String::new());
    for (k, sheet) in sheets.iter().enumerate() {
        let n = k + 1;
        let state = sheet.state.map(|s| format!(r#" state="{s}""#)).unwrap_or_default();
        list.push_str(&format!(
            r#"<sheet name="{}" sheetId="{n}"{state} r:id="rId{n}"/>"#,
            sheet.name
        ));
        rels.push_str(&format!(
            r#"<Relationship Id="rId{n}" Type="{R}/worksheet" Target="worksheets/sheet{n}.xml"/>"#
        ));
        types.push_str(&format!(r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
        let dimension = sheet
            .dimension
            .as_ref()
            .map(|d| format!(r#"<dimension ref="{d}"/>"#))
            .unwrap_or_default();
        let drawing_ref = if sheet.drawing.is_some() {
            r#"<drawing r:id="rIdD"/>"#
        } else {
            ""
        };
        parts.push((
            format!("xl/worksheets/sheet{n}.xml"),
            format!(
                r#"<worksheet xmlns="{MAIN}" xmlns:r="{R}">{dimension}<sheetData>{}</sheetData>{}{drawing_ref}</worksheet>"#,
                sheet.rows, sheet.after
            )
            .into_bytes(),
        ));
        if let Some(drawing) = &sheet.drawing {
            parts.push((
                format!("xl/worksheets/_rels/sheet{n}.xml.rels"),
                format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdD" Type="{R}/drawing" Target="../drawings/drawing{n}.xml"/></Relationships>"#).into_bytes(),
            ));
            parts.push((
                format!("xl/drawings/drawing{n}.xml"),
                format!(
                    r#"<xdr:wsDr xmlns:xdr="{XDR}" xmlns:a="{A}" xmlns:r="{R}" xmlns:c="{C}">{drawing}</xdr:wsDr>"#
                )
                .into_bytes(),
            ));
            parts.push((
                format!("xl/drawings/_rels/drawing{n}.xml.rels"),
                format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdP" Type="{R}/image" Target="../media/image1.png"/><Relationship Id="rIdL" Type="{R}/image" Target="https://example.com/made-up.png" TargetMode="External"/><Relationship Id="rIdC" Type="{R}/chart" Target="../charts/chart1.xml"/></Relationships>"#).into_bytes(),
            ));
            types.push_str(&format!(r#"<Override PartName="/xl/drawings/drawing{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>"#));
        }
    }
    let k = sheets.len();
    rels.push_str(&format!(
        r#"<Relationship Id="rId{}" Type="{R}/styles" Target="styles.xml"/><Relationship Id="rId{}" Type="{R}/sharedStrings" Target="sharedStrings.xml"/>"#,
        k + 1,
        k + 2
    ));
    types.push_str(r#"<Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/></Types>"#);
    let items: String = strings.iter().map(|s| format!("<si><t>{s}</t></si>")).collect();
    parts.extend([
        (CONTENT_TYPES_PART.to_owned(), types.into_bytes()),
        ("_rels/.rels".to_owned(), format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#).into_bytes()),
        ("xl/workbook.xml".to_owned(), format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{R}"><sheets>{list}</sheets></workbook>"#).into_bytes()),
        ("xl/_rels/workbook.xml.rels".to_owned(), format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#).into_bytes()),
        ("xl/styles.xml".to_owned(), STYLES.as_bytes().to_vec()),
        ("xl/sharedStrings.xml".to_owned(), format!(r#"<sst xmlns="{MAIN}">{items}</sst>"#).into_bytes()),
        ("xl/charts/chart1.xml".to_owned(), CHART.as_bytes().to_vec()),
        ("xl/media/image1.png".to_owned(), PNG.to_vec()),
    ]);
    zipped(parts)
}

/// `parts` in a ZIP archive.
fn zipped(parts: Vec<(String, Vec<u8>)>) -> Vec<u8> {
    let mut w = Writer::new();
    for (name, data) in parts {
        let entry = NewEntry {
            name,
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 0x21,
            external_attr: 0,
            create_system: 0,
        };
        w.add(&entry, &data).unwrap();
    }
    w.finish(b"").unwrap()
}

fn stream(bytes: Vec<u8>) -> XlsxStream {
    XlsxStream::open(StreamedPackage::open(InMemory(bytes), &Limits::default()).unwrap()).unwrap()
}

fn whole(stream: &XlsxStream) -> (String, Pass) {
    let mut out = Vec::new();
    let pass = stream.write_markdown(&mut out).unwrap();
    (String::from_utf8(out).unwrap(), pass)
}

/// The text read through windows of `rows` rows.
fn windowed(stream: &XlsxStream, rows: usize) -> String {
    windowed_as(stream, rows, RepeatedRows::All).0
}

/// As [`windowed`], runs of identical rows written as `repeated` says; what it met.
fn windowed_as(stream: &XlsxStream, rows: usize, repeated: RepeatedRows) -> (String, Pass) {
    let mut sheets = stream.windows_of(rows, repeated);
    let mut out = String::new();
    while let Some(text) = sheets.next_text().unwrap() {
        out.push_str(&text);
    }
    (out, sheets.pass())
}

/// An absolute linked picture, a chart anchored at E10, and a grouped picture at B3.
fn drawing() -> String {
    let pic = |id: usize, name: &str, blip: &str| {
        format!(
            r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{id}" name="{name}" descr="A made-up [logo]"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip {blip}/></xdr:blipFill><xdr:spPr/></xdr:pic>"#
        )
    };
    let from = |col: u32, row: u32| {
        format!("<xdr:from><xdr:col>{col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>")
    };
    let chart = r#"<xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id="9" name="Chart 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rIdC"/></a:graphicData></a:graphic></xdr:graphicFrame>"#;
    format!(
        "<xdr:absoluteAnchor><xdr:pos x=\"0\" y=\"0\"/><xdr:ext cx=\"952500\" cy=\"952500\"/>{}<xdr:clientData/></xdr:absoluteAnchor>\
         <xdr:twoCellAnchor>{}<xdr:to/>{}<xdr:clientData/></xdr:twoCellAnchor>\
         <xdr:oneCellAnchor>{}<xdr:ext cx=\"1905000\" cy=\"952500\"/><xdr:grpSp><xdr:nvGrpSpPr/><xdr:grpSpPr/>{}</xdr:grpSp><xdr:clientData/></xdr:oneCellAnchor>",
        pic(4, "Linked", r#"r:link="rIdL""#),
        from(4, 9),
        chart,
        from(1, 2),
        pic(3, "Logo", r#"r:embed="rIdP""#),
    )
}

fn sales() -> Spec {
    Spec {
        name: "Sales",
        dimension: Some("A1:C3".into()),
        rows: [
            row(1, &["Region", "s:0", "Q2"]),
            row(2, &["North", "=12", "=7.5"]),
            row(3, &["South|East", "=3", ""]),
        ]
        .concat(),
        ..Spec::default()
    }
}

#[test]
fn chunks_and_windows_are_the_whole_reading() {
    let mut big = String::new();
    for n in 1..=40 {
        big.push_str(&row(n, &[&format!("Name {n}"), &format!("={n}")]));
    }
    let long = Spec {
        name: "Long",
        dimension: Some("A1:B40".into()),
        rows: big,
        drawing: Some(drawing()),
        ..Spec::default()
    };
    let stream = stream(book(&[sales(), long], &["Q1"]));
    let (text, pass) = whole(&stream);
    for size in [1, 7, 100, 1 << 20] {
        let mut chunks = stream.markdown(size);
        let joined: Vec<String> = chunks.by_ref().map(Result::unwrap).collect();
        assert!(joined.iter().all(|c| c.chars().count() <= size));
        assert_eq!(joined.concat(), text);
        assert_eq!(chunks.pass().pictures, pass.pictures);
    }
    for rows in [1, 2, 3, 39] {
        assert_eq!(windowed(&stream, rows), text, "windows of {rows}");
    }
    assert_eq!(pass.counters.sheets, 2);
    assert_eq!(pass.counters.rows, 3 + 40);
}

#[test]
fn a_sheet_is_a_label_and_a_table_of_shown_values() {
    let rows = [
        // styled, shows nothing: not the header
        r#"<row r="2"><c r="A2" s="4"/></row>"#.to_owned(),
        row(3, &["Item", "When", "Share", "Price", "Done", "Check", "Note"]),
        r#"<row r="4"><c r="A4" t="s"><v>0</v></c><c r="B4" s="1"><v>45306</v></c><c r="C4" s="2"><v>0.125</v></c><c r="D4" s="3"><v>1234.5</v></c><c r="E4" t="b"><v>1</v></c><c r="F4" t="e"><v>#DIV/0!</v></c><c r="G4" t="inlineStr"><is><t>two
lines *and* &lt;b&gt;</t></is></c></row>"#
            .to_owned(),
        // shows nothing: left out
        r#"<row r="5"><c r="A5" s="4"/></row>"#.to_owned(),
        r#"<row r="6"><c r="A6" t="inlineStr"><is><t>Last</t></is></c><c r="D6" s="3"><v>-2</v></c><c r="E6" t="b"><v>0</v></c></row>"#.to_owned(),
    ]
    .concat();
    let spec = Spec {
        name: "Data",
        dimension: Some("A2:G6".into()),
        rows,
        ..Spec::default()
    };
    let bytes = book(&[spec], &["Widget"]);
    let (text, _) = whole(&stream(bytes.clone()));
    assert_eq!(
        text,
        "Sheet: Data (A2:G6)\n\n\
         | Item | When | Share | Price | Done | Check | Note |\n\
         | --- | --- | --- | --- | --- | --- | --- |\n\
         | Widget | 1/15/24 | 12.50% | $1,234.50 | TRUE | #DIV/0! | two<br>lines \\*and\\* \\<b> |\n\
         | Last |  |  | -$2.00 | FALSE |  |  |\n"
    );
    // each value as the store's reader types it and the readers show it (built-in format 14
    // is Excel en-US's `m/d/yy`, as every reader shows it)
    let workbook = Workbook::open(Arc::from(bytes), &Limits::default()).unwrap();
    let sheet = workbook.sheets()[0].clone();
    let mut shown = Vec::new();
    read_cells(&workbook, &sheet, &ReadSettings::default(), &mut |cell| {
        if let Some(value) = cell.shown_value() {
            let text = CellFormat::new(cell.format.as_deref(), &EN_US)
                .text(value, false)
                .unwrap();
            shown.push(cell_markdown(&text));
        }
        true
    })
    .unwrap();
    assert_eq!(shown.len(), 17);
    for value in shown {
        assert!(text.contains(&format!("| {value} |")), "{value}");
    }
}

/// A cell's number format of 64 places after the slash: the fraction was looked for without end.
#[test]
fn a_fraction_of_very_many_places_is_shown() {
    let spec = Spec {
        name: "Data",
        rows: [
            row(1, &["a"]),
            r#"<row r="2"><c r="A2" s="5"><v>3.3E-11</v></c></row>"#.to_owned(),
        ]
        .concat(),
        ..Spec::default()
    };
    let (text, _) = whole(&stream(book(&[spec], &[])));
    assert!(text.contains("| 262144/7943757575757575"), "{text}");
}

#[test]
fn merged_areas_hidden_sheets_and_tables_without_a_dimension() {
    let merged = Spec {
        name: "Merged",
        dimension: Some("A1:C2".into()),
        rows: [
            r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Title</t></is></c><c r="B1"/><c r="C1"/></row>"#.to_owned(),
            row(2, &["a", "b", "c"]),
        ]
        .concat(),
        after: r#"<mergeCells count="1"><mergeCell ref="A1:C1"/></mergeCells>"#,
        ..Spec::default()
    };
    let hidden = Spec {
        name: "Hid",
        state: Some("hidden"),
        rows: row(1, &["x"]),
        ..Spec::default()
    };
    let very = Spec {
        name: "Very",
        state: Some("veryHidden"),
        ..Spec::default()
    };
    let (text, _) = whole(&stream(book(&[merged, hidden, very], &[])));
    assert_eq!(
        text,
        "Sheet: Merged (A1:C2)\n\n| Title |  |  |\n| --- | --- | --- |\n| a | b | c |\n\n\
         Sheet: Hid (hidden)\n\n| x |\n| --- |\n\n\
         Sheet: Very (hidden)\n"
    );
}

#[test]
fn a_window_wider_than_the_table_starts_a_new_one() {
    let spec = Spec {
        name: "Grow",
        rows: [row(1, &["h1", "h2"]), row(2, &["a", "b"]), row(3, &["c", "d", "", "e"])].concat(),
        ..Spec::default()
    };
    let stream = stream(book(&[spec], &[]));
    let narrow = "Sheet: Grow\n\n| h1 | h2 |\n| --- | --- |\n| a | b |\n\n\
                  | h1 | h2 |  |  |\n| --- | --- | --- | --- |\n| c | d |  | e |\n";
    assert_eq!(windowed(&stream, 2), narrow);
    let (_, pass) = windowed_as(&stream, 2, RepeatedRows::All);
    assert_eq!(pass.counters.tables_widened, 1);
    // one window holds them all: one table
    assert_eq!(
        whole(&stream).0,
        "Sheet: Grow\n\n| h1 | h2 |  |  |\n| --- | --- | --- | --- |\n| a | b |  |  |\n| c | d |  | e |\n"
    );
}

#[test]
fn pictures_and_charts_follow_the_table_in_anchor_order() {
    let mut data = sales();
    data.drawing = Some(drawing());
    let stream = stream(book(&[data], &["Q1"]));
    let (text, pass) = whole(&stream);
    let tail = "| South\\|East | 3 |  |\n\n\
                ![A made-up \\[logo\\]](xl/media/image1.png \"Logo\")\n\n\
                [chart: column; series: Sales; categories: Q1, Q2]\n\n\
                ![A made-up \\[logo\\]](https://example.com/made-up.png \"Linked\")\n";
    assert!(text.ends_with(tail), "{text}");
    let [logo, linked] = &pass.pictures[..] else {
        panic!("{:?}", pass.pictures)
    };
    assert_eq!(
        (logo.anchor.as_deref(), logo.sheet.as_str(), logo.heading.as_deref()),
        (Some("B3"), "Sales", Some("Sales"))
    );
    assert_eq!(
        (logo.size_emu, logo.size_px),
        (Some((1_905_000, 952_500)), Some((200, 100)))
    );
    assert_eq!(
        (
            logo.target.as_str(),
            logo.rel_id.as_deref(),
            logo.source_part.as_str(),
            logo.external
        ),
        ("xl/media/image1.png", Some("rIdP"), "xl/drawings/drawing1.xml", false)
    );
    assert_eq!(
        (linked.anchor.as_deref(), linked.external, linked.ordinal),
        (None, true, 2)
    );
    assert_eq!(stream.drawing_parts().unwrap(), ["xl/drawings/drawing1.xml"]);
    let chars: Vec<char> = text.chars().collect();
    for picture in &pass.pictures {
        let rest: String = chars[picture.offset.unwrap()..].iter().collect();
        assert!(rest.starts_with("!["), "{rest}");
    }
}

/// The pieces of `chunks`, each request answered as it comes, or held and answered newest
/// first when the reading waits.
fn read_described(mut chunks: Chunks, in_order: bool) -> (String, Vec<Request>, Pass) {
    let describe = |r: &Request| format!("Description of {} {}", r.kind.name(), r.ordinal);
    let (mut text, mut asked, mut held) = (String::new(), Vec::new(), Vec::new());
    while let Some(piece) = chunks.next_piece() {
        match piece.unwrap() {
            Piece::Text(t) => text.push_str(&t),
            Piece::Request(r, _) => {
                asked.push(r);
                if in_order {
                    chunks.supply(r.kind, r.ordinal, Some(&describe(&r))).unwrap();
                } else {
                    held.push(r);
                }
            }
            Piece::Wait(_) => {
                for r in held.drain(..).rev() {
                    chunks.supply(r.kind, r.ordinal, Some(&describe(&r))).unwrap();
                }
            }
        }
    }
    let pass = chunks.pass();
    (text, asked, pass)
}

#[test]
fn descriptions_come_after_their_markers_in_any_order() {
    let mut one = sales();
    one.drawing = Some(drawing());
    let mut two = sales();
    two.name = "Again";
    two.drawing = Some(drawing());
    let stream = stream(book(&[one, two], &["Q1"]));
    let asks = Asks {
        pictures: true,
        embedded: true,
    };
    let ahead = Ahead {
        requests: 2,
        held_bytes: 1 << 20,
    };
    let (text, asked, pass) = read_described(stream.described(64, asks, ahead, RepeatedRows::All), true);
    let (other, _, out_of_order) = read_described(stream.described(5, asks, ahead, RepeatedRows::All), false);
    assert_eq!(text, other);
    assert_eq!(pass.pictures, out_of_order.pictures);
    assert_eq!(asked.len(), 4);
    assert!(out_of_order.counters.outstanding_peak <= 2);
    assert!(text.contains("(xl/media/image1.png \"Logo\")\n\nDescription of picture 1\n\n[chart: "));
    let chars: Vec<char> = text.chars().collect();
    for picture in &pass.pictures {
        let rest: String = chars[picture.offset.unwrap()..].iter().collect();
        assert!(rest.starts_with("![") && rest.contains(&format!("Description of picture {}", picture.ordinal)));
    }
    let (plain, asked, _) = read_described(stream.described(64, Asks::default(), ahead, RepeatedRows::All), true);
    assert_eq!((plain, asked.len()), (whole(&stream).0, 0));
}

/// Formula cells as a generator (openpyxl, say) writes them: the formula and no saved
/// value (an empty `v`, or none); `cached` one with a saved value.
fn unsaved_rows() -> String {
    [
        row(1, &["Item", "Total", "Note"]),
        // plain, with an empty `v`; a saved value beside it
        r#"<row r="2"><c r="A2" t="inlineStr"><is><t>plain</t></is></c><c r="B2"><f>1+1</f><v></v></c><c r="C2"><f>2*3</f><v>6</v></c></row>"#.to_owned(),
        // pipes, a backtick and a line break in the text
        r#"<row r="3"><c r="A3" t="inlineStr"><is><t>pipes</t></is></c><c r="B3"><f>IF(A3="a|b",1,2)</f></c><c r="C3" t="str"><f>"`x"&amp;"y"&#10;&amp;"z"</f></c></row>"#.to_owned(),
        // an array formula: its first cell holds the text, the others nothing
        r#"<row r="4"><c r="A4" t="inlineStr"><is><t>array</t></is></c><c r="B4"><f t="array" ref="B4:B5">SUM(A1:A3*2)</f></c></row>"#.to_owned(),
        r#"<row r="5"><c r="B5"/></row>"#.to_owned(),
        // a shared group over B6:C7: its other cells hold the first cell's text moved
        r#"<row r="6"><c r="A6" t="inlineStr"><is><t>shared</t></is></c><c r="B6"><f t="shared" ref="B6:C7" si="0">A6+$A$1</f></c><c r="C6"><f t="shared" si="0"/></c></row>"#.to_owned(),
        r#"<row r="7"><c r="B7"><f t="shared" si="0"/></c><c r="C7"><f t="shared" si="0"/><v>9</v></c></row>"#.to_owned(),
    ]
    .concat()
}

#[test]
fn a_formula_with_no_saved_value_shows_its_text() {
    let sheet = Spec {
        name: "Calc",
        dimension: Some("A1:C7".into()),
        rows: unsaved_rows(),
        ..Spec::default()
    };
    let stream = stream(book(&[sheet], &[]));
    let (text, pass) = whole(&stream);
    assert_eq!(
        text,
        "Sheet: Calc (A1:C7)\n\n\
         | Item | Total | Note |\n| --- | --- | --- |\n\
         | plain | `=1+1` | 6 |\n\
         | pipes | `=IF(A3=\"a\\|b\",1,2)` | ``=\"`x\"&\"y\" &\"z\"`` |\n\
         | array | `=SUM(A1:A3*2)` |  |\n\
         | shared | `=A6+$A$1` | `=B6+$A$1` |\n\
         |  | `=A7+$A$1` | 9 |\n"
    );
    // the array's other cell (B5) holds nothing: its row shows nothing
    assert_eq!(pass.counters.formulas_unsaved, 7);
    assert_eq!(pass.counters.rows, 6);
    for rows in [1, 2, 3] {
        assert_eq!(windowed(&stream, rows), text, "windows of {rows}");
    }
    // the GFM table reads back with the pipe in the span, not as a column
    let blocks = ooxml_markdown::parse(&text).0;
    assert!(format!("{blocks:?}").contains(r#"=IF(A3=\"a|b\",1,2)"#), "{blocks:?}");
}

#[test]
fn a_row_of_unsaved_formulas_is_a_header_candidate() {
    let sheet = Spec {
        name: "Gen",
        rows: [
            r#"<row r="1"><c r="A1"><f>"Name"</f></c><c r="B1"><f>UPPER("total")</f></c></row>"#.to_owned(),
            row(2, &["x", "=1"]),
        ]
        .concat(),
        ..Spec::default()
    };
    let (text, pass) = whole(&stream(book(&[sheet], &[])));
    assert_eq!(
        text,
        "Sheet: Gen\n\n| `=\"Name\"` | `=UPPER(\"total\")` |\n| --- | --- |\n| x | 1 |\n"
    );
    assert_eq!((pass.counters.formulas_unsaved, pass.counters.rows), (2, 2));
}

#[test]
fn saved_formula_values_are_written_as_before() {
    // a saved formula's value is written as the same value stored without a formula
    let with = Spec {
        name: "S",
        rows: r#"<row r="1"><c r="A1"><f>1+1</f><v>2</v></c><c r="B1" t="str"><f>"a|b"</f><v>a|b</v></c><c r="C1" t="b"><f>TRUE()</f><v>1</v></c></row>"#.to_owned(),
        ..Spec::default()
    };
    let without = Spec {
        name: "S",
        rows: r#"<row r="1"><c r="A1"><v>2</v></c><c r="B1" t="inlineStr"><is><t>a|b</t></is></c><c r="C1" t="b"><v>1</v></c></row>"#.to_owned(),
        ..Spec::default()
    };
    let (text, pass) = whole(&stream(book(&[with], &[])));
    assert_eq!(text, whole(&stream(book(&[without], &[]))).0);
    assert_eq!(text, "Sheet: S\n\n| 2 | a\\|b | TRUE |\n| --- | --- | --- |\n");
    assert_eq!(pass.counters.formulas_unsaved, 0);
}

#[test]
fn a_withheld_formula_text_is_not_shown() {
    let sheet = Spec {
        name: "Calc",
        rows: [
            row(1, &["Item", "Total"]),
            r#"<row r="2"><c r="A2" t="inlineStr"><is><t>out</t></is></c><c r="B2"><f>[1]Madeup!A1*2</f></c></row>"#.to_owned(),
            r#"<row r="3"><c r="A3" t="inlineStr"><is><t>group</t></is></c><c r="B3"><f t="shared" ref="B3:B4" si="0">[1]Madeup!A3</f></c></row>"#.to_owned(),
            r#"<row r="4"><c r="B4"><f t="shared" si="0"/></c></row>"#.to_owned(),
            r#"<row r="5"><c r="A5" t="inlineStr"><is><t>kept</t></is></c><c r="B5"><f>A1</f></c></row>"#.to_owned(),
        ]
        .concat(),
        ..Spec::default()
    };
    let opened = stream(book(&[sheet], &[]));
    let terms = ["Madeup".to_owned()];
    let redaction =
        ooxml_sheets::redact::Redaction::new(vec![ooxml_sheets::redact::Rule::new(&terms, "[x]", false).unwrap()]);
    let workbook = Workbook::from_package_checked(opened.package.package().clone())
        .unwrap()
        .with_redaction(Some(Arc::new(redaction)));
    let redacted = XlsxStream {
        package: opened.package,
        workbook: Arc::new(workbook),
    };
    let (text, pass) = whole(&redacted);
    assert_eq!(
        text,
        "Sheet: Calc\n\n| Item | Total |\n| --- | --- |\n| out | `=…` |\n| group | `=…` |\n|  | `=…` |\n| kept | `=A1` |\n"
    );
    assert_eq!(pass.counters.formulas_unsaved, 4);
}

/// `rows` (`sheetData`'s children) as a sheet of the made-up book, read with runs written
/// once: the same through windows of 1, 2, 3 and [`WINDOW_ROWS`] rows and in chunks of any
/// size, its rows and the rows its notes stand for as many as the full reading's.
fn once(rows: String) -> (String, Counters) {
    let spec = Spec {
        name: "Log",
        dimension: Some("B1:D9".into()),
        rows,
        ..Spec::default()
    };
    let stream = stream(book(&[spec], &[]));
    let (text, pass) = windowed_as(&stream, WINDOW_ROWS, RepeatedRows::Once);
    let full = whole(&stream).1.counters;
    for window in [1, 2, 3] {
        let (windowed, pass) = windowed_as(&stream, window, RepeatedRows::Once);
        assert_eq!(windowed, text, "windows of {window}");
        assert_eq!(pass.counters.rows + pass.counters.rows_repeated, full.rows);
    }
    for size in [1, 7, 1 << 20] {
        let mut chunks = stream.described(size, Asks::default(), Ahead::default(), RepeatedRows::Once);
        assert_eq!(chunks.by_ref().map(Result::unwrap).collect::<String>(), text);
        assert_eq!(chunks.pass().counters, pass.counters);
    }
    assert_eq!(pass.counters.rows + pass.counters.rows_repeated, full.rows);
    assert_eq!(full.rows_repeated, 0);
    (text, pass.counters)
}

/// Rows `numbers`, each showing `a` in B and 0 in D.
fn same(numbers: impl IntoIterator<Item = u32>) -> String {
    numbers.into_iter().map(|n| row(n, &["", "a", "", "=0"])).collect()
}

const HEAD: &str = "Sheet: Log (B1:D9)\n\n| Item |  | Count |\n| --- | --- | --- |\n";
const SAME: &str = "| a |  | 0 |\n";

#[test]
fn a_run_of_identical_rows_is_written_once() {
    let head = row(1, &["", "Item", "", "Count"]);
    let (text, counters) = once([head.clone(), same(2..=9), row(10, &["", "b"])].concat());
    let note = "| (rows 3\u{2013}9: the same as row 2) |  |  |\n";
    assert_eq!(text, [HEAD, SAME, note, "| b |  |  |\n"].concat());
    assert_eq!((counters.rows, counters.rows_repeated), (3, 7));
    // up to the sheet's end; three repeats are the fewest a note stands for
    let (text, _) = once([head.clone(), same(2..=5)].concat());
    assert_eq!(
        text,
        [HEAD, SAME, "| (rows 3\u{2013}5: the same as row 2) |  |  |\n"].concat()
    );
    let (text, counters) = once([head, same(2..=4)].concat());
    assert_eq!(text, [HEAD, SAME, SAME, SAME].concat());
    assert_eq!((counters.rows, counters.rows_repeated), (4, 0));
    // the header's own row starts a run too
    assert_eq!(
        once(same(3..=8)).0,
        [
            "Sheet: Log (B1:D9)\n\n",
            SAME,
            "| --- | --- | --- |\n| (rows 4\u{2013}8: the same as row 3) |  |  |\n"
        ]
        .concat()
    );
}

#[test]
fn a_run_holds_only_rows_that_follow_each_other() {
    let head = row(1, &["", "Item", "", "Count"]);
    // row 6 shows nothing (left out), then row 6 is not stored at all, then stored too late
    let blank = r#"<row r="6"><c r="B6" s="4"/></row>"#;
    let (first, second) = (
        "| (rows 3\u{2013}5: the same as row 2) |  |  |\n",
        "| (rows 8\u{2013}10: the same as row 7) |  |  |\n",
    );
    let split = [HEAD, SAME, first, SAME, second].concat();
    for between in [blank, ""] {
        assert_eq!(
            once([&head, &same(2..=5), between, &same(7..=10)].concat()).0,
            split,
            "{between:?}"
        );
    }
    let (text, _) = once([head.clone(), same(2..=5), same(7..=10), same([6])].concat());
    assert_eq!(text, [&split, SAME].concat());
    // the same value in another column, or shown another way, is another row
    let (text, counters) = once([head, same(2..=3), row(4, &["", "a", "=0"]), same(5..=6)].concat());
    assert_eq!(text, [HEAD, SAME, SAME, "| a | 0 |  |\n", SAME, SAME].concat());
    assert_eq!(counters.rows_repeated, 0);
}

#[test]
fn a_run_ends_where_a_wider_window_starts_a_table() {
    let wide = |n| row(n, &["a", "", "x"]);
    let narrow: String = (2..=9).map(|n| row(n, &["a"])).collect();
    let spec = Spec {
        name: "Grow",
        rows: [row(1, &["h"]), narrow, wide(10), row(11, &["a"])].concat(),
        ..Spec::default()
    };
    let stream = stream(book(&[spec], &[]));
    let (text, pass) = windowed_as(&stream, 3, RepeatedRows::Once);
    // the window of rows 7 to 9 repeats; the one of rows 10 and 11 is wider
    assert_eq!(
        text,
        "Sheet: Grow\n\n| h |\n| --- |\n| a |\n| (rows 3\u{2013}9: the same as row 2) |\n\n\
         | h |  |  |\n| --- | --- | --- |\n| a |  | x |\n| a |  |  |\n"
    );
    let full = windowed_as(&stream, 3, RepeatedRows::All).1.counters;
    assert_eq!((full.tables_widened, pass.counters.tables_widened), (1, 1));
    assert_eq!(pass.counters.rows + pass.counters.rows_repeated, full.rows);
}

#[test]
fn formulas_with_no_saved_value_repeat_only_where_their_text_does() {
    let filled = |text: &dyn Fn(u32) -> String| -> String {
        (2..=6)
            .map(|n| format!(r#"<row r="{n}"><c r="B{n}"><f>{}</f></c></row>"#, text(n)))
            .collect()
    };
    let head = row(1, &["", "Item", "", "Count"]);
    let (text, counters) = once([head.clone(), filled(&|n| format!("B{}+1", n - 1))].concat());
    assert!(text.ends_with("| `=B4+1` |  |  |\n| `=B5+1` |  |  |\n"), "{text}");
    assert_eq!(
        (counters.rows, counters.rows_repeated, counters.formulas_unsaved),
        (6, 0, 5)
    );
    let (text, counters) = once([head, filled(&|_| "$B$1".to_owned())].concat());
    assert!(
        text.ends_with("| `=$B$1` |  |  |\n| (rows 3\u{2013}6: the same as row 2) |  |  |\n"),
        "{text}"
    );
    assert_eq!(
        (counters.rows, counters.rows_repeated, counters.formulas_unsaved),
        (2, 4, 5)
    );
}

#[test]
fn pictures_after_a_run_are_placed_in_the_shorter_text() {
    let spec = |name| Spec {
        name,
        rows: same(1..=9),
        drawing: Some(drawing()),
        ..Spec::default()
    };
    let stream = stream(book(&[spec("One"), spec("Two")], &[]));
    let asks = Asks {
        pictures: true,
        embedded: false,
    };
    let (plain, pass) = windowed_as(&stream, 4, RepeatedRows::Once);
    assert_eq!(
        plain
            .matches("(rows 2\u{2013}9: the same as row 1) |  |  |\n\n![")
            .count(),
        2
    );
    let at = |text: &str, pass: &Pass| {
        for picture in &pass.pictures {
            let rest: String = text.chars().skip(picture.offset.unwrap()).collect();
            assert!(
                rest.starts_with(&format!("![A made-up \\[logo\\]]({}", picture.target)),
                "{rest}"
            );
        }
    };
    at(&plain, &pass);
    let (text, _, described) = read_described(stream.described(9, asks, Ahead::default(), RepeatedRows::Once), true);
    at(&text, &described);
    let mut chunks = stream
        .described(9, asks, Ahead::default(), RepeatedRows::Once)
        .with_before(40);
    let mut asked = 0;
    while let Some(piece) = chunks.next_piece() {
        if let Piece::Request(r, before) = piece.unwrap() {
            let before = before.unwrap();
            let offset = pass.pictures[r.ordinal - 1].offset.unwrap();
            assert_eq!(before.plain_offset, offset);
            let shown: String = plain.chars().take(offset).skip(offset - 40).collect();
            assert_eq!(before.text, shown);
            chunks.supply(r.kind, r.ordinal, None).unwrap();
            asked += 1;
        }
    }
    assert_eq!(asked, 4);
}

#[test]
fn the_package_refusals_and_limits() {
    let compound = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1].repeat(64);
    assert!(StreamedPackage::open(InMemory(compound), &Limits::default()).is_err());
    let mut limits = Limits::default();
    limits.zip.max_entries = 4;
    let refused = StreamedPackage::open(InMemory(book(&[sales()], &["Q1"])), &limits).unwrap_err();
    assert!(matches!(refused, StreamError::Limit { .. }), "{refused:?}");
    // a sheet over the XML limits is refused when it is read
    let mut limits = Limits::default();
    limits.xml.max_text_len = 4;
    let package = StreamedPackage::open(InMemory(book(&[sales()], &["Q1"])), &limits).unwrap();
    let error = XlsxStream::open(package).map(|s| s.write_markdown(&mut Vec::new()));
    assert!(
        matches!(
            error,
            Err(XlsxStreamError::Package(_)) | Ok(Err(XlsxStreamError::Package(_)))
        ),
        "{error:?}"
    );
    // a package whose main part is a document's
    let package = ooxml_opc::Package::open(Arc::from(book(&[sales()], &["Q1"])), &Limits::default()).unwrap();
    let types = String::from_utf8(package.read(CONTENT_TYPES_PART).unwrap().unwrap().to_vec())
        .unwrap()
        .replace("spreadsheetml.sheet.main+xml", "wordprocessingml.document.main+xml");
    let other = package
        .with_bytes(CONTENT_TYPES_PART, Arc::from(types.into_bytes()))
        .save()
        .unwrap();
    let package = StreamedPackage::open(InMemory(other), &Limits::default()).unwrap();
    let refused = XlsxStream::open(package).unwrap_err();
    assert!(matches!(refused, XlsxStreamError::NotWorkbook(_)), "{refused}");
}

/// The numbers: with `XLSX_STREAM_READ=<path>`, streams the workbook from the file to
/// nothing, printing the time to the first chunk and the counters (`XLSX_STREAM_ONCE` set:
/// runs of identical rows written once). Run in release under
/// `/usr/bin/time -l`, one process per reading.
#[test]
#[ignore = "a measurement: run by hand"]
fn measure() {
    let Ok(path) = std::env::var("XLSX_STREAM_READ") else {
        return;
    };
    let started = std::time::Instant::now();
    let file = std::fs::File::open(path).unwrap();
    let stream = XlsxStream::open(StreamedPackage::open(file, &Limits::default()).unwrap()).unwrap();
    let repeated = match std::env::var_os("XLSX_STREAM_ONCE") {
        Some(_) => RepeatedRows::Once,
        None => RepeatedRows::All,
    };
    let mut chunks = stream.described(64 << 10, Asks::default(), Ahead::default(), repeated);
    let first = chunks.next().unwrap().unwrap();
    eprintln!("first chunk {:?} ({} chars)", started.elapsed(), first.chars().count());
    let mut chars = first.chars().count();
    for chunk in chunks.by_ref() {
        chars += chunk.unwrap().chars().count();
    }
    eprintln!(
        "all {:?}, {chars} chars, {:?}",
        started.elapsed(),
        chunks.pass().counters
    );
}
