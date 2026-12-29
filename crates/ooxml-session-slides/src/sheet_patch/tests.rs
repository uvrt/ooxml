use super::*;
use ooxml_xml::Limits;

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const PART: &str = "ppt/slides/slide1.xml";

fn shape(id: u32, text: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="S{id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

fn slide(shapes: &[String], bg: &str) -> Tree {
    let xml = format!(
        r#"<p:sld {NS}><p:cSld>{bg}<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:spTree></p:cSld></p:sld>"#,
        shapes.concat()
    );
    ooxml_xml::parse(xml.as_bytes(), &Limits::default()).unwrap()
}

fn shapes(texts: &[(u32, &str)]) -> Vec<String> {
    texts.iter().map(|(id, t)| shape(*id, t)).collect()
}

fn applied(tree: &Tree, patches: &[Keyed]) -> Tree {
    patches.iter().fold(tree.clone(), |t, (p, _)| p.apply(&t).unwrap())
}

fn shape_key(local: &str) -> DeckKey {
    DeckKey::Shape {
        part: PART.into(),
        local: local.into(),
    }
}

fn keys(patches: &[Keyed]) -> Vec<DeckKey> {
    let mut out: Vec<DeckKey> = patches.iter().flat_map(|(_, k)| k.clone()).collect();
    out.sort();
    out.dedup();
    out
}

#[test]
fn a_text_change_is_its_shapes_patch() {
    let old = slide(&shapes(&[(2, "a"), (3, "b")]), "");
    let new = slide(&shapes(&[(2, "a"), (3, "B")]), "");
    let patches = patched(PART, &old, &new).unwrap();
    assert_eq!(keys(&patches), vec![shape_key("3")]);
    assert_eq!(applied(&old, &patches), new);
}

#[test]
fn two_shapes_changed_apart_move_past_each_other_to_the_serial_result() {
    let old = slide(&shapes(&[(2, "a"), (3, "b"), (4, "c")]), "");
    let first = patched(PART, &old, &slide(&shapes(&[(2, "A"), (3, "b"), (4, "c")]), "")).unwrap();
    // the second one adds a shape at the back too
    let second = patched(
        PART,
        &old,
        &slide(&shapes(&[(5, "e"), (2, "a"), (3, "b"), (4, "C")]), ""),
    )
    .unwrap();
    let mut serial = applied(&old, &first);
    for (patch, _) in &second {
        let mut moved = patch.clone();
        for (earlier, _) in &first {
            moved = moved.rebase(earlier).unwrap();
        }
        serial = moved.apply(&serial).unwrap();
    }
    assert_eq!(serial, slide(&shapes(&[(5, "e"), (2, "A"), (3, "b"), (4, "C")]), ""));
    assert!(keys(&second).contains(&DeckKey::Sheet(PART.into())));
    assert!(keys(&second).contains(&shape_key("5")));
    assert!(!keys(&second).contains(&shape_key("2")));
}

#[test]
fn a_moved_shape_writes_its_key_and_the_sheet_never_its_neighbours() {
    let old = slide(&shapes(&[(2, "a"), (3, "b"), (4, "c")]), "");
    let new = slide(&shapes(&[(3, "b"), (4, "c"), (2, "a")]), "");
    let patches = patched(PART, &old, &new).unwrap();
    assert_eq!(keys(&patches), vec![shape_key("2"), DeckKey::Sheet(PART.into())]);
    assert_eq!(applied(&old, &patches), new);
}

#[test]
fn a_change_outside_the_tree_writes_the_sheet() {
    let old = slide(&shapes(&[(2, "a")]), "");
    let bg = r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></p:bgPr></p:bg>"#;
    let new = slide(&shapes(&[(2, "A")]), bg);
    let patches = patched(PART, &old, &new).unwrap();
    assert_eq!(keys(&patches), vec![shape_key("2"), DeckKey::Sheet(PART.into())]);
    assert_eq!(applied(&old, &patches), new);
}

#[test]
fn a_shape_without_a_durable_id_is_written_whole() {
    // two shapes share cNvPr id 2: their local ids are paths
    let old = slide(&shapes(&[(2, "a"), (2, "b")]), "");
    let new = slide(&shapes(&[(2, "a"), (2, "B")]), "");
    assert!(patched(PART, &old, &new).is_none());
}

#[test]
fn a_group_member_reads_its_group() {
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="7" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:grpSp>"#,
        shape(8, "in")
    );
    let tree = slide(&[shape(2, "a"), group], "");
    let index = ShapeIndex::of_part(tree.root());
    assert_eq!(member_of(&index, "8").as_deref(), Some("7"));
    assert_eq!(member_of(&index, "2").as_deref(), Some("2"));
    assert!(member(tree.root(), "7").is_some());
}

/// An icon tied to a row of the table 4 (`cell_bond`), or to none.
fn icon(id: u32, tied: bool) -> String {
    let bond = ooxml_slides::cell_bond::BOND_URI;
    let record = format!(
        r#"<a:extLst><a:ext uri="{bond}"><b:onCell xmlns:b="{bond}" icon="{id}" table="4" row="1" column="1" x="0" y="0" tableX="0" tableY="0"/></a:ext></a:extLst>"#
    );
    let record = if tied { &record } else { "" };
    format!(r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="I">{record}</p:cNvPr></p:nvPicPr></p:pic>"#)
}

#[test]
fn an_icon_put_in_a_cell_or_taken_out_of_it_writes_its_tables_key() {
    let sheet = |icon: Option<String>, text: &str| {
        let own = shapes(&[(4, "table"), (5, text)]);
        slide(&[own, icon.into_iter().collect()].concat(), "")
    };
    let writes = |old: &Tree, new: &Tree| {
        let patches = patched(PART, old, new).unwrap();
        assert_eq!(applied(old, &patches), *new);
        keys(&patches)
    };
    let (none, loose, tied) = (
        sheet(None, "a"),
        sheet(Some(icon(9, false)), "a"),
        sheet(Some(icon(9, true)), "a"),
    );
    let ties = DeckKey::Tied(PART.into());
    let put = vec![
        shape_key("4"),
        shape_key("9"),
        DeckKey::Sheet(PART.into()),
        ties.clone(),
    ];
    assert_eq!(writes(&none, &tied), put);
    assert_eq!(writes(&tied, &none), put);
    assert_eq!(writes(&loose, &tied), [shape_key("4"), shape_key("9"), ties]);
    // no other shape does, nor the icon where it stays tied
    assert_eq!(writes(&none, &loose), [shape_key("9"), DeckKey::Sheet(PART.into())]);
    assert_eq!(writes(&tied, &sheet(Some(icon(9, true)), "b")), [shape_key("5")]);
    let renamed = sheet(Some(icon(9, true).replace("\"I\"", "\"J\"")), "a");
    assert_eq!(writes(&tied, &renamed), [shape_key("9")]);
}
