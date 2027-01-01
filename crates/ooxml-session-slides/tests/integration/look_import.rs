//! A shape that comes from another deck with one of its looks (production round 89, request 2, part 2):
//! imported with its slide, or following a sample of that deck, it takes this deck's look of the name,
//! piece by piece; without one here it keeps its formatting and loses its record; on a slide that keeps
//! its own master it keeps its formatting. And a shape our tools resize keeps its look's corner.

use crate::common::{call, session, DECK};
use ooxml_opc::{Limits, Package};
use ooxml_session::{DocId, DocKind, Session};
use ooxml_slides::looks::Worn;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::ShapeIndex;
use serde_json::{json, Value};
use std::sync::Arc;

const THEIRS: &str = "fill bg1; line #DDE5DF 0.75; corner 6; text tx1 14";
const OURS: &str = "fill accent2; line accent1 2; corner 12; text bg1 20 bold";
const THEME: &str = "ppt/theme/theme1.xml";

/// A template's default for new shapes: a fill of `colour`, and text of `size` hundredths of a point.
fn default_shape(colour: &str, size: u32) -> String {
    format!(
        r#"<a:objectDefaults><a:spDef><a:spPr>{}</a:spPr><a:bodyPr/><a:lstStyle><a:defPPr><a:defRPr sz="{size}"/></a:defPPr></a:lstStyle></a:spDef></a:objectDefaults>"#,
        solid(colour)
    )
}

fn solid(colour: &str) -> String {
    format!(r#"<a:solidFill><a:schemeClr val="{colour}"/></a:solidFill>"#)
}

/// The deck with `old` in its part `name` replaced by `new`, each as another program saves it.
fn deck(changes: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    for (name, old, new) in changes {
        let text = String::from_utf8(package.read(name).unwrap().unwrap().to_vec()).unwrap();
        assert!(text.contains(old), "{name}: {old}");
        package = package.with_bytes(name, Arc::from(text.replace(old, new).into_bytes()));
    }
    package.save().unwrap()
}

/// [`deck`] with a layout and a master no other deck has.
fn of_another_master() -> Vec<u8> {
    deck(&[
        (
            "ppt/slideLayouts/slideLayout1.xml",
            "Authoring Contract Layout",
            "Source layout",
        ),
        (
            "ppt/slideMasters/slideMaster1.xml",
            "Authoring Contract Master",
            "Source master",
        ),
    ])
}

struct Doc<'s> {
    s: &'s Session,
    doc: String,
}

