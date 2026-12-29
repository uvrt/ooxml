#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::args::Insets;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, SeenIds};
use serde_json::json;
use std::sync::Arc;

/// pptx2svg's frozen sample: six slides on one master's layouts, no table or chart.
const SAMPLE: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";

fn package() -> Package {
    Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()
}

fn deck() -> Deck {
    Deck::read(package()).unwrap()
}

static DEFAULT_LIMITS: std::sync::LazyLock<ooxml_tools::Limits> =
    std::sync::LazyLock::new(ooxml_tools::Limits::default);

fn call<'a>(deck: &'a Deck, arguments: &'a Map<String, Value>) -> DeckCall<'a> {
    DeckCall {
        limits: &DEFAULT_LIMITS,
        ..DeckCall::bare(deck, "ppt_format_text", arguments)
    }
}

fn given(target: &str) -> FormatTextItem {
    FormatTextItem {
        target: Some(target.into()),
        ..FormatTextItem::default()
    }
}

/// The item `given`, for the target it names.
fn item<'a>(call: &DeckCall<'_>, given: &'a FormatTextItem, index: usize) -> Result<Item<'a>, ToolError> {
    let target = Named {
        address: given.target.clone().unwrap(),
        place: None,
    };
    super::item(call, given, index, &target)
}

/// The slide as `items` leave it.
fn formatted(items: &[FormatTextItem]) -> String {
    let deck = deck();
    let arguments = Map::new();
    let call = call(&deck, &arguments);
    let checked: Vec<Item<'_>> = items
        .iter()
        .enumerate()
        .map(|(i, g)| item(&call, g, i).unwrap())
        .collect();
    let mut working = Working::new(deck.clone(), SeenIds::opened(package()), repo_office_tables());
    FormatTextEdit {
        arguments: &arguments,
        judged: Mutex::default(),
        items: &checked,
        language: "en-US",
    }
    .prepare(&mut working)
    .unwrap();
    let parts = working.finish(crate::recorder::still()).unwrap().trees();
    let (_, tree) = parts.iter().find(|(p, _)| p == SLIDE).unwrap();
    String::from_utf8(tree.write()).unwrap()
}

fn refused(item_given: FormatTextItem) -> Value {
    let deck = deck();
    let arguments = json!({"doc": "d1", "items": [{"target": item_given.target.clone(), "size": 0.5}]});
    let arguments = arguments.as_object().unwrap().clone();
    let call = call(&deck, &arguments);
    match item(&call, &item_given, 0) {
        Ok(_) => panic!("not refused"),
        Err(error) => error.to_json(),
    }
}

