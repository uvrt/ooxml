//! `ppt_tiles` filling shapes a deck has (`targets`), through a host (made-up data): what each
//! shape keeps and what goes, the records of its values, its refusals and their ways out, its
//! fit and autofit; the shapes `like` copies (a text box, a picture fill and bullet carried to
//! another slide) and does not; both forms inside a batch.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_host::{call, session_with};
use crate::slides_tiles::{host, ok, part, said, scale, tiles, DECK, TWO_MASTERS};
use ooxml_host::{CallAs, HostSession};
use ooxml_opc::{Limits, Package};
use serde_json::{json, Value};
use std::sync::Arc;

const SLIDE: &str = "ppt/slides/slide1.xml";
const PNG: &[u8] = include_bytes!("../../../ooxml-session-slides/tests/integration/fallback-given-0.1.png");

/// [`TWO_MASTERS`] with `shapes` last on its slide 256 and `after` behind the slide's content,
/// and a picture, `rIdPic`.
fn deck(shapes: &str, after: &str) -> Vec<u8> {
    deck_on(TWO_MASTERS, shapes, after)
}

/// [`deck`] made of `base`.
fn deck_on(base: &[u8], shapes: &str, after: &str) -> Vec<u8> {
    let package = Package::open(Arc::from(base), &Limits::default()).unwrap();
    let edit = |package: &Package, part: &str, from: &str, to: &str| {
        let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
        let at = text.rfind(from).unwrap();
        let text = format!("{}{to}{}", &text[..at], &text[at + from.len()..]);
        package.with_bytes(part, Arc::from(text.into_bytes()))
    };
    let package = package.with_bytes("ppt/media/made-up.png", Arc::from(PNG));
    let package = edit(&package, SLIDE, "</p:spTree>", &format!("{shapes}</p:spTree>"));
    let package = edit(&package, SLIDE, "</p:sld>", &format!("{after}</p:sld>"));
    let rel = r#"<Relationship Id="rIdPic" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/made-up.png"/></Relationships>"#;
    let package = edit(&package, "ppt/slides/_rels/slide1.xml.rels", "</Relationships>", rel);
    let png = r#"<Override PartName="/ppt/media/made-up.png" ContentType="image/png"/></Types>"#;
    let package = edit(&package, "[Content_Types].xml", "</Types>", png);
    package.save().unwrap()
}

/// A shape `id` 100 x `h` pt, its properties' `fill`, its frame's `fit` and its `paragraphs`.
fn sp(id: u32, h: i64, fill: &str, fit: &str, paragraphs: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Made {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{fill}</p:spPr><p:txBody><a:bodyPr>{fit}</a:bodyPr><a:lstStyle/>{paragraphs}</p:txBody></p:sp>"#,
        h * 12_700
    )
}

