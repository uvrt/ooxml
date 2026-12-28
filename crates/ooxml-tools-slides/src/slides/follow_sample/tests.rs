#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

//! `ppt_follow_sample`'s front end against pptx-agent 0.1.27 (ph4-t2/t5e2/ref/ref_follow.py,
//! made-up decks): shape matching, the copies found, the slide forms, the refusals, the
//! reply's budget and the fit report; whole follows (ph4-t2/t5e3b/ref/ref_follow.py), with
//! main's rulings' departures ([`departed`]).

use super::fit_report::{new_problems, slide_problems};
use super::reply::reply;
use super::{copies, find, follow_sample, found_json, nothing_tells, slide_of, Sample};
use crate::args::FollowSample;
use crate::call::{DeckCall, DeckOthers};
use crate::checks::Measuring;
use crate::like_shapes::top_shapes;
use crate::slides::tests::forgetting;
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_slides::matching::{match_shapes, SlideShape};
use ooxml_slides::sample_colours::{self, Sample as Origin};
use ooxml_slides::Deck;
use ooxml_slides_layout::fields::Clock;
use ooxml_tools::{IntOrStr, Outcome, ToolArgs};
use serde_json::{json, Value};
use std::sync::Arc;

/// 0.1's answers: `match`, `find`, `forms`, `tool`, `reply`, `fit`.
const REFERENCE: &str = include_str!("follow-0.1.json");

fn reference() -> Value {
    serde_json::from_str(REFERENCE).unwrap()
}

fn deck(name: &str) -> Deck {
    let bytes: &[u8] = match name {
        "defaults" => include_bytes!("follow-defaults.pptx"),
        "far" => include_bytes!("follow-far.pptx"),
        "lonely" => include_bytes!("follow-lonely.pptx"),
        "mixed" => include_bytes!("follow-mixed.pptx"),
        "moved" => include_bytes!("follow-moved.pptx"),
        "placeholders" => include_bytes!("follow-placeholders.pptx"),
        "renamed" => include_bytes!("follow-renamed.pptx"),
        "report" => include_bytes!("follow-report.pptx"),
        "run" => include_bytes!("follow-run.pptx"),
        "samples" => include_bytes!("follow-samples.pptx"),
        "squeeze-after" => include_bytes!("follow-squeeze-after.pptx"),
        "squeeze-before" => include_bytes!("follow-squeeze-before.pptx"),
        "valves" => include_bytes!("follow-valves.pptx"),
        other => panic!("no deck {other}"),
    };
    Deck::read(Package::open(Arc::from(bytes), &Limits::default()).unwrap()).unwrap()
}

fn shapes_of(deck: &Deck, id: u64) -> Vec<SlideShape> {
    let entry = deck.slides().iter().find(|s| u64::from(s.id) == id).unwrap();
    top_shapes(deck, repo_office(), &entry.part).unwrap()
}

#[test]
fn shapes_are_matched_as_0_1_matches_them() {
    for case in reference()["match"].as_array().unwrap() {
        let name = case["case"].as_str().unwrap();
        let here = deck(case["deck"].as_str().unwrap());
        let mut slides: Vec<(u64, u64, Vec<SlideShape>)> = Vec::new();
        if let Some(other) = case["sample_deck"].as_str() {
            let id = case["sample"].as_u64().unwrap();
            slides.push((0, id, shapes_of(&deck(other), id)));
        }
        for id in case["slides"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()) {
            slides.push((id, id, shapes_of(&here, id)));
        }
        let given: Vec<(u64, &[SlideShape])> = slides.iter().map(|(k, _, s)| (*k, s.as_slice())).collect();
        let groups: Vec<Value> = match_shapes(&given)
            .iter()
            .map(|g| {
                let shapes: Vec<Value> = g
                    .shapes
                    .iter()
                    .map(|(key, z)| {
                        let (_, id, shapes) = slides.iter().find(|(k, _, _)| k == key).unwrap();
                        json!([key, format!("{id}.{}", shapes[*z].local.as_deref().unwrap())])
                    })
                    .collect();
                json!({"by": g.by.name(), "kind": g.kind, "shapes": shapes})
            })
            .collect();
        assert_eq!(Value::from(groups), case["groups"], "{name}");
    }
}

