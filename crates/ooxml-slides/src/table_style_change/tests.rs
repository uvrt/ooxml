#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_colour::spec::{parse, DECK_SCHEMES};
use ooxml_opc::Limits;

const NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const ID: &str = "{11111111-2222-3333-4444-555555555555}";

fn list(styles: &str) -> Arc<Element> {
    let xml = format!(r#"<a:tblStyleLst xmlns:a="{NS}" def="{ID}">{styles}</a:tblStyleLst>"#);
    Arc::clone(ooxml_xml::parse(xml.as_bytes(), &Limits::default().xml).unwrap().root())
}

fn style(inner: &str) -> Arc<Element> {
    list(&format!(
        r#"<a:tblStyle styleId="{ID}" styleName="Acme">{inner}</a:tblStyle>"#
    ))
}

fn colour(spec: &str) -> ColourSpec {
    parse(spec, DECK_SCHEMES).unwrap()
}

/// `root`'s styles as written, from the first on.
fn written(root: &Element) -> String {
    let xml = String::from_utf8(root.write()).unwrap();
    let from = xml.find("<a:tblStyle ").unwrap();
    xml[from..].replace("</a:tblStyleLst>", "").trim_end().to_owned()
}

fn change(root: &Element, change: RegionChange) -> String {
    let inner = written(&with_style_changed(root, ID, &[change], &colour("tx1")));
    let from = inner.find('>').unwrap() + 1;
    inner[from..].replace("</a:tblStyle>", "")
}

fn line(width: i64, spec: Option<&str>) -> EdgeChange {
    EdgeChange::Line {
        width,
        colour: spec.map(colour),
    }
}

const NO_LINES: &str = "<a:left><a:ln><a:noFill/></a:ln></a:left><a:right><a:ln><a:noFill/></a:ln></a:right>\
    <a:top><a:ln><a:noFill/></a:ln></a:top><a:bottom><a:ln><a:noFill/></a:ln></a:bottom>\
    <a:insideH><a:ln><a:noFill/></a:ln></a:insideH><a:insideV><a:ln><a:noFill/></a:ln></a:insideV>";

#[test]
fn a_new_style_states_every_edge_of_the_whole_table_and_its_regions_in_the_schemas_order() {
    let header = RegionChange {
        fill: Some(Fill::Solid(colour("accent2"))),
        text: Some(Some(colour("bg1"))),
        bold: Some(true),
        ..RegionChange::of(Region::FirstRow)
    };
    let whole = RegionChange {
        edges: vec![(Edge::InsideH, line(9525, Some("C9D6CD")))],
        ..RegionChange::of(Region::WholeTable)
    };
    let (root, id) = with_new_style(&list(""), "House", &[header.clone(), whole], &colour("tx1"));
    let lines = NO_LINES.replace(
        "<a:insideH><a:ln><a:noFill/>",
        r#"<a:insideH><a:ln w="9525"><a:solidFill><a:srgbClr val="C9D6CD"/></a:solidFill>"#,
    );
    let head = r#"<a:firstRow><a:tcTxStyle b="on"><a:schemeClr val="bg1"/></a:tcTxStyle><a:tcStyle><a:fill><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></a:fill></a:tcStyle></a:firstRow>"#;
    let want = |lines: &str, id: &str| {
        format!(
            r#"<a:tblStyle styleId="{id}" styleName="House"><a:wholeTbl><a:tcStyle><a:tcBdr>{lines}</a:tcBdr></a:tcStyle></a:wholeTbl>{head}</a:tblStyle>"#
        )
    };
    assert_eq!(written(&root), want(&lines, &id));
    // without a word of the whole table too: PowerPoint draws what it leaves unstated black
    let (bare, other) = with_new_style(&list(""), "House", &[header], &colour("tx1"));
    assert_eq!(written(&bare), want(NO_LINES, &other));
    assert_ne!(id, other, "one name, two looks: two ids");
}

#[test]
fn a_new_styles_id_is_made_of_its_name_and_look_and_stays_when_it_changes() {
    let bold = |on| RegionChange {
        bold: Some(on),
        ..RegionChange::of(Region::FirstRow)
    };
    let tx1 = colour("tx1");
    let (root, id) = with_new_style(&list(""), "House", &[bold(true)], &tx1);
    assert_eq!(with_new_style(&list(""), "House", &[bold(true)], &tx1).1, id);
    assert_ne!(with_new_style(&list(""), "Other", &[bold(true)], &tx1).1, id);
    assert_ne!(with_new_style(&root, "House", &[bold(true)], &tx1).1, id, "taken");
    let after = with_style_changed(&root, &id, &[bold(false)], &tx1);
    assert_eq!(attr(style_in(&after, &id).unwrap(), "styleName"), Some("House"));
}

#[test]
fn a_change_touches_only_what_it_names() {
    // a whole table that leaves edges unstated keeps leaving them so
    let whole = r#"<a:wholeTbl><a:tcTxStyle i="on"><a:fontRef idx="minor"/><a:schemeClr val="tx2"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:top><a:ln w="12700" cap="rnd"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:prstDash val="dash"/></a:ln></a:top></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="bg2"/></a:solidFill></a:fill></a:tcStyle></a:wholeTbl>"#;
    let given = RegionChange {
        fill: Some(Fill::Solid(colour("accent3"))),
        ..RegionChange::of(Region::WholeTable)
    };
    assert_eq!(change(&style(whole), given), whole.replace("bg2", "accent3"));
    let given = RegionChange {
        edges: vec![(Edge::Top, line(25400, None))],
        ..RegionChange::of(Region::WholeTable)
    };
    assert_eq!(change(&style(whole), given), whole.replace("12700", "25400"));
    let given = RegionChange {
        text: Some(Some(colour("accent3"))),
        ..RegionChange::of(Region::WholeTable)
    };
    assert_eq!(change(&style(whole), given), whole.replace("tx2", "accent3"));
}

#[test]
fn inherit_takes_away_what_a_region_states_and_makes_nothing_where_there_is_none() {
    let inherit = RegionChange {
        fill: Some(Fill::Inherit),
        text: Some(None),
        ..RegionChange::of(Region::FirstRow)
    };
    let filled = r#"<a:firstRow><a:tcTxStyle b="on"><a:schemeClr val="bg1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstRow>"#;
    let themed = r#"<a:firstRow><a:tcTxStyle b="on"/><a:tcStyle><a:tcBdr/><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></a:tcStyle></a:firstRow>"#;
    let left = r#"<a:firstRow><a:tcTxStyle b="on"/><a:tcStyle><a:tcBdr/></a:tcStyle></a:firstRow>"#;
    assert_eq!(change(&style(filled), inherit.clone()), left);
    assert_eq!(change(&style(themed), inherit.clone()), left);
    let other = r#"<a:lastRow><a:tcTxStyle b="on"/></a:lastRow>"#;
    assert_eq!(change(&style(other), inherit), other);
}

#[test]
fn a_line_without_a_colour_takes_the_edges_own_or_the_texts() {
    let edge = |inner: &str| {
        format!("<a:lastRow><a:tcStyle><a:tcBdr><a:top>{inner}</a:top></a:tcBdr></a:tcStyle></a:lastRow>")
    };
    let given = |line: EdgeChange| RegionChange {
        edges: vec![(Edge::Top, line)],
        ..RegionChange::of(Region::LastRow)
    };
    let solid = |slot: &str| {
        edge(&format!(
            r#"<a:ln w="25400"><a:solidFill><a:schemeClr val="{slot}"/></a:solidFill></a:ln>"#
        ))
    };
    let reference = edge(r#"<a:lnRef idx="2"><a:schemeClr val="accent4"/></a:lnRef>"#);
    assert_eq!(change(&style(&reference), given(line(25400, None))), solid("accent4"));
    let hidden = edge("<a:ln><a:noFill/></a:ln>");
    assert_eq!(change(&style(&hidden), given(line(25400, None))), solid("tx1"));
    assert_eq!(change(&style(&solid("accent1")), given(EdgeChange::None)), hidden);
}

#[test]
fn a_whole_table_added_to_a_style_that_had_none_draws_no_line_it_was_not_given() {
    let header = r#"<a:firstRow><a:tcTxStyle b="on"/></a:firstRow>"#;
    let given = RegionChange {
        italic: Some(true),
        ..RegionChange::of(Region::WholeTable)
    };
    let whole = format!(
        r#"<a:wholeTbl><a:tcTxStyle i="on"/><a:tcStyle><a:tcBdr>{NO_LINES}</a:tcBdr></a:tcStyle></a:wholeTbl>"#
    );
    assert_eq!(change(&style(header), given), format!("{whole}{header}"));
}

#[test]
fn a_deck_without_the_part_gets_one_and_a_deck_with_one_keeps_it() {
    let bytes: &[u8] = include_bytes!("../../tests/fixtures/authoring-integration.pptx");
    let mut package = Package::open(Arc::from(bytes), &Limits::default()).unwrap();
    let rels = "ppt/_rels/presentation.xml.rels";
    let text = String::from_utf8(package.read(rels).unwrap().unwrap().to_vec()).unwrap();
    assert!(!text.contains("tableStyles"));
    if package.has_part(PART) {
        package = package.without(PART).unwrap();
    }
    let (made, part) = with_table_styles(&Deck::read(package).unwrap()).unwrap();
    assert_eq!(part, PART);
    let deck = Deck::read(made.clone()).unwrap();
    let list = String::from_utf8(made.read(PART).unwrap().unwrap().to_vec()).unwrap();
    assert!(list.contains(&format!(r#"xmlns:a="{NS}""#)), "{list}");
    assert_eq!(deck.table_styles_part().unwrap().as_deref(), Some(PART));
    assert_eq!(
        deck.default_table_style().unwrap().as_deref(),
        Some(DEFAULT_TABLE_STYLE)
    );
    let kind = made.content_types().unwrap();
    assert!(kind.of(PART).unwrap().ends_with("presentationml.tableStyles+xml"));
    let (again, _) = with_table_styles(&deck).unwrap();
    assert!(again.changed_parts(&made).is_empty());
}

#[test]
fn a_new_style_takes_the_lists_own_prefix() {
    let xml = format!(r#"<d:tblStyleLst xmlns:d="{NS}" def="{ID}"/>"#);
    let tree = ooxml_xml::parse(xml.as_bytes(), &Limits::default().xml).unwrap();
    let filled = RegionChange {
        fill: Some(Fill::Solid(colour("accent2"))),
        ..RegionChange::of(Region::FirstRow)
    };
    let (root, _) = with_new_style(tree.root(), "House", &[filled], &colour("tx1"));
    let xml = String::from_utf8(root.write()).unwrap();
    assert!(xml.contains("<d:tblStyle ") && !xml.contains("<a:"), "{xml}");
}
