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
    assert_eq!(member_of(tree.root(), "8").as_deref(), Some("7"));
    assert_eq!(member_of(tree.root(), "2").as_deref(), Some("2"));
    assert!(member(tree.root(), "7").is_some());
}