/// The sample `id` of `deck`, or of `other` when given.
fn sample<'d>(here: &'d Deck, other: Option<&'d Deck>, id: u64) -> Sample<'d> {
    let deck = other.unwrap_or(here);
    Sample {
        deck,
        entry: deck.slides().iter().find(|s| u64::from(s.id) == id).unwrap(),
        here: other.is_none(),
        office: repo_office(),
    }
}

#[test]
fn copies_are_found_as_0_1_finds_them() {
    for case in reference()["find"].as_array().unwrap() {
        let name = case["case"].as_str().unwrap();
        let here = deck(case["deck"].as_str().unwrap());
        let other = case["sample_deck"].as_str().map(deck);
        let sample = sample(&here, other.as_ref(), case["sample"].as_u64().unwrap());
        match find(&sample, &here) {
            Ok(found) => assert_eq!(found_json(&sample, &found), case["found"], "{name}"),
            Err(_) => assert_eq!(nothing_tells(&sample), case["error"].as_str().unwrap(), "{name}"),
        }
    }
}

fn int_or_str(value: &Value) -> IntOrStr<1> {
    match value {
        Value::Number(n) => IntOrStr::Int(n.as_i64().unwrap()),
        Value::String(s) => IntOrStr::Str(s.clone()),
        other => panic!("not a slide: {other}"),
    }
}

fn error_json(error: &ooxml_tools::ToolError) -> Value {
    let options = error.way_out().map(|w| w.valid_options().to_vec()).unwrap_or_default();
    json!({"code": error.code().as_str(), "message": error.message(), "field": error.field(),
           "valid_options": options})
}

/// `error` as 0.1's `want`: where 0.1 offered no option, the way out is the Rust tool's.
fn same_error(error: &ooxml_tools::ToolError, want: &Value, at: &str) {
    let mut got = error_json(error);
    if want["valid_options"] == json!([]) {
        got["valid_options"] = json!([]);
    }
    assert_eq!(&got, want, "{at}");
}

#[test]
fn a_sample_and_its_copies_are_named_in_the_forms_0_1_takes() {
    let run = deck("run");
    for (index, case) in reference()["forms"].as_array().unwrap().iter().enumerate() {
        let at = format!("form {index}: {} {}", case["sample"], case["copies"]);
        let mut warnings = Vec::new();
        let given: Option<Vec<IntOrStr<1>>> = case["copies"].as_array().map(|c| c.iter().map(int_or_str).collect());
        let answer = slide_of(&run, &int_or_str(&case["sample"]), "sample", &mut warnings).and_then(|entry| {
            let sample = Sample {
                deck: &run,
                entry,
                here: true,
                office: repo_office(),
            };
            let chosen = copies(&run, given.as_deref(), &sample, &mut warnings)?;
            Ok((
                entry.id,
                chosen.map(|c| c.iter().map(|e| format!("s:{}", e.id)).collect::<Vec<_>>()),
            ))
        });
        match answer {
            Ok((id, chosen)) => assert_eq!(
                json!({"sample": format!("s:{id}"), "copies": chosen, "warnings": warnings}),
                case["out"],
                "{at}"
            ),
            Err(error) => same_error(&error, &case["error"], &at),
        }
    }
}

#[test]
fn the_tool_refuses_as_0_1_refuses() {
    for case in reference()["tool"].as_array().unwrap() {
        let name = case["case"].as_str().unwrap();
        let here = deck(case["deck"].as_str().unwrap());
        let others: Vec<(String, Deck)> = case["other"]
            .as_str()
            .map(|other| vec![("d2".to_owned(), deck(other))])
            .unwrap_or_default();
        let mut arguments = case["arguments"].clone();
        arguments["doc"] = json!("d1");
        let given = arguments.as_object().unwrap().clone();
        let call = DeckCall {
            others: DeckOthers::new(&others),
            ..DeckCall::bare(&here, "ppt_follow_sample", &given)
        };
        let (args, _) = FollowSample::accept(arguments.clone(), Some("pptx")).unwrap();
        let Outcome::Failed(error) = follow_sample(&args, &call).outcome else {
            panic!("{name}: not refused");
        };
        same_error(&error, &case["error"], name);
    }
}

