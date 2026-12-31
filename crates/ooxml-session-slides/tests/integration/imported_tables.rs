//! A table that comes from another deck (decision table-style-imported-2026-12-31): imported with
//! its slide it takes the deck's default style, unless its style is one the deck has too or a
//! built-in one someone chose; with its own master it keeps its look, the definition with it; one
//! that follows a sample of another deck the same; what the reply says; undo and a refusal leave
//! no definition behind.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::common::{call, session};
use crate::table_styles::{deck_with_default, drawn, ok, open, package, part, table, MEDIUM, STYLES};
use ooxml_opc::Package;
use ooxml_session::Session;
use serde_json::{json, Value};
use std::sync::Arc;

const SLIDE: &str = "ppt/slides/slide1.xml";
const HOUSE: &str = "{11111111-2222-4333-8444-555555555555}";
const TARGET: &str = "{22222222-3333-4444-8555-666666666666}";
const CHOSEN: &str = "{33333333-4444-4555-8666-777777777777}";
const ACCENT3: &str = "{F5AB1C69-6EDB-4FF4-983F-18BD219EF322}";

/// A style whose header is `colour`.
fn style(id: &str, name: &str, colour: &str) -> String {
    format!(
        r#"<a:tblStyle styleId="{id}" styleName="{name}"><a:firstRow><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:srgbClr val="{colour}"/></a:solidFill></a:fill></a:tcStyle></a:firstRow></a:tblStyle>"#
    )
}

fn target() -> String {
    style(TARGET, "Target table", "123456")
}

/// A style that refers to the theme's lines and fills.
fn themed() -> String {
    format!(
        r#"<a:tblStyle styleId="{HOUSE}" styleName="House table"><a:tblBg><a:fillRef idx="1"><a:schemeClr val="bg2"/></a:fillRef></a:tblBg><a:wholeTbl><a:tcStyle><a:tcBdr><a:bottom><a:lnRef idx="2"><a:schemeClr val="accent2"/></a:lnRef></a:bottom></a:tcBdr></a:tcStyle></a:wholeTbl><a:firstRow><a:tcStyle><a:tcBdr/><a:fillRef idx="1"><a:schemeClr val="accent2"/></a:fillRef></a:tcStyle></a:firstRow></a:tblStyle>"#
    )
}

/// `deck` with `old` in the part `name` replaced by `new`.
fn changed(deck: &Package, name: &str, old: &str, new: &str) -> Package {
    let text = part(deck, name);
    assert!(text.contains(old), "{name}: {old}");
    deck.with_bytes(name, Arc::from(text.replace(old, new).into_bytes()))
}

/// `deck` without the table its slide has.
fn without_table(deck: &Package) -> Package {
    let slide = part(deck, SLIDE);
    let is_table = |frame: &&str| frame.contains("<a:tbl>");
    let mut frames = slide.split("<p:graphicFrame").skip(1);
    let frame = frames
        .find(is_table)
        .unwrap()
        .split("</p:graphicFrame>")
        .next()
        .unwrap();
    changed(deck, SLIDE, &format!("<p:graphicFrame{frame}</p:graphicFrame>"), "")
}

/// `deck` opened with a table in each of `styles` on its slide, in order, and no other.
fn with_tables(s: &Session, deck: &Package, styles: &[&str]) -> String {
    let deck = without_table(deck);
    let doc = open(s, &deck.save().unwrap());
    for id in styles {
        let target = table(s, &doc, "s:256");
        ok(
            s,
            "ppt_edit_table",
            json!({"doc": doc, "target": target, "action": "set_style", "style": id}),
        );
    }
    doc
}

fn import(s: &Session, doc: &str, source: &str, layout: Option<&str>) -> Value {
    let mut given = json!({"doc": doc, "action": "import", "source_doc": source, "slide": "s:256"});
    if let Some(layout) = layout {
        given["layout"] = json!(layout);
    }
    ok(s, "ppt_manage_slides", given)
}

/// The style ids the tables of the slide part `slide` name, in order.
fn ids(s: &Session, doc: &str, slide: usize) -> Vec<String> {
    let text = part(&package(s, doc), &format!("ppt/slides/slide{slide}.xml"));
    let after = text.split("<a:tableStyleId>").skip(1);
    after.map(|t| t.split('<').next().unwrap().to_owned()).collect()
}

