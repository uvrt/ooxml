//! Every shape id once in a part after another editor's version came in, wherever its shape is:
//! on a slide, a layout or a master, in a group or a group's group; what referred to a shape of
//! ours by its id (a connector's glue, an animation, a comment) refers to it by the new one, and
//! an address given for it is refused for theirs, naming where ours is. And what names a slide
//! outside a deck's tool call: an undo's scope, and the slide an import copies.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{call, call_as, session, DECK};
use crate::foreign_ids::{created, named, open, opened, part, refresh, refused, renumbered, text_box, theirs, token};
use ooxml_opc::Package;
use ooxml_session::{CallContext, Caller, DocId, DocKind, Refreshed, Session};
use ooxml_session_slides::SlidesDoc;
use ooxml_slides::{Deck, PartKind};
use ooxml_tools::ToolError;
use ooxml_tools_slides::{DeckEdit, Working};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

const SLIDE: &str = "ppt/slides/slide1.xml";

#[track_caller]
fn ok(reply: &Value) {
    assert_eq!(reply["ok"], json!(true), "{reply}");
}

/// Each shape of `part` by its name: its local id and its `cNvPr@id`.
fn shapes(package: &Package, part: &str) -> BTreeMap<String, (String, String)> {
    let deck = Deck::read(package.clone()).unwrap();
    let tree = package.tree(part).unwrap().unwrap();
    let index = deck.shape_index(part).unwrap();
    let shape = |s: &ooxml_slides::ids::Indexed| {
        let element = ooxml_slides::reshape::shape_at(tree.root(), &s.path).unwrap();
        let name = ooxml_xml::view::attr(ooxml_slides::stamp::properties_of(element).unwrap(), "name").unwrap();
        (name.to_owned(), (s.local.clone(), s.cnv_id.clone().unwrap()))
    };
    index.shapes().iter().map(shape).collect()
}

/// Every shape id once in each slide, layout and master of `package`.
#[track_caller]
pub(crate) fn each_once(package: &Package) {
    let deck = Deck::read(package.clone()).unwrap();
    let slides = deck.slides().iter().map(|s| s.part.as_str());
    for part in slides
        .chain(deck.parts(PartKind::Layout))
        .chain(deck.parts(PartKind::Master))
    {
        let index = deck.shape_index(part).unwrap();
        let mut ids: Vec<&str> = index.shapes().iter().filter_map(|s| s.cnv_id.as_deref()).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count, "{part}: {:?}", index.shapes());
    }
}

/// A new box named `name` on `sheet`: its address.
fn made(s: &Session, d: &str, sheet: &str, name: &str) -> String {
    let address = created(&text_box(s, d, sheet, name));
    ok(&self::named(s, d, &address, name));
    address
}

/// `targets` grouped, the group named `name`: its address.
fn grouped(s: &Session, d: &str, targets: &[String], name: &str) -> String {
    let arguments = json!({"doc": d, "targets": targets, "action": "group"});
    let address = created(&call(s, "ppt_arrange", arguments));
    ok(&self::named(s, d, &address, name));
    address
}

/// Two boxes and a group of them, named after `who`.
fn group(s: &Session, d: &str, who: &str) -> (String, [String; 2]) {
    let members = ["a", "b"].map(|m| made(s, d, "256", &format!("{who} {m}")));
    (grouped(s, d, &members, who), members)
}

/// Both sides change the deck `bytes`: `ours` in a session, `other` in theirs, which comes in.
fn both(bytes: &[u8], ours: impl Fn(&Session, &str), other: impl Fn(&Session, &str)) -> (Session, DocId, Refreshed) {
    let s = session();
    let d = open(&s, bytes);
    let (base, bytes) = (token(&s, &d), s.save(&d).unwrap());
    ours(&s, &d.to_string());
    let done = refresh(&s, &d, (&base, &bytes), theirs(&bytes, other));
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    each_once(s.snapshot(&d).unwrap().package());
    (s, d, done)
}

/// The deck as `edit` leaves it.
fn deck_with(edit: impl Fn(&Session, &str)) -> Vec<u8> {
    theirs(DECK, edit)
}

