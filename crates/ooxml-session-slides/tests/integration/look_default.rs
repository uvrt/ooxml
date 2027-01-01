//! One of the deck's looks that new shapes get (production round 89, request 2, part 2):
//! `ppt_set_theme`'s `default_shape`, written as every theme's default for new shapes too, over the
//! template's, which comes back; a default a person sets since stays until one is asked for again.

use crate::common::{call, session};
use ooxml_opc::{Limits, Package};
use ooxml_session::{DocId, DocKind, Session};
use ooxml_slides::looks::Worn;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::ShapeIndex;
use serde_json::{json, Value};
use std::sync::Arc;

/// Three slides, two masters, each with a theme of its own; the third slide on the second.
const DECK: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/shapes/set_shape/background-two-masters.pptx");
const THEMES: [&str; 2] = ["ppt/theme/theme1.xml", "ppt/theme/theme2.xml"];
const CARD: &str =
    "fill accent2; line accent1 2; corner 6; shadow #000000 alpha=20% blur 8 distance 3 angle 90; text bg1 14 bold";
/// A template's default for new shapes.
const TEMPLATE: &str = r#"<a:objectDefaults><a:spDef><a:spPr><a:solidFill><a:schemeClr val="accent4"/></a:solidFill></a:spPr><a:bodyPr lIns="12700"/><a:lstStyle><a:defPPr><a:defRPr sz="1300"/></a:defPPr></a:lstStyle></a:spDef></a:objectDefaults>"#;

struct Open {
    s: Session,
    doc: String,
}

impl Open {
    /// `bytes` with the looks `card`, and `note`, which says a text alone.
    fn of(bytes: &[u8]) -> Open {
        let s = session();
        let doc = s
            .open(Arc::from(bytes), DocKind::Pptx, "deck.pptx")
            .unwrap()
            .to_string();
        let open = Open { s, doc };
        open.theme(json!({"looks": {"card": CARD, "note": "text tx1 11"}}));
        open
    }

    fn tried(&self, tool: &str, mut arguments: Value) -> Value {
        arguments["doc"] = json!(self.doc);
        call(&self.s, tool, arguments)
    }

    #[track_caller]
    fn call(&self, tool: &str, arguments: Value) -> Value {
        let reply = self.tried(tool, arguments);
        assert_eq!(reply["ok"], json!(true), "{reply}");
        reply
    }

    #[track_caller]
    fn theme(&self, arguments: Value) -> Value {
        self.call("ppt_set_theme", arguments)
    }

    /// `item` on `slide`, a rectangle with a text where it says nothing else; its xml and record.
    #[track_caller]
    fn add(&self, slide: &str, item: Value) -> (String, Option<Worn>) {
        self.shape(&self.made(slide, item))
    }

    /// [`Open::add`]; its address.
    #[track_caller]
    fn made(&self, slide: &str, mut item: Value) -> String {
        for (key, value) in [
            ("preset", json!("rect")),
            ("text", json!("Made up")),
            ("box", json!({"x": 40, "y": 300, "w": 300, "h": 60})),
        ] {
            if item.get(key).is_none() {
                item[key] = value;
            }
        }
        let reply = self.call("ppt_add_shape", json!({"slide": slide, "items": [item]}));
        assert!(!reply["warnings"].to_string().contains("corner"), "{reply}");
        reply["created"][0].as_str().unwrap().to_owned()
    }

    fn saved(&self) -> Vec<u8> {
        self.s.save(&DocId::parse(&self.doc).unwrap()).unwrap()
    }

    fn part(&self, name: &str) -> String {
        part(&self.saved(), name)
    }

    fn shape(&self, address: &str) -> (String, Option<Worn>) {
        let (slide, local) = address.split_once('.').unwrap();
        let part = format!("ppt/slides/slide{}.xml", slide.parse::<u32>().unwrap() - 255);
        let package = Package::open(Arc::from(self.saved()), &Limits::default()).unwrap();
        let tree = package.tree(&part).unwrap().unwrap();
        let index = ShapeIndex::of_part(tree.root());
        let shape = shape_at(tree.root(), &index.find(local).unwrap().path).unwrap();
        (String::from_utf8(shape.write()).unwrap(), Worn::of(shape))
    }

    fn described(&self) -> Value {
        self.call("describe", json!({}))["data"]["theme"]["default_shape"].clone()
    }