#[test]
fn a_shape_formats_every_run_and_its_frame() {
    let mut one = given("256.3");
    one.bold = Some(true);
    one.size = Some(20.0);
    one.align = Some(Align::Center);
    one.insets = Some(Insets {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    });
    one.anchor = Some(Anchor::Middle);
    let written = formatted(&[one]);
    assert!(
        written.contains(r#"<p:txBody><a:bodyPr lIns="0" tIns="0" rIns="0" bIns="0" anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr b="1" sz="2000"/><a:t>VS Code"#),
        "{written}"
    );
}

#[test]
fn size_0_removes_the_sizes_set_and_a_bullet_hangs_by_the_size_drawn() {
    let mut one = given("256.2");
    one.size = Some(0.0);
    let written = formatted(&[one]);
    assert!(written.contains(r#"<a:pPr><a:defRPr b="1"/></a:pPr>"#), "{written}");
    let mut bullet = given("256.2/p0");
    bullet.bullet = Some(Bullet::Bullet);
    let written = formatted(&[bullet]);
    // the title's 28 pt: 0.5 in
    assert!(
        written.contains(
            r#"<a:pPr marL="457200" indent="-457200"><a:buChar char="•"/><a:defRPr b="1" sz="2800"/></a:pPr>"#
        ),
        "{written}"
    );
}

#[test]
fn a_run_takes_only_run_formatting() {
    let mut one = given("256.2/p0/r0");
    one.italic = Some(true);
    one.align = Some(Align::Right);
    let written = formatted(&[one]);
    assert!(written.contains(r#"<a:r><a:rPr i="1"/><a:t>md-pptx"#), "{written}");
    assert!(!written.contains("algn"), "{written}");
}

#[test]
fn font_theme_takes_the_typed_faces_out_of_its_scope() {
    let typed = |target: &str| FormatTextItem {
        font: Some("Verdana".into()),
        ..given(target)
    };
    let theme = |target: &str| FormatTextItem {
        font: Some("theme".into()),
        ..given(target)
    };
    let all = formatted(&[typed("256.3"), theme("256.3")]);
    assert!(!all.contains("Verdana"), "{all}");
    let one = formatted(&[typed("256.2"), typed("256.3"), theme("256.3/p0/r0")]);
    assert!(one.contains(r#"<a:r><a:rPr/><a:t>VS Code"#), "{one}");
    assert!(
        one.contains(r#"<a:latin typeface="Verdana"/></a:rPr><a:t>md-pptx"#),
        "the other shape keeps its face: {one}"
    );
}

#[test]
fn refusals_say_what_0_1_said_with_the_call_made_again() {
    let error = refused({
        let mut g = given("256.2");
        g.size = Some(0.5);
        g
    });
    assert_eq!(error["field"], json!("items[0].size"));
    assert_eq!(
        error["message"],
        json!("size 0.5 is below 1 pt; give points from 1 to 400, or 0 to remove the size set here so the layout's applies")
    );
    assert_eq!(error["try_call"]["arguments"]["items"], json!([{"target": "256.2"}]));
    let error = refused(given("256.2/col0"));
    assert_eq!(error["field"], json!("items[0].target"));
    assert_eq!(
        error["message"],
        json!("256.2 is not a table: /row and /col name a table's row or column; a cell is <table>/cell1,2")
    );
    let error = refused({
        let mut g = given("256.2/p0");
        g.wrap = Some(false);
        g
    });
    assert_eq!(error["field"], json!("items[0].wrap"));
    let error = refused(given("256.2/p3"));
    assert_eq!(error["code"], json!("not_found"));
    assert_eq!(
        error["message"],
        json!("'256.2/p3': 256.2 has 1 paragraph, p0; no p3 (paragraphs count from p0)")
    );
    let error = refused(given("256.2/p0/r1"));
    assert_eq!(
        error["message"],
        json!("'256.2/p0/r1': 256.2/p0 has 1 run, r0; no r1 (runs count from r0)")
    );
    // a colour that is not one: 0.1's `invalid_arguments`, the one parser's words
    let error = refused({
        let mut g = given("256.2");
        g.color = Some("accent1 lumMod=x%".into());
        g
    });
    assert_eq!(error["code"], json!("invalid_arguments"), "{error}");
    assert_eq!(
        error["message"],
        json!("colour modifier 'lumMod=x%': a percentage or an integer")
    );
}

/// The txBody of shape `id` in `written`.
fn body_of(written: &str, id: &str) -> String {
    let shape = written
        .split("<p:sp>")
        .find(|s| s.contains(&format!(r#"<p:cNvPr id="{id}""#)))
        .unwrap();
    let start = shape.find("<p:txBody>").unwrap();
    let end = shape.find("</p:txBody>").unwrap() + "</p:txBody>".len();
    shape[start..end].to_owned()
}

/// 0.1.27's `ppt_format_text` colours on the sample deck (recorded from the reference by
/// ph4-t2/scripts/ref_colour_runs.py): the shape's, a paragraph's and a run's, and `phClr`.
#[test]
fn colours_are_written_as_0_1_writes_them() {
    let colour = |target: &str, colour: &str, bold: Option<bool>| {
        let mut one = given(target);
        one.color = Some(colour.into());
        one.bold = bold;
        formatted(&[one])
    };
    assert_eq!(
        body_of(&colour("256.3", "accent2 lumMod=75%", None), "3"),
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr><a:solidFill><a:schemeClr val="accent2"><a:lumMod val="75000"/></a:schemeClr></a:solidFill></a:rPr><a:t>VS Code拡張の動作確認用</a:t></a:r></a:p></p:txBody>"#
    );
    assert_eq!(
        body_of(&colour("256.3/p0/r0", "Text 2", None), "3"),
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr><a:solidFill><a:schemeClr val="tx2"/></a:solidFill></a:rPr><a:t>VS Code拡張の動作確認用</a:t></a:r></a:p></p:txBody>"#
    );
    assert_eq!(
        body_of(&colour("256.2/p0", "#ff0000 alpha=50%", Some(true)), "2"),
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr b="1" sz="2800"/></a:pPr><a:r><a:rPr b="1"><a:solidFill><a:srgbClr val="FF0000"><a:alpha val="50000"/></a:srgbClr></a:solidFill></a:rPr><a:t>md-pptx サンプル</a:t></a:r></a:p></p:txBody>"#
    );
    assert_eq!(
        body_of(&colour("256.2", "phClr inv", None), "2"),
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr b="1" sz="2800"/></a:pPr><a:r><a:rPr><a:solidFill><a:schemeClr val="phClr"><a:inv/></a:schemeClr></a:solidFill></a:rPr><a:t>md-pptx サンプル</a:t></a:r></a:p></p:txBody>"#
    );
}

/// pptx2svg's frozen table deck: slide 257, a 5 x 5 table (257.c8060F849-...) with a header row.
const TABLE: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/table test.pptx");

/// The table deck's slide as `items` leave it, or the first refusal.
fn table_formatted(items: &[FormatTextItem]) -> Result<String, Value> {
    let package = Package::open(Arc::from(TABLE), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let arguments =
        json!({"doc": "d1", "items": items.iter().map(|i| json!({"target": i.target})).collect::<Vec<_>>()});
    let arguments = arguments.as_object().unwrap().clone();
    let call = call(&deck, &arguments);
    let mut checked = Vec::new();
    for (i, g) in items.iter().enumerate() {
        checked.push(item(&call, g, i).map_err(|e| e.to_json())?);
    }
    let mut working = Working::new(deck.clone(), SeenIds::opened(package), repo_office_tables());
    FormatTextEdit {
        arguments: &arguments,
        judged: Mutex::default(),
        items: &checked,
        language: "en-US",
    }
    .prepare(&mut working)
    .unwrap();
    let parts = working.finish(crate::recorder::still()).unwrap().trees();
    Ok(String::from_utf8(parts[0].1.write()).unwrap())
}

/// The run properties of each cell of `written`, row by row.
fn cell_runs(written: &str) -> Vec<String> {
    written
        .split("<a:tc>")
        .skip(1)
        .map(|cell| {
            cell.split("<a:t>")
                .next()
                .unwrap_or_default()
                .rsplit("<a:r>")
                .next()
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

#[test]
fn a_table_formats_every_cell_a_row_or_a_column() {
    // the cells with text: the header row's five, (1,0) and (4,4)
    let texts = [0, 1, 2, 3, 4, 5, 24];
    let with =
        |runs: &[String], attribute: &str| -> Vec<usize> { (0..25).filter(|i| runs[*i].contains(attribute)).collect() };
    let mut all = given("257.c8060F849-39B1-F422-EA22-77B9CEA0B107");
    all.bold = Some(true);
    let runs = cell_runs(&table_formatted(&[all]).unwrap());
    assert_eq!(runs.len(), 25);
    assert_eq!(with(&runs, r#"b="1""#), texts);
    let mut row = given("257.c8060F849-39B1-F422-EA22-77B9CEA0B107/row0");
    row.size = Some(11.0);
    let mut column = given("257.c8060F849-39B1-F422-EA22-77B9CEA0B107/col0");
    column.italic = Some(true);
    let runs = cell_runs(&table_formatted(&[row, column]).unwrap());
    assert_eq!(with(&runs, r#"sz="1100""#), vec![0, 1, 2, 3, 4]);
    assert_eq!(with(&runs, r#"i="1""#), vec![0, 5]);
}

#[test]
fn a_cell_s_insets_and_anchor_are_its_margins() {
    let mut cell = given("257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell1,0");
    cell.insets = Some(Insets {
        left: 8.0,
        top: 3.6,
        right: 7.2,
        bottom: 3.6,
    });
    cell.anchor = Some(Anchor::Middle);
    let written = table_formatted(&[cell]).unwrap();
    let second_row = written.split("<a:tr ").nth(2).unwrap();
    assert!(
        second_row.contains(r#"<a:tcPr marL="101600" marT="45720" marR="91440" marB="45720" anchor="ctr"/>"#),
        "{second_row}"
    );
}

#[test]
fn a_table_target_not_there_or_a_wrap_is_refused_in_0_1_s_words() {
    let error = table_formatted(&[given("257.c8060F849-39B1-F422-EA22-77B9CEA0B107/row5")]).unwrap_err();
    assert_eq!(error["code"], json!("not_found"));
    assert_eq!(error["field"], json!("items[0].target"));
    assert_eq!(
        error["message"],
        json!("no row5: 257.c8060F849-39B1-F422-EA22-77B9CEA0B107 has 5 rows, row0-row4")
    );
    let error = table_formatted(&[given("257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell0,9")]).unwrap_err();
    assert_eq!(error["message"], json!("'257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell0,9': 257.c8060F849-39B1-F422-EA22-77B9CEA0B107: no cell (0,9)"));
    let error = table_formatted(&[given("257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell0,0/p2")]).unwrap_err();
    assert_eq!(error["message"], json!("'257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell0,0/p2': 257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell0,0 has 1 paragraph, p0; no p2 (paragraphs count from p0)"));
    let mut wrap = given("257.c8060F849-39B1-F422-EA22-77B9CEA0B107");
    wrap.wrap = Some(false);
    let error = table_formatted(&[wrap]).unwrap_err();
    assert_eq!(error["code"], json!("invalid_arguments"));
    assert_eq!(
        error["message"],
        json!("257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell0,0: a table cell always wraps")
    );
    assert_eq!(
        error["try_call"]["arguments"]["items"],
        json!([{"target": "257.c8060F849-39B1-F422-EA22-77B9CEA0B107"}])
    );
}

/// test_touched's plan.pptx: three slides, titles from a 44 pt title style, no notes.
const PLAN: &[u8] = include_bytes!(
    "../../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
);

/// `items` formatted on `package`: `part`'s `p:txBody` (the first that `marker` is in).
fn formatted_body(package: &Package, items: &[FormatTextItem], part: &str, marker: &str) -> String {
    let deck = Deck::read(package.clone()).unwrap();
    let arguments = Map::new();
    let call = call(&deck, &arguments);
    let checked: Vec<Item<'_>> = items
        .iter()
        .enumerate()
        .map(|(i, g)| item(&call, g, i).unwrap())
        .collect();
    let mut working = Working::new(deck.clone(), SeenIds::opened(package.clone()), repo_office_tables());
    FormatTextEdit {
        arguments: &arguments,
        judged: Mutex::default(),
        items: &checked,
        language: "en-US",
    }
    .prepare(&mut working)
    .unwrap();
    let parts = working.finish(crate::recorder::still()).unwrap().trees();
    let (_, tree) = parts.iter().find(|(p, _)| p == part).unwrap();
    let written = String::from_utf8(tree.write()).unwrap();
    let shape = written.split("<p:sp>").find(|s| s.contains(marker)).unwrap();
    let start = shape.find("<p:txBody>").unwrap();
    let end = shape.find("</p:txBody>").unwrap() + "</p:txBody>".len();
    shape[start..end].to_owned()
}

/// A bullet on a paragraph with no run and no end mark hangs by the size its level takes
/// (here the master's 44 pt title style), not a fixed 18 pt: as 0.1.27 hangs it (recorded by
/// ph4-t2/spec-ref/bare_ref.py).
#[test]
fn a_bullet_on_a_bare_paragraph_hangs_by_its_levels_size() {
    let package = Package::open(Arc::from(PLAN), &Limits::default()).unwrap();
    let slide = package.read("ppt/slides/slide1.xml").unwrap().unwrap();
    let bare = String::from_utf8(slide.to_vec()).unwrap().replace(
        r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Plan</a:t></a:r><a:endParaRPr lang="en-US"/></a:p>"#,
        "<a:p/>",
    );
    let package = package.with_bytes("ppt/slides/slide1.xml", Arc::from(bare.as_bytes()));
    let mut bullet = given("256.2");
    bullet.bullet = Some(Bullet::Bullet);
    assert_eq!(
        formatted_body(&package, &[bullet], "ppt/slides/slide1.xml", "Title 1"),
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr marL="571500" indent="-571500"><a:buChar char="•"/></a:pPr></a:p></p:txBody>"#
    );
}

/// The speaker notes format as a shape's text: runs, paragraphs (a bullet hung by the notes
/// style's 12 pt), the frame; as 0.1.27 formats them.
#[test]
fn notes_are_formatted_as_0_1_formats_them() {
    let package = Package::open(Arc::from(PLAN), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let mut working = Working::new(deck, SeenIds::opened(package.clone()), repo_office_tables());
    super::super::write_notes(&mut working, 256, "a\nb", "en-US").unwrap();
    let noted = working.package_now().unwrap();
    let mut item_given = given("256/notes");
    item_given.bold = Some(true);
    item_given.bullet = Some(Bullet::Bullet);
    item_given.anchor = Some(Anchor::Middle);
    assert_eq!(
        formatted_body(
            &noted,
            &[item_given],
            "ppt/notesSlides/notesSlide1.xml",
            r#"type="body""#
        ),
        concat!(
            r#"<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/>"#,
            r#"<a:p><a:pPr marL="171450" indent="-171450"><a:buChar char="•"/></a:pPr><a:r><a:rPr lang="en-US" b="1"/><a:t>a</a:t></a:r><a:endParaRPr lang="en-US"/></a:p>"#,
            r#"<a:p><a:pPr marL="171450" indent="-171450"><a:buChar char="•"/></a:pPr><a:r><a:rPr lang="en-US" b="1"/><a:t>b</a:t></a:r><a:endParaRPr lang="en-US"/></a:p></p:txBody>"#
        )
    );
    // a slide without notes: formatting its (absent) text makes nothing
    let deck = Deck::read(package.clone()).unwrap();
    let arguments = Map::new();
    let call = call(&deck, &arguments);
    let mut bold = given("256/notes");
    bold.bold = Some(true);
    let checked = vec![item(&call, &bold, 0).unwrap()];
    let mut working = Working::new(deck.clone(), SeenIds::opened(package), repo_office_tables());
    FormatTextEdit {
        arguments: &arguments,
        judged: Mutex::default(),
        items: &checked,
        language: "en-US",
    }
    .prepare(&mut working)
    .unwrap();
    assert!(working.finish(crate::recorder::still()).unwrap().parts.is_empty());
}

/// A deck with a table (256.5, two rows of two cells).
const TABLED: &[u8] = include_bytes!("../../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

#[test]
fn a_whole_table_is_found_again_on_the_version_the_edit_runs_on() {
    // the call reads the table with two rows; another writer adds a third before the edit
    // runs: every cell of the three is formatted, as the serial order formats them
    let package = Package::open(Arc::from(TABLED), &Limits::default()).unwrap();
    let called = Deck::read(package.clone()).unwrap();
    let xml = String::from_utf8(package.tree(SLIDE).unwrap().unwrap().write()).unwrap();
    let last = xml.rfind("<a:tr ").unwrap();
    let row = &xml[last..xml.rfind("</a:tbl>").unwrap()];
    let grown = xml.replacen("</a:tbl>", &format!("{row}</a:tbl>"), 1);
    let tree = ooxml_xml::parse(grown.as_bytes(), &package.limits().xml).unwrap();
    let newer = package.with_tree(SLIDE, tree).unwrap();
    let arguments = Map::new();
    let call = call(&called, &arguments);
    let mut bold = given("256.5");
    bold.bold = Some(true);
    let items = vec![item(&call, &bold, 0).unwrap()];
    let mut working = Working::new(
        Deck::read(newer.clone()).unwrap(),
        SeenIds::opened(newer),
        repo_office_tables(),
    );
    FormatTextEdit {
        arguments: &arguments,
        judged: Mutex::default(),
        items: &items,
        language: "en-US",
    }
    .prepare(&mut working)
    .unwrap();
    let parts = working.finish(crate::recorder::still()).unwrap().trees();
    let (_, tree) = parts.iter().find(|(p, _)| p == SLIDE).unwrap();
    let written = String::from_utf8(tree.write()).unwrap();
    assert_eq!(written.matches("<a:rPr b=\"1\"").count(), 6, "{written}");
}

/// The slide as `items` leave it, and what the edit says.
fn formatted_with_notes(items: &[FormatTextItem]) -> (String, Value) {
    let deck = deck();
    let arguments = Map::new();
    let call = call(&deck, &arguments);
    let checked: Vec<Item<'_>> = items
        .iter()
        .enumerate()
        .map(|(i, g)| item(&call, g, i).unwrap())
        .collect();
    let mut working = Working::new(deck.clone(), SeenIds::opened(package()), repo_office_tables());
    let notes = FormatTextEdit {
        arguments: &arguments,
        judged: Mutex::default(),
        items: &checked,
        language: "en-US",
    }
    .prepare(&mut working)
    .unwrap();
    let parts = working.finish(crate::recorder::still()).unwrap().trees();
    let (_, tree) = parts.iter().find(|(p, _)| p == SLIDE).unwrap();
    (String::from_utf8(tree.write()).unwrap(), notes)
}

#[test]
fn symbol_font_writes_a_runs_codes_as_insert_symbol_does_keeping_its_latin_face() {
    let symbols = |target: &str, font: &str| FormatTextItem {
        symbol_font: Some(font.into()),
        ..given(target)
    };
    let typed = FormatTextItem {
        font: Some("Wingdings".into()),
        ..given("256.2/p0/r0")
    };
    let (written, notes) = formatted_with_notes(&[typed.clone(), symbols("256.2/p0/r0", "Wingdings")]);
    let aliases: String = "md-pptx"
        .chars()
        .map(|c| char::from_u32(0xF000 + u32::from(c)).unwrap())
        .collect();
    assert!(
        written.contains(&format!(
            r#"<a:latin typeface="Wingdings"/><a:sym typeface="Wingdings" charset="2"/></a:rPr><a:t>{aliases}"#
        )),
        "{written}"
    );
    // its space stays a space, its four Japanese characters text
    assert!(written.contains(&format!("{aliases} \u{30b5}")), "{written}");
    assert_eq!(
        notes,
        json!([
            "items[1].symbol_font: 4 character(s) have no symbol code (20 to FF): left as text in the run's latin font"
        ])
    );
    // a second pass changes nothing, and says so
    let (_, notes) = formatted_with_notes(&[
        typed,
        symbols("256.2/p0/r0", "Wingdings"),
        symbols("256.2/p0/r0", "Wingdings"),
    ]);
    assert_eq!(
        notes[2],
        json!("items[2].symbol_font: the text is already Wingdings symbols: nothing changed")
    );
    // a face with no symbol map: written, with a note; characters past FF stay text
    let (written, notes) = formatted_with_notes(&[symbols("256.3/p0/r0", "Segoe Fluent Icons")]);
    assert!(
        written.contains(r#"<a:sym typeface="Segoe Fluent Icons"/>"#),
        "{written}"
    );
    let notes = notes.to_string();
    assert!(
        notes.contains("'Segoe Fluent Icons' is no symbol font known here"),
        "{notes}"
    );
}
