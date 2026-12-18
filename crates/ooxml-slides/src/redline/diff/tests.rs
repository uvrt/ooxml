#![allow(clippy::unwrap_used, clippy::expect_used)]

// Made-up decks from the oracle's frozen pptx-agent inputs: test_golden's pilot-retrospective
// deck (four slides, 256-259, the third with notes), a one-slide deck with a 3-column table
// (cells "r<row>c<column>"), one with a bar chart (North, Q1-Q2) and one with two SmartArt
// lists ("Plan", "Build", ...); each changed as a test needs.

use crate::redline::{plan, with_copies, Diff, Entry, Plan};
use crate::table::structure::delete_column;
use crate::Deck;
use ooxml_opc::{Limits, Package};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, local};
use std::sync::Arc;

const INPUTS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../ooxml-oracle/frozen/pptx-agent/streams/inputs/"
);
const PILOT: &str = "ea2c5453e264914b79f4286ed5bd13b1e8426687424b16ff42f75b438b19b03f.pptx";
const TABLE: &str = "78bd6b05d33ecf4f69c9e950eda309c4ec3dc2af20559bcde098e86c26968098.pptx";
const CHART: &str = "54753e2ef3e476366eb64d068e0cc1d14cf2ec5aa2665a5d8b799eb92242b0a6.pptx";
const SMARTART: &str = "262992b239d7542487b933aada5d5e5c25da4256f8860fd4625ff082102dd5c8.pptx";
const PRES: &str = "ppt/presentation.xml";
const DELETED: &str = r#"<a:srgbClr val="C00000"/>"#;
const INSERTED: &str = r#"<a:srgbClr val="00B050"/>"#;