#[test]
fn the_reply_keeps_to_its_budget_as_0_1_does() {
    for case in reference()["reply"].as_array().unwrap() {
        let name = case["case"].as_str().unwrap();
        let made = reply(
            case["full"].clone(),
            case["brief"].clone(),
            usize::try_from(case["budget"].as_u64().unwrap()).unwrap(),
            case["actionable"].as_bool().unwrap(),
            case["preview"].as_bool().unwrap(),
        );
        assert_eq!(made.data, case["data"], "{name}: data");
        assert_eq!(
            made.notes,
            serde_json::from_value::<Vec<String>>(case["notes"].clone()).unwrap(),
            "{name}"
        );
        assert_eq!(made.summary, case["summary"].as_str().unwrap(), "{name}: summary");
        // the data's keys in 0.1's order too
        assert_eq!(
            ooxml_tools::python_dumps(&made.data),
            ooxml_tools::python_dumps(&case["data"]),
            "{name}: order"
        );
    }
}

#[test]
fn new_overflows_are_reported_as_0_1_reports_them() {
    for case in reference()["fit"].as_array().unwrap() {
        let name = case["case"].as_str().unwrap();
        let before = deck(&format!("{name}-before"));
        let after = deck(&format!("{name}-after"));
        let measuring = Measuring::at(Clock::from_unix(0), repo_office());
        for id in case["slides"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()) {
            let entry = |deck: &Deck| deck.slides().iter().find(|s| u64::from(s.id) == id).cloned().unwrap();
            let old = slide_problems(&before, &entry(&before), measuring);
            let new = slide_problems(&after, &entry(&after), measuring);
            let mut found = new_problems(&old, &new);
            if name == "squeeze" && id == 257 {
                // the banner, lower now, is run through by the circle over it: told since the
                // decision form-edge-collisions-2026-12-28
                let edge = found.remove(1);
                assert_eq!((&edge["shape"], &edge["with"]), (&json!("257.5"), &json!("257.4")));
            }
            assert_eq!(Value::from(found), case["new"][id.to_string()], "{name} s:{id}");
        }
    }
}

/// A deck of `follow` cases (follow3-<name>.pptx).
fn follow_deck(name: &str) -> Package {
    let bytes: &[u8] = match name {
        "adds" => include_bytes!("follow3-adds.pptx"),
        "budget" => include_bytes!("follow3-budget.pptx"),
        "chart-in-table" => include_bytes!("follow3-chart-in-table.pptx"),
        "group" => include_bytes!("follow3-group.pptx"),
        "imported" => include_bytes!("follow3-imported.pptx"),
        "imported-sample" => include_bytes!("follow3-imported-sample.pptx"),
        "levels" => include_bytes!("follow3-levels.pptx"),
        "overflow" => include_bytes!("follow3-overflow.pptx"),
        "own" => include_bytes!("follow3-own.pptx"),
        "picture" => include_bytes!("follow3-picture.pptx"),
        "picture-placeholder" => include_bytes!("follow3-picture-placeholder.pptx"),
        "remove-all" => include_bytes!("follow3-remove-all.pptx"),
        "removes" => include_bytes!("follow3-removes.pptx"),
        "restack" => include_bytes!("follow3-restack.pptx"),
        "run" => include_bytes!("follow3-run.pptx"),
        "tables" => include_bytes!("follow3-tables.pptx"),
        other => panic!("no deck {other}"),
    };
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

/// One call on `package` through a test editor: its result, and the parts it wrote that
/// differ from `package`'s (`None`: removed).
fn follow_step(
    package: &Package,
    arguments: &Value,
    others: DeckOthers<'_>,
    limits: &ooxml_tools::Limits,
) -> (ooxml_tools::ToolResult, Vec<String>, crate::recorder::Parts) {
    let deck = Deck::read(package.clone()).unwrap();
    let recorder = crate::recorder::Recorder::new(package.clone());
    let given = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        editor: Some(&recorder),
        others,
        limits,
        ..DeckCall::bare(&deck, "ppt_follow_sample", &given)
    };
    let (args, warnings) = FollowSample::accept(arguments.clone(), Some("pptx")).unwrap();
    let result = follow_sample(&args, &call);
    let parts = recorder
        .parts()
        .into_iter()
        .filter(|(name, bytes)| package.read(name).ok().flatten().map(|b| b.to_vec()) != *bytes)
        .collect();
    (result, warnings, parts)
}

