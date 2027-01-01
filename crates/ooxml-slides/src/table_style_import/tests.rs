#![allow(clippy::unwrap_used)]

use super::*;
use crate::table_style_change::with_default_style;
use ooxml_opc::Limits;
use ooxml_xml::parse;

const DECK: &[u8] = include_bytes!("../../tests/fixtures/authoring-integration.pptx");
const HOUSE: &str = "{11111111-2222-4333-8444-555555555555}";
const TARGET: &str = "{22222222-3333-4444-8555-666666666666}";
const UNKNOWN: &str = "{99999999-8888-4777-8666-555555555555}";
const MEDIUM: &str = DEFAULT_TABLE_STYLE;
const ACCENT3: &str = "{F5AB1C69-6EDB-4FF4-983F-18BD219EF322}";

fn style(id: &str, name: &str, colour: &str) -> String {
    format!(
        r#"<a:tblStyle styleId="{id}" styleName="{name}"><a:firstRow><a:tcStyle><a:fill><a:solidFill><a:schemeClr val="{colour}"/></a:solidFill></a:fill></a:tcStyle></a:firstRow></a:tblStyle>"#
    )
}

fn deck(default: &str, styles: &[String]) -> Deck {
    let deck = Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap();
    let (package, part) = with_table_styles(&deck).unwrap();
    let list = format!(
        r#"<a:tblStyleLst xmlns:a="{A}" def="{default}">{}</a:tblStyleLst>"#,
        styles.concat()
    );
    Deck::read(package.with_bytes(&part, Arc::from(list.into_bytes()))).unwrap()
}

fn house() -> String {
    style(HOUSE, "House table", "accent2")
}

fn target() -> String {
    style(TARGET, "Target table", "accent6")
}

/// The style a table that names `id` takes.
fn takes(target: &Deck, source: &Deck, look: Look, id: Option<&str>) -> Option<String> {
    StyleImport::new(target, source, look).unwrap().style_for(id)
}

#[test]
fn in_the_decks_look_a_table_takes_its_default_unless_its_style_is_shared_or_chosen() {
    let ours = deck(TARGET, &[target()]);
    let default = Some(TARGET.to_owned());
    let took = |source: &Deck, id: &str| takes(&ours, source, Look::Target, Some(id));
    let source = deck(MEDIUM, &[house()]);
    assert_eq!(took(&source, HOUSE), default, "the source's own");
    assert_eq!(took(&source, MEDIUM), default, "the source's default");
    assert_eq!(took(&source, UNKNOWN), default, "one neither has");
    assert_eq!(took(&source, ACCENT3), None, "a built-in one someone chose");
    assert_eq!(takes(&ours, &source, Look::Target, None), None);
    let source = deck(HOUSE, &[house()]);
    assert_eq!(took(&source, HOUSE), default);
    assert_eq!(took(&source, MEDIUM), None, "built in, and not that source's default");

    // the deck has the style too: it stays, also the source's default; with another look not
    let shared = deck(TARGET, &[target(), house()]);
    assert_eq!(takes(&shared, &source, Look::Target, Some(HOUSE)), None);
    let other = deck(TARGET, &[target(), style(HOUSE, "House table", "accent4")]);
    assert_eq!(takes(&other, &source, Look::Target, Some(HOUSE)), default);
    // a default nobody has is PowerPoint's
    let lost = deck(UNKNOWN, &[]);
    assert_eq!(
        takes(&lost, &source, Look::Target, Some(HOUSE)),
        Some(MEDIUM.to_owned())
    );
}