fn of(s: &Session, d: &DocId, part: &str) -> BTreeMap<String, (String, String)> {
    shapes(s.snapshot(d).unwrap().package(), part)
}

/// A call by `ours`, the address of a shape of ours, is refused and names where it is now; that
/// one and theirs are reached each by its own.
#[track_caller]
fn told_apart(s: &Session, d: &DocId, (sheet, was): (&str, &str), names: (&str, &str)) {
    let doc = d.to_string();
    let now = of(s, d, sheet)[names.0].0.clone();
    let head = was.split_once('.').unwrap().0;
    let theirs = format!("{was}!");
    assert_eq!(
        refused(&named(s, &doc, was, "x"), was),
        [format!("{head}.{now}"), theirs.clone()]
    );
    let before = of(s, d, sheet).len();
    ok(&named(s, &doc, &theirs, "reached theirs"));
    ok(&named(s, &doc, &format!("{head}.{now}"), "reached ours"));
    let after = of(s, d, sheet);
    assert_eq!(after.len(), before);
    assert!(
        !after.contains_key(names.0) && !after.contains_key(names.1),
        "{after:?}"
    );
    assert_eq!(after["reached ours"].0, now);
}

#[test]
fn shapes_both_added_to_a_layout_or_a_master_hold_an_id_each() {
    for (sheet, part) in [
        ("L1", "ppt/slideLayouts/slideLayout1.xml"),
        ("M0", "ppt/slideMasters/slideMaster1.xml"),
    ] {
        let add = |name: &'static str| move |s: &Session, d: &str| drop(made(s, d, sheet, name));
        let (s, d, done) = both(DECK, add("ours"), add("theirs"));
        let now = of(&s, &d, part);
        let was = format!("{sheet}.{}", now["theirs"].0);
        assert_eq!(
            renumbered(&done),
            [(was.as_str(), Some(format!("{sheet}.{}", now["ours"].0).as_str()))]
        );
        told_apart(&s, &d, (part, &was), ("ours", "theirs"));
    }
}

#[test]
fn groups_both_made_hold_an_id_each_with_their_members() {
    let (s, d, done) = both(
        DECK,
        |s, d| drop(group(s, d, "ours")),
        |s, d| drop(group(s, d, "theirs")),
    );
    let now = of(&s, &d, SLIDE);
    let id = |name: &str| now[name].1.as_str();
    assert_eq!([id("theirs a"), id("theirs b"), id("theirs")], ["7", "8", "9"]);
    assert_eq!([id("ours"), id("ours a"), id("ours b")], ["10", "11", "12"]);
    assert!(now.values().all(|(local, _)| !local.contains('#')), "{now:?}");
    let expected = [
        ("256.7", Some("256.11")),
        ("256.8", Some("256.12")),
        ("256.9", Some("256.10")),
    ];
    assert_eq!(renumbered(&done), expected);
    told_apart(&s, &d, (SLIDE, "256.8"), ("ours b", "theirs b"));
}

#[test]
fn a_group_in_a_group_meets_a_shape_of_theirs() {
    let ours = |s: &Session, d: &str| {
        let (inner, _) = group(s, d, "inner");
        let other = made(s, d, "256", "beside");
        grouped(s, d, &[inner, other], "outer");
    };
    let plain = |s: &Session, d: &str| {
        for name in ["one", "two", "three", "four"] {
            made(s, d, "256", name);
        }
    };
    // ours nested, and theirs nested
    let (s, d, done) = both(DECK, ours, plain);
    let now = of(&s, &d, SLIDE);
    assert_eq!(done.renumbered.len(), 4, "{:?}", done.renumbered);
    assert_eq!(now["outer"].1, "11", "met none: {now:?}");
    told_apart(&s, &d, (SLIDE, "256.7"), ("inner a", "one"));
    let (s, d, done) = both(DECK, plain, ours);
    assert_eq!(done.renumbered.len(), 4, "{:?}", done.renumbered);
    told_apart(&s, &d, (SLIDE, "256.9"), ("three", "inner"));
}