fn line(text: &str, size: i64) -> String {
    format!(r#"<a:p><a:r><a:rPr lang="en-US" sz="{size}"/><a:t>{text}</a:t></a:r></a:p>"#)
}

fn fill(s: &HostSession, targets: Value, text: &str, from: &str) -> Value {
    let arguments = json!({"doc": "d1", "targets": targets, "text": text, "from": from});
    call(s, "ppt_tiles", arguments)
}

/// The shape of slide 256 whose `p:cNvPr` id is `id`, as XML.
fn shape(s: &HostSession, id: u32) -> String {
    let xml = part(s, "slides/slide1.xml");
    let id = format!("<p:cNvPr id=\"{id}\"");
    let found = xml.split("<p:sp>").find(|x| x.contains(&id)).unwrap();
    found.split("</p:sp>").next().unwrap().to_owned()
}

fn sizes(xml: &str) -> Vec<&str> {
    let sizes = xml.split(" sz=\"").skip(1);
    sizes.filter_map(|r| r.split('"').next()).collect()
}

fn records(s: &HostSession) -> String {
    part(s, "tags/").replace("&quot;", "\"")
}

fn message(reply: &Value) -> &str {
    assert_eq!(reply["ok"], json!(false), "{reply:#}");
    reply["error"]["message"].as_str().unwrap()
}

/// Shapes 100 and 101 of three lines, 100 turned, named, linked, described and animated by
/// paragraph, a link on its first line.
fn animated() -> Vec<u8> {
    let linked = r#"<a:p><a:pPr algn="r"/><a:r><a:rPr lang="en-US" sz="1100" b="1"><a:hlinkClick r:id="" action="ppaction://hlinkshowjump?jump=nextslide"/></a:rPr><a:t>Old name</a:t></a:r><a:r><a:rPr lang="en-US" sz="3000"/><a:t> more</a:t></a:r></a:p>"#;
    let lines = format!("{linked}{}{}", line("9", 2000), line("third", 900));
    let first = sp(100, 200, "", "", &lines)
        .replace("<a:xfrm>", "<a:xfrm rot=\"600000\">")
        .replace(
            "name=\"Made 100\"/>",
            "name=\"Card\" descr=\"A card\"><a:hlinkClick r:id=\"\" action=\"ppaction://hlinkshowjump?jump=firstslide\"/></p:cNvPr>",
        );
    let effect = |n: u32, at: u32| {
        format!(
            r#"<p:par><p:cTn id="{}" fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="{}" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="{}" presetID="1" presetClass="entr" presetSubtype="0" fill="hold" grpId="0" nodeType="clickEffect"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:set><p:cBhvr><p:cTn id="{}" dur="1" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn><p:tgtEl><p:spTgt spid="100"><p:txEl><p:pRg st="{at}" end="{at}"/></p:txEl></p:spTgt></p:tgtEl><p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"#,
            n,
            n + 1,
            n + 2,
            n + 3
        )
    };
    let timing = format!(
        r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{}{}{}</p:childTnLst></p:cTn><p:prevCondLst><p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst><p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst><p:bldLst><p:bldP spid="100" grpId="0" build="p"/></p:bldLst></p:timing>"#,
        effect(3, 0),
        effect(7, 1),
        effect(11, 2)
    );
    // (PowerPoint does not open the other sample)
    deck_on(DECK, &format!("{first}{}", sp(101, 200, "", "", &lines)), &timing)
}

#[test]
fn a_filled_shape_keeps_all_but_its_text() {
    let s = host(&animated(), 3);
    let before = (shape(&s, 100), part(&s, "slides/slide1.xml"), part(&s, ""));
    let reply = fill(&s, json!(["256.100", "256.101"]), "{name}\n{score}", "d:areas/#1:#2");
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert_eq!(
        (&reply["summary"], &reply["changed"], &reply["created"]),
        (
            &json!("Filled 2 shape(s) with 2 row(s)"),
            &json!(["256.100", "256.101"]),
            &json!([])
        ),
        "{reply:#}"
    );
    let after = shape(&s, 100);
    assert_eq!(said(&after), ["Area 1", "1"]);
    assert_eq!(said(&shape(&s, 101)), ["Area 2", "2"]);
    // each line in its paragraph's format, its first run's; no link left on the text
    assert_eq!(sizes(&after), ["1100", "2000"], "{after}");
    assert!(after.contains("algn=\"r\"") && !after.contains("nextslide"), "{after}");
    // the shape itself: its name, alt text, link, turn and place
    let own = |xml: &str| {
        let looks = xml
            .split("<p:spPr>")
            .nth(1)
            .unwrap()
            .split("<p:txBody>")
            .next()
            .unwrap()
            .to_owned();
        let named = xml
            .split("name=")
            .nth(1)
            .unwrap()
            .split("<a:extLst>")
            .next()
            .unwrap()
            .to_owned();
        (looks, named.split("</p:cNvPr>").next().unwrap().to_owned())
    };
    assert_eq!(own(&after), own(&before.0));
    // its animation, by paragraph too
    let timing = |xml: &str| xml.split("<p:timing>").nth(1).map(str::to_owned);
    assert_eq!(timing(&part(&s, "slides/slide1.xml")), timing(&before.1));
    ok(&s, "undo", json!({"doc": "d1"}));
    assert_eq!(part(&s, ""), before.2);
}

#[test]
fn a_shape_filled_again_keeps_only_the_new_rows_values() {
    let shapes = format!(
        "{}{}",
        sp(100, 90, "", "", &line("x", 1200)),
        sp(101, 90, "", "", &line("y", 1200))
    );
    let s = host(&deck(&shapes, ""), 12);
    let targets = || json!(["256.100", "256.101"]);
    ok(
        &s,
        "ppt_set_text",
        json!({"doc": "d1", "items": [{"target": "256.100", "text": "1 {{d:areas/#3/name}}"}]}),
    );
    let first = fill(&s, targets(), "{score}", "d:areas/#1:#2");
    assert_eq!(first["changed"], targets(), "{first:#}");
    assert_eq!(first["summary"], json!("Filled 2 shape(s) with 2 row(s)"));
    let kept = records(&s);
    assert!(kept.contains("d:areas/#1/score") && !kept.contains("#3/name"), "{kept}");
    // the same rows again: nothing written, no step
    let now = part(&s, "");
    let same = fill(&s, targets(), "{score}", "d:areas/#1:#2");
    assert_eq!((&same["ok"], part(&s, "")), (&json!(true), now), "{same:#}");
    assert_eq!(same["changed"], json!([]), "{same:#}");
    assert_eq!(same["version"], first["version"], "{same:#}");
    let nothing = "Nothing changed: 2 shape(s) already have what was given; no undo step was made";
    assert_eq!(same["summary"], json!(nothing));
    let preview = |from: &str| {
        let arguments = json!({"doc": "d1", "targets": targets(), "text": "{score}", "from": from, "preview": true});
        ok(&s, "ppt_tiles", arguments)["summary"].clone()
    };
    let would = "Nothing would change: 2 shape(s) already have what was given";
    assert_eq!(preview("d:areas/#1:#2"), json!(would));
    // in a batch, whose reply speaks of the step
    let op = json!({"tool": "ppt_tiles", "arguments": {"doc": "d1", "targets": targets(), "text": "{score}", "from": "d:areas/#1:#2"}});
    let batched = ok(&s, "batch", json!({"ops": [op]})).to_string();
    assert!(batched.contains("already have what was given\""), "{batched}");
    // rows 6 and 7 read the same (1 and 2) and are other values: the records change
    let step = scale(json!(["{{d:areas/*/score}}"]));
    ok(&s, "style_by_value", json!({"doc": "d1", "scale": step}));
    assert_eq!(preview("d:areas/#6:#7"), json!("Would fill 2 shape(s) with 2 row(s)"));
    let other = fill(&s, targets(), "{score}", "d:areas/#6:#7");
    assert_eq!(other["changed"], targets(), "{other:#}");
    let kept = records(&s);
    assert!(kept.contains("#6/score") && kept.contains("#7/score"), "{kept}");
    assert!(!kept.contains("#1/score") && !kept.contains("#2/score"), "{kept}");
    let checked = ok(
        &s,
        "check",
        json!({"doc": "d1", "scale": scale(json!(["{{d:areas/*/score}}"]))}),
    );
    assert_eq!(checked["data"]["scale"]["checked"], json!(2), "{checked:#}");
    // one step each: the last fill, the colours, the first fill
    let undo = || ok(&s, "undo", json!({"doc": "d1"}));
    undo();
    assert!(records(&s).contains("#1/score"));
    undo();
    undo();
    assert!(records(&s).contains("#3/name"));
    // a value written as its step's label keeps no label once the shape is filled again
    fill(&s, targets(), "{score}", "d:areas/#1:#2");
    let mut labels = scale(json!(["{{d:areas/*/score}}"]));
    labels["show"] = json!("label");
    ok(&s, "style_by_value", json!({"doc": "d1", "scale": labels}));
    assert!(records(&s).contains("\"labels\""), "{}", records(&s));
    assert_eq!(fill(&s, targets(), "{name}", "d:areas/#1:#2")["ok"], json!(true));
    let kept = records(&s);
    assert!(!kept.contains("\"labels\"") && kept.contains("#1/name"), "{kept}");
    // one as it is, one other text
    ok(
        &s,
        "ppt_set_text",
        json!({"doc": "d1", "items": [{"target": "256.101", "text": "other"}]}),
    );
    let mixed = fill(&s, targets(), "{name}", "d:areas/#1:#2");
    assert_eq!(mixed["changed"], json!(["256.101"]), "{mixed:#}");
    let one = "Filled 1 shape(s) with 1 row(s); 1 already had what was given";
    assert_eq!(mixed["summary"], json!(one));
    // a row with no value leaves no record
    assert_eq!(
        fill(&s, json!(["256.100"]), "{score}", "d:areas/#5")["data"]["blank"][0]["row"],
        json!(5)
    );
    assert!(!records(&s).contains("#1/name"), "{}", records(&s));
}

#[test]
fn targets_that_no_row_goes_into_are_refused_with_what_would() {
    let picture = r#"<p:pic><p:nvPicPr><p:cNvPr id="103" name="Picture"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rIdPic"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="9000" cy="9000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#;
    let holder = |id: u32, kind: &str| {
        sp(id, 40, "", "", &line("x", 1200)).replace(
            "<p:nvPr/>",
            &format!("<p:nvPr><p:ph type=\"{kind}\" idx=\"{id}\"/></p:nvPr>"),
        )
    };
    let holders = ["pic", "dt", "ftr", "sldNum"];
    let shapes: String = (110..).zip(holders).map(|(id, kind)| holder(id, kind)).collect();
    let s = host(&deck(&format!("{picture}{shapes}"), ""), 3);
    let before = part(&s, "");
    for (target, what) in [
        ("256.22", "a table"),
        ("256.15", "a group"),
        ("256.16", "a connector"),
        ("256.103", "a picture"),
        ("256.110", "a pic placeholder"),
        ("256.111", "a dt placeholder, whose text PowerPoint writes"),
        ("256.112", "a ftr placeholder"),
        ("256.113", "a sldNum placeholder"),
        ("256.3", "is named twice (targets[0] too)"),
        ("L2.2", "not a slide"),
        ("256.99", "no shape 256.99"),
    ] {
        let refused = fill(&s, json!(["256.3", target, "256.4"]), "{name}", "d:areas");
        assert!(message(&refused).contains(what), "{target}: {refused:#}");
        assert_eq!(refused["error"]["field"], json!("targets[1]"), "{refused:#}");
        // each shape offered takes a row
        let offered = refused["error"]["valid_options"].as_array().unwrap();
        if target != "L2.2" && target != "256.99" {
            assert!(!offered.is_empty());
            for option in offered {
                let address = option.as_str().unwrap().split(' ').next().unwrap();
                let filled = json!({"doc": "d1", "targets": [address], "text": "{score}", "from": "d:areas/#1", "preview": true});
                let reply = call(&s, "ppt_tiles", filled);
                // (a line drawn as a shape takes it too, and has no room for it)
                assert!(
                    reply["ok"] == json!(true) || reply["error"]["code"] == json!("refused"),
                    "{reply:#}"
                );
            }
        }
    }
    // another number of rows than targets: both, and what would do
    let more = fill(&s, json!(["256.3", "256.4"]), "{name}", "d:areas");
    assert!(
        message(&more).contains("gives 3 row(s) and targets 2 shape(s)"),
        "{more:#}"
    );
    let from = more["error"]["valid_options"][0]["from"].as_str().unwrap();
    assert_eq!(from, "d:areas/#1:#2");
    let fewer = fill(&s, json!(["256.3", "256.4", "256.5", "256.6"]), "{name}", "d:areas");
    let first = fewer["error"]["valid_options"][0]["targets"].clone();
    assert_eq!(first, json!(["256.3", "256.4", "256.5"]), "{fewer:#}");
    // one form or the other
    let both = tiles(&s, "{name}", json!({"targets": first, "group_by": "region"}));
    assert!(message(&both).contains("leave out slide, grid, group_by"), "{both:#}");
    let offered = both["error"]["try_call"].clone();
    assert_eq!(offered["arguments"].get("grid"), None, "{both:#}");
    let neither = call(
        &s,
        "ppt_tiles",
        json!({"doc": "d1", "text": "{name}", "from": "d:areas"}),
    );
    assert!(
        message(&neither).contains("give targets (shapes to fill), or slide and grid"),
        "{neither:#}"
    );
    let half = json!({"doc": "d1", "slide": "s:256", "text": "{name}", "from": "d:areas"});
    assert_eq!(call(&s, "ppt_tiles", half)["error"]["field"], json!("grid"));
    assert_eq!(part(&s, ""), before);
    // what each offers works
    assert_eq!(fill(&s, json!(["256.3", "256.4"]), "{name}", from)["ok"], json!(true));
    assert_eq!(call(&s, "ppt_tiles", offered["arguments"].clone())["ok"], json!(true));
}

#[test]
fn shapes_in_a_group_and_on_several_slides_are_filled_in_one_step() {
    let s = host(TWO_MASTERS, 3);
    let before = part(&s, "");
    // (a group's member; two slides' text placeholders)
    let reply = fill(&s, json!(["256.11", "257.3", "258.2"]), "{name}", "d:areas");
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let xml = part(&s, "slides/slide");
    for name in ["Area 1", "Area 2", "Area 3"] {
        assert!(xml.contains(&format!("<a:t>{name}</a:t>")), "{name}");
    }
    assert!(xml.contains("<p:grpSp>"));
    let long = "{name} {name} {name} {name} {name} {name} {name} {name} {name} {name} {name}";
    let fits = fill(
        &s,
        json!(["256.11", "257.3", "258.2"]),
        &format!("{long}\n{long}\n{long}"),
        "d:areas",
    );
    let unfit = fits["data"]["not_fitting"].as_array().unwrap();
    assert_eq!(
        (&unfit[0]["row"], &unfit[0]["shape"]),
        (&json!(1), &json!("256.11")),
        "{fits:#}"
    );
    ok(&s, "undo", json!({"doc": "d1"}));
    ok(&s, "undo", json!({"doc": "d1"}));
    assert_eq!(part(&s, ""), before);
}

#[test]
fn text_no_target_fits_is_refused_with_the_height_that_would() {
    let shapes = [(100, 14), (101, 14), (102, 60)].map(|(id, h)| sp(id, h, "", "", &line("x", 1800)));
    let s = host(&deck(&shapes.concat(), ""), 3);
    let before = part(&s, "");
    let refused = fill(&s, json!(["256.100", "256.101"]), "{name}\n{score}", "d:areas/#1:#2");
    assert!(
        message(&refused).contains("no target's text fits: row 1's needs 256.100 to be"),
        "{refused:#}"
    );
    assert_eq!(part(&s, ""), before);
    let taller = &refused["error"]["try_call"];
    ok(&s, taller["tool"].as_str().unwrap(), taller["arguments"].clone());
    let some = fill(&s, json!(["256.100", "256.101"]), "{name}\n{score}", "d:areas/#1:#2");
    assert_eq!(some["ok"], json!(true), "{some:#}");
    let unfit = some["data"]["not_fitting"].as_array().unwrap();
    assert_eq!(unfit.len(), 1, "{some:#}");
    assert_eq!((&unfit[0]["row"], &unfit[0]["shape"]), (&json!(2), &json!("256.101")));
}

#[test]
fn a_shape_powerpoint_fits_itself_is_said_apart_as_set_text_measures_it() {
    let shrinks = sp(
        100,
        30,
        "",
        "<a:normAutofit fontScale=\"50000\" lnSpcReduction=\"10000\"/>",
        &line("x", 1800),
    );
    let grows = sp(101, 30, "", "<a:spAutoFit/>", &line("x", 1800));
    for (id, given, mode) in [(100, &shrinks, "normal"), (101, &grows, "shape")] {
        let s = host(&deck(given, ""), 3);
        let target = format!("256.{id}");
        let text = "{name}\n{score}\n{share}\n{region}";
        // alone, and not refused: PowerPoint fits it
        let reply = fill(&s, json!([target]), text, "d:areas/#1");
        assert_eq!(reply["ok"], json!(true), "{reply:#}");
        assert_eq!(reply["data"].get("not_fitting"), None, "{reply:#}");
        let said = &reply["data"]["autofit"][0];
        assert_eq!(
            (&said["shape"], &said["autofit"]),
            (&json!(target), &json!(mode)),
            "{reply:#}"
        );
        assert!(
            reply["warnings"].to_string().contains("when it is next edited there"),
            "{reply:#}"
        );
        // its frame and size as they were, and the facts ppt_set_text gives of the same text
        let xml = shape(&s, id);
        assert!(
            xml.contains("fontScale=\"50000\"") == (id == 100) && xml.contains("cy=\"381000\""),
            "{xml}"
        );
        let item = json!({"target": target, "text": "Area 1\n1\n50%\nNorth"});
        let set = ok(&s, "ppt_set_text", json!({"doc": "d1", "items": [item]}));
        let fit = &set["data"]["fits"][&target];
        assert_eq!(
            (&fit["needed"], &fit["available"], &fit["autofit"]),
            (&said["needs"], &said["has"], &said["autofit"]),
            "{set:#}"
        );
    }
}

#[test]
fn a_line_a_blank_value_empties_keeps_its_size() {
    let s = host(
        &deck(
            &sp(100, 90, "", "", &format!("{}{}", line("x", 1100), line("9", 2000))),
            "",
        ),
        6,
    );
    // row 5's score is blank: filled, then filled again
    assert_eq!(
        fill(&s, json!(["256.100"]), "{name}\n{score}", "d:areas/#5")["ok"],
        json!(true)
    );
    let xml = shape(&s, 100);
    assert_eq!(
        (said(&xml), sizes(&xml)),
        (vec!["Area 5".into(), String::new()], vec!["1100", "2000"]),
        "{xml}"
    );
    assert_eq!(
        fill(&s, json!(["256.100"]), "{name}\n{score}", "d:areas/#6")["ok"],
        json!(true)
    );
    let xml = shape(&s, 100);
    assert_eq!(
        (said(&xml)[1].as_str(), sizes(&xml)),
        ("1", vec!["1100", "2000", "2000"]),
        "{xml}"
    );
    // a new tile like it, too
    let made = tiles(
        &s,
        "{name}\n{score}",
        json!({"slide": "s:256", "like": "256.100", "from": "d:areas/#5"}),
    );
    let id: u32 = made["created"][0]
        .as_str()
        .unwrap()
        .split('.')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(sizes(&shape(&s, id)), ["1100", "2000"], "{made:#}");
}

#[test]
fn like_carries_a_picture_fill_and_bullet_and_leaves_what_is_the_shapes_own() {
    let picture = "<a:blipFill><a:blip r:embed=\"rIdPic\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>";
    let bullet = "<a:p><a:pPr marL=\"171450\" indent=\"-171450\"><a:buBlip><a:blip r:embed=\"rIdPic\"/></a:buBlip></a:pPr><a:r><a:rPr lang=\"en-US\" sz=\"1400\"/><a:t>x</a:t></a:r></a:p>";
    let own = sp(100, 60, picture, "", bullet).replace("<a:xfrm>", "<a:xfrm rot=\"600000\">").replace(
        "name=\"Made 100\"/>",
        "name=\"Card\" descr=\"A card\"><a:hlinkClick r:id=\"\" action=\"ppaction://hlinkshowjump?jump=firstslide\"/></p:cNvPr>",
    );
    let grouped = sp(102, 60, "<a:grpFill/>", "", &line("x", 1200));
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="101" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="762000"/><a:chOff x="0" y="0"/><a:chExt cx="1270000" cy="762000"/></a:xfrm><a:solidFill><a:srgbClr val="112233"/></a:solidFill></p:grpSpPr>{grouped}</p:grpSp>"#
    );
    let shown = r#"<p:pic><p:nvPicPr><p:cNvPr id="103" name="Picture"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rIdPic"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr/></p:pic>"#;
    let s = host(&deck(&format!("{own}{group}{shown}"), ""), 2);
    let made = tiles(
        &s,
        "{name}",
        json!({"like": "256.100", "grid": {"columns": 2, "gap": 4}}),
    );
    assert_eq!(made["ok"], json!(true), "{made:#}");
    let slide = part(&s, "slides/slide3.xml");
    let blips: Vec<&str> = slide
        .split("r:embed=\"")
        .skip(1)
        .filter_map(|b| b.split('"').next())
        .collect();
    assert_eq!(blips.len(), 4, "a fill and a bullet each: {slide}");
    let saved = s.save(&ooxml_session::DocId::parse("d1").unwrap()).unwrap();
    let package = Package::open(Arc::from(saved.data.as_slice()), &Limits::default()).unwrap();
    let related = package.relationships("ppt/slides/slide3.xml").unwrap();
    for blip in blips {
        let target = related.get(blip).unwrap().target_part.clone().unwrap();
        assert_eq!(&*package.read(&target).unwrap().unwrap(), PNG);
    }
    for gone in ["descr=", "hlinkClick", "rot=", "name=\"Card\""] {
        assert!(!slide.contains(gone), "{gone}: {slide}");
    }
    for (target, what) in [
        ("256.102", "its group's fill"),
        ("256.16", "a connector"),
        ("256.103", "a picture"),
    ] {
        let refused = tiles(&s, "{name}", json!({"like": target}));
        assert!(message(&refused).contains(what), "{refused:#}");
    }
    // a filled shape keeps the group's fill: it stays in the group
    assert_eq!(fill(&s, json!(["256.102"]), "{name}", "d:areas/#1")["ok"], json!(true));
    assert!(shape(&s, 102).contains("<a:grpFill/>"));
    // a text box
    let item = json!({"preset": "textbox", "box": {"x": 9, "y": 9, "w": 90, "h": 40}, "paragraphs": [{"runs": [{"text": "x", "size": 9}]}]});
    let added = ok(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:256", "items": [item]}),
    );
    let made = tiles(&s, "{score}", json!({"slide": "s:257", "like": added["created"][0]}));
    assert_eq!(made["ok"], json!(true), "{made:#}");
    let boxes = part(&s, "slides/slide2.xml");
    assert!(
        boxes.matches("txBox=\"1\"").count() == 2 && boxes.contains("name=\"TextBox "),
        "{boxes}"
    );
    assert!(sizes(&boxes).iter().filter(|z| **z == "900").count() >= 2, "{boxes}");
}

