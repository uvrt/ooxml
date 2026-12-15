use super::*;
use ooxml_opc::Limits;

const DECK: &[u8] = include_bytes!("../../tests/fixtures/authoring-integration.pptx");

fn package() -> Package {
    Package::open(Arc::from(DECK), &Limits::default()).unwrap()
}

fn deck() -> Deck {
    Deck::read(package()).unwrap()
}

#[test]
fn reads_the_slides_in_order_with_their_layout_and_master() {
    let deck = deck();
    assert_eq!(deck.presentation(), "ppt/presentation.xml");
    assert_eq!(
        deck.slides(),
        [SlideEntry {
            id: 256,
            part: "ppt/slides/slide1.xml".into(),
            layout: Some("ppt/slideLayouts/slideLayout1.xml".into()),
            master: Some("ppt/slideMasters/slideMaster1.xml".into()),
            notes: None,
        }]
    );
    assert_eq!(deck.slide(256).map(|s| s.part.as_str()), Some("ppt/slides/slide1.xml"));
    assert_eq!(deck.slide(257), None);
}

#[test]
fn knows_its_parts_by_kind() {
    let deck = deck();
    assert_eq!(
        deck.parts(PartKind::Master).collect::<Vec<_>>(),
        ["ppt/slideMasters/slideMaster1.xml"]
    );
    assert_eq!(
        deck.parts(PartKind::Layout).collect::<Vec<_>>(),
        ["ppt/slideLayouts/slideLayout1.xml"]
    );
    assert_eq!(deck.parts(PartKind::Theme).count(), 1);
    assert_eq!(deck.kind_of("ppt/slides/slide1.xml"), Some(PartKind::Slide));
    assert_eq!(deck.kind_of("docProps/core.xml"), None);
}

#[test]
fn reads_the_size_and_title_as_pptx_agent_does() {
    let deck = deck();
    assert_eq!(deck.size(), (9_144_000, 5_143_500));
    assert_eq!(deck.title(), None);
}