/// A member either side adds to a group both have, and a
/// new shape of the other's beside it.
#[test]
fn a_member_added_to_a_group_both_have_meets_a_shape_beside_it() {
    let bytes = deck_with(|s, d| drop(group(s, d, "had")));
    let member = |s: &Session, d: &str| {
        let member =
            r#"<p:sp><p:nvSpPr><p:cNvPr id="10" name="member"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#;
        write(s, d, "</p:grpSp>", member.to_owned());
    };
    let beside = |s: &Session, d: &str| drop(made(s, d, "256", "beside"));
    let (s, d, _) = both(&bytes, member, beside);
    let inside = |s: &Session, d: &DocId| {
        let package = s.snapshot(d).unwrap().package().clone();
        let index = Deck::read(package).unwrap().shape_index(SLIDE).unwrap();
        let local = of(s, d, SLIDE)["member"].0.clone();
        index.find(&local).unwrap().path.len()
    };
    assert_eq!(inside(&s, &d), 2);
    told_apart(&s, &d, (SLIDE, "256.10"), ("member", "beside"));
    let (s, d, _) = both(&bytes, beside, member);
    assert_eq!(inside(&s, &d), 2);
    told_apart(&s, &d, (SLIDE, "256.10"), ("beside", "member"));
}

/// Where each end of the connector `name` of `part` is glued.
fn glue(s: &Session, d: &DocId, name: &str) -> [String; 2] {
    let xml = part(s, d, SLIDE);
    let at = xml.find(&format!("name=\"{name}\"")).unwrap();
    ["stCxn", "endCxn"].map(|end| {
        let from = at + xml[at..].find(&format!("<a:{end} ")).unwrap();
        let id = from + xml[from..].find("id=\"").unwrap() + 4;
        xml[id..].split('"').next().unwrap().to_owned()
    })
}

/// Connectors glued across levels: one beside the group to a member, one in the group to a
/// shape beside it.
#[test]
fn a_connector_follows_a_shape_of_ours_at_any_level() {
    let connected = |who: &'static str| {
        move |s: &Session, d: &str| {
            let members = ["a", "b"].map(|m| made(s, d, "256", &format!("{who} {m}")));
            made(s, d, "256", &format!("{who} c"));
            grouped(s, d, &members, who);
            let connector = |id: u32, from: u32, to: u32, name: &str| {
                format!(
                    r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="{id}" name="{who} {name}"/><p:cNvCxnSpPr><a:stCxn id="{from}" idx="0"/><a:endCxn id="{to}" idx="1"/></p:cNvCxnSpPr><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm><a:off x="600000" y="600000"/><a:ext cx="900000" cy="900000"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom></p:spPr></p:cxnSp>"#
                )
            };
            write(s, d, "</p:grpSp>", connector(11, 7, 9, "within"));
            write(s, d, "</p:spTree>", connector(12, 9, 8, "beside"));
        }
    };
    let (s, d, _) = both(DECK, connected("ours"), connected("theirs"));
    let now = of(&s, &d, SLIDE);
    for who in ["ours", "theirs"] {
        let id = |m: &str| now[&format!("{who} {m}")].1.clone();
        assert_eq!(glue(&s, &d, &format!("{who} within")), [id("a"), id("c")], "{who}");
        assert_eq!(glue(&s, &d, &format!("{who} beside")), [id("c"), id("b")], "{who}");
    }
    assert_ne!(now["ours a"].1, now["theirs a"].1);
}

/// The application's own edit of the first slide's XML, which reads it by shape: `with` before
/// the last `at`.
struct Written {
    at: &'static str,
    with: String,
}

impl DeckEdit for Written {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let tree = working.tree(SLIDE)?;
        let mut xml = String::from_utf8(tree.write()).unwrap();
        xml.insert_str(xml.rfind(self.at).unwrap(), &self.with);
        working.put(
            SLIDE,
            ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap(),
        );
        Ok(Value::Null)
    }
    fn reads_shapes_only(&self) -> bool {
        true
    }
}

fn write(s: &Session, d: &str, at: &'static str, with: String) {
    let format = s.format_doc(&DocId::parse(d).unwrap()).unwrap();
    let slides = format.as_any().downcast_ref::<SlidesDoc>().unwrap();
    slides.edit(&Caller::anonymous(), &Written { at, with }).unwrap();
}

