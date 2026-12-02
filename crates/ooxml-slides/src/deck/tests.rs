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
    assert_eq!(py_int(" 256 "), Some(256));
    assert_eq!(py_int("+2_56"), Some(256));
    assert_eq!(py_int("2.5"), None);
    assert_eq!(py_int(""), None);
}