    /// The deck as another program saves it with `change` made in the part `name`, opened anew.
    fn resaved(&self, name: &str, change: impl FnOnce(String) -> String) -> Open {
        let bytes = rewritten(&self.saved(), name, change);
        let s = session();
        let doc = s
            .open(Arc::from(bytes), DocKind::Pptx, "deck.pptx")
            .unwrap()
            .to_string();
        Open { s, doc }
    }
}

fn part(bytes: &[u8], name: &str) -> String {
    let package = Package::open(Arc::from(bytes), &Limits::default()).unwrap();
    String::from_utf8(package.read(name).unwrap().unwrap().to_vec()).unwrap()
}

fn rewritten(bytes: &[u8], name: &str, change: impl FnOnce(String) -> String) -> Vec<u8> {
    let package = Package::open(Arc::from(bytes), &Limits::default()).unwrap();
    let text = change(part(bytes, name));
    package.with_bytes(name, Arc::from(text.into_bytes())).save().unwrap()
}

/// The deck, its first theme with the template's default.
fn with_template() -> Vec<u8> {
    rewritten(DECK, THEMES[0], |theme| {
        let (before, rest) = theme.split_once("<a:objectDefaults").unwrap();
        let after = rest.find("<a:extraClrSchemeLst").unwrap();
        format!("{before}{TEMPLATE}{}", &rest[after..])
    })
}

/// The default for new shapes `theme` has.
fn definition(theme: &str) -> &str {
    let Some(from) = theme.find("<a:spDef>") else { return "" };
    let to = theme.find("</a:spDef>").unwrap();
    // (what is kept beside it is further on)
    if from > theme.find("<a:extraClrSchemeLst").unwrap_or(theme.len()) {
        return "";
    }
    &theme[from..to]
}

