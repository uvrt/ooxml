#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use ooxml_store::{KeySet, Seq, StepInfo};

const DECK: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";

fn opened() -> Package {
    Package::open(Arc::from(DECK), &ooxml_base::Limits::default()).unwrap()
}

/// Their version: the deck with its first slide's XML as `edit` makes it.
fn theirs(edit: impl Fn(String) -> String) -> Package {
    let package = opened();
    let xml = String::from_utf8(package.read(SLIDE).unwrap().unwrap().to_vec()).unwrap();
    let tree = ooxml_xml::parse(edit(xml).as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let saved = package.with_tree(SLIDE, tree).unwrap().save().unwrap();
    Package::open(Arc::from(saved), &ooxml_base::Limits::default()).unwrap()
}

fn shape(local: &str) -> DeckKey {
    DeckKey::Shape {
        part: SLIDE.to_owned(),
        local: local.to_owned(),
    }
}

/// A step of ours that read `reads` and wrote `writes`.
fn step(reads: Vec<DeckKey>, writes: Vec<DeckKey>) -> StepInfo<DeckKey> {
    StepInfo {
        step: Seq(2),
        from: Seq(1),
        number: 2,
        from_number: 1,
        caller: None,
        foreign: false,
        reads: KeySet::of(reads),
        writes: KeySet::of(writes),
        merges: KeySet::of(Vec::new()),
    }
}

fn touches(arrival: &Arrival, step: &StepInfo<DeckKey>) -> bool {
    arrival.touches(step, false, &Since::default())
}

/// A text box of ours or theirs, stamped `local` with the id `id`.
fn added(id: u32, local: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="TextBox {id}"><a:extLst><a:ext uri="{}"><pa:id xmlns:pa="https://github.com/uvrt/pptx-agent/2026/ids" val="{local}"/></a:ext></a:extLst></p:cNvPr><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#,
        ooxml_slides::ids::STAMP_URI
    )
}

#[test]
fn a_shape_both_changed_touches_and_another_shape_does_not() {
    let base = DeckDoc::opened(opened());
    let arrival = Arrival::plan(
        &base,
        theirs(|x| x.replace("Authoring integration fixture", "their title")),
    );
    assert_eq!(arrival.parts(), vec![SLIDE.to_owned()]);
    let content = DeckKey::Content(SLIDE.to_owned());
    // a writer of the title
    assert!(touches(
        &arrival,
        &step(vec![shape("1")], vec![shape("1"), content.clone()])
    ));
    // a writer of another shape, reading by shape
    let part = DeckKey::Part(SLIDE.to_owned());
    assert!(!touches(
        &arrival,
        &step(vec![part.clone(), shape("2")], vec![shape("2"), content.clone()])
    ));
    // a reader of the whole slide, and a writer of it whole
    assert!(touches(
        &arrival,
        &step(vec![part.clone(), content.clone()], vec![shape("2")])
    ));
    assert!(touches(&arrival, &step(vec![], vec![part, content])));
}

#[test]
fn their_background_touches_a_step_that_changed_the_members_only() {
    let base = DeckDoc::opened(opened());
    let arrival = Arrival::plan(&base, theirs(|x| x.replace("FFF7ED", "FF0000")));
    assert_eq!(arrival.parts(), vec![SLIDE.to_owned()]);
    let sheet = DeckKey::Sheet(SLIDE.to_owned());
    // a shape added here (the members and their order) meets a change outside them
    assert!(touches(&arrival, &step(vec![sheet.clone()], vec![sheet, shape("7")])));
    // a shape's text does not
    assert!(!touches(&arrival, &step(vec![shape("2")], vec![shape("2")])));
}

#[test]
fn a_shape_both_added_under_one_id_does_not_touch() {
    let base = DeckDoc::opened(opened());
    let arrival = Arrival::plan(
        &base,
        theirs(|x| x.replace("</p:spTree>", &format!("{}</p:spTree>", added(7, "7")))),
    );
    assert_eq!(arrival.parts(), vec![SLIDE.to_owned()]);
    let sheet = DeckKey::Sheet(SLIDE.to_owned());
    // ours added under the same id and stamp: two new shapes, both kept
    assert!(!touches(&arrival, &step(vec![sheet.clone()], vec![sheet, shape("7")])));
}