/// `package` with each slide but the case's sample recording that slide as looking as it does
/// itself: every difference is then the sample's change, as 0.1 took each.
fn remembering(package: &Package, sample: &Package, elsewhere: bool) -> Package {
    let sample_deck = Deck::read(sample.clone()).unwrap();
    let entry = sample_deck.slides().first().unwrap();
    let root = sample.tree(&entry.part).unwrap().unwrap();
    let origin = Origin::of(entry.id, root.root(), elsewhere);
    let mut out = package.clone();
    for slide in Deck::read(package.clone()).unwrap().slides() {
        if elsewhere || slide.id != entry.id {
            let kept =
                sample_colours::copied(&out, (slide.id, &slide.part), origin.clone(), Default::default()).unwrap();
            out = kept.and_then(|k| k.package).unwrap_or(out);
        }
    }
    out
}

/// The case's decks: the copies', and the sample's where it is another.
fn decks_of(case: &Value) -> (Package, Vec<(String, Deck)>) {
    let other = case["other"].as_str().map(|o| Deck::read(follow_deck(o)).unwrap());
    let package = follow_deck(case["case"].as_str().unwrap());
    (package, other.map(|deck| ("d2".to_owned(), deck)).into_iter().collect())
}

/// 0.1's budget for the case, under the session's limit as the tool takes it.
fn limits_of(case: &Value) -> ooxml_tools::Limits {
    let budget = case["budget"].as_u64().map(|b| usize::try_from(b).unwrap() + 2000);
    ooxml_tools::Limits {
        result_chars: budget.unwrap_or(ooxml_tools::Limits::DEFAULT.result_chars),
        ..ooxml_tools::Limits::DEFAULT
    }
}

#[test]
fn copies_follow_their_sample_as_0_1_makes_them() {
    for case in reference()["follow"].as_array().unwrap() {
        let name = case["case"].as_str().unwrap();
        let (plain, other) = decks_of(case);
        let sample = other.first().map_or(&plain, |(_, deck)| deck.package());
        let mut package = remembering(&plain, sample, !other.is_empty());
        for (index, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let at = format!("{name} step {index}");
            let mut arguments = step["arguments"].clone();
            arguments["doc"] = json!("d1");
            let (result, mut warnings, parts) =
                follow_step(&package, &arguments, DeckOthers::new(&other), &limits_of(case));
            let want = &departed(name, index, &step["reply"]);
            let done = match result.outcome {
                Outcome::Done(done) => done,
                Outcome::Failed(error) => panic!("{at}: {}", error.message()),
            };
            // (that a copy has no other to compare with is said since the ruling)
            warnings.extend(result.warnings.into_iter().filter(|w| !w.contains("no other copy")));
            assert_eq!(done.summary, want["summary"].as_str().unwrap(), "{at}: summary");
            assert_eq!(done.data.as_ref().unwrap(), &want["data"], "{at}: data");
            assert_eq!(
                ooxml_tools::python_dumps(&done.data.as_ref().unwrap().to_value()),
                ooxml_tools::python_dumps(&want["data"]),
                "{at}: order"
            );
            assert_eq!(json!(warnings), want["warnings"], "{at}: warnings");
            assert_eq!(json!(done.changed), want["changed"], "{at}: changed");
            let before = forgetting(&package);
            for (part, bytes) in &parts {
                package = match bytes {
                    Some(bytes) => package.with_bytes(part, Arc::from(bytes.clone())),
                    None => package.without(part).unwrap(),
                };
            }
            // the records left out, 0.1's parts, byte for byte
            let after = forgetting(&package);
            let text = |package: &Package, part: &str| {
                let bytes = package.read(part).unwrap();
                bytes.map(|b| String::from_utf8(b.to_vec()).unwrap())
            };
            let mut written = after.changed_parts(&before);
            written.retain(|part| text(&after, part) != text(&before, part));
            written.sort();
            let wanted = step["parts"].as_object().unwrap();
            assert_eq!(written, wanted.keys().cloned().collect::<Vec<_>>(), "{at}: parts");
            for part in &written {
                assert_eq!(json!(text(&after, part)), wanted[part.as_str()], "{at}: {part}");
            }
        }
    }
}