#[test]
fn both_forms_run_in_a_batch() {
    let s = host(DECK, 4);
    let before = part(&s, "");
    let op = |tool: &str, mut arguments: Value| {
        arguments["doc"] = json!("d1");
        json!({"tool": tool, "arguments": arguments})
    };
    let card = |name: &str, x: i64| json!({"preset": "rect", "ref": name, "box": {"x": x, "y": 60, "w": 90, "h": 60}, "text": "old"});
    let add = op(
        "ppt_add_shape",
        json!({"slide": "s:258", "items": [card("one", 10), card("two", 110)]}),
    );
    let filled = op(
        "ppt_tiles",
        json!({"targets": ["$one", "$two"], "from": "d:areas/#1:#2", "text": "{name}\n{score}"}),
    );
    let grid = json!({"columns": 2, "gap": 4, "box": {"x": 40, "y": 200, "w": 400, "h": 200}});
    let made = op(
        "ppt_tiles",
        json!({"slide": "s:258", "like": "$one", "from": "d:areas", "text": "{name}\n{score}", "grid": grid}),
    );
    let coloured = op(
        "style_by_value",
        json!({"scale": scale(json!(["{{d:areas/*/score}}"]))}),
    );
    let reply = ok(&s, "batch", json!({"ops": [add, filled, made, coloured]}));
    let xml = part(&s, "slides/slide3.xml");
    assert_eq!(xml.matches("<a:t>Area ").count(), 6, "{reply:#}");
    assert!(!xml.contains("<a:t>old</a:t>"));
    assert_eq!(
        xml.matches("val=\"F8696B\"").count(),
        2,
        "a filled and a new shape at 1: {xml}"
    );
    ok(&s, "undo", json!({"doc": "d1"}));
    assert_eq!(part(&s, ""), before);
    // one refused is said with its way out, the other done
    let into = |from: &str| {
        op(
            "ppt_tiles",
            json!({"targets": ["258.2"], "from": from, "text": "{name}"}),
        )
    };
    let reply = ok(&s, "batch", json!({"ops": [into("d:areas/#1"), into("d:areas")]}));
    assert_eq!(reply["data"]["failed"], json!([1]), "{reply:#}");
    let offered = &reply["data"]["ops"][1]["error"]["valid_options"][0]["from"];
    assert_eq!(offered, &json!("d:areas/#1"));
}