#[test]
fn a_copy_powerpoint_made_comes_in_without_the_stamp() {
    let base = DeckDoc::opened(theirs(|x| {
        x.replace("</p:spTree>", &format!("{}</p:spTree>", added(7, "7")))
    }));
    let copy = added(9, "7");
    let arrival = Arrival::plan(
        &base,
        theirs(|x| x.replace("</p:spTree>", &format!("{}{copy}</p:spTree>", added(7, "7")))),
    );
    // by shape: the copy is a shape of its own, by its id
    assert_eq!(arrival.parts(), vec![SLIDE.to_owned()]);
}

/// Their slide's `commentRel` extension (a comment's bookkeeping) is not a change of the slide
/// that meets ours: a writer of its members or of its own extensions does not touch it; any
/// other change outside the shape tree does.
#[test]
fn a_comment_extension_of_theirs_meets_no_writer_of_the_slide() {
    let base = DeckDoc::opened(opened());
    let ext = r#"<p:extLst><p:ext uri="{6950BFC3-D8DA-4A85-94F7-54DA5524770B}"><p188:commentRel xmlns:p188="http://schemas.microsoft.com/office/powerpoint/2018/8/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId9"/></p:ext></p:extLst></p:sld>"#;
    let sheet = DeckKey::Sheet(SLIDE.to_owned());
    let part = DeckKey::Part(SLIDE.to_owned());
    let content = DeckKey::Content(SLIDE.to_owned());
    let writer = step(
        vec![part.clone(), sheet.clone()],
        vec![sheet.clone(), shape("9"), content.clone()],
    );
    let commented = Arrival::plan(&base, theirs(|x| x.replace("</p:sld>", ext)));
    assert!(!touches(&commented, &writer));
    let coloured = Arrival::plan(
        &base,
        theirs(|x| x.replace("<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>", "")),
    );
    assert!(touches(&coloured, &writer));
}

const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";