fn open(name: &str) -> Package {
    let bytes = std::fs::read(format!("{INPUTS}{name}")).unwrap();
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

fn xml(package: &Package, part: &str) -> String {
    String::from_utf8(package.tree(part).unwrap().unwrap().write()).unwrap()
}

fn with_text(package: &Package, part: &str, old: &str, new: &str) -> Package {
    let was = xml(package, part);
    assert!(was.contains(old), "{part}: {old}");
    package.with_bytes(part, Arc::from(was.replacen(old, new, 1).into_bytes()))
}

/// The copies a save of `now` against `base` writes, and the deck with them.
fn saved(now: &Package, base: &Package) -> (Vec<Entry>, Package) {
    let entries = plan(now, base).unwrap();
    let diff = Diff::between(now, base).unwrap();
    let plan = Plan {
        save: "a1b2c3-7",
        base: "0f1e2d3c",
        entries: &entries,
    };
    let out = with_copies(now, base, &plan, Some(&diff)).unwrap();
    (entries, out)
}

/// The parts of the copies (the slides past `now`'s).
fn copies(out: &Package, now: &Package) -> Vec<String> {
    let count = Deck::read(now.clone()).unwrap().slides().len();
    Deck::read(out.clone()).unwrap().slides()[count..]
        .iter()
        .map(|s| s.part.clone())
        .collect()
}

/// The one copy's part and XML.
fn only_copy(out: &Package, now: &Package) -> (String, String) {
    let parts = copies(out, now);
    assert_eq!(parts.len(), 1, "{parts:?}");
    let part = parts[0].clone();
    let text = xml(out, &part);
    (part, text)
}

/// The part a slide's relationship of a type ending `/kind` targets.
fn target(package: &Package, part: &str, kind: &str) -> String {
    package
        .relationships(part)
        .unwrap()
        .iter()
        .find(|r| r.rel_type.ends_with(&format!("/{kind}")))
        .and_then(|r| r.target_part.clone())
        .unwrap()
}

const CHANGED: Entry = Entry::Changed { now: 257, base: 257 };

#[test]
fn changed_text_is_marked_word_by_word_on_one_copy() {
    let base = open(PILOT);
    let now = with_text(&base, "ppt/slides/slide2.xml", "Lessons learned", "Lessons we learned");
    let (entries, out) = saved(&now, &base);
    assert_eq!(entries, [CHANGED]);
    let (_, copy) = only_copy(&out, &now);
    assert!(copy.contains("Slide 2 changed"), "{copy}");
    assert!(copy.contains(INSERTED), "{copy}");
    assert!(!copy.contains("Moved from"), "{copy}");
}

#[test]
fn a_change_undone_or_slides_only_reordered_give_no_copy() {
    let base = open(PILOT);
    let there = with_text(&base, "ppt/slides/slide2.xml", "Agenda", "Plan");
    let back = with_text(&there, "ppt/slides/slide2.xml", "Plan", "Agenda");
    assert_eq!(plan(&back, &base).unwrap(), []);
    let reordered = swapped(&base);
    assert_eq!(plan(&reordered, &base).unwrap(), []);
    // the original's id stamp alone is no change either
    let stamped = with_text(
        &base,
        "ppt/slides/slide2.xml",
        r#"<p:cNvPr id="2" name="Title 1"/>"#,
        r#"<p:cNvPr id="2" name="Title 1"><a:extLst><a:ext uri="{4D9F3A21-7C6B-4E52-9E1A-PPTXAGENTID01}"><pa:id xmlns:pa="https://github.com/uvrt/pptx-agent/2026/ids" val="2"/></a:ext></a:extLst></p:cNvPr>"#,
    );
    assert_eq!(plan(&stamped, &base).unwrap(), []);
}

/// The deck with its second and third slides in each other's place.
fn swapped(package: &Package) -> Package {
    let text = xml(package, PRES);
    let entry = |id: &str| {
        let at = text.find(&format!(r#"<p:sldId id="{id}""#)).unwrap();
        let end = at + text[at..].find("/>").unwrap() + 2;
        text[at..end].to_owned()
    };
    let (a, b) = (entry("257"), entry("258"));
    let swapped = text
        .replacen(&a, "\u{1}", 1)
        .replacen(&b, &a, 1)
        .replacen('\u{1}', &b, 1);
    package.with_bytes(PRES, Arc::from(swapped.into_bytes()))
}

#[test]
fn a_slide_moved_and_changed_says_where_it_was() {
    let base = open(PILOT);
    let now = with_text(&swapped(&base), "ppt/slides/slide2.xml", "Agenda", "Our agenda");
    let (entries, out) = saved(&now, &base);
    assert_eq!(entries, [CHANGED]);
    let (_, copy) = only_copy(&out, &now);
    assert!(copy.contains("Slide 3 changed"), "{copy}");
    assert!(copy.contains("Moved from 2"), "{copy}");
}

#[test]
fn notes_only_give_a_copy_with_its_notes_marked() {
    let base = open(PILOT);
    let notes = target(&base, "ppt/slides/slide3.xml", "notesSlide");
    let now = with_text(&base, &notes, "about six weeks", "about eight weeks");
    let (entries, out) = saved(&now, &base);
    assert_eq!(entries, [Entry::Changed { now: 258, base: 258 }]);
    let (part, copy) = only_copy(&out, &now);
    assert!(copy.contains("Notes changed"), "{copy}");
    assert!(!copy.contains(INSERTED), "the slide itself is not marked: {copy}");
    let copied_notes = target(&out, &part, "notesSlide");
    assert_ne!(copied_notes, notes);
    let marked = xml(&out, &copied_notes);
    assert!(marked.contains(DELETED) && marked.contains(INSERTED), "{marked}");
    assert!(
        !xml(&out, &notes).contains(INSERTED),
        "the slide's own notes are untouched"
    );
}

#[test]
fn shapes_added_removed_and_moved_are_named_on_the_label() {
    let base = open(PILOT);
    let part = "ppt/slides/slide1.xml";
    let text = xml(&base, part);
    let start = text.find("<p:sp>").unwrap();
    let second = start + 1 + text[start + 1..].find("<p:sp>").unwrap();
    let end = second + text[second..].find("</p:sp>").unwrap() + "</p:sp>".len();
    let subtitle = &text[second..end];
    let callout = r#"<p:sp><p:nvSpPr><p:cNvPr id="7" name="Callout 6"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="100" y="100"/><a:ext cx="1000000" cy="300000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Draft</a:t></a:r></a:p></p:txBody></p:sp>"#;
    let now = text.replacen(subtitle, callout, 1);
    let now = base.with_bytes(part, Arc::from(now.into_bytes()));
    let now = with_text(
        &now,
        part,
        r#"<p:spPr/>"#,
        r#"<p:spPr><a:xfrm><a:off x="5" y="5"/><a:ext cx="5" cy="5"/></a:xfrm></p:spPr>"#,
    );
    let (entries, out) = saved(&now, &base);
    assert_eq!(entries, [Entry::Changed { now: 256, base: 256 }]);
    let (_, copy) = only_copy(&out, &now);
    assert!(
        copy.contains("Added: shape &apos;Callout 6&apos;") || copy.contains("Added: shape 'Callout 6'"),
        "{copy}"
    );
    assert!(copy.contains("Removed: shape"), "{copy}");
    assert!(copy.contains("Subtitle 2"), "{copy}");
    assert!(copy.contains("Formatting/position changed:"), "{copy}");
    assert!(copy.contains("Title 1"), "{copy}");
    // the removed shape is not drawn again
    assert!(!copy.contains("Customer portal pilot"), "{copy}");
}

#[test]
fn a_creation_id_of_another_slide_is_a_removed_and_a_new_slide() {
    let base = open(PILOT);
    let ext = |id: &str| {
        format!(
            r#"<p:extLst><p:ext uri="{{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}}"><p14:creationId xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" val="{id}"/></p:ext></p:extLst></p:sld>"#
        )
    };
    let base = with_text(&base, "ppt/slides/slide2.xml", "</p:sld>", &ext("1111"));
    let now = with_text(&base, "ppt/slides/slide2.xml", r#"val="1111""#, r#"val="2222""#);
    assert_eq!(
        plan(&now, &base).unwrap(),
        [Entry::Removed { base: 257 }, Entry::New { now: 257 }]
    );
    // a removed slide's copy goes after the slide before it
    let gone = crate::slide_list::with_removed(&base, PRES, 258).unwrap().package;
    let now = with_text(&gone, "ppt/slides/slide4.xml", "Next steps", "Then");
    assert_eq!(
        plan(&now, &base).unwrap(),
        [Entry::Removed { base: 258 }, Entry::Changed { now: 259, base: 259 }]
    );
}

#[test]
fn a_group_member_is_marked_inside_its_group() {
    let group = |text: &str| {
        format!(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="Group 8"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="10" name="Box 9"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:spTree>"#
        )
    };
    let base = with_text(
        &open(PILOT),
        "ppt/slides/slide2.xml",
        "</p:spTree>",
        &group("Owner: Ana"),
    );
    let now = with_text(&base, "ppt/slides/slide2.xml", "Owner: Ana", "Owner: Ben");
    let (entries, out) = saved(&now, &base);
    assert_eq!(entries, [CHANGED]);
    let (_, copy) = only_copy(&out, &now);
    let at = copy.find("Group 8").unwrap();
    assert!(copy[at..].contains(DELETED) && copy[at..].contains(INSERTED), "{copy}");
    assert!(!copy[..at].contains(INSERTED), "{copy}");
}

/// The deck's table slide with `change` made to its `a:tbl`.
fn with_table(package: &Package, change: impl FnOnce(&mut Owned)) -> Package {
    let part = "ppt/slides/slide1.xml";
    let tree = package.tree(part).unwrap().unwrap();
    let nodes = find_path(tree.root(), "tbl").unwrap();
    let mut owned = Owned::open(crate::reshape::element_at(tree.root(), &nodes).unwrap());
    change(&mut owned);
    let root = crate::reshape::replaced_at(tree.root(), &nodes, owned.close()).unwrap();
    package.with_tree(part, tree.with_root(Arc::new(root))).unwrap()
}

/// The child-node places down to the first element (depth first) of local name `name`.
fn find_path(element: &ooxml_xml::Element, name: &str) -> Option<Vec<usize>> {
    if local(element) == name {
        return Some(Vec::new());
    }
    element.children().iter().enumerate().find_map(|(k, n)| {
        let mut below = find_path(n.as_element()?, name)?;
        below.insert(0, k);
        Some(below)
    })
}

fn find<'a>(element: &'a ooxml_xml::Element, name: &str) -> Option<&'a ooxml_xml::Element> {
    if local(element) == name {
        return Some(element);
    }
    element.child_elements().find_map(|e| find(e, name))
}

/// The rows of the copy's table: each cell's XML.
fn rows(copy: &str) -> Vec<Vec<String>> {
    let tree = ooxml_xml::parse(copy.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let table = find(tree.root(), "tbl").unwrap();
    ooxml_xml::view::children(table, "tr")
        .map(|r| {
            ooxml_xml::view::children(r, "tc")
                .map(|c| String::from_utf8(ooxml_xml::Tree::from_root(Arc::new(c.clone())).write()).unwrap())
                .collect()
        })
        .collect()
}

#[test]
fn table_rows_added_and_removed_are_marked_and_put_back() {
    let base = open(TABLE);
    let text = xml(&base, "ppt/slides/slide1.xml");
    let first = text.find("<a:tr ").unwrap();
    let second = first + 1 + text[first + 1..].find("<a:tr ").unwrap();
    let end = second + text[second..].find("</a:tr>").unwrap() + "</a:tr>".len();
    let row = &text[second..end];
    let added = row.replace(">r1c", ">r9c").replace(r#"val="10002""#, r#"val="10099""#);
    let now = text
        .replacen(row, "", 1)
        .replacen("</a:tbl>", &format!("{added}</a:tbl>"), 1);
    let now = base.with_bytes("ppt/slides/slide1.xml", Arc::from(now.into_bytes()));
    let (entries, out) = saved(&now, &base);
    assert_eq!(entries, [Entry::Changed { now: 256, base: 256 }]);
    let (_, copy) = only_copy(&out, &now);
    let table = rows(&copy);
    let base_rows = rows(&xml(&base, "ppt/slides/slide1.xml")).len();
    assert_eq!(
        table.len(),
        base_rows + 1,
        "the removed row put back, the added one kept"
    );
    let row1 = &table[1];
    assert!(row1.iter().all(|c| c.contains(DELETED)), "{row1:?}");
    assert!(row1[0].contains(">r1c0<"), "{row1:?}");
    let last = table.last().unwrap();
    assert!(
        last.iter().all(|c| c.contains(INSERTED) && c.contains(">r9c")),
        "{last:?}"
    );
    assert!(table[0].iter().all(|c| !c.contains(DELETED) && !c.contains(INSERTED)));
}

#[test]
fn a_table_column_removed_is_put_back_struck() {
    let base = open(TABLE);
    let now = with_table(&base, |t| {
        delete_column(t, "table", 1).unwrap();
    });
    let now = with_text(&now, "ppt/slides/slide1.xml", ">r0c0<", ">Name<");
    let (entries, out) = saved(&now, &base);
    assert_eq!(entries, [Entry::Changed { now: 256, base: 256 }]);
    let (_, copy) = only_copy(&out, &now);
    let table = rows(&copy);
    assert!(table.iter().all(|r| r.len() == 3), "{table:?}");
    assert!(table.iter().all(|r| r[1].contains(DELETED)), "{table:?}");
    assert!(
        table[0][0].contains(DELETED) && table[0][0].contains(INSERTED),
        "{:?}",
        table[0]
    );
    assert!(
        table[1][2].contains(">r1c2<") && !table[1][2].contains(DELETED),
        "{:?}",
        table[1]
    );
    let width = |xml: &str| {
        let at = xml.find("<p:xfrm>").unwrap();
        let cx = xml[at..].find(r#"cx=""#).unwrap() + at + 4;
        xml[cx..cx + xml[cx..].find('"').unwrap()].parse::<i64>().unwrap()
    };
    assert!(width(&copy) > width(&xml(&now, "ppt/slides/slide1.xml")));
}

#[test]
fn a_merged_table_on_another_grid_is_named_not_marked() {
    let base = open(TABLE);
    let now = with_text(&base, "ppt/slides/slide1.xml", "<a:tc>", r#"<a:tc gridSpan="2">"#);
    let now = with_table(&now, |t| {
        delete_column(t, "table", 2).unwrap_or_else(|_| panic!("delete"));
    });
    let now = with_text(&now, "ppt/slides/slide1.xml", ">r1c0<", ">changed<");
    let (_, out) = saved(&now, &base);
    let (_, copy) = only_copy(&out, &now);
    assert!(copy.contains("Table changed:"), "{copy}");
    assert!(!copy.contains(DELETED), "{copy}");
}

/// The chart deck with a title `title` on its chart.
fn titled(title: &str) -> Package {
    let base = open(CHART);
    let chart = r#"<c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>"#
        .to_owned()
        + title
        + "</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title>";
    with_text(&base, "ppt/charts/chart1.xml", "<c:chart>", &chart)
}

#[test]
fn a_chart_title_is_marked_in_the_copy_s_own_chart() {
    let base = titled("Sales");
    let now = with_text(&base, "ppt/charts/chart1.xml", ">Sales<", ">Sales 2026<");
    let (entries, out) = saved(&now, &base);
    assert_eq!(entries, [Entry::Changed { now: 256, base: 256 }]);
    let (part, copy) = only_copy(&out, &now);
    assert!(!copy.contains("Chart data changed"), "{copy}");
    let chart = target(&out, &part, "chart");
    assert_ne!(chart, "ppt/charts/chart1.xml");
    assert!(xml(&out, &chart).contains(INSERTED));
    assert!(!xml(&out, "ppt/charts/chart1.xml").contains(INSERTED));
}

#[test]
fn chart_data_changed_is_a_line() {
    let base = titled("Sales");
    let now = with_text(&base, "ppt/charts/chart1.xml", "<c:v>0.4</c:v>", "<c:v>0.9</c:v>");
    let (_, out) = saved(&now, &base);
    let (_, copy) = only_copy(&out, &now);
    assert!(copy.contains("Chart data changed:"), "{copy}");
}

#[test]
fn smartart_texts_changed_are_a_line() {
    let base = open(SMARTART);
    let now = with_text(&base, "ppt/diagrams/data1.xml", "<a:t>Plan</a:t>", "<a:t>Prepare</a:t>");
    let (entries, out) = saved(&now, &base);
    assert_eq!(entries.len(), 1, "{entries:?}");
    let (_, copy) = only_copy(&out, &now);
    let line = copy.find("SmartArt").map(|at| &copy[at..at + 120]).unwrap_or(&copy);
    assert!(
        line.contains("removed") && line.contains("Plan") && line.contains("Prepare"),
        "{line}"
    );
}

#[test]
fn another_layout_is_a_design_change() {
    let base = open(PILOT);
    let rels = "ppt/slides/_rels/slide2.xml.rels";
    let was = xml(&base, rels);
    let layout = was
        .split("slideLayouts/")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_owned();
    let other = if layout == "slideLayout6.xml" {
        "slideLayout7.xml"
    } else {
        "slideLayout6.xml"
    };
    let now = with_text(&base, rels, &layout, other);
    let (entries, out) = saved(&now, &base);
    assert_eq!(entries, [CHANGED]);
    let (_, copy) = only_copy(&out, &now);
    assert!(copy.contains("Design changed"), "{copy}");
}

#[test]
fn pictures_added_and_removed_are_named() {
    let base = open(PILOT);
    let types = with_text(
        &base,
        "[Content_Types].xml",
        "<Default ",
        r#"<Default Extension="png" ContentType="image/png"/><Default "#,
    );
    let with_image = types.with_bytes("ppt/media/image1.png", Arc::from(&b"\x89PNG made-up"[..]));
    let rels = "ppt/slides/_rels/slide4.xml.rels";
    let with_rel = with_text(
        &with_image,
        rels,
        "</Relationships>",
        r#"<Relationship Id="rId99" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/></Relationships>"#,
    );
    let pic = r#"<p:pic><p:nvPicPr><p:cNvPr id="8" name="Logo 7"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId99"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100000" cy="100000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic></p:spTree>"#;
    let pictured = with_text(&with_rel, "ppt/slides/slide4.xml", "</p:spTree>", pic);
    let (entries, out) = saved(&pictured, &with_rel);
    assert_eq!(entries, [Entry::Changed { now: 259, base: 259 }]);
    let (_, copy) = only_copy(&out, &pictured);
    assert!(copy.contains("Added: picture"), "{copy}");
    let (_, out) = saved(&with_rel, &pictured);
    let (_, copy) = only_copy(&out, &with_rel);
    assert!(copy.contains("Removed: picture"), "{copy}");
    assert!(!copy.contains("rId99"), "{copy}");
}

#[test]
fn the_same_save_gives_the_same_bytes() {
    let base = open(PILOT);
    let now = with_text(&base, "ppt/slides/slide2.xml", "Next steps", "What comes next");
    let gone = crate::slide_list::with_removed(&now, PRES, 259).unwrap().package;
    let (first, a) = saved(&gone, &base);
    let (second, b) = saved(&gone, &base);
    assert_eq!(first, second);
    assert_eq!(first, [CHANGED, Entry::Removed { base: 259 }]);
    assert_eq!(a.save().unwrap(), b.save().unwrap());
    assert!(child(
        Deck::read(a).unwrap().package().tree(PRES).unwrap().unwrap().root(),
        "sldIdLst"
    )
    .is_some());
}

/// A notes page's body is marked at its own place, though an equal text body before it (one
/// node, under ooxml-xml's `share-all`) is found first by a search.
#[test]
fn the_notes_body_is_marked_where_it_is() {
    use crate::identity_tests::{members, slide, sp};
    let root = slide(&format!("{}{}", sp("", ""), sp("", r#"<p:ph type="body" idx="1"/>"#)));
    let kids = members(&root);
    assert!(
        std::ptr::eq(child(&kids[2], "txBody").unwrap(), child(&kids[3], "txBody").unwrap()),
        "one node (share-all)"
    );
    let marked = Owned::open(child(&kids[2], "txBody").unwrap())
        .with(Owned::like(child(&kids[2], "txBody").unwrap().name(), "p"))
        .close();
    let changed = super::parts::with_body_text(&root, &marked).unwrap();
    let after = members(&changed);
    assert!(Arc::ptr_eq(&after[2], &kids[2]), "the other shape untouched");
    assert_eq!(child(&after[3], "txBody").unwrap().child_elements().count(), 3);
}