fn solid(colour: &str) -> String {
    format!(r#"<a:solidFill><a:schemeClr val="{colour}"/></a:solidFill>"#)
}

#[track_caller]
fn has(xml: &str, parts: &[&str]) {
    for part in parts {
        assert!(xml.contains(part), "{part} is not in {xml}");
    }
}

#[test]
fn new_shapes_get_the_default_look_and_a_persons_too() {
    let d = Open::of(DECK);
    let reply = d.theme(json!({"default_shape": "Card"}));
    assert_eq!(reply["data"]["default_shape"]["look"], json!("card"), "{reply}");
    assert_eq!(reply["data"]["default_shape"]["masters"], json!(2));
    assert!(
        reply["data"]["default_shape"]["note"].to_string().contains("corner"),
        "{reply}"
    );
    assert_eq!(reply["changed"], json!(["default_shape"]), "{reply}");
    assert_eq!(reply["summary"], json!("New shapes get the look 'card'"));
    assert_eq!(d.described(), json!("card"));
    for theme in THEMES {
        has(
            definition(&d.part(theme)),
            &[
                &solid("accent2"),
                r#"<a:ln w="25400">"#,
                "<a:outerShdw",
                r#"sz="1400" b="1""#,
                &solid("bg1"),
            ],
        );
    }
    let (plain, worn) = d.add("s:256", json!({}));
    has(
        &plain,
        &[
            &solid("accent2"),
            r#"prst="roundRect""#,
            r#"<a:ln w="25400">"#,
            "<a:outerShdw",
        ],
    );
    assert_eq!(worn.unwrap().gave, CARD);
    // what the call states goes over it, another look and none stand for it
    let (own, worn) = d.add("s:258", json!({"fill": "accent3"}));
    has(&own, &[&solid("accent3"), r#"<a:ln w="25400">"#]);
    assert_eq!(worn.unwrap().own, "fill");
    let (note, worn) = d.add("s:256", json!({"look": "note"}));
    assert!(!note.contains("accent2") && note.contains(r#"sz="1100""#), "{note}");
    assert_eq!(worn.unwrap().look, "note");
    let (none, worn) = d.add("s:256", json!({"look": "none"}));
    assert!(!none.contains("accent2") && worn.is_none(), "{none}");
    // a text box and a line have defaults of their own; an ellipse has no corner, and nothing is said
    for item in [json!({"preset": "textbox"}), json!({"preset": "line"})] {
        let (xml, worn) = d.add("s:256", item);
        assert!(worn.is_none() && !xml.contains("accent2"), "{xml}");
    }
    let (ellipse, worn) = d.add("s:256", json!({"preset": "ellipse"}));
    has(&ellipse, &[&solid("accent2")]);
    assert!(worn.is_some());

    let again = d.theme(json!({"default_shape": "card"}));
    assert_eq!(again["changed"], json!([]), "{again}");
    let refused = d.tried("ppt_set_theme", json!({"default_shape": "cards"}));
    assert_eq!(refused["error"]["valid_options"], json!(["card", "note"]), "{refused}");
}

#[test]
fn a_changed_default_is_followed_and_what_was_before_comes_back() {
    let d = Open::of(&with_template());
    let before = THEMES.map(|theme| d.part(theme));
    let (plain, _) = d.add("s:256", json!({}));
    has(&plain, &[&solid("accent4"), r#"sz="1300""#]);
    d.theme(json!({"default_shape": "card"}));
    has(definition(&d.part(THEMES[0])), &[r#"lIns="12700""#, r#"sz="1400""#]);
    // the template's own lies under it
    let (none, _) = d.add("s:256", json!({"look": "none"}));
    has(&none, &[&solid("accent4"), r#"sz="1300""#]);
    let (note, _) = d.add("s:256", json!({"look": "note"}));
    has(&note, &[&solid("accent4")]);
    let card = d.made("s:256", json!({}));
    let reply = d.theme(json!({"looks": {"card": "fill inherit; text bg1 16"}}));
    assert_eq!(
        reply["data"]["default_shape"],
        json!({"look": "card", "masters": 2}),
        "{reply}"
    );
    has(definition(&d.part(THEMES[0])), &[&solid("accent4"), r#"sz="1600""#]);
    assert!(!definition(&d.part(THEMES[1])).contains("accent2"));
    // the shape that had it goes back to the template's fill
    let shape = d.shape(&card).0;
    has(&shape, &[&solid("accent4")]);
    // a default text goes under it, and stays when it goes
    d.theme(json!({"default_text": {"size": 12}}));
    has(definition(&d.part(THEMES[0])), &[r#"sz="1600""#]);
    d.call("undo", json!({}));
    let gone = d.theme(json!({"default_shape": "none"}));
    assert_eq!(gone["data"]["default_shape"], json!("none"));
    assert_eq!(definition(&d.part(THEMES[0])), definition(&before[0]));
    assert_eq!(definition(&d.part(THEMES[1])), definition(&before[1]));
    assert!(!d.part(THEMES[0]).contains("default-shape:v1") && d.described().is_null());
    // taking the look away takes the default with it, and one step brings both back
    d.theme(json!({"default_shape": "card"}));
    let gone = d.theme(json!({"looks": {"card": "remove"}}));
    assert_eq!(gone["data"]["default_shape"], json!("none"), "{gone}");
    assert_eq!(definition(&d.part(THEMES[0])), definition(&before[0]));
    d.call("undo", json!({}));
    assert_eq!(d.described(), json!("card"));
}

#[test]
fn default_text_beneath_a_default_look_shows_again_without_it() {
    let d = Open::of(DECK);
    d.theme(json!({"default_shape": "card"}));
    d.theme(json!({"default_text": {"size": 12}}));
    has(definition(&d.part(THEMES[1])), &[r#"sz="1400""#, &solid("accent2")]);
    let (note, _) = d.add("s:258", json!({"look": "none"}));
    has(&note, &[r#"sz="1200""#]);
    d.theme(json!({"default_shape": "none"}));
    has(definition(&d.part(THEMES[1])), &[r#"sz="1200""#]);
}

#[test]
fn a_persons_default_stays_until_one_is_asked_for_again() {
    let d = Open::of(DECK);
    d.theme(json!({"default_shape": "card"}));
    let theirs = |theme: String| {
        let ours = format!("{}</a:spDef>", definition(&theme));
        theme.replacen(&ours, &ours.replace("accent2", "accent6"), 1)
    };
    let d = d.resaved(THEMES[0], theirs);
    assert_eq!(
        d.described(),
        json!("card, but on 1 master(s) a person set another default")
    );
    let (shape, worn) = d.add("s:256", json!({}));
    has(&shape, &[&solid("accent6")]);
    assert!(worn.is_none());
    assert!(d.add("s:258", json!({})).1.is_some(), "the other master's is ours");
    let reply = d.theme(json!({"looks": {"card": "fill accent5"}}));
    has(&reply["warnings"].to_string(), &["it stays"]);
    has(definition(&d.part(THEMES[0])), &[&solid("accent6")]);
    has(definition(&d.part(THEMES[1])), &[&solid("accent5")]);
    let reply = d.theme(json!({"default_shape": "card"}));
    has(
        &reply["warnings"].to_string(),
        &["replaced a default shape a person set"],
    );
    has(definition(&d.part(THEMES[0])), &[&solid("accent5")]);
    d.theme(json!({"default_shape": "none"}));
    has(definition(&d.part(THEMES[0])), &[&solid("accent6")]);
}

#[test]
fn a_default_whose_look_is_gone_is_no_error() {
    let d = Open::of(DECK);
    d.theme(json!({"default_shape": "card"}));
    let d = d.resaved(THEMES[0], |theme| {
        theme.replace(r#"default="card""#, r#"default="gone""#)
    });
    assert!(d.described().is_null());
    d.add("s:256", json!({}));
    let checked = d.call("check", json!({}));
    assert!(!checked.to_string().contains("gone"), "{checked}");
}

#[test]
fn tiles_and_measured_shapes_have_it_too() {
    let d = Open::of(DECK);
    let measured = |look: Value| {
        let item = json!({"preset": "rect", "text": "Made up words of a card", "look": look, "box": {"x": 0, "y": 0, "w": 90, "h": 0}});
        d.call(
            "ppt_add_shape",
            json!({"slide": "s:256", "measure": true, "items": [item]}),
        )["data"]["measured"][0]
            .clone()
    };
    let (card, plain) = (measured(json!("card")), measured(json!("none")));
    assert_ne!(card["text_height"], plain["text_height"]);
    d.theme(json!({"default_shape": "card"}));
    assert_eq!(measured(Value::Null), card);
    assert_eq!(measured(json!("none")), plain);
    let rows =
        json!({"slide": "s:256", "box": {"x": 40, "y": 400, "w": 300, "h": 60}, "data": [["Name"], ["Made"], ["up"]]});
    let table = d.call("ppt_add_table", rows)["created"][0].clone();
    for (look, worn) in [(Value::Null, true), (json!("none"), false)] {
        let given = json!({"from": format!("t:{}", table.as_str().unwrap()), "text": "{Name}", "slide": "s:256", "look": look,
            "grid": {"columns": 2, "gap": 10, "box": {"x": 40, "y": 40, "w": 400, "h": 80}}});
        let reply = d.call("ppt_tiles", given);
        for tile in reply["created"].as_array().unwrap() {
            assert_eq!(d.shape(tile.as_str().unwrap()).1.is_some(), worn, "{reply}");
        }
    }
}

#[test]
fn a_slide_with_its_own_master_keeps_the_default_it_came_with() {
    let source = Open::of(DECK);
    source.theme(json!({"default_shape": "card"}));
    let s = session();
    let opened = |bytes: &[u8]| {
        s.open(Arc::from(bytes), DocKind::Pptx, "deck.pptx")
            .unwrap()
            .to_string()
    };
    let (from, doc) = (opened(&source.saved()), opened(crate::common::DECK));
    let d = Open { s, doc };
    d.theme(json!({"looks": {"card": "fill accent6"}, "default_shape": "card"}));
    let given = json!({"action": "import", "source_doc": from, "slide": "s:256", "layout": "source"});
    let slide = d.call("ppt_manage_slides", given)["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let theme = || {
        let package = Package::open(Arc::from(d.saved()), &Limits::default()).unwrap();
        let mut themes = package
            .part_names()
            .into_iter()
            .filter(|name| name.starts_with("ppt/theme/theme"));
        d.part(
            &themes
                .find(|name| definition(&d.part(name)).contains("accent2"))
                .unwrap(),
        )
    };
    let came = theme();
    let (shape, worn) = d.add(&slide, json!({}));
    has(&shape, &[&solid("accent2")]);
    assert!(worn.is_none(), "not this deck's card");
    assert!(d.add("s:256", json!({})).1.is_some());
    // it is that master's own: a change of this deck's look, or none, leaves it
    d.theme(json!({"looks": {"card": "fill accent5"}}));
    assert_eq!(theme(), came);
    d.theme(json!({"default_shape": "none"}));
    assert_eq!(theme(), came);
}
