//! A changed look changes the shapes that have it (production round 89, request 2, part 1b):
//! `ppt_set_theme` changes a named look, and each shape follows piece by piece, but for what a call or
//! a person made its own; a look taken away leaves the formatting.

use crate::common::{call, call_as, session};
use ooxml_opc::{Limits, Package};
use ooxml_session::{CallContext, Caller, DocId, DocKind, Session};
use ooxml_slides::looks::Worn;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::ShapeIndex;
use serde_json::{json, Value};
use std::sync::Arc;

/// Three slides, two masters, each with a theme of its own.
const DECK: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/shapes/set_shape/background-two-masters.pptx");
const THEME: &str = "ppt/theme/theme1.xml";
const SLIDE: &str = "ppt/slides/slide1.xml";
const CARD: &str = "fill bg1; line #DDE5DF 0.75; corner 6; shadow #000000 alpha=16% blur 10 distance 3 angle 90";
/// A template's default for new shapes.
const DEFAULT: &str = r#"<a:objectDefaults><a:spDef><a:spPr><a:solidFill><a:schemeClr val="accent4"/></a:solidFill><a:ln w="38100"><a:prstDash val="dash"/></a:ln></a:spPr><a:bodyPr/><a:lstStyle><a:defPPr><a:defRPr sz="1300" b="1"/></a:defPPr></a:lstStyle></a:spDef></a:objectDefaults>"#;

struct Open {
    s: Session,
    doc: String,
}

impl Open {
    fn bytes(bytes: &[u8]) -> Open {
        let s = session();
        let doc = s
            .open(Arc::from(bytes), DocKind::Pptx, "deck.pptx")
            .unwrap()
            .to_string();
        Open { s, doc }
    }

    /// The deck with the look `card`.
    fn new() -> Open {
        let open = Open::bytes(DECK);
        open.look("card", CARD);
        open
    }

    #[track_caller]
    fn call(&self, tool: &str, mut arguments: Value) -> Value {
        arguments["doc"] = json!(self.doc);
        let reply = call(&self.s, tool, arguments);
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
            ("box", json!({"x": 40, "y": 300, "w": 300, "h": 60})),
        ] {
            if item.get(key).is_none() {
                item[key] = value;
            }
        }
        let reply = self.call("ppt_add_shape", json!({"slide": slide, "items": [item]}));
        reply["created"][0].as_str().unwrap().to_owned()
    }

    fn saved(&self) -> Vec<u8> {
        self.s.save(&DocId::parse(&self.doc).unwrap()).unwrap()
    }

    /// The shape `address` of the first slide as saved, and its record.
    fn shape(&self, address: &str) -> (String, Option<Worn>) {
        let package = Package::open(Arc::from(self.saved()), &Limits::default()).unwrap();
        let tree = package.tree(SLIDE).unwrap().unwrap();
        let index = ShapeIndex::of_part(tree.root());
        let found = index.find(address.split_once('.').unwrap().1).unwrap();
        let shape = shape_at(tree.root(), &found.path).unwrap();
        (String::from_utf8(shape.write()).unwrap(), Worn::of(shape))
    }

    fn xml(&self, address: &str) -> String {
        self.shape(address).0
    }
}

/// `bytes` with `change` made to the text of `part`, as another program saves it.
fn rewritten(bytes: &[u8], part: &str, change: impl FnOnce(String) -> String) -> Vec<u8> {
    let package = Package::open(Arc::from(bytes), &Limits::default()).unwrap();
    let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let after = change(text.clone());
    assert_ne!(after, text, "nothing changed in {part}");
    package.with_bytes(part, Arc::from(after.into_bytes())).save().unwrap()
}

/// The deck with the template's default of [`DEFAULT`].
fn with_default() -> Open {
    let bytes = rewritten(DECK, THEME, |mut theme| {
        let from = theme.find("<a:objectDefaults").unwrap();
        let to = theme.find("<a:extraClrSchemeLst").unwrap();
        theme.replace_range(from..to, DEFAULT);
        theme
    });
    Open::bytes(&bytes)
}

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

fn warned(reply: &Value) -> String {
    reply["warnings"].to_string()
}