impl<'s> Doc<'s> {
    fn open(s: &'s Session, bytes: &[u8], looks: &[(&str, &str)]) -> Doc<'s> {
        let doc = s
            .open(Arc::from(bytes), DocKind::Pptx, "deck.pptx")
            .unwrap()
            .to_string();
        let open = Doc { s, doc };
        for (name, look) in looks {
            open.look(name, look);
        }
        open
    }

    #[track_caller]
    fn call(&self, tool: &str, mut arguments: Value) -> Value {
        arguments["doc"] = json!(self.doc);
        let reply = call(self.s, tool, arguments);
        assert_eq!(reply["ok"], json!(true), "{reply}");
        reply
    }

    #[track_caller]
    fn look(&self, name: &str, look: &str) -> Value {
        self.call("ppt_set_theme", json!({"looks": [{"name": name, "look": look}]}))
    }

    /// `item` added to `slide` with the look `card` where it names none; its address.
    #[track_caller]
    fn add(&self, slide: &str, mut item: Value) -> String {
        for (key, value) in [
            ("look", json!("card")),
            ("preset", json!("rect")),
            ("text", json!("Made up")),
            ("box", json!({"x": 40, "y": 300, "w": 300, "h": 60})),
        ] {
            if item.get(key).is_none() {
                item[key] = value;
            }
        }
        let reply = self.call("ppt_add_shape", json!({"slide": slide, "items": [item]}));
        reply["created"][0].as_str().unwrap().to_owned()
    }

    #[track_caller]
    fn import(&self, source: &Doc<'_>, layout: Option<&str>) -> Value {
        let mut given = json!({"action": "import", "source_doc": source.doc, "slide": "s:256"});
        if let Some(layout) = layout {
            given["layout"] = json!(layout);
        }
        self.call("ppt_manage_slides", given)
    }

    fn package(&self) -> Package {
        let bytes = self.s.save(&DocId::parse(&self.doc).unwrap()).unwrap();
        Package::open(Arc::from(bytes), &Limits::default()).unwrap()
    }

    /// The shape with the local id of `address` in `part` as saved, and its record.
    #[track_caller]
    fn shape(&self, part: &str, address: &str) -> (String, Option<Worn>) {
        let tree = self.package().tree(part).unwrap().unwrap();
        let index = ShapeIndex::of_part(tree.root());
        let found = index.find(address.split_once('.').unwrap().1).unwrap();
        let shape = shape_at(tree.root(), &found.path).unwrap();
        (String::from_utf8(shape.write()).unwrap(), Worn::of(shape))
    }

    /// Every part as saved, but for what each save writes anew.
    fn parts(&self) -> Vec<(String, Vec<u8>)> {
        let package = self.package();
        let names = package
            .part_names()
            .into_iter()
            .filter(|name| !name.contains("docProps"));
        let mut parts: Vec<_> = names
            .map(|name| {
                let bytes = package.read(&name).unwrap().unwrap().to_vec();
                (name, bytes)
            })
            .collect();
        parts.sort();
        parts
    }
}

const IMPORTED: &str = "ppt/slides/slide2.xml";

#[track_caller]
fn has(xml: &str, parts: &[&str]) {
    for part in parts {
        assert!(xml.contains(part), "{part} is not in {xml}");
    }
}

#[track_caller]
fn lacks(xml: &str, parts: &[&str]) {
    for part in parts {
        assert!(!xml.contains(part), "{part} is in {xml}");
    }
}

#[test]
fn a_shape_imported_takes_the_decks_look_of_the_name_but_for_its_own() {
    let s = session();
    let banner = ("banner", "fill accent4; corner 3");
    let source = Doc::open(&s, DECK, &[("card", THEIRS), banner]);
    let plain = source.add("s:256", json!({}));
    let own = source.add("s:256", json!({"fill": "accent3"}));
    let recoloured = source.add("s:256", json!({}));
    source.call(
        "ppt_set_shape",
        json!({"items": [{"target": recoloured, "fill": "accent5"}]}),
    );
    let other = source.add("s:256", json!({"look": "banner"}));
    let (one, two) = (source.add("s:256", json!({})), source.add("s:256", json!({})));
    source.call("ppt_arrange", json!({"action": "group", "targets": [one, two]}));

    let ours = Doc::open(&s, DECK, &[("Card", OURS)]);
    let before = ours.parts();
    let reply = ours.import(&source, None);
    assert_eq!(reply["data"]["looks"], json!({"Card": 5}), "{reply}");
    let line = format!(r#"<a:ln w="25400">{}</a:ln>"#, solid("accent1"));
    let (xml, worn) = ours.shape(IMPORTED, &plain);
    has(
        &xml,
        &[&solid("accent2"), &line, r#"fmla="val 20000""#, r#"sz="2000" b="1""#],
    );
    lacks(&xml, &["DDE5DF", r#"sz="1400""#]);
    assert_eq!(worn.unwrap().gave, OURS);
    for (address, colour) in [(&own, "accent3"), (&recoloured, "accent5")] {
        let (xml, worn) = ours.shape(IMPORTED, address);
        has(&xml, &[&solid(colour), &line, r#"fmla="val 20000""#, r#"sz="2000""#]);
        assert_eq!(worn.unwrap().own, "fill");
    }
    has(&ours.shape(IMPORTED, &one).0, &[&solid("accent2"), &line]);
    // a look this deck does not have
    let (xml, worn) = ours.shape(IMPORTED, &other);
    has(&xml, &[&solid("accent4"), r#"fmla="val 5000""#]);
    assert!(worn.is_none() && !xml.contains("urn:uvrt"), "{xml}");

    // they have the deck's look from then on
    let changed = ours.look("card", "fill accent6");
    assert!(
        changed["summary"].to_string().contains("3 shapes followed on 1 slide"),
        "{changed}"
    );
    has(&ours.shape(IMPORTED, &plain).0, &[&solid("accent6")]);
    for _ in 0..2 {
        ours.call("undo", json!({}));
    }
    assert!(ours.parts() == before, "an import is undone in one step");
}

#[test]
fn a_look_that_says_the_same_changes_nothing_and_is_not_told() {
    let s = session();
    let source = Doc::open(&s, DECK, &[("card", THEIRS)]);
    let card = source.add("s:256", json!({}));
    let was = source.shape("ppt/slides/slide1.xml", &card);
    let ours = Doc::open(&s, DECK, &[("card", THEIRS)]);
    let reply = ours.import(&source, None);
    assert!(reply["data"].get("looks").is_none(), "{reply}");
    assert_eq!(ours.shape(IMPORTED, &card), was);
}

#[test]
fn a_piece_this_decks_look_does_not_say_goes_to_this_templates_default() {
    let s = session();
    let with = |colour, size| deck(&[(THEME, "<a:objectDefaults/>", &default_shape(colour, size))]);
    let source = Doc::open(&s, &with("accent4", 1300), &[("card", "fill bg1; text tx1")]);
    let card = source.add("s:256", json!({}));
    has(&source.shape("ppt/slides/slide1.xml", &card).0, &[r#"sz="1300""#]);
    let ours = Doc::open(&s, &with("accent6", 1700), &[("card", "text tx1 20")]);
    let reply = ours.import(&source, None);
    assert_eq!(reply["data"]["looks"], json!({"card": 1}), "{reply}");
    let (xml, _) = ours.shape(IMPORTED, &card);
    // the size its own template gave it is not its own, and would hide the look's
    has(&xml, &[&solid("accent6"), r#"sz="2000""#]);
    lacks(&xml, &[&solid("bg1"), r#"sz="1300""#, r#"sz="1700""#]);
}

#[test]
fn a_slide_with_its_own_master_keeps_its_looks_formatting() {
    let s = session();
    let source = Doc::open(&s, &of_another_master(), &[("card", THEIRS)]);
    let on = [
        ("s:256", IMPORTED),
        ("L1", "ppt/slideLayouts/slideLayout2.xml"),
        ("M0", "ppt/slideMasters/slideMaster2.xml"),
    ];
    let cards: Vec<(String, &str)> = on
        .iter()
        .map(|(sheet, part)| (source.add(sheet, json!({})), *part))
        .collect();
    // another order, and a number written otherwise, say the same
    let same = "text tx1 14.0; corner 6; line #dde5df 0.75; fill bg1";
    for (look, stays) in [(Some(OURS), false), (Some(same), true), (None, false)] {
        let looks: Vec<(&str, &str)> = look.into_iter().map(|look| ("card", look)).collect();
        let ours = Doc::open(&s, DECK, &looks);
        let before = ours.parts();
        let reply = ours.import(&source, Some("source"));
        assert!(reply["data"].get("looks").is_none(), "{reply}");
        for (card, part) in &cards {
            let (xml, worn) = ours.shape(part, card);
            has(&xml, &[&solid("bg1"), "DDE5DF", r#"fmla="val 10000""#, r#"sz="1400""#]);
            assert_eq!(worn.is_some(), stays, "{look:?} {part}");
        }
        // the next slide finds its master here, and keeps its look too
        ours.import(&source, Some("source"));
        let (xml, worn) = ours.shape("ppt/slides/slide3.xml", &cards[0].0);
        has(&xml, &[&solid("bg1")]);
        assert_eq!(worn.is_some(), stays);
        for _ in 0..2 {
            ours.call("undo", json!({}));
        }
        assert!(ours.parts() == before, "{look:?}");
    }
}

#[test]
fn a_layout_brought_onto_this_decks_master_takes_its_look() {
    let s = session();
    let layout = (
        "ppt/slideLayouts/slideLayout1.xml",
        "Authoring Contract Layout",
        "Source layout",
    );
    let source = Doc::open(&s, &deck(&[layout]), &[("card", THEIRS)]);
    let card = source.add("L1", json!({}));
    let ours = Doc::open(&s, DECK, &[("card", OURS)]);
    let reply = ours.import(&source, Some("source"));
    // (told of the slide's own shapes alone)
    assert!(reply["data"].get("looks").is_none(), "{reply}");
    let (xml, worn) = ours.shape("ppt/slideLayouts/slideLayout2.xml", &card);
    has(&xml, &[&solid("accent2")]);
    assert_eq!(worn.unwrap().gave, OURS);
}

#[test]
fn a_shape_that_follows_another_decks_sample_keeps_to_this_decks_look() {
    let s = session();
    let source = Doc::open(&s, DECK, &[("card", THEIRS)]);
    let card = source.add("s:256", json!({}));
    let ours = Doc::open(&s, DECK, &[("card", OURS)]);
    let copy = ours.import(&source, None)["created"][0].clone();
    let follow = || {
        let given = json!({"sample": "s:256", "sample_doc": source.doc, "copies": [copy]});
        ours.call("ppt_follow_sample", given)["data"]["copies"][0].clone()
    };
    let imported = ours.shape(IMPORTED, &card);
    let said = follow();
    assert_eq!(said["changed"], json!(false), "as it was imported: {said}");
    assert_eq!(ours.shape(IMPORTED, &card), imported);

    // what the sample has of its own now, and a shape the copy had not
    source.call(
        "ppt_set_shape",
        json!({"items": [{"target": card, "fill": "accent3", "h": 120}]}),
    );
    let added = source.add("s:256", json!({"name": "Second card"}));
    let said = follow();
    assert_eq!(said["looks"], json!({"card": 2}), "{said}");
    let (xml, worn) = ours.shape(IMPORTED, &card);
    has(
        &xml,
        &[&solid("accent3"), r#"w="25400""#, r#"fmla="val 10000""#, r#"sz="2000""#],
    );
    let worn = worn.unwrap();
    assert_eq!((worn.own.as_str(), worn.corner), ("fill", Some(10_000)));
    let (xml, worn) = ours.shape(IMPORTED, &added);
    has(&xml, &[&solid("accent2"), r#"sz="2000""#]);
    assert_eq!(worn.unwrap().gave, OURS);
    // both follow the deck's look on
    ours.look("card", "corner 24; line accent4");
    for address in [&card, &added] {
        has(&ours.shape(IMPORTED, address).0, &[&solid("accent4")]);
    }
    has(&ours.shape(IMPORTED, &card).0, &[r#"fmla="val 20000""#]);
}

#[test]
fn a_copy_that_follows_a_resized_sample_has_its_corner_as_the_looks() {
    let s = session();
    let d = Doc::open(&s, DECK, &[("card", THEIRS)]);
    let card = d.add("s:256", json!({}));
    let copy = d.call("ppt_manage_slides", json!({"action": "duplicate", "slide": "s:256"}))["created"][0].clone();
    d.call("ppt_set_shape", json!({"items": [{"target": card, "h": 120}]}));
    d.call("ppt_follow_sample", json!({"sample": "s:256", "copies": [copy]}));
    let (xml, worn) = d.shape(IMPORTED, &card);
    has(&xml, &[r#"fmla="val 5000""#]);
    assert_eq!(worn.unwrap().corner, Some(5_000));
    d.look("card", "corner 12");
    has(&d.shape(IMPORTED, &card).0, &[r#"fmla="val 10000""#]);
}

#[test]
fn a_resized_shape_keeps_its_looks_corner_in_points() {
    let s = session();
    let d = Doc::open(&s, DECK, &[("card", THEIRS)]);
    let on = "ppt/slides/slide1.xml";
    let sized = d.add("s:256", json!({}));
    d.call(
        "ppt_set_shape",
        json!({"items": [{"target": sized, "w": 200, "h": 120}]}),
    );
    let (xml, worn) = d.shape(on, &sized);
    has(&xml, &[r#"fmla="val 5000""#]);
    assert_eq!(worn.unwrap().corner, Some(5_000));
    // one in a grid, as tall as its box
    let (large, like) = (
        d.add("s:256", json!({"box": {"x": 40, "y": 40, "w": 300, "h": 240}})),
        d.add("s:256", json!({})),
    );
    let whole = json!({"x": 40, "y": 40, "w": 620, "h": 240});
    d.call(
        "ppt_arrange",
        json!({"action": "grid", "targets": [large, like], "columns": 2, "gap": 20, "box": whole}),
    );
    has(&d.shape(on, &like).0, &[r#"fmla="val 2500""#]);
    // another corner than the look's stays
    let own = d.add("s:256", json!({}));
    let corner = json!({"items": [{"target": own, "adjustments": [{"name": "adj", "value": 30000}]}]});
    d.call("ppt_set_shape", corner);
    d.call("ppt_set_shape", json!({"items": [{"target": own, "h": 120}]}));
    has(&d.shape(on, &own).0, &[r#"fmla="val 30000""#]);
    // members of a group shown twice as large
    let (one, two) = (
        d.add("s:256", json!({})),
        d.add("s:256", json!({"box": {"x": 40, "y": 400, "w": 300, "h": 60}})),
    );
    let group = d.call("ppt_arrange", json!({"action": "group", "targets": [one, two]}))["created"][0].clone();
    d.call(
        "ppt_set_shape",
        json!({"items": [{"target": group, "w": 600, "h": 320}]}),
    );
    for member in [&one, &two] {
        has(&d.shape(on, member).0, &[r#"fmla="val 5000""#]);
    }
    d.call("ppt_set_shape", json!({"items": [{"target": one, "h": 30}]}));
    has(&d.shape(on, &one).0, &[r#"fmla="val 10000""#]);
}