/// A slide's timing as PowerPoint writes one that shows the shape `id`.
fn timing(id: &str) -> String {
    format!(
        r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:set><p:cBhvr><p:cTn id="7" dur="1" fill="hold"/><p:tgtEl><p:spTgt spid="{id}"/></p:tgtEl></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set></p:childTnLst></p:cTn></p:par></p:tnLst><p:bldLst><p:bldP spid="{id}" grpId="0" animBg="1"/></p:bldLst></p:timing>"#
    )
}

#[test]
fn an_animation_of_ours_follows_its_shape() {
    let animated = |s: &Session, d: &str| {
        made(s, d, "256", "ours");
        write(s, d, "</p:sld>", timing("7"));
    };
    let (s, d, _) = both(DECK, animated, |s, d| drop(made(s, d, "256", "theirs")));
    let xml = part(&s, &d, SLIDE);
    assert_eq!(of(&s, &d, SLIDE)["ours"].1, "8");
    // (a time node's own id is no shape's)
    assert!(
        xml.contains(r#"<p:spTgt spid="8"/>"#)
            && xml.contains(r#"<p:bldP spid="8""#)
            && xml.contains(r#"<p:cTn id="7""#),
        "{xml}"
    );
}

#[test]
fn a_comment_of_ours_stays_on_our_shape() {
    let commented = |who: &'static str| {
        move |s: &Session, d: &str| {
            let on = made(s, d, "256", who);
            let items = json!([{"target": on, "text": who}]);
            let arguments = json!({"doc": d, "action": "add", "author": who, "items": items});
            ok(&call(s, "ppt_comments", arguments));
        }
    };
    let quiet = |s: &Session, d: &str| drop(made(s, d, "256", "theirs"));
    let threads = |s: &Session, d: &DocId| -> BTreeMap<String, Option<String>> {
        let deck = Deck::read(s.snapshot(d).unwrap().package().clone()).unwrap();
        let threads = ooxml_slides::comments::threads(deck.package(), deck.presentation(), deck.slides()).unwrap();
        threads.into_iter().map(|t| (t.text, t.shape)).collect()
    };
    let (s, d, _) = both(DECK, commented("ours"), commented("theirs"));
    let at = |name: &str| Some(name.to_owned());
    assert_eq!(
        threads(&s, &d),
        BTreeMap::from([("ours".to_owned(), at("256.8")), ("theirs".to_owned(), at("256.7"))])
    );
    let (s, d, _) = both(DECK, commented("ours"), quiet);
    assert_eq!(threads(&s, &d), BTreeMap::from([("ours".to_owned(), at("256.8"))]));
}

/// Undo and redo of ours after the refresh, and what was undone before it: no id twice, theirs
/// there, and the refusal kept; and after a save with the state and a reopen.
#[test]
fn each_id_stays_once_over_undo_redo_and_a_reopen() {
    let s = session();
    let (d, base, bytes) = opened(&s);
    let doc = d.to_string();
    let me = CallContext {
        caller: Caller::named("me"),
        ..CallContext::default()
    };
    let mine = |name: &str, arguments: Value| call_as(&s, name, arguments, &me);
    group(&s, &doc, "ours");
    let box_ =
        json!({"doc": doc, "slide": "256", "items": [{"preset": "rect", "box": {"x": 1, "y": 1, "w": 9, "h": 9}}]});
    ok(&mine("ppt_add_shape", box_));
    ok(&mine("undo", json!({"doc": doc})));
    let file = theirs(&bytes, |s, d| {
        group(s, d, "theirs");
        made(s, d, "256", "theirs c");
    });
    refresh(&s, &d, (&base, &bytes), file);
    let whole = |s: &Session, d: &DocId| {
        each_once(s.snapshot(d).unwrap().package());
        let now = of(s, d, SLIDE);
        assert!(
            ["theirs", "theirs a", "theirs b", "theirs c"]
                .iter()
                .all(|n| now.contains_key(*n)),
            "{now:?}"
        );
    };
    whole(&s, &d);
    mine("undo", json!({"doc": doc, "redo": true}));
    whole(&s, &d);
    for redo in [false, false, false, true, true, true] {
        call(&s, "undo", json!({"doc": doc, "redo": redo}));
        whole(&s, &d);
    }
    let state = s.format_doc(&d).unwrap().state(s.snapshot(&d).unwrap().any()).unwrap();
    let saved: Arc<[u8]> = s.save(&d).unwrap().into();
    let again = session();
    let d = again
        .open_as(saved, DocKind::Pptx, "deck.pptx", None, Some(&state), None)
        .unwrap();
    whole(&again, &d);
    told_apart(&again, &d, (SLIDE, "256.8"), ("ours b", "theirs b"));
}

/// Ours before theirs in the slide, and after it.
#[test]
fn theirs_is_reached_wherever_ours_stands() {
    let (s, d, _) = both(
        DECK,
        |s, d| drop(made(s, d, "256", "ours")),
        |s, d| drop(made(s, d, "256", "theirs")),
    );
    let place = |name: &str| part(&s, &d, SLIDE).find(&format!("name=\"{name}\"")).unwrap();
    assert!(place("ours") < place("theirs"));
    told_apart(&s, &d, (SLIDE, "256.7"), ("ours", "theirs"));
    let front = |s: &Session, d: &str| {
        let address = made(s, d, "256", "theirs");
        ok(&call(
            s,
            "ppt_arrange",
            json!({"doc": d, "targets": [address], "action": "back"}),
        ));
    };
    let (s, d, _) = both(DECK, |s, d| drop(made(s, d, "256", "ours")), front);
    let place = |name: &str| part(&s, &d, SLIDE).find(&format!("name=\"{name}\"")).unwrap();
    assert!(place("theirs") < place("ours"));
    told_apart(&s, &d, (SLIDE, "256.7"), ("ours", "theirs"));
}

fn slide_with(s: &Session, d: &str, words: &str) {
    let layout = json!({"doc": d, "layout": "Authoring Contract Layout"});
    let slide = created(&call(s, "ppt_add_slide", layout));
    ok(&text_box(s, d, &slide, words));
}

#[test]
fn an_undo_by_the_scope_of_a_slide_renumbered_leaves_theirs() {
    let (s, d, _) = both(
        DECK,
        |s, d| slide_with(s, d, "our words"),
        |s, d| slide_with(s, d, "their words"),
    );
    let doc = d.to_string();
    let undo = |scope: &str, redo: bool| call(&s, "undo", json!({"doc": doc, "scope": scope, "redo": redo}));
    let words = |file: &str| {
        s.snapshot(&d)
            .unwrap()
            .package()
            .has_part(file)
            .then(|| part(&s, &d, file))
    };
    for scope in ["257", "s:257"] {
        for redo in [false, true] {
            let reply = undo(scope, redo);
            assert_eq!(refused(&reply, scope).len(), 2, "{reply}");
        }
    }
    // theirs is there after one by its own address, or ours by its own
    for scope in ["257!", "s:257!", "258"] {
        let reply = undo(scope, false);
        let theirs = words("ppt/slides/slide2.xml").unwrap();
        assert!(theirs.contains("their words"), "{scope}: {reply}");
    }
    assert!(words("ppt/slides/slide3.xml").is_some_and(|x| x.contains("our words")));
}

#[test]
fn an_import_of_a_slide_renumbered_in_its_deck_is_refused_with_both_named() {
    let (s, d, _) = both(
        DECK,
        |s, d| slide_with(s, d, "our words"),
        |s, d| slide_with(s, d, "their words"),
    );
    let to = open(&s, DECK);
    let import = |slide: &str| {
        let arguments = json!({"doc": to.to_string(), "action": "import", "source_doc": d.to_string(), "slide": slide});
        call(&s, "ppt_manage_slides", arguments)
    };
    let [own, their] = refused(&import("s:257"), "s:257").try_into().unwrap();
    for (slide, words) in [(own, "our words"), (their, "their words")] {
        let reply = import(&slide);
        ok(&reply);
        let id = reply["created"][0]
            .as_str()
            .unwrap()
            .strip_prefix("s:")
            .unwrap()
            .parse()
            .unwrap();
        let deck = Deck::read(s.snapshot(&to).unwrap().package().clone()).unwrap();
        let file = deck.slide(id).unwrap().part.clone();
        assert!(part(&s, &to, &file).contains(words), "{slide}: {reply}");
    }
}