fn solid(colour: &str) -> String {
    format!(r#"<a:solidFill><a:schemeClr val="{colour}"/></a:solidFill>"#)
}

#[test]
fn a_shape_follows_piece_by_piece_but_for_its_own() {
    let d = Open::new();
    let plain = d.add("s:256", json!({}));
    let stated = d.add("s:256", json!({"line": {"width": 3}}));
    let recoloured = d.add("s:256", json!({}));
    let resized = d.add("s:256", json!({}));
    let hex = d.add("s:256", json!({}));
    d.call(
        "ppt_set_shape",
        json!({"items": [{"target": recoloured, "fill": "accent3"}, {"target": hex, "fill": "#123456"},
            {"target": resized, "w": 300, "h": 120}]}),
    );
    let bare = d.add("s:256", json!({"look": "none"}));
    let untouched = d.xml(&bare);
    let other = d.add("s:257", json!({}));
    let reply = d.look("card", "fill accent2; line accent1 2; corner 12; shadow none");
    assert_eq!(
        reply["summary"],
        json!("Changed the look 'card'; 6 shapes followed on 2 slides")
    );
    assert_eq!(reply["changed"], json!(["looks", "s:256", "s:257"]));
    let kept = format!("3 shapes keep formatting of their own where the look changed: {stated}, {recoloured}, {hex}");
    assert!(warned(&reply).contains(&kept), "{reply}");
    let line = format!(r#"<a:ln w="25400">{}</a:ln>"#, solid("accent1"));
    let (xml, worn) = d.shape(&plain);
    has(&xml, &[&solid("accent2"), &line, r#"fmla="val 20000""#]);
    lacks(&xml, &["outerShdw", "DDE5DF"]);
    let worn = worn.unwrap();
    assert_eq!(worn.gave, "fill accent2; line accent1 2; corner 12; shadow none");
    assert_eq!((worn.own.as_str(), worn.corner), ("", Some(20_000)));
    has(
        &d.xml(&stated),
        &[
            &solid("accent2"),
            r#"<a:ln w="38100">"#,
            "DDE5DF",
            r#"fmla="val 20000""#,
        ],
    );
    let (xml, worn) = d.shape(&recoloured);
    has(&xml, &[&solid("accent3"), &line, r#"fmla="val 20000""#]);
    assert_eq!(worn.unwrap().own, "fill");
    has(&d.xml(&hex), &[r#"<a:srgbClr val="123456"/>"#, &line]);
    // twelve points of the height it has now
    has(&d.xml(&resized), &[&solid("accent2"), r#"fmla="val 10000""#]);
    assert_eq!(d.xml(&bare), untouched);
    // what is its own stays so, also where the look comes to say the same and goes on
    d.look("card", "fill accent3");
    let reply = d.look("card", "fill accent5");
    assert_eq!(
        reply["summary"],
        json!("Changed the look 'card'; 4 shapes followed on 2 slides")
    );
    has(&d.xml(&recoloured), &[&solid("accent3")]);
    has(&d.xml(&plain), &[&solid("accent5")]);
    // one undo step each
    for _ in 0..3 {
        d.call("undo", json!({}));
    }
    has(&d.xml(&plain), &[&solid("bg1"), "outerShdw", r#"fmla="val 10000""#]);
    assert!(d.saved().len() > other.len());
}

#[test]
fn set_back_to_what_the_look_gave_it_follows_again() {
    let d = Open::new();
    let card = d.add("s:256", json!({}));
    for fill in ["accent3", "bg1"] {
        d.call("ppt_set_shape", json!({"items": [{"target": card, "fill": fill}]}));
    }
    let reply = d.look("card", "fill accent2");
    assert!(!warned(&reply).contains("of their own"), "{reply}");
    has(&d.xml(&card), &[&solid("accent2")]);
}

#[test]
fn layouts_masters_and_groups_follow_too() {
    let d = Open::new();
    let first = d.add("s:256", json!({}));
    let second = d.add("s:256", json!({"box": {"x": 40, "y": 400, "w": 300, "h": 60}}));
    let group = d.call("ppt_arrange", json!({"action": "group", "targets": [first, second]}));
    let group = group["created"][0].as_str().unwrap().to_owned();
    // the group drawn twice as large shows its members so, and their corners
    d.call(
        "ppt_set_shape",
        json!({"items": [{"target": group, "x": 40, "y": 100, "w": 600, "h": 320}]}),
    );
    let (layout, master) = (d.add("L1", json!({})), d.add("M0", json!({})));
    assert!(layout.starts_with("L1.") && master.starts_with("M0."));
    let reply = d.look("card", "fill accent2; corner 12");
    assert_eq!(
        reply["summary"],
        json!("Changed the look 'card'; 4 shapes followed on 1 slide and 2 layouts or masters")
    );
    assert_eq!(reply["changed"], json!(["looks", "s:256", "L1", "M0"]));
    has(&d.xml(&first), &[&solid("accent2"), r#"fmla="val 10000""#]);
}

#[test]
fn text_follows_in_the_list_style_and_a_run_keeps_its_own() {
    let d = with_default();
    d.look("card", "fill bg1; text tx1 14");
    let runs = json!([{"runs": [{"text": "One"}, {"text": "two", "size": 9}]}]);
    let card = d.add("s:256", json!({"paragraphs": runs}));
    // (the default's bold is on the runs: the look says none)
    has(&d.xml(&card), &[r#"sz="1400""#, r#"b="1""#, r#"sz="900""#]);
    d.look("card", "text accent2 20 not bold");
    let xml = d.xml(&card);
    has(
        &xml,
        &[
            r#"<a:defRPr sz="2000" b="0"><a:solidFill><a:schemeClr val="accent2"/>"#,
            r#"sz="900""#,
        ],
    );
    lacks(&xml, &[r#"b="1""#, r#"sz="1400""#, r#"sz="1300""#]);
    // taken out of the look: the template's default again
    d.look("card", "text inherit");
    let (xml, worn) = d.shape(&card);
    has(&xml, &[r#"sz="1300""#, r#"b="1""#, r#"sz="900""#]);
    lacks(&xml, &["lvl1pPr", r#"val="accent2""#]);
    assert_eq!(worn.unwrap().gave, "fill bg1");
}

#[test]
fn a_texts_colour_goes_with_the_fill_behind_it() {
    let d = Open::new();
    d.look("card", "fill bg1; text tx1 14");
    let plain = d.add("s:256", json!({"text": "Word"}));
    let stated = d.add("s:256", json!({"text": "Word", "fill": "accent4"}));
    let recoloured = d.add("s:256", json!({"text": "Word"}));
    d.call(
        "ppt_set_shape",
        json!({"items": [{"target": recoloured, "fill": "#F7DC6F"}]}),
    );
    let run = |size: u32, colour: &str| format!(r#"<a:defRPr sz="{size}" b="1">{}"#, solid(colour));
    // the text's colour alone, then the fill with it
    for (look, size, colour) in [
        ("text accent5 16 bold", 1600, "accent5"),
        ("fill accent1; text bg1 20", 2000, "bg1"),
    ] {
        let reply = d.look("card", look);
        assert!(warned(&reply).contains(&format!("{stated}, {recoloured}")), "{reply}");
        assert!(
            reply["summary"].as_str().unwrap().contains("3 shapes followed"),
            "{reply}"
        );
        has(&d.xml(&plain), &[&run(size, colour)]);
        for own in [&stated, &recoloured] {
            let (xml, worn) = d.shape(own);
            has(&xml, &[&run(size, "tx1")]);
            let gave = worn.unwrap().gave;
            assert!(gave.ends_with(&format!("text tx1 {} bold", size / 100)), "{gave}");
        }
    }
    d.look("card", "text inherit");
    lacks(&d.xml(&plain), &["lvl1pPr"]);
    has(&d.xml(&recoloured), &[&format!("<a:defRPr>{}", solid("tx1"))]);
    // no fill said and none of its own: the colour follows
    d.look("note", "text tx1 14");
    let note = d.add("s:256", json!({"look": "note", "text": "Word"}));
    let reply = d.look("note", "text accent2");
    assert!(!warned(&reply).contains("of their own"), "{reply}");
    has(&d.xml(&note), &[&solid("accent2")]);
}

#[test]
fn a_new_piece_is_given_and_one_taken_out_goes_back_to_the_templates_default() {
    let d = with_default();
    d.look("card", "text 14");
    let plain = d.add("s:256", json!({"preset": "roundRect"}));
    let own = d.add("s:256", json!({}));
    d.call("ppt_set_shape", json!({"items": [{"target": own, "fill": "accent6"}]}));
    let fresh = d.xml(&plain);
    let reply = d.look("card", "fill bg1; line #112233 1; corner 6; shadow #000000 blur 4");
    assert!(warned(&reply).contains(&own), "{reply}");
    has(
        &d.xml(&plain),
        &[
            &solid("bg1"),
            r#"<a:ln w="12700"><a:solidFill><a:srgbClr val="112233"/></a:solidFill><a:prstDash val="dash"/>"#,
            "outerShdw",
            r#"fmla="val 10000""#,
        ],
    );
    has(&d.xml(&own), &[&solid("accent6"), "112233"]);
    d.look("card", "fill inherit; line inherit; corner inherit; shadow inherit");
    let back = d.xml(&plain);
    has(
        &back,
        &[
            &solid("accent4"),
            r#"<a:ln w="38100"><a:prstDash val="dash"/></a:ln>"#,
            r#"prst="roundRect""#,
        ],
    );
    lacks(&back, &["outerShdw", "112233", "val 10000"]);
    assert!(fresh.contains(r#"prst="roundRect""#));
}

#[test]
fn what_powerpoint_writes_otherwise_is_the_same_and_a_pasted_shape_follows_nothing() {
    let d = Open::new();
    let card = d.add("s:256", json!({}));
    let bytes = d.saved();
    let more = |slide: String| {
        slide
            .replace(
                r#"<a:ln w="9525">"#,
                r#"<a:ln w="9525" cap="flat" cmpd="sng" algn="ctr">"#,
            )
            .replace(
                r#"<a:srgbClr val="DDE5DF"/></a:solidFill>"#,
                r#"<a:srgbClr val="dde5df"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/>"#,
            )
    };
    let saved = Open::bytes(&rewritten(&bytes, SLIDE, more));
    let reply = saved.look("card", "fill accent2; line accent1");
    assert!(!warned(&reply).contains("of their own"), "{reply}");
    has(&saved.xml(&card), &[&solid("accent2"), &solid("accent1")]);
    // pasted with its source's formatting: its colours fixed, its style gone
    let pasted = |slide: String| {
        let slide = more(slide);
        let at = slide.find("urn:uvrt:pptx-agent:looks:v1").unwrap();
        let (before, shape) = slide.split_at(at);
        let fixed = r#"<a:sysClr val="window" lastClr="FFFFFF"/>"#;
        let shape = shape.replacen(r#"<a:schemeClr val="bg1"/>"#, fixed, 1);
        let (from, to) = (shape.find("<p:style>").unwrap(), shape.find("</p:style>").unwrap());
        format!("{before}{}{}", &shape[..from], &shape[to + "</p:style>".len()..])
    };
    let pasted = Open::bytes(&rewritten(&bytes, SLIDE, pasted));
    let before = pasted.xml(&card);
    let reply = pasted.look("card", "fill accent2; line accent1");
    assert!(warned(&reply).contains(&card), "{reply}");
    assert_eq!(pasted.xml(&card), before);
}

#[test]
fn a_text_box_given_a_fixed_colour_follows_where_its_look_has_another_theme_colour() {
    for (look, follows) in [
        ("fill bg1; text tx1 14; line #112233 1", true),
        ("fill bg1; line #112233 1", false),
    ] {
        let d = Open::new();
        d.look("card", look);
        let card = d.add("s:256", json!({"preset": "textbox", "text": "Word"}));
        d.call("ppt_set_shape", json!({"items": [{"target": card, "fill": "#123456"}]}));
        let reply = d.look("card", "fill accent2; line #445566");
        assert!(warned(&reply).contains(&card), "{reply}");
        let xml = d.xml(&card);
        has(&xml, &["123456"]);
        assert_eq!(xml.contains("445566"), follows, "{xml}");
    }
}

#[test]
fn a_record_not_read_here_leaves_its_shape_alone() {
    let d = Open::new();
    let (strange, empty) = (d.add("s:256", json!({})), d.add("s:257", json!({})));
    let later = rewritten(&d.saved(), SLIDE, |slide| {
        slide.replace("gave=\"fill bg1", "gave=\"sound loud; fill bg1")
    });
    let d = Open::bytes(&later);
    let before = d.xml(&strange);
    let reply = d.look("card", "fill accent2");
    assert!(warned(&reply).contains("1 shape left alone"), "{reply}");
    assert!(
        reply["summary"]
            .as_str()
            .unwrap()
            .contains("1 shape followed on 1 slide"),
        "{reply} {empty}"
    );
    assert_eq!(d.xml(&strange), before);
}

#[test]
fn a_look_removed_leaves_the_formatting() {
    let d = Open::new();
    let card = d.add("s:256", json!({}));
    let reply = d.look("card", "remove");
    assert_eq!(
        reply["summary"],
        json!("Removed the look 'card'; 1 shape had it and kept the formatting")
    );
    let (xml, worn) = d.shape(&card);
    assert_eq!(worn, None);
    has(&xml, &[&solid("bg1"), "DDE5DF", "outerShdw"]);
    lacks(&xml, &["urn:uvrt:pptx-agent:looks"]);
    let bytes = d.saved();
    let reply = d.look("card", "Remove");
    assert_eq!(reply["summary"], json!("No look 'card' to remove"));
    assert!(reply["changed"].as_array().is_none_or(Vec::is_empty), "{reply}");
    assert_eq!(d.saved(), bytes);
    d.call("undo", json!({}));
    assert_eq!(d.shape(&card).1.unwrap().look, "card");
}

#[test]
fn copies_and_lines_follow_and_theme_colours_stay_theme_colours() {
    let d = Open::new();
    let card = d.add("s:256", json!({}));
    let line = d.add("s:256", json!({"preset": "line"}));
    d.call("ppt_arrange", json!({"action": "duplicate", "targets": [card]}));
    d.call("ppt_manage_slides", json!({"action": "duplicate", "slide": "s:256"}));
    let before = d.xml(&card);
    d.call(
        "ppt_set_theme",
        json!({"colors": [{"slot": "accent2", "hex": "#0B5A3C"}]}),
    );
    assert_eq!(d.xml(&card), before);
    let reply = d.look("card", "fill accent2; line accent2 2; corner 3");
    assert!(
        reply["summary"]
            .as_str()
            .unwrap()
            .contains("6 shapes followed on 2 slides"),
        "{reply}"
    );
    let xml = d.xml(&line);
    has(&xml, &[&format!(r#"<a:ln w="25400">{}"#, solid("accent2"))]);
    assert_eq!(xml.matches("accent2").count(), 2, "{xml}");
}

#[test]
fn another_writers_shape_keeps_its_place_in_the_order() {
    let named = |writer: &str| CallContext {
        caller: Caller::named(writer),
        ..CallContext::default()
    };
    // a's step under b's change of the look: taken out where b's read nothing of it
    let undone = |own: bool| {
        let d = Open::new();
        let card = d.add("s:256", json!({}));
        let other = d.add("s:256", json!({"look": "none"}));
        let target = if own { card } else { other };
        let step = json!({"doc": d.doc, "items": [{"target": target, "fill": "accent3"}]});
        let reply = call_as(&d.s, "ppt_set_shape", step, &named("a"));
        assert_eq!(reply["ok"], json!(true), "{reply}");
        let looks = json!({"doc": d.doc, "looks": {"card": "fill accent2"}});
        let reply = call_as(&d.s, "ppt_set_theme", looks, &named("b"));
        assert_eq!(reply["ok"], json!(true), "{reply}");
        call_as(&d.s, "undo", json!({"doc": d.doc}), &named("a"))["ok"] == json!(true)
    };
    assert!(undone(false));
    assert!(!undone(true));
}

#[test]
fn writers_beside_a_changed_look_leave_no_shape_behind() {
    let d = Open::new();
    let card = d.add("s:256", json!({}));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for n in 0..8 {
                d.look("card", &format!("fill accent{}", n % 6 + 1));
            }
        });
        scope.spawn(|| {
            for n in 0..8 {
                d.call(
                    "ppt_set_shape",
                    json!({"items": [{"target": card, "name": format!("Card {n}")}]}),
                );
                d.add("s:256", json!({}));
            }
        });
    });
    let package = Package::open(Arc::from(d.saved()), &Limits::default()).unwrap();
    let slide = String::from_utf8(package.read(SLIDE).unwrap().unwrap().to_vec()).unwrap();
    assert_eq!(slide.matches(r#"gave="fill accent2;"#).count(), 9, "{slide}");
}