/// 0.1's decks as they are record nothing of the sample: a colour the copy states unlike the
/// sample's is kept and said, whatever else follows (main's ruling
/// follow-own-colours-2026-12-24). Each case that moves by it, with its first copy's entry.
#[test]
fn a_copy_without_a_record_keeps_its_colours_and_says_so() {
    let mut moved: Vec<(String, String)> = Vec::new();
    for case in reference()["follow"].as_array().unwrap() {
        let (package, other) = decks_of(case);
        let step = &case["steps"][0];
        let mut arguments = step["arguments"].clone();
        arguments["doc"] = json!("d1");
        let (result, _, _) = follow_step(&package, &arguments, DeckOthers::new(&other), &limits_of(case));
        let Outcome::Done(done) = result.outcome else {
            panic!("refused")
        };
        let data = done.data.unwrap().into_value();
        let entries = data["copies"][0]["not_followed"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let kept = entries.iter().find(|e| e["kind"] == json!("colours"));
        if let Some(entry) = kept {
            let said = entry["why"].as_str().unwrap().to_owned();
            moved.push((case["case"].as_str().unwrap().to_owned(), said));
            assert!(result.warnings.iter().any(|w| w.contains("nothing records")));
        }
    }
    // each its Band's fill, recoloured on the sample
    let cases = ["run", "levels", "own", "imported", "budget", "adds", "tables"];
    let wanted = cases.map(|case| {
        let band = if case == "imported" { "256.4" } else { "257.4" };
        let said = format!("nothing records what the sample had: colours kept on 1 ({band})");
        (case.to_owned(), said)
    });
    assert_eq!(moved, wanted);
}

/// So are its sizes and places (main's ruling follow-own-boxes-2026-12-24), said once for the
/// copies: each case that moves by it, with the sample's numbers not followed.
#[test]
fn a_copy_without_a_record_keeps_its_boxes_and_says_so() {
    let mut moved = Vec::new();
    for case in reference()["follow"].as_array().unwrap() {
        let (package, other) = decks_of(case);
        let mut arguments = case["steps"][0]["arguments"].clone();
        arguments["doc"] = json!("d1");
        let (result, _, _) = follow_step(&package, &arguments, DeckOthers::new(&other), &limits_of(case));
        let Outcome::Done(done) = result.outcome else {
            panic!("refused")
        };
        let data = done.data.unwrap().into_value();
        for entry in data["kept_boxes"].as_array().into_iter().flatten() {
            assert!(entry["why"].as_str().unwrap().contains("nothing records"), "{entry}");
            assert!(done.summary.contains("no record"), "{}", done.summary);
            let said = format!("{} {} {}", case["case"], entry["name"], entry["sample"]);
            moved.push(said.replace('"', ""));
        }
    }
    // the sample's Band moved, its Marker resized (six decks); a band made lower, a table's
    // columns, a group and a picture moved; a placeholder's picture has the box it was given
    let mut wanted = vec![
        "picture-placeholder Picture Placeholder 2 {x:null,y:null,w:null,h:null}".to_owned(),
        "overflow Band {h:12}".to_owned(),
        "tables Band {y:280}".to_owned(),
        "tables Figures {column 0:200,column 1:100}".to_owned(),
        "group Pair {x:80}".to_owned(),
        "picture Photo {x:200}".to_owned(),
    ];
    for case in ["run", "levels", "own", "imported", "budget", "adds"] {
        wanted.extend([format!("{case} Band {{y:280}}"), format!("{case} Marker {{w:80}}")]);
    }
    moved.sort();
    wanted.sort();
    assert_eq!(moved, wanted);
}

#[test]
fn a_picture_keeps_its_own_crop_and_takes_a_changed_one() {
    let part = |n: u32| format!("ppt/slides/slide{n}.xml");
    let cropped = |package: &Package, n: u32, left: u32| {
        let xml = String::from_utf8(package.read(&part(n)).unwrap().unwrap().to_vec()).unwrap();
        let xml = xml.replace("<a:stretch>", &format!("<a:srcRect l=\"{left}\"/><a:stretch>"));
        package.with_bytes(&part(n), Arc::from(xml.into_bytes()))
    };
    let plain = follow_deck("picture");
    let package = remembering(&plain, &plain, false);
    let none = Vec::<(String, Deck)>::new();
    let crops = |package: &Package| {
        let arguments = json!({"doc": "d1", "sample": "s:256"});
        let limits = ooxml_tools::Limits::DEFAULT;
        let (result, _, parts) = follow_step(package, &arguments, DeckOthers::new(&none), &limits);
        let Outcome::Done(done) = result.outcome else {
            panic!("refused")
        };
        let written = |n: u32| parts.iter().find(|(p, _)| *p == part(n)).unwrap().1.clone();
        let text = |n: u32| String::from_utf8(written(n).unwrap()).unwrap();
        let crop = |n| {
            text(n)
                .split("srcRect l=\"")
                .nth(1)
                .map(|r| r.split('"').next().unwrap().to_owned())
        };
        (crop(2), crop(3), done.data.unwrap().into_value()["kept_boxes"].clone())
    };
    // the first copy's own crop stays while the sample's place is followed
    let own = cropped(&package, 2, 25_000);
    assert_eq!(crops(&own), (Some("25000".to_owned()), None, Value::Null));
    // the sample cropped: both take it, but where a copy has its own neither does
    let both = |n: &str| Some(n.to_owned());
    assert_eq!(
        crops(&cropped(&package, 1, 10_000)),
        (both("10000"), both("10000"), Value::Null)
    );
    let (first, second, kept) = crops(&cropped(&own, 1, 10_000));
    assert_eq!((first, second), (both("25000"), None));
    assert_eq!(kept[0]["sample"], json!({"crop": "10000 0 0 0"}));
}

/// 0.1's reply where a ruling departs from it: `follow-restack-reported-2026-12-09` (the
/// restack 0.1 wrote but did not report is reported: the one shape it moves, `order`);
/// `follow-own-text-2026-12-25` (a bold word kept where the sample has other paragraphs than
/// recorded is said).
fn departed(case: &str, step: usize, reply: &Value) -> Value {
    let mut reply = reply.clone();
    if (case, step) == ("restack", 0) {
        let data = &mut reply["data"];
        data["followed"] = json!(1);
        data["unchanged"] = json!(1);
        data["copies"][0] = json!({"slide": "s:257", "changed": true,
            "shapes": [{"shape": "257.4", "name": "Band", "what": ["order"]}]});
        reply["summary"] = json!("2 copies of s:256: 1 followed, 1 already follow");
        reply["changed"] = json!(["s:257"]);
    }
    if (case, step) == ("levels", 0) {
        let entries = reply["data"]["copies"][0]["not_followed"].as_array_mut().unwrap();
        entries.push(
            json!({"shape": "257.3", "name": "Content Placeholder 2", "kind": "text", "count": 1,
            "why": "bold (257.3): own kept, nothing records what the sample had"}),
        );
        let said = "text formats unlike the sample's were kept (not_followed, kind text), and count as the copy's \
                    own from now on: take: [\"256.3\"] gives every copy the sample's there, ppt_format_text sets one";
        reply["warnings"].as_array_mut().unwrap().push(json!(said));
    }
    reply
}

/// `follow3-run.pptx` with the sample's (slide1) Band label linked to an address.
fn linked_run() -> Package {
    let package = follow_deck("run");
    let slide = String::from_utf8(package.read("ppt/slides/slide1.xml").unwrap().unwrap().to_vec()).unwrap();
    let slide = slide.replacen(
        r#"<a:rPr lang="en-US" b="1"/><a:t>Band label"#,
        r#"<a:rPr lang="en-US" b="1"><a:hlinkClick r:id="rId9"/></a:rPr><a:t>Band label"#,
        1,
    );
    let rels = String::from_utf8(
        package
            .read("ppt/slides/_rels/slide1.xml.rels")
            .unwrap()
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let rels = rels.replace(
        "</Relationships>",
        r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/" TargetMode="External"/></Relationships>"#,
    );
    package
        .with_bytes("ppt/slides/slide1.xml", Arc::from(slide.into_bytes()))
        .with_bytes("ppt/slides/_rels/slide1.xml.rels", Arc::from(rels.into_bytes()))
}

#[test]
fn a_sample_hyperlink_leaves_no_stray_relationship() {
    // main's ruling follow-no-stray-rels-2026-12-09: 0.1 carried rId9 to each copy, then
    // dropped the link, leaving the relationship behind
    let package = linked_run();
    let limits = ooxml_tools::Limits::DEFAULT;
    let (result, _, parts) = follow_step(
        &package,
        &json!({"doc": "d1", "sample": "s:256"}),
        DeckOthers::new(&Vec::<(String, Deck)>::new()),
        &limits,
    );
    assert!(matches!(result.outcome, Outcome::Done(_)));
    assert!(!parts.is_empty());
    for (part, bytes) in &parts {
        let text = String::from_utf8(bytes.clone().unwrap()).unwrap();
        assert!(!text.contains("example.com"), "{part}: the relationship brought");
        assert!(!text.contains("hlinkClick"), "{part}: the sample's link brought");
    }
}

#[test]
fn an_unmoved_frame_in_a_placeholder_reports_no_box() {
    // main's ruling follow-frame-box-xfrm-2026-12-09: the sample's placeholder holds a shape at
    // the copy's chart's box; 0.1 compared a:xfrm with p:xfrm and reported (and wrote) a box
    let package = follow_deck("chart-in-table");
    let slide = String::from_utf8(package.read("ppt/slides/slide1.xml").unwrap().unwrap().to_vec()).unwrap();
    let (from, to) = (
        slide.find("<p:graphicFrame>").unwrap(),
        slide.find("</p:graphicFrame>").unwrap(),
    );
    let shape = r#"<p:sp><p:nvSpPr><p:cNvPr id="4" name="Data"/><p:cNvSpPr/><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="508000" y="1524000"/><a:ext cx="3810000" cy="2540000"/></a:xfrm></p:spPr></p:sp>"#;
    let slide = format!("{}{shape}{}", &slide[..from], &slide[to + "</p:graphicFrame>".len()..]);
    let package = package.with_bytes("ppt/slides/slide1.xml", Arc::from(slide.into_bytes()));
    let limits = ooxml_tools::Limits::DEFAULT;
    let arguments = json!({"doc": "d1", "sample": "s:256", "copies": ["s:257"]});
    let (result, _, parts) = follow_step(
        &package,
        &arguments,
        DeckOthers::new(&Vec::<(String, Deck)>::new()),
        &limits,
    );
    let Outcome::Done(done) = result.outcome else {
        panic!("refused")
    };
    let data = done.data.unwrap().into_value();
    assert_eq!(data["copies"][0]["changed"], json!(false), "{data}");
    assert_eq!(data["copies"][0]["not_followed"][0]["kind"], json!("own"), "{data}");
    assert!(parts.is_empty(), "{:?}", parts.iter().map(|p| &p.0).collect::<Vec<_>>());
}