#[test]
fn an_imported_table_takes_the_decks_style_and_the_reply_says_so() {
    let s = session();
    let source = deck_with_default(MEDIUM, &style(HOUSE, "House table", "654321"));
    let source = with_tables(&s, &source, &[HOUSE, MEDIUM, ACCENT3]);
    let first = format!("256.{}", table_id(&s, &source));
    let own = json!({"doc": source, "target": first, "action": "format_cells", "rows": [1], "fill": "accent3"});
    ok(&s, "ppt_edit_table", own);
    let doc = open(&s, &deck_with_default(TARGET, &target()).save().unwrap());
    let before = package(&s, &doc);
    let reply = import(&s, &doc, &source, None);
    assert_eq!(ids(&s, &doc, 2), [TARGET, TARGET, ACCENT3]);
    assert_eq!(reply["data"]["table_styles"], json!({"Target table": 2}), "{reply}");
    assert_eq!(reply["data"]["own_format_cells"], json!(2), "{reply}");
    let slide = part(&package(&s, &doc), "ppt/slides/slide2.xml");
    assert_eq!(slide.matches(r#"<a:tblPr firstRow="1" bandRow="1">"#).count(), 3);
    let picture = drawn(&s, &doc, 1);
    assert!(picture.contains("#123456") && !picture.contains("#654321"));
    assert_eq!(part(&package(&s, &doc), STYLES), part(&before, STYLES));

    // a deck of the same template has the style too: nothing changes, nothing is said
    let both = [target(), style(HOUSE, "House table", "654321")].concat();
    let doc = open(&s, &deck_with_default(HOUSE, &both).save().unwrap());
    let reply = import(&s, &doc, &source, Some("source"));
    assert_eq!(ids(&s, &doc, 2), [HOUSE, HOUSE, ACCENT3]);
    assert_eq!(reply["data"]["table_styles"], json!({"House table": 1}), "{reply}");
}

/// The local id of the first table on `doc`'s slide.
fn table_id(s: &Session, doc: &str) -> String {
    let text = part(&package(s, doc), SLIDE);
    let frames = text.split("<p:graphicFrame").filter(|frame| frame.contains("<a:tbl>"));
    let id = frames.map(|frame| frame.split(r#" id=""#).nth(1).unwrap().split('"').next().unwrap());
    id.map(str::to_owned).next().unwrap()
}

#[test]
fn a_slide_with_its_own_master_brings_its_tables_style_once() {
    let s = session();
    let source = deck_with_default(HOUSE, &themed());
    let layout = "ppt/slideLayouts/slideLayout1.xml";
    let source = changed(&source, layout, "Authoring Contract Layout", "Source layout");
    // on this deck's master, so in its look, though the layout came
    let doc = open(&s, &deck_with_default(TARGET, &target()).save().unwrap());
    let same_master = with_tables(&s, &source, &[HOUSE]);
    let reply = import(&s, &doc, &same_master, Some("source"));
    assert_eq!(reply["data"]["table_styles"], json!({"Target table": 1}), "{reply}");

    let master = "ppt/slideMasters/slideMaster1.xml";
    let source = changed(&source, master, "Authoring Contract Master", "Source master");
    let source = with_tables(&s, &source, &[HOUSE, MEDIUM]);
    let clash = style(HOUSE, "House table", "AABBCC");
    for (styles, new_id) in [(target(), false), ([target(), clash].concat(), true)] {
        let doc = open(&s, &deck_with_default(TARGET, &styles).save().unwrap());
        let before = package(&s, &doc);
        let refused = call(
            &s,
            "ppt_manage_slides",
            json!({"doc": doc, "action": "import", "source_doc": source, "slide": "s:256"}),
        );
        assert_eq!(refused["ok"], json!(false), "{refused}");
        assert_eq!(part(&package(&s, &doc), STYLES), part(&before, STYLES));

        let reply = import(&s, &doc, &source, Some("source"));
        assert_eq!(reply["data"]["table_styles"], json!({"House table": 1}), "{reply}");
        assert!(reply["data"].get("own_format_cells").is_none());
        let named = ids(&s, &doc, 2);
        assert_eq!(named[1], MEDIUM);
        assert_eq!(named[0] != HOUSE, new_id);
        let whole = themed().replace(HOUSE, &named[0]);
        let list = part(&package(&s, &doc), STYLES);
        assert!(list.contains(&whole), "{list}");
        assert!(list.contains(&format!(r#"def="{TARGET}""#)));
        // the next slide finds the master there: its tables look as the first's
        import(&s, &doc, &source, Some("source"));
        assert_eq!(ids(&s, &doc, 3), named);
        assert_eq!(part(&package(&s, &doc), STYLES), list, "one definition");
        for _ in 0..2 {
            ok(&s, "undo", json!({"doc": doc}));
        }
        assert_eq!(part(&package(&s, &doc), STYLES), part(&before, STYLES));
    }
}

#[test]
fn a_table_that_follows_another_decks_sample_keeps_to_the_decks_styles() {
    let s = session();
    let source = deck_with_default(MEDIUM, &style(HOUSE, "House table", "654321"));
    let source = with_tables(&s, &source, &[HOUSE]);
    let ours = [target(), style(CHOSEN, "Chosen table", "ABCDEF")].concat();
    let doc = open(&s, &deck_with_default(TARGET, &ours).save().unwrap());
    let copy = import(&s, &doc, &source, None)["created"][0].clone();
    let follow = || {
        let given = json!({"doc": doc, "sample": "s:256", "sample_doc": source, "copies": [copy]});
        ok(&s, "ppt_follow_sample", given)["data"]["copies"][0].clone()
    };
    assert_eq!(follow()["changed"], json!(false), "as it was imported");
    let on_copy = format!(
        "{}.{}",
        copy.as_str().unwrap().trim_start_matches("s:"),
        table_id(&s, &source)
    );
    let set = |style: &str| {
        let given = json!({"doc": doc, "target": on_copy, "action": "set_style", "style": style});
        ok(&s, "ppt_edit_table", given);
    };
    set(CHOSEN);
    assert_eq!(follow()["changed"], json!(false), "a style of the deck's someone chose");
    set(ACCENT3);
    let said = follow();
    assert_eq!(said["table_styles"], json!({"Target table": 1}), "{said}");
    assert_eq!(ids(&s, &doc, 2), [TARGET]);
    // a table the sample has now and the copy had not; the flags are the sample's
    let added = table(&s, &source, "s:256");
    let styled = json!({"doc": source, "target": added, "action": "set_style", "style": HOUSE});
    ok(&s, "ppt_edit_table", styled);
    let flags = json!({"doc": source, "target": added, "action": "set_flags", "flags": {"last_row": true}});
    ok(&s, "ppt_edit_table", flags);
    let said = follow();
    assert_eq!(said["table_styles"], json!({"Target table": 1}), "{said}");
    assert_eq!(ids(&s, &doc, 2), [TARGET, TARGET]);
    assert!(part(&package(&s, &doc), "ppt/slides/slide2.xml").contains(r#"lastRow="1""#));
}

#[test]
fn a_sample_in_the_same_deck_gives_its_style_as_before() {
    let s = session();
    let ours = [target(), style(CHOSEN, "Chosen table", "ABCDEF")].concat();
    let doc = with_tables(&s, &deck_with_default(TARGET, &ours), &[CHOSEN]);
    let copied = json!({"doc": doc, "action": "duplicate", "slide": "s:256"});
    let copy = ok(&s, "ppt_manage_slides", copied)["created"][0].clone();
    let sample = format!("256.{}", table_id(&s, &doc));
    let given = json!({"doc": doc, "target": sample, "action": "set_style", "style": MEDIUM});
    ok(&s, "ppt_edit_table", given);
    let given = json!({"doc": doc, "sample": "s:256", "copies": [copy]});
    let said = ok(&s, "ppt_follow_sample", given)["data"]["copies"][0].clone();
    assert_eq!(ids(&s, &doc, 2), [MEDIUM]);
    assert!(said.get("table_styles").is_none(), "{said}");
}