/// Whether writer a's step (`first`) is taken out from under writer b's (`second`) by a's undo.
fn undone_under(first: (&str, Value), second: (&str, Value)) -> bool {
    let shapes = [100, 101].map(|id| sp(id, 60, "", "", &line("x", 1200))).concat();
    let s = host(&deck(&shapes, ""), 4);
    let by = |writer: &str, tool: &str, arguments: Value| {
        let context = json!({"agent": writer}).as_object().cloned();
        let writer = CallAs {
            context,
            ..CallAs::default()
        };
        Value::Object(s.call(tool, arguments, &writer).unwrap().to_json())
    };
    for (writer, (tool, arguments)) in [("a", first), ("b", second)] {
        let reply = by(writer, tool, arguments);
        assert_eq!(reply["ok"], json!(true), "{reply:#}");
    }
    by("a", "undo", json!({"doc": "d1"}))["ok"] == json!(true)
}

#[test]
fn two_writers_on_one_slide_meet_only_on_the_shapes_tiles_read() {
    let text = |target: &str| {
        (
            "ppt_set_text",
            json!({"doc": "d1", "items": [{"target": target, "text": "from a"}]}),
        )
    };
    let added = json!({"preset": "rect", "box": {"x": 1, "y": 1, "w": 50, "h": 50}});
    let added = (
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:256", "items": [added]}),
    );
    let fill = |target: &str| {
        let arguments = json!({"doc": "d1", "targets": [target], "from": "d:areas/#1", "text": "{name}\n{score}"});
        ("ppt_tiles", arguments)
    };
    let new = |like: Option<&str>| {
        let grid = json!({"columns": 2, "gap": 4, "box": {"x": 40, "y": 100, "w": 400, "h": 200}});
        let arguments = json!({"doc": "d1", "slide": "s:256", "from": "d:areas", "text": "{name}\n{score}", "grid": grid, "like": like});
        ("ppt_tiles", arguments)
    };
    // another shape's text, or a new shape, beside a fill; not the shape it fills
    assert!(undone_under(text("256.100"), fill("256.101")));
    assert!(undone_under(added.clone(), fill("256.101")));
    assert!(!undone_under(text("256.101"), fill("256.101")));
    let referenced = |target: &str| {
        let item = json!({"target": target, "text": "{{d:areas/#1/name}}"});
        ("ppt_set_text", json!({"doc": "d1", "items": [item]}))
    };
    // two fills each keep a record, which the slide's relationships name, as two texts written
    // by reference do: the first is not taken out from under the second
    assert_eq!(
        undone_under(fill("256.100"), fill("256.101")),
        undone_under(referenced("256.100"), referenced("256.101"))
    );
    // new tiles read which shapes there are, and the shape they are like
    assert!(undone_under(text("256.100"), new(None)));
    assert!(undone_under(text("256.100"), new(Some("256.101"))));
    assert!(!undone_under(text("256.101"), new(Some("256.101"))));
    assert!(!undone_under(added, new(None)));
}

