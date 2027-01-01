//! `ppt_set_theme`'s `table_style` (decision table-style-made-2026-12-31): a style made, new tables
//! in it where it is the default, changed with its tables following, a template's own style too; what
//! is refused and with what way out; the theme's part untouched; one undo.

use crate::common::{call, new_deck, session, DECK};
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_session::{DocId, DocKind, Session};
use ooxml_slides::Deck;
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts};
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) const STYLES: &str = "ppt/tableStyles.xml";
const THEME: &str = "ppt/theme/theme1.xml";
pub(crate) const MEDIUM: &str = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";

pub(crate) fn ok(s: &Session, tool: &str, arguments: Value) -> Value {
    let reply = call(s, tool, arguments);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

fn refused(s: &Session, doc: &str, style: Value) -> Value {
    let reply = call(s, "ppt_set_theme", json!({"doc": doc, "table_style": style}));
    assert_eq!(reply["ok"], json!(false), "{reply}");
    reply["error"].clone()
}

fn set(s: &Session, doc: &str, style: Value) -> Value {
    ok(s, "ppt_set_theme", json!({"doc": doc, "table_style": style}))
}

pub(crate) fn package(s: &Session, doc: &str) -> Package {
    let id = DocId::parse(doc).unwrap();
    Package::open(Arc::from(s.save(&id).unwrap()), &Limits::default()).unwrap()
}

pub(crate) fn part(package: &Package, name: &str) -> String {
    String::from_utf8(package.read(name).unwrap().unwrap().to_vec()).unwrap()
}

/// `slide` of `doc` drawn.
pub(crate) fn drawn(s: &Session, doc: &str, slide: usize) -> String {
    let deck = Deck::read(package(s, doc)).unwrap();
    let fonts = SlideFonts::of_deck(&deck, repo_office());
    let options = RenderOptions::at(Clock::from_unix(0));
    render_slide(&deck, &deck.slides()[slide], &fonts, &options)
        .unwrap()
        .unwrap()
        .svg
}

/// A table on `slide`: its address.
pub(crate) fn table(s: &Session, doc: &str, slide: &str) -> String {
    let given = json!({"doc": doc, "slide": slide, "box": {"x": 40, "y": 200, "w": 400, "h": 90},
        "data": [["Part", "Score"], ["Access", "2"], ["Audit", "3"]]});
    ok(s, "ppt_add_table", given)["created"][0].as_str().unwrap().to_owned()
}

/// The fixture deck with `styles` as its table styles part.
fn deck_with(styles: &str) -> Vec<u8> {
    deck_with_default(MEDIUM, styles).save().unwrap()
}

/// The fixture deck with `styles` as its table styles part, `default` its `def`.
pub(crate) fn deck_with_default(default: &str, styles: &str) -> Package {
    let rels = "ppt/_rels/presentation.xml.rels";
    let deck = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let related = part(&deck, rels).replace(
        "</Relationships>",
        r#"<Relationship Id="rId99" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/tableStyles" Target="tableStyles.xml"/></Relationships>"#,
    );
    let list = format!(
        r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{default}">{styles}</a:tblStyleLst>"#
    );
    deck.with_bytes(rels, Arc::from(related.into_bytes()))
        .with_bytes(STYLES, Arc::from(list.into_bytes()))
}

pub(crate) fn open(s: &Session, bytes: &[u8]) -> String {
    s.open(Arc::from(bytes), DocKind::Pptx, "deck.pptx")
        .unwrap()
        .to_string()
}

fn house() -> Value {
    json!({"name": "House table", "default": true, "regions": [
        {"region": "header", "fill": "#123456", "text": "bg1", "bold": true},
        {"region": "whole", "borders": [{"side": "inside_h", "width": 0.75, "color": "#C9D6CD"}]},
        {"region": "first_column", "bold": true}]})
}

#[test]
fn a_style_made_the_default_is_a_new_tables_and_its_tables_follow_a_change() {
    let s = session();
    // the fixture has no table styles part
    let doc = open(&s, DECK);
    let before = package(&s, &doc);
    assert!(Deck::read(before.clone())
        .unwrap()
        .table_styles_part()
        .unwrap()
        .is_none());
    let reply = set(&s, &doc, house());
    assert_eq!(
        reply["summary"],
        json!("Made the table style 'House table', the default for new tables")
    );
    let id = reply["data"]["table_style"]["id"].as_str().unwrap().to_owned();
    let show = json!({"tool": "ppt_edit_table", "action": "set_flags", "flags": {"first_column": true}});
    let said = json!({"table_style": {"name": "House table", "id": id, "default": true, "to_show": show}});
    assert_eq!(reply["data"], said, "without the theme, which it left alone");
    let after = package(&s, &doc);
    assert_eq!(before.read(THEME).unwrap(), after.read(THEME).unwrap());
    let theme = ok(&s, "describe", json!({"doc": doc}))["data"]["theme"]["table_styles"].clone();
    assert_eq!(theme["default"], json!("House table"));
    assert_eq!(theme["own"][0]["style"], json!("House table"));
    let look = theme["own"][0]["look"].as_str().unwrap();
    assert!(
        look.starts_with("whole: ") && look.contains(" | header: fill "),
        "{look}"
    );

    let first = table(&s, &doc, "s:256");
    let slide = part(&package(&s, &doc), "ppt/slides/slide1.xml");
    assert!(
        slide.contains(&format!(r#"<a:tblPr firstRow="1" bandRow="1"><a:tableStyleId>{id}"#)),
        "{slide}"
    );
    let own = json!({"doc": doc, "target": first, "action": "format_cells", "rows": [1], "fill": "accent3"});
    ok(&s, "ppt_edit_table", own);
    let picture = drawn(&s, &doc, 0);
    assert!(picture.contains("#123456") && picture.contains("#c9d6cd"), "{picture}");

    // only the header's fill changes; its words stay as they were, and so does the id
    let reply = set(
        &s,
        &doc,
        json!({"name": "house  TABLE", "regions": [{"region": "header", "fill": "#654321"}]}),
    );
    assert_eq!(
        reply["summary"],
        json!("Changed the table style 'House table', the default for new tables")
    );
    let said = reply["data"]["table_style"].clone();
    assert_eq!((&said["id"], &said["tables"]), (&json!(id), &json!(1)));
    assert_eq!(said["cells_with_own_fill_or_border"], json!(2));
    let after = drawn(&s, &doc, 0);
    assert!(after.contains("#654321") && !after.contains("#123456") && after.contains("#c9d6cd"));
    let styles = part(&package(&s, &doc), STYLES);
    assert!(
        styles.contains(r#"<a:firstRow><a:tcTxStyle b="on"><a:schemeClr val="bg1"/>"#),
        "{styles}"
    );
    // the same again changes nothing
    let reply = set(
        &s,
        &doc,
        json!({"name": "House table", "regions": [{"region": "header", "fill": "#654321"}]}),
    );
    assert_eq!(reply["summary"], json!("The table style 'House table' was so already"));
    assert!(reply["changed"].as_array().is_none_or(Vec::is_empty), "{reply}");
    ok(&s, "undo", json!({"doc": doc}));
    assert_eq!(drawn(&s, &doc, 0), picture);
}

#[test]
fn undo_takes_the_part_away_again() {
    let s = session();
    let doc = open(&s, DECK);
    let before = package(&s, &doc);
    set(&s, &doc, house());
    ok(&s, "undo", json!({"doc": doc}));
    let after = package(&s, &doc);
    assert_eq!(before.part_names(), after.part_names());
    assert!(after.changed_parts(&before).is_empty() || before.save().unwrap() == after.save().unwrap());
}

#[test]
fn a_hex_that_is_a_theme_colour_becomes_it_also_one_this_call_sets() {
    let s = session();
    let doc = new_deck(&s).to_string();
    let given = json!({"doc": doc, "colors": [{"slot": "accent2", "hex": "#0A5C36"}], "table_style": {"name": "House",
        "regions": [{"region": "header", "fill": "#0a5c36", "borders": [{"side": "bottom", "width": 1, "color": "#0A5C37"}]}]}});
    let reply = ok(&s, "ppt_set_theme", given);
    assert_eq!(reply["data"]["colors"]["accent2"], json!("#0A5C36"));
    assert_eq!(reply["summary"], json!("Set the theme; made the table style 'House'"));
    let styles = part(&package(&s, &doc), STYLES);
    assert!(
        styles.contains(r#"<a:fill><a:solidFill><a:schemeClr val="accent2"/>"#),
        "{styles}"
    );
    assert!(styles.contains(r#"<a:srgbClr val="0A5C37"/>"#), "{styles}");
}

#[test]
fn a_built_in_style_is_made_the_default_but_never_changed() {
    let s = session();
    let doc = new_deck(&s).to_string();
    let name = "Medium Style 1 - Accent 2";
    let reply = set(&s, &doc, json!({"name": name, "default": true}));
    assert_eq!(reply["data"]["table_style"]["name"], json!(name));
    assert!(reply["data"]["table_style"].get("to_show").is_none());
    let shown = ok(&s, "describe", json!({"doc": doc}))["data"]["theme"]["table_styles"]["default"].clone();
    assert_eq!(shown, json!(name));
    let style = json!({"name": name, "default": true, "regions": [{"region": "header", "bold": false}]});
    let error = refused(&s, &doc, style);
    assert!(
        error["message"].as_str().unwrap().contains("PowerPoint's own style"),
        "{error}"
    );
    let retry = error["try_call"]["arguments"].clone();
    assert_eq!(retry["table_style"]["name"], json!("House table"), "{error}");
    ok(&s, "ppt_set_theme", retry);
}

#[test]
fn a_templates_own_style_changes_by_name_or_id_and_keeps_what_the_call_leaves_out() {
    let nameless = "{22222222-2222-3333-4444-555555555555}";
    let twin = |id: &str| format!(r#"<a:tblStyle styleId="{id}" styleName="Twin"/>"#);
    let twins = [
        "{33333333-2222-3333-4444-555555555555}",
        "{44444444-2222-3333-4444-555555555555}",
    ];
    let whole = r#"<a:wholeTbl><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="bg2"/></a:solidFill></a:fill></a:tcStyle></a:wholeTbl>"#;
    let styles = format!(
        r#"<a:tblStyle styleId="{nameless}">{whole}</a:tblStyle>{}{}<a:tblStyle styleId="{MEDIUM}" styleName="Mine"/>"#,
        twin(twins[0]),
        twin(twins[1])
    );
    let s = session();
    let doc = open(&s, &deck_with(&styles));
    // the edges its whole table leaves unstated stay so
    let reply = set(
        &s,
        &doc,
        json!({"name": nameless, "default": false, "regions": [{"region": "total", "bold": true, "fill": ""}]}),
    );
    assert_eq!(reply["data"]["table_style"]["name"], json!(nameless));
    let after = part(&package(&s, &doc), STYLES);
    assert!(
        after.contains(&format!(r#"{whole}<a:lastRow><a:tcTxStyle b="on"/></a:lastRow>"#)),
        "{after}"
    );
    assert!(after.contains(&format!(r#"def="{MEDIUM}""#)));
    set(
        &s,
        &doc,
        json!({"name": nameless, "regions": [{"region": "whole", "fill": "inherit"}]}),
    );
    assert!(part(&package(&s, &doc), STYLES).contains("<a:wholeTbl><a:tcStyle><a:tcBdr/></a:tcStyle></a:wholeTbl>"));
    let bold = json!([{"region": "header", "bold": true}]);
    let error = refused(&s, &doc, json!({"name": "Twin", "regions": bold}));
    assert_eq!(error["valid_options"], json!(twins), "{error}");
    // the deck's copy of a built-in style is PowerPoint's too, whatever it is called
    let error = refused(&s, &doc, json!({"name": "Mine", "regions": bold}));
    assert!(
        error["message"].as_str().unwrap().contains("PowerPoint's own"),
        "{error}"
    );
}

#[test]
fn all_goes_first_and_what_is_given_twice_or_not_at_all_is_told() {
    let s = session();
    let doc = new_deck(&s).to_string();
    let border = |side: &str, width: f64| json!({"side": side, "width": width, "color": "accent1"});
    let region = |borders: Value| json!([{"region": "whole", "borders": borders}]);
    set(
        &s,
        &doc,
        json!({"name": "House", "regions": region(json!([border("top", 0.0), border("all", 1.0), border("bottom", 2.0)]))}),
    );
    let styles = part(&package(&s, &doc), STYLES);
    assert!(styles.contains("<a:top><a:ln><a:noFill/></a:ln></a:top>"), "{styles}");
    assert_eq!(
        (
            styles.matches(r#"w="12700""#).count(),
            styles.matches(r#"w="25400""#).count()
        ),
        (4, 1)
    );
    let twice = region(json!([border("top", 1.0), border("top", 2.0)]));
    for (style, said) in [
        (
            json!({"name": "House", "regions": twice}),
            "whole has the border top twice",
        ),
        (
            json!({"name": "House", "regions": [{"region": "band", "bold": true}, {"region": "band", "fill": "none"}]}),
            "band is given twice",
        ),
        (json!({"name": "House"}), "say what 'House' looks like"),
        (json!({"name": " ", "default": true}), "has a name"),
        (json!({"name": "Hose", "default": true}), "no table style 'Hose'"),
        (
            json!({"name": "{99999999-2222-3333-4444-555555555555}", "regions": region(json!([border("top", 1.0)]))}),
            "no table style",
        ),
        (
            json!({"name": "House", "regions": [{"region": "header", "fill": "reddish"}]}),
            "neither a hex colour",
        ),
    ] {
        let error = refused(&s, &doc, style);
        assert!(error["message"].as_str().unwrap().contains(said), "{error}");
        assert!(error["field"].as_str().unwrap().starts_with("table_style"), "{error}");
        let out = error["valid_options"].as_array();
        assert!(out.is_some_and(|o| !o.is_empty()), "{error}");
    }
}

/// `table-plain.json`: a table that names no style has none, whatever the default is. It is read as
/// one without, drawn as before when the default changes, and not among the tables a changed
/// default's are.
#[test]
fn a_table_without_a_style_does_not_follow_the_default() {
    let s = session();
    let made = new_deck(&s).to_string();
    let slide = ok(
        &s,
        "ppt_add_slide",
        json!({"doc": made, "layout": "Title Only", "title": "Parts"}),
    )["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let at = table(&s, &made, &slide);
    let file = package(&s, &made);
    let name = "ppt/slides/slide1.xml";
    let id = format!("<a:tableStyleId>{MEDIUM}</a:tableStyleId>");
    let xml = part(&file, name);
    assert!(xml.contains(&id), "{xml}");
    let doc = open(
        &s,
        &file
            .with_bytes(name, Arc::from(xml.replace(&id, "").into_bytes()))
            .save()
            .unwrap(),
    );
    let flags = json!({"doc": doc, "target": at, "action": "set_flags", "flags": {"first_row": true}});
    let told = ok(&s, "ppt_edit_table", flags);
    assert_eq!(told["data"]["table"]["style"], Value::Null, "{told}");
    assert!(told["data"]["table"]["rows"].is_number(), "{told}");
    let picture = drawn(&s, &doc, 0);
    set(&s, &doc, house());
    assert_eq!(drawn(&s, &doc, 0), picture);
    table(&s, &doc, &slide);
    let change = json!({"name": "House table", "regions": [{"region": "header", "fill": "accent4"}]});
    assert_eq!(set(&s, &doc, change)["data"]["table_style"]["tables"], json!(1));
}

/// PowerPoint does not open a deck with an empty style id: no tool writes one.
#[test]
fn a_blank_style_is_refused() {
    let s = session();
    let doc = new_deck(&s).to_string();
    let slide = ok(&s, "ppt_add_slide", json!({"doc": doc, "layout": "Blank"}))["created"][0].clone();
    let at = table(&s, &doc, slide.as_str().unwrap());
    for style in ["", " "] {
        let add = json!({"doc": doc, "slide": slide, "box": {"x": 40, "y": 320, "w": 400, "h": 60},
            "data": [["Part"], ["Access"]], "style": style});
        let edit = json!({"doc": doc, "target": at, "action": "set_style", "style": style});
        for (tool, given) in [("ppt_add_table", add), ("ppt_edit_table", edit)] {
            let reply = call(&s, tool, given);
            assert_eq!(reply["error"]["field"], json!("style"), "{tool} {reply}");
        }
        refused(&s, &doc, json!({"name": style, "default": true}));
    }
    assert!(!part(&package(&s, &doc), "ppt/slides/slide1.xml").contains("<a:tableStyleId/>"));
}