#[test]
fn a_source_that_keeps_its_look_brings_a_definition_once_and_under_a_new_id_where_it_must() {
    let source = deck(HOUSE, &[house()]);
    let ours = deck(TARGET, &[target()]);
    let mut styles = StyleImport::new(&ours, &source, Look::Source).unwrap();
    assert_eq!(styles.style_for(Some(HOUSE)), None);
    assert_eq!(styles.style_for(None), None);
    assert_eq!(styles.style_for(Some(ACCENT3)), None);
    let (package, part) = styles.with_definitions(&ours).unwrap().unwrap();
    let after = Deck::read(package).unwrap();
    let own = |deck: &Deck| {
        deck.table_style_entries()
            .unwrap()
            .into_iter()
            .filter(|e| !e.builtin)
            .count()
    };
    assert_eq!(own(&after), 2);
    assert_eq!(after.default_table_style().unwrap().as_deref(), Some(TARGET));
    let list = after.package().tree(&part).unwrap().unwrap();
    assert!(alike(
        style_in(list.root(), HOUSE).unwrap(),
        style_in(&styles.theirs, HOUSE).unwrap()
    ));

    // the deck's own look under that id stays; the other gets one id, however often it comes
    let clash = deck(TARGET, &[target(), style(HOUSE, "House table", "accent4")]);
    let mut first = StyleImport::new(&clash, &source, Look::Source).unwrap();
    let new = first.style_for(Some(HOUSE)).unwrap();
    assert_ne!(new, HOUSE);
    assert_eq!(first.style_for(Some(HOUSE)), Some(new.clone()));
    let after = Deck::read(first.with_definitions(&clash).unwrap().unwrap().0).unwrap();
    assert_eq!(own(&after), 3);
    let mut second = StyleImport::new(&after, &source, Look::Source).unwrap();
    assert_eq!(second.style_for(Some(HOUSE)), Some(new));
    assert!(second.with_definitions(&after).unwrap().is_none());
}

#[test]
fn a_table_that_follows_keeps_the_decks_style_someone_chose() {
    let chosen = "{33333333-4444-4555-8666-777777777777}";
    let ours = deck(TARGET, &[target(), style(chosen, "Chosen", "accent5"), house()]);
    let own = "{44444444-5555-4666-8777-888888888888}";
    let source = deck(MEDIUM, &[house(), style(own, "Theirs", "accent1")]);
    let styles = StyleImport::new(&ours, &source, Look::Target).unwrap();
    let after = |theirs, ours| styles.followed(theirs, ours);
    assert_eq!(after(Some(own), Some(chosen)).as_deref(), Some(chosen));
    assert_eq!(after(Some(MEDIUM), Some(chosen)).as_deref(), Some(chosen));
    assert_eq!(after(Some(HOUSE), Some(chosen)).as_deref(), Some(HOUSE), "both have it");
    assert_eq!(after(Some(ACCENT3), Some(chosen)).as_deref(), Some(ACCENT3));
    assert_eq!(after(Some(own), Some(ACCENT3)).as_deref(), Some(TARGET));
    assert_eq!(
        after(Some(own), Some(own)).as_deref(),
        Some(TARGET),
        "nobody here has it"
    );
    assert_eq!(
        after(Some(MEDIUM), Some(MEDIUM)).as_deref(),
        Some(MEDIUM),
        "as it stands"
    );
    assert_eq!(after(None, None), None);
    assert_eq!(after(None, Some(ACCENT3)), None, "the sample has no style");
    assert_eq!(after(None, Some(chosen)).as_deref(), Some(chosen));
}

#[test]
fn a_look_is_the_same_whatever_its_prefix_name_or_an_empty_border_list() {
    let read = |text: &str| (**parse(text.as_bytes(), &Limits::default().xml).unwrap().root()).clone();
    let one = read(&format!(
        r#"<a:tblStyle xmlns:a="{A}" styleId="1" styleName="x"><a:firstRow><a:tcStyle><a:tcBdr/></a:tcStyle></a:firstRow></a:tblStyle>"#
    ));
    let two = read(&format!(
        r#"<tblStyle xmlns="{A}" styleId="2"><firstRow><tcStyle/></firstRow></tblStyle>"#
    ));
    let bold = read(&format!(
        r#"<tblStyle xmlns="{A}" styleId="2"><firstRow><tcTxStyle b="on"/><tcStyle/></firstRow></tblStyle>"#
    ));
    assert!(alike(&one, &two) && !alike(&one, &bold));
    assert_eq!(default_of(&with_default_style(&one, MEDIUM)), MEDIUM);
}

#[test]
fn an_empty_style_id_does_not_come_along() {
    let (ours, source) = (deck(TARGET, &[target()]), deck(MEDIUM, &[]));
    for look in [Look::Target, Look::Source] {
        let xml =
            format!(r#"<a:x xmlns:a="{A}"><a:tbl><a:tblPr bandRow="1"><a:tableStyleId/></a:tblPr></a:tbl></a:x>"#);
        let tree = parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
        let mut told = Vec::new();
        let mut styles = StyleImport::new(&ours, &source, look).unwrap();
        let root = styles.restyled(tree.root(), &mut told).unwrap();
        let written = String::from_utf8(root.write()).unwrap();
        assert!(written.contains(r#"<a:tblPr bandRow="1"/>"#), "{written}");
        assert!(told.is_empty());
        assert!(styles.restyled(&root, &mut told).is_none());
    }
}