#[test]
fn saves_every_untouched_part_as_stored() {
    let deck = deck();
    let saved = deck.package().save().unwrap();
    let again = Package::open(Arc::from(saved.as_slice()), &Limits::default()).unwrap();
    assert_eq!(again.part_names(), deck.package().part_names());
    for name in deck.package().part_names() {
        assert_eq!(
            again.read_saved(&name).unwrap(),
            deck.package().read_saved(&name).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn detects_a_deck_by_name_or_presentation_part() {
    assert!(is_deck(DECK, "x.bin"));
    assert!(is_deck(b"PK..", "a.POTX"));
    assert!(!is_deck(b"not a zip", "a.pptx"));
}

#[test]
fn refuses_a_package_without_a_presentation() {
    let without = package().without("ppt/presentation.xml").unwrap();
    assert_eq!(Deck::read(without).unwrap_err(), SlidesError::NoPresentation);
}

#[test]
fn reads_whole_numbers_as_python_int_does() {
    assert_eq!(int_u32(" 256 "), Some(256));
    assert_eq!(int_u32("+2_56"), Some(256));
    assert_eq!(int_u32("2.5"), None);
    assert_eq!(int_u32(""), None);
    // past a slide id's range, or a misplaced underscore, as Python's int() refuses it
    assert_eq!(int_u32("-1"), None);
    assert_eq!(int_u32("4294967296"), None);
    assert_eq!(int_u32("2__56"), None);
}

#[test]
fn leads_from_a_slide_to_its_parts_models() {
    let deck = deck();
    let entry = &deck.slides()[0];
    let layout = entry.layout.as_deref().unwrap();
    let master = deck.master_of(layout).unwrap();
    assert_eq!(Some(master), entry.master.as_deref());
    assert_eq!(deck.theme_of(master), Some("ppt/theme/theme1.xml"));
    // a link is asked of the part of its kind only
    assert_eq!(deck.master_of(master), None);
    assert_eq!(deck.theme_of(layout), None);

    let slide = deck.slide_part(&entry.part).unwrap().unwrap();
    assert!(slide.show_master_shapes);
    assert!(matches!(
        slide.sheet.background,
        Some(crate::model::Background::Fill(_))
    ));
    assert!(!slide.sheet.shapes.is_empty());
    let master_model = deck.master(master).unwrap().unwrap();
    assert_eq!(master_model.sheet.name.as_deref(), Some("Authoring Contract Master"));
    assert_eq!(master_model.colour_map.as_ref().map(|m| m.len()), Some(12));
    assert!(deck.layout(layout).unwrap().is_some());
    assert!(deck.theme("ppt/theme/theme1.xml").unwrap().is_some());
    // a part of another kind is not read as this one
    assert!(deck.master(layout).unwrap().is_none());
    assert!(deck.notes(&entry.part).unwrap().is_none());
    assert_eq!(deck.properties().first_slide_number, 1);
}

#[test]
fn versions_share_the_reads_of_the_parts_they_share() {
    let first = deck();
    // what reading the deck kept: its presentation's properties and its parts' relationships
    let read = first.models().kept();
    let entry = first.slides()[0].clone();
    let master = entry.master.clone().unwrap();
    let before = first.slide_part(&entry.part).unwrap().unwrap();
    let kept_master = first.master(&master).unwrap().unwrap();
    assert_eq!(first.models().kept(), read + 2);
    // asked again: the same read
    assert!(Arc::ptr_eq(&before, &first.slide_part(&entry.part).unwrap().unwrap()));

    // the next version writes the slide only
    let tree = first.package().tree(&entry.part).unwrap().unwrap();
    let edited = first.package().with_tree(&entry.part, tree.clone()).unwrap();
    let next = Deck::read_with(edited, Arc::clone(first.models())).unwrap();
    assert_eq!(next.models().kept(), read + 2, "its relationships read again from none");
    assert!(Arc::ptr_eq(&kept_master, &next.master(&master).unwrap().unwrap()));
    let after = next.slide_part(&entry.part).unwrap().unwrap();
    assert!(!Arc::ptr_eq(&before, &after));
    assert_eq!(*before, *after);
}

/// What a deck reads of its package's structure, to compare two reads by.
fn structure(deck: &Deck) -> String {
    let kinds = [
        PartKind::Presentation,
        PartKind::Slide,
        PartKind::Layout,
        PartKind::Master,
        PartKind::Notes,
        PartKind::NotesMaster,
        PartKind::Theme,
    ];
    let parts: Vec<Vec<&str>> = kinds.iter().map(|k| deck.parts(*k).collect()).collect();
    format!(
        "{:?} {:?} {:?} {:?} {parts:?} {:?}",
        deck.presentation(),
        deck.slides(),
        deck.size(),
        deck.title(),
        deck.links
    )
}

#[test]
fn a_version_is_read_by_the_one_before_where_its_structure_is_the_same() {
    let before = deck();
    let edited = |part: &str, old: &str, new: &str| {
        let text = String::from_utf8(before.package().read(part).unwrap().unwrap().to_vec()).unwrap();
        assert!(text.contains(old), "{old}");
        before
            .package()
            .with_bytes(part, Arc::from(text.replacen(old, new, 1).into_bytes()))
    };
    let cases = [
        // a slide's content: the structure is the one before's
        (
            edited("ppt/slides/slide1.xml", "</p:spTree>", "<!-- x --></p:spTree>"),
            true,
        ),
        // the presentation's size, the core title and a slide's relationships: read again
        (
            edited("ppt/presentation.xml", r#"cy="5143500""#, r#"cy="6858000""#),
            false,
        ),
        (
            edited(
                "docProps/core.xml",
                "<dc:creator>",
                "<dc:title>T</dc:title><dc:creator>",
            ),
            false,
        ),
        (
            edited(
                "ppt/slides/_rels/slide1.xml.rels",
                "</Relationships>",
                r#"<Relationship Id="rId99" Type="x/image" Target="../media/none.png"/></Relationships>"#,
            ),
            false,
        ),
    ];
    for (n, (package, shared)) in cases.into_iter().enumerate() {
        let read = Deck::read_from(package.clone(), &before).unwrap();
        let whole = Deck::read(package).unwrap();
        assert_eq!(structure(&read), structure(&whole), "case {n}");
        assert_eq!(Arc::ptr_eq(&read.slides, &before.slides), shared, "case {n}");
        assert!(read.package().same_parts(whole.package()), "case {n}");
    }
}