/// Two hundred tiles made, and two hundred shapes filled, and half as many: how long each took.
///
///     cargo test --release -p ooxml-oracle --test integration -- --ignored --nocapture two_hundred
#[test]
#[ignore = "a timing: run it in release"]
fn two_hundred_tiles_timed() {
    let grid = json!({"columns": 20, "gap": 1, "box": {"x": 0, "y": 0, "w": 900, "h": 500}});
    for count in [50, 100, 200] {
        let s = host(DECK, count);
        let timed = |what: &str, call: &dyn Fn() -> Value| {
            let start = std::time::Instant::now();
            let reply = call();
            assert_eq!(reply["ok"], json!(true), "{reply:#}");
            println!("{count} {what}: {:?}", start.elapsed());
            reply
        };
        let made = timed("new", &|| tiles(&s, "{score}", json!({"grid": grid})));
        timed("filled", &|| {
            fill(&s, made["created"].clone(), "{score:0.0}", "d:areas")
        });
    }
}

/// The decks `powerpoint/probes/tiles_probe.py` opens, written into `OOXML_TILES_DECKS`: tiles
/// made and coloured; the same shapes filled again; a shape animated by paragraph, and it
/// filled with a line less.
#[test]
#[ignore = "writes decks for a PowerPoint probe"]
fn tiles_decks_for_the_probe() {
    let folder = std::path::PathBuf::from(std::env::var("OOXML_TILES_DECKS").unwrap());
    let save = |s: &HostSession, name: &str, slide: u32| {
        let saved = s.save(&ooxml_session::DocId::parse("d1").unwrap()).unwrap();
        std::fs::write(folder.join(format!("{name}.pptx")), saved.data.as_slice()).unwrap();
        let raster = ooxml_slides_render::SlideRaster::folders(&[], true);
        let format = ooxml_session_slides::SlidesFormat {
            raster: Some(Arc::new(raster)),
            ..ooxml_session_slides::SlidesFormat::new(ooxml_fonts::testing::repo_office_tables())
        };
        let ask = json!({"doc": "d1", "slides": [slide], "width": 1600});
        let drawn = session_with(&saved.data.to_vec(), format).call("render", ask, &CallAs::default());
        let drawn = drawn.unwrap();
        let picture = drawn.app.files.first().expect("a picture");
        std::fs::write(folder.join(format!("{name}.png")), &picture.bytes).unwrap();
    };
    let s = host(DECK, 45);
    let grid = json!({"columns": 9, "gap": 4, "group_gap": 16});
    let made = tiles(&s, "{name}\n{score}", json!({"grid": grid, "group_by": "region"}));
    let colours = json!({"doc": "d1", "scale": scale(json!(["{{d:areas/*/score}}"]))});
    ok(&s, "style_by_value", colours);
    save(&s, "made", 3);
    let again = fill(&s, made["created"].clone(), "{share}\n{name}", "d:areas");
    assert_eq!(again["ok"], json!(true), "{again:#}");
    save(&s, "filled", 3);
    let s = host(&animated(), 2);
    save(&s, "animated", 1);
    let filled = fill(&s, json!(["256.100"]), "{name}\n{score}", "d:areas/#1");
    assert_eq!(filled["ok"], json!(true), "{filled:#}");
    save(&s, "animated-filled", 1);
}