/// Their version: the deck with the part `part`'s XML as `edit` makes it.
fn theirs_part(part: &str, edit: impl Fn(String) -> String) -> Package {
    let package = opened();
    let xml = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let tree = ooxml_xml::parse(edit(xml).as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let saved = package.with_tree(part, tree).unwrap().save().unwrap();
    Package::open(Arc::from(saved), &ooxml_base::Limits::default()).unwrap()
}

#[test]
fn a_layout_list_they_changed_meets_no_reader_or_writer_of_the_master() {
    let base = DeckDoc::opened(opened());
    let from = theirs_part(MASTER, |xml| {
        xml.replace(
            "</p:sldLayoutIdLst>",
            r#"<p:sldLayoutId id="2147483650" r:id="rId9"/></p:sldLayoutIdLst>"#,
        )
    });
    let arrival = Arrival::plan(&base, from);
    assert!(arrival
        .shaped
        .get(MASTER)
        .is_some_and(|by| by.quiet && by.unlisted.is_some()));
    // a step that read the master whole (a slide's text laid out in its design), and one that
    // listed a layout of its own on it
    let design = step(
        vec![DeckKey::Part(MASTER.to_owned()), DeckKey::Content(MASTER.to_owned())],
        vec![],
    );
    let listed = step(
        vec![],
        vec![DeckKey::Sheet(MASTER.to_owned()), DeckKey::Content(MASTER.to_owned())],
    );
    assert!(!touches(&arrival, &design));
    assert!(!touches(&arrival, &listed));
}

#[test]
fn a_master_shape_they_changed_meets_a_reader_of_the_master() {
    let base = DeckDoc::opened(opened());
    let from = theirs_part(MASTER, |xml| {
        let at = xml.find("<a:off ").unwrap();
        let end = at + xml[at..].find("/>").unwrap() + 2;
        format!("{}<a:off x=\"1\" y=\"1\"/>{}", &xml[..at], &xml[end..])
    });
    let arrival = Arrival::plan(&base, from);
    assert!(arrival
        .shaped
        .get(MASTER)
        .is_some_and(|by| !by.quiet && by.unlisted.is_none()));
    let design = step(
        vec![DeckKey::Part(MASTER.to_owned()), DeckKey::Content(MASTER.to_owned())],
        vec![],
    );
    assert!(touches(&arrival, &design));
}

/// A presentation part whose master list holds `masters` (`sldMasterId`, `r:id`).
fn presentation_of(masters: &[(u64, &str)]) -> Tree {
    let entries: String = masters
        .iter()
        .map(|(id, rid)| format!(r#"<p:sldMasterId id="{id}" r:id="{rid}"/>"#))
        .collect();
    let xml = format!(
        r#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldMasterIdLst>{entries}</p:sldMasterIdLst><p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst></p:presentation>"#
    );
    ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap()
}

fn targets_of(pairs: &[(&str, &str)]) -> templates::Targets {
    pairs
        .iter()
        .map(|(rid, part)| ((*rid).to_owned(), (*part).to_owned()))
        .collect()
}

#[test]
fn masters_both_added_are_both_kept_theirs_first_and_adding_one_meets_nothing() {
    let m = |n: u32| format!("ppt/slideMasters/slideMaster{n}.xml");
    let base = presentation_of(&[(2_147_483_648, "rId1")]);
    // both drew the next id and relationship id, for masters of their own
    let here = presentation_of(&[(2_147_483_648, "rId1"), (2_147_483_650, "rId7")]);
    let theirs = presentation_of(&[(2_147_483_648, "rId1"), (2_147_483_650, "rId7")]);
    let (b, h, t) = (
        targets_of(&[("rId1", &m(1))]),
        targets_of(&[("rId1", &m(1)), ("rId7", &m(3))]),
        targets_of(&[("rId1", &m(1)), ("rId7", &m(2))]),
    );
    let masters = presentation::Masters {
        base: &b,
        here: &h,
        theirs: &t,
    };
    let made = presentation::merged(&here, Some(&base), &theirs, &masters, &mut |_| None);
    let list = ooxml_xml::view::child(made.tree.root(), "sldMasterIdLst").unwrap();
    let entries: Vec<&Arc<ooxml_xml::Element>> = list.child_elements().collect();
    assert_eq!(entries.len(), 3);
    // theirs first; ours an element of its own (its relationship id renamed when the
    // relationships merge), not theirs, though alike
    let theirs_entry = ooxml_xml::view::child(theirs.root(), "sldMasterIdLst")
        .unwrap()
        .child_elements()
        .nth(1)
        .unwrap();
    assert!(Arc::ptr_eq(entries[1], theirs_entry));
    assert!(!Arc::ptr_eq(entries[2], theirs_entry) && **entries[2] == **theirs_entry);
    // a master added is not a change that meets
    assert!(presentation::changed(Some(&base), Some(&theirs)).is_empty());
}

struct Still;

impl ooxml_store::Clock for Still {
    fn monotonic(&self) -> std::time::Duration {
        std::time::Duration::ZERO
    }
}

const LAYOUT: &str = "ppt/slideLayouts/slideLayout1.xml";
const PNG: (&str, &str) = ("png", "image/png");

/// `package` with `part` related to the made-up picture `data` (its file found or stored); the relationship's id.
fn showing(package: &Package, part: &str, data: &str) -> (Package, String) {
    let data = Arc::from(format!("\u{89}PNG {data}").into_bytes());
    let (stored, media) = ooxml_slides::pictures::with_media(package, &data, PNG).unwrap();
    ooxml_slides::pictures::with_image_relationship(&stored, part, &media).unwrap()
}

/// `package` with the relationship `id` of `part`, which nothing names, let go, and the file only it led to.
fn let_go(package: &Package, part: &str, id: &str) -> Package {
    ooxml_opc::release::release(package, part, &[id.to_owned()])
        .unwrap()
        .package
}

/// The deck after `theirs`, made from `base`, came in on `ours`; no relationship of it leads to a missing part.
fn taken_in(base: &Package, ours: &Package, theirs: &Package) -> Package {
    let theirs = Package::open(Arc::from(theirs.save().unwrap()), &ooxml_base::Limits::default()).unwrap();
    let store = Store::new(
        DeckDoc::opened(ours.clone()),
        ooxml_store::StoreConfig::default(),
        Arc::new(Still),
    );
    let mut tx = store.begin(&Default::default());
    let base = DeckDoc::opened(base.clone());
    assert!(Arrival::plan(&base, theirs).prepare(&mut tx, &base).is_ok());
    let now = tx.doc().package().clone();
    for source in now.part_names().iter().filter_map(|n| ooxml_opc::name::rels_owner(n)) {
        let related = now.relationships(&source).unwrap();
        for target in related.iter().filter_map(|r| r.target_part.as_deref()) {
            assert!(now.has_part(target), "{source} -> {target}");
        }
    }
    now
}

/// The pictures `part` relates to, by their content.
fn shown(package: &Package, part: &str) -> Vec<String> {
    let rels = package.relationships(part).unwrap();
    let images = rels.iter().filter(|r| r.rel_type.ends_with("/image"));
    let read = |target: &str| package.read(target).unwrap().unwrap();
    let mut out: Vec<String> = images
        .map(|r| String::from_utf8_lossy(&read(r.target_part.as_deref().unwrap())).into_owned())
        .collect();
    out.sort();
    out
}

/// The content of the made-up picture `name`, as [`shown`] reads it.
fn picture(name: &str) -> String {
    String::from_utf8_lossy(format!("\u{89}PNG {name}").as_bytes()).into_owned()
}

/// A picture theirs shows from a file taken away here comes with it.
#[test]
fn a_picture_of_theirs_brings_its_file() {
    let before = shown(&opened(), SLIDE).len();
    let (base, id) = showing(&opened(), LAYOUT, "old");
    let gone = let_go(&base, LAYOUT, &id);
    let theirs = showing(&base, SLIDE, "old").0;
    let now = taken_in(&base, &gone, &theirs);
    assert!(shown(&now, SLIDE).contains(&picture("old")));
    assert_eq!(shown(&now, SLIDE).len(), before + 1);
}

/// The same where a picture put here since took the file's name: each place shows its own.
#[test]
fn a_picture_of_theirs_never_shows_one_of_ours_under_its_name() {
    let (base, id) = showing(&opened(), LAYOUT, "old");
    let theirs = showing(&base, SLIDE, "old").0;
    let ours = showing(&let_go(&base, LAYOUT, &id), LAYOUT, "new").0;
    let now = taken_in(&base, &ours, &theirs);
    assert!(shown(&now, SLIDE).contains(&picture("old")), "{:?}", shown(&now, SLIDE));
    assert!(shown(&now, LAYOUT).contains(&picture("new")));
    assert!(!shown(&now, LAYOUT).contains(&picture("old")));
}

/// A picture taken away here stays away where theirs changes its part's relationships for something else.
#[test]
fn a_picture_taken_away_here_stays_away() {
    let (base, id) = showing(&opened(), LAYOUT, "old");
    let mut expected = shown(&opened(), LAYOUT);
    expected.push(picture("beside"));
    expected.sort();
    let theirs = showing(&base, LAYOUT, "beside").0;
    let now = taken_in(&base, &let_go(&base, LAYOUT, &id), &theirs);
    assert_eq!(shown(&now, LAYOUT), expected);
}

/// A slide put on another layout here stays on it, and on that one alone, where theirs adds a picture to it.
#[test]
fn a_slide_keeps_the_layout_given_here() {
    let (base, new) = ooxml_opc::write::with_copy(&opened(), LAYOUT).unwrap();
    let rels = "ppt/slides/_rels/slide1.xml.rels";
    let layouts = |package: &Package| -> Vec<String> {
        let related = package.relationships(SLIDE).unwrap();
        let found = related.iter().filter(|r| r.rel_type.ends_with("/slideLayout"));
        found.filter_map(|r| r.target_part.clone()).collect()
    };
    let file = |part: &str| part.rsplit('/').next().unwrap().to_owned();
    let text = String::from_utf8(base.read(rels).unwrap().unwrap().to_vec()).unwrap();
    let moved = text.replace(&file(LAYOUT), &file(&new));
    let tree = ooxml_xml::parse(moved.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let ours = base.with_tree(rels, tree).unwrap();
    let now = taken_in(&base, &ours, &showing(&base, SLIDE, "theirs").0);
    assert_eq!(layouts(&now), [new]);
}
