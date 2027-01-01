#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{add_slide, manage_slides};
use crate::args::{AddSlide, DraftSlides, EditMaster, ManageSlides, SetTheme};
use crate::call::DeckCall;
use crate::recorder::Recorder;
use ooxml_opc::{Limits, Package};
use ooxml_slides::provenance::tags::without_prefixed;
use ooxml_slides::sample_colours::SAMPLE_TAG;
use ooxml_slides::Deck;
use ooxml_tools::blobs::{Blob, BlobList};
use ooxml_tools::{Outcome, ToolArgs, ToolError, ToolResult};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::sync::Arc;

/// test_golden's pilot-retrospective.pptx: four slides, the fourth with notes.
const DECK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/ea2c5453e264914b79f4286ed5bd13b1e8426687424b16ff42f75b438b19b03f.pptx"
);
/// 0.1.27's `ppt_add_slide` and `ppt_manage_slides` on the deck and variants of it
/// (ph4-t2/t5a/ref/ref_slides.py): each case's steps and replies, and the parts its steps
/// added, removed or changed -- each relationships part as (id, type, target), the content
/// types' overrides added and removed, every other part as its sha256 and length.
const REFERENCE: &str = include_str!("slides-0.1.json");

const PRES: &str = "ppt/presentation.xml";
const SECTIONS: &str = concat!(
    r#"<p:extLst><p:ext uri="{521415D9-36F7-43E2-AB2F-B90AF26B5E84}">"#,
    r#"<p14:sectionLst xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main">"#,
    r#"<p14:section name="Intro" id="{11111111-1111-4111-8111-111111111111}"><p14:sldIdLst>"#,
    r#"<p14:sldId id="256"/><p14:sldId id="257"/></p14:sldIdLst></p14:section>"#,
    r#"<p14:section name="Body" id="{22222222-2222-4222-8222-222222222222}"><p14:sldIdLst>"#,
    r#"<p14:sldId id="258"/><p14:sldId id="259"/></p14:sldIdLst></p14:section>"#,
    r#"</p14:sectionLst></p:ext></p:extLst>"#
);
const CREATION: &str = concat!(
    r#"<p:extLst><p:ext uri="{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}">"#,
    r#"<p14:creationId xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" val="1234567"/>"#,
    r#"</p:ext></p:extLst></p:sld>"#
);

fn base() -> Package {
    Package::open(Arc::from(DECK), &Limits::default()).unwrap()
}

/// `package` with `old` in `part` replaced by `new`, once.
fn changed(package: &Package, part: &str, old: &str, new: &str) -> Package {
    let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    assert!(text.contains(old), "{part}: {old}");
    package.with_bytes(part, Arc::from(text.replacen(old, new, 1).into_bytes()))
}

/// The deck `name` of the reference script (`DECKS`).
fn deck(name: &str) -> Package {
    let deck = base();
    let master = "ppt/slideMasters/slideMaster1.xml";
    match name {
        "deck" => deck,
        "sections" => changed(
            &deck,
            PRES,
            "</p:presentation>",
            &format!("{SECTIONS}</p:presentation>"),
        ),
        "show" => changed(
            &deck,
            PRES,
            "<p:defaultTextStyle>",
            r#"<p:custShowLst><p:custShow name="Short" id="0"><p:sldLst><p:sld r:id="rId7"/><p:sld r:id="rId6"/></p:sldLst></p:custShow></p:custShowLst><p:defaultTextStyle>"#,
        ),
        "footers" => changed(&deck, master, "<p:txStyles>", r#"<p:hf hdr="0"/><p:txStyles>"#),
        "footers_no_title" => {
            let deck = changed(&deck, master, "<p:txStyles>", r#"<p:hf hdr="0" dt="0"/><p:txStyles>"#);
            changed(
                &deck,
                PRES,
                "<p:presentation ",
                r#"<p:presentation showSpecialPlsOnTitleSld="0" "#,
            )
        }
        "linked" => {
            let deck = changed(
                &deck,
                "ppt/slides/_rels/slide1.xml.rels",
                "</Relationships>",
                r#"<Relationship Id="rId99" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slide2.xml"/></Relationships>"#,
            );
            changed(
                &deck,
                "ppt/slides/slide1.xml",
                r#"<a:rPr lang="en-US"/>"#,
                r#"<a:rPr lang="en-US"><a:hlinkClick r:id="rId99" action="ppaction://hlinksldjump"/></a:rPr>"#,
            )
        }
        "creation" => changed(&deck, "ppt/slides/slide1.xml", "</p:sld>", CREATION),
        other => panic!("no deck {other}"),
    }
}

/// One step on `package`: its reply's compared fields, and the package as the step left it.
fn step(package: &Package, tool: &str, arguments: &Value) -> (Result<Value, ToolError>, Package) {
    step_with(package, tool, arguments, crate::call::DeckOthers::NONE)
}

/// The session's blobs as 0.1's reference has them: b1 its tests' MARKER, b2 its ORANGE.
fn test_blobs() -> BlobList {
    let blob = |handle: &str, name: &str, data: &[u8]| Blob {
        handle: handle.to_owned(),
        name: name.to_owned(),
        mime: "image/png".to_owned(),
        data: Arc::from(data),
    };
    BlobList(vec![
        blob("b1", "marker.png", include_bytes!("draft-marker.png")),
        blob("b2", "orange.png", include_bytes!("draft-orange.png")),
    ])
}

/// [`step`] with the other decks the call names.
fn step_with(
    package: &Package,
    tool: &str,
    arguments: &Value,
    others: crate::call::DeckOthers<'_>,
) -> (Result<Value, ToolError>, Package) {
    let deck = Deck::read(package.clone()).unwrap();
    let recorder = Recorder::new(package.clone());
    let given = arguments.as_object().unwrap().clone();
    let blobs = test_blobs();
    let call = DeckCall {
        editor: Some(&recorder),
        blobs: Some(&blobs),
        others,
        ..DeckCall::bare(&deck, tool, &given)
    };
    // the warnings accepting the arguments gave come first, as the host gives them
    let result: Result<(ToolResult, Vec<String>), ToolError> = match tool {
        "ppt_add_slide" => AddSlide::accept(arguments.clone(), Some("pptx")).map(|(a, w)| (add_slide(&a, &call), w)),
        "ppt_draft_slides" => {
            DraftSlides::accept(arguments.clone(), Some("pptx")).map(|(a, w)| (super::draft_slides(&a, &call), w))
        }
        "ppt_edit_master" => {
            EditMaster::accept(arguments.clone(), Some("pptx")).map(|(a, w)| (super::edit_master(&a, &call), w))
        }
        "ppt_set_theme" => {
            SetTheme::accept(arguments.clone(), Some("pptx")).map(|(a, w)| (super::set_theme(&a, &call), w))
        }
        _ => ManageSlides::accept(arguments.clone(), Some("pptx")).map(|(a, w)| (manage_slides(&a, &call), w)),
    };
    let reply = result.and_then(|(result, mut warnings)| match result.outcome {
        Outcome::Done(done) => {
            warnings.extend(result.warnings);
            let refs: Map<String, Value> = done.refs.into_iter().map(|(k, v)| (k, Value::from(v))).collect();
            let renamed: Map<String, Value> = done.renamed.into_iter().map(|(k, v)| (k, Value::from(v))).collect();
            Ok(
                json!({"summary": done.summary, "data": done.data, "changed": done.changed,
                      "created": done.created, "removed": done.removed, "refs": refs,
                      "renamed": renamed, "warnings": warnings}),
            )
        }
        Outcome::Failed(error) => Err(error),
    });
    let mut after = package.clone();
    if reply.is_ok() {
        for (name, bytes) in recorder.parts() {
            after = match bytes {
                Some(bytes) => after.with_bytes(&name, Arc::from(bytes)),
                None => after.without(&name).unwrap(),
            };
        }
    }
    (reply, after)
}

fn sha(bytes: &[u8]) -> Value {
    let hex: String = ooxml_base::sha256::sha256(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    json!({"sha256": hex, "len": bytes.len()})
}

#[test]
fn slides_are_added_moved_deleted_duplicated_and_found_as_0_1_does() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let start = deck(case["deck"].as_str().unwrap());
        let package = replayed(name, &start, &case);
        parts_as_0_1_left_them(name, &start, &forgetting(&package), &case["parts"]);
    }
}

/// `case`'s steps run from `start`, each reply compared with 0.1's; the package they left.
fn replayed(name: &str, start: &Package, case: &Value) -> Package {
    replayed_with(name, start, case, crate::call::DeckOthers::NONE)
}

/// [`replayed`] with the other decks the calls name.
fn replayed_with(name: &str, start: &Package, case: &Value, others: crate::call::DeckOthers<'_>) -> Package {
    let mut package = start.clone();
    for (index, (given, expected)) in case["steps"]
        .as_array()
        .unwrap()
        .iter()
        .zip(case["replies"].as_array().unwrap())
        .enumerate()
    {
        let at = format!("{name} step {index}");
        let (reply, after) = step_with(&package, given["tool"].as_str().unwrap(), &given["arguments"], others);
        package = after;
        if expected["ok"] == json!(false) {
            let error = reply.err().unwrap_or_else(|| panic!("{at}: not refused"));
            let want = &expected["error"];
            // (ppt_set_theme takes default_text, table_style, looks and default_shape since: decisions default-text-2026-12-27, table-style-made-2026-12-31, shape-looks-2026-12-31, default-shape-2027-01-01)
            let message = match want["message"].as_str().unwrap() {
                "give colors or fonts" => "give colors, fonts, default_text, table_style, looks or default_shape",
                message => message,
            };
            assert_eq!(error.message(), message, "{at}");
            assert_eq!(error.code().as_str(), want["code"].as_str().unwrap(), "{at}");
            assert_eq!(error.field(), want["field"].as_str(), "{at}");
            let options = error.way_out().map(|w| w.valid_options().to_vec()).unwrap_or_default();
            let wanted = want["valid_options"].as_array().unwrap();
            // where 0.1 offered none, the way out is the Rust host's (rule 2)
            if !wanted.is_empty() {
                assert_eq!(&options, wanted, "{at}");
            }
            continue;
        }
        let mut reply = reply.unwrap_or_else(|e| panic!("{at}: {}", e.message()));
        without_repeated_idx(&mut reply["data"], &expected["data"]);
        for key in ["summary", "data", "changed", "created", "removed", "warnings"] {
            assert_eq!(reply[key], expected[key], "{at}: {key}");
        }
        let refs = expected.get("refs").cloned().unwrap_or_else(|| json!({}));
        assert_eq!(reply["refs"], refs, "{at}: refs");
        let renamed = expected.get("renamed").cloned().unwrap_or_else(|| json!({}));
        assert_eq!(reply["renamed"], renamed, "{at}: renamed");
    }
    package
}

/// `data`'s placeholders without the idx and name 0.1 gave none of: a type that repeats is
/// told apart by them (decision slide-placeholder-refs-2026-12-24).
fn without_repeated_idx(data: &mut Value, expected: &Value) {
    let Some(listed) = data.get_mut("placeholders").and_then(Value::as_array_mut) else {
        return;
    };
    let types: Vec<Option<Value>> = listed.iter().map(|p| p.get("type").cloned()).collect();
    for (at, item) in listed.iter_mut().enumerate() {
        let repeats = types[at].is_some() && types.iter().filter(|t| **t == types[at]).count() > 1;
        if repeats && expected["placeholders"][at].get("idx").is_none() {
            let item = item.as_object_mut().unwrap();
            assert!(item.shift_remove("idx").is_some() && item.shift_remove("name").is_some());
        }
    }
}

/// `package` without its slides' records of a sample, and their `p14:creationId`s as 0.1 has
/// them: outside `p:cSld`, and none where no slide of the deck has one there (a copy is given
/// one since, as PowerPoint gives a slide it duplicates).
pub(crate) fn forgetting(package: &Package) -> Package {
    let deck = Deck::read(package.clone()).unwrap();
    let text = |p: &Package, part: &str| String::from_utf8(p.read(part).unwrap().unwrap().to_vec()).unwrap();
    let head = &CREATION[..CREATION.find("<p14:").unwrap()];
    let outside = |xml: String| xml.split("</p:cSld>").nth(1).is_some_and(|x| x.contains(head));
    let given = deck.slides().iter().any(|s| outside(text(package, &s.part)));
    deck.slides().iter().fold(package.clone(), |out, slide| {
        let out = without_prefixed(&out, &slide.part, SAMPLE_TAG).unwrap();
        let xml = text(&out, &slide.part);
        let end = xml.find("</p:cSld>").unwrap();
        let Some(at) = xml[..end].find(head) else {
            return out;
        };
        let last = if given { &xml[at..end] } else { "" };
        let xml = format!("{}{}", &xml[..at], &xml[end..]).replace("</p:sld>", &format!("{last}</p:sld>"));
        out.with_bytes(&slide.part, Arc::from(xml.into_bytes()))
    })
}

/// The parts a case added, removed and changed, as the reference lists them.
pub(crate) fn parts_as_0_1_left_them(name: &str, start: &Package, package: &Package, parts: &Value) {
    let before: BTreeSet<String> = start.part_names().into_iter().collect();
    let now: BTreeSet<String> = package.part_names().into_iter().collect();
    let added: Vec<&String> = now.difference(&before).collect();
    let removed: Vec<&String> = before.difference(&now).collect();
    assert_eq!(json!(added), parts["added"], "{name}: parts added");
    assert_eq!(json!(removed), parts["removed"], "{name}: parts removed");
    let mut changed: Vec<String> = now
        .iter()
        .filter(|p| !p.starts_with("docProps/"))
        .filter(|p| start.read(p).ok().flatten() != package.read(p).ok().flatten())
        .filter(|p| {
            !(p.ends_with(".rels") && start.has_part(p) && relationships(start, p) == relationships(package, p))
        })
        .cloned()
        .collect();
    changed.sort();
    let mut listed: Vec<String> = parts
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| *k != "added" && *k != "removed")
        // a relationships part written out again whose relationships stayed as they were is
        // not changed (0.1's lxml and the Rust writer each rewrite one now and then)
        .filter(|k| !(k.ends_with(".rels") && start.has_part(k) && relationships(start, k) == parts[k.as_str()]))
        .cloned()
        .collect();
    listed.sort();
    assert_eq!(changed, listed, "{name}: parts changed");
    for (part, want) in parts.as_object().unwrap() {
        let at = format!("{name}: {part}");
        match part.as_str() {
            "added" | "removed" => {}
            "[Content_Types].xml" => {
                let overrides = |p: &Package| -> BTreeSet<(String, String)> {
                    let text = String::from_utf8(p.read(part).unwrap().unwrap().to_vec()).unwrap();
                    text.split("<Override PartName=\"")
                        .skip(1)
                        .map(|t| {
                            let mut pieces = t.split('"');
                            let name = pieces.next().unwrap_or_default().to_owned();
                            let kind = pieces.nth(1).unwrap_or_default().to_owned();
                            (name, kind)
                        })
                        .collect()
                };
                let (now, then) = (overrides(package), overrides(start));
                let added: Vec<_> = now.difference(&then).map(|(a, b)| json!([a, b])).collect();
                let removed: Vec<_> = then.difference(&now).map(|(a, b)| json!([a, b])).collect();
                let mut got = json!({"added": added, "removed": removed});
                // the `Default` elements added, as written, where the reference lists them
                let defaults = |p: &Package| -> Vec<String> {
                    let text = String::from_utf8(p.read(part).unwrap().unwrap().to_vec()).unwrap();
                    text.split("<Default ")
                        .skip(1)
                        .map(|t| format!("<Default {}/>", t.split("/>").next().unwrap_or_default()))
                        .collect()
                };
                let had = defaults(start);
                let new: Vec<String> = defaults(package).into_iter().filter(|d| !had.contains(d)).collect();
                if !new.is_empty() {
                    got["defaults"] = json!(new);
                }
                assert_eq!(got, *want, "{at}");
            }
            p if p.ends_with(".rels") => assert_eq!(relationships(package, p), *want, "{at}"),
            p => {
                let bytes = dates_of_0_1(&pa_stamps(&package.read(p).unwrap().unwrap()));
                if sha(&bytes) != *want {
                    panic!("{at}: {}", String::from_utf8_lossy(&bytes));
                }
            }
        }
    }
}

/// `bytes` with each stamp's prefix spelled `pa`, as the references spell it (0.1's lxml
/// writes `ns0` for a stamp it added to a part it did not parse with the prefix).
fn pa_stamps(bytes: &[u8]) -> Vec<u8> {
    const IDS: &str = "=\"https://github.com/uvrt/pptx-agent/2026/ids\"";
    let Ok(text) = std::str::from_utf8(bytes) else {
        return bytes.to_vec();
    };
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("<ns") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 3..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        let spelled = format!("<ns{digits}:id xmlns:ns{digits}{IDS}");
        if !digits.is_empty() && rest[at..].starts_with(&spelled) {
            out.push_str(&format!("<pa:id xmlns:pa{IDS}"));
            rest = &rest[at + spelled.len()..];
        } else {
            out.push_str("<ns");
            rest = after;
        }
    }
    out.push_str(rest);
    out.into_bytes()
}

/// `bytes` with a date field's cached text as 0.1 wrote it, a year of two digits (decision
/// dates-as-windows-2026-12-30): the reference then holds everything but that.
fn dates_of_0_1(bytes: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return bytes.to_vec();
    };
    let mut fields = text.split(r#" type="datetime1">"#);
    let mut out = fields.next().unwrap_or_default().to_owned();
    for field in fields {
        out.push_str(r#" type="datetime1">"#);
        out.push_str(&field.replacen("<a:t>1/5/2026</a:t></a:fld>", "<a:t>1/5/26</a:t></a:fld>", 1));
    }
    out.into_bytes()
}

/// The relationships part `rels`' relationships as the reference lists them: (id, type,
/// target), sorted.
fn relationships(package: &Package, rels: &str) -> Value {
    let source = rels.replace("/_rels/", "/").trim_end_matches(".rels").to_owned();
    let held = package.relationships(&source).unwrap();
    let mut listed: Vec<Value> = held.iter().map(|r| json!([r.id, r.rel_type, r.target])).collect();
    listed.sort_by_key(ToString::to_string);
    Value::from(listed)
}

#[test]
fn a_duplicate_empties_notes_copied_as_they_were_stored() {
    // the slide's notes page is read from the archive, never parsed: the copy holds it as
    // stored bytes, which emptying its notes reads as the package does
    let start = base();
    let deck = Deck::read(start.clone()).unwrap();
    let noted = deck.slides().iter().find(|s| s.notes.is_some()).unwrap().clone();
    let (reply, after) = step(
        &start,
        "ppt_manage_slides",
        &json!({"doc": "d1", "action": "duplicate", "slide": format!("s:{}", noted.id), "notes": ""}),
    );
    let reply = reply.unwrap();
    let copy = reply["data"]["slide"]
        .as_str()
        .unwrap()
        .trim_start_matches("s:")
        .parse::<u32>()
        .unwrap();
    let deck = Deck::read(after).unwrap();
    let copied = deck.slides().iter().find(|s| s.id == copy).unwrap().clone();
    let notes = ooxml_slides::new_parts::notes::notes_part(deck.package(), &copied.part).unwrap();
    let text = String::from_utf8(deck.package().read(&notes).unwrap().unwrap().to_vec()).unwrap();
    // the notes body holds one empty paragraph; the slide number field stays
    assert!(
        text.contains(r#"<p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody>"#),
        "{text}"
    );
}

/// A placeholder `id` of `ph` (its `p:ph` attributes), its `p:spPr` children `fill`, and its
/// paragraphs `body`.
fn placeholder(id: u32, ph: &str, fill: &str, body: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="P {id}"/><p:cNvSpPr/><p:nvPr><p:ph {ph}/></p:nvPr></p:nvSpPr><p:spPr>{fill}</p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody></p:sp>"#
    )
}

#[test]
fn empty_placeholders_go_but_an_empty_title_and_a_drawn_box_stay_and_are_said() {
    let start = base();
    let deck = Deck::read(start.clone()).unwrap();
    let first = deck.slides()[0].clone();
    let shapes = [
        placeholder(2, r#"type="title""#, "", "<a:p/>"),
        placeholder(3, r#"idx="1""#, "", "<a:p/>"),
        // whitespace only: a stray bullet, empty too
        placeholder(4, r#"type="body" idx="2""#, "", "<a:p><a:r><a:t> </a:t></a:r></a:p>"),
        placeholder(
            5,
            r#"idx="3""#,
            r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#,
            "<a:p/>",
        ),
        placeholder(6, r#"idx="4""#, r#"<a:ln><a:noFill/></a:ln>"#, "<a:p/>"),
        placeholder(7, r#"idx="5""#, "", "<a:p><a:r><a:t>Kept</a:t></a:r></a:p>"),
        placeholder(8, r#"type="dt" idx="10""#, "", "<a:p/>"),
    ]
    .concat();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let start = start.with_bytes(&first.part, Arc::from(xml.into_bytes()));
    let s = first.id;
    let (reply, after) = step(
        &start,
        "ppt_manage_slides",
        &json!({"doc": "d1", "action": "delete_empty_placeholders", "slide": format!("s:{s}")}),
    );
    let reply = reply.unwrap();
    assert_eq!(
        reply["data"],
        json!({"slide": format!("s:{s}"), "deleted": [format!("{s}.3"), format!("{s}.4"), format!("{s}.6")],
               "empty_title": [format!("{s}.2")], "kept_drawn": [format!("{s}.5")]}),
        "{reply:#}"
    );
    assert_eq!(reply["removed"], reply["data"]["deleted"]);
    assert_eq!(
        reply["summary"],
        format!(
            "Deleted 3 empty placeholder(s) on s:{s}; kept the empty title {s}.2: fill it; kept {s}.5: its fill or \
             outline is drawn; delete it with ppt_arrange if the box should go"
        )
    );
    let text = String::from_utf8(after.read(&first.part).unwrap().unwrap().to_vec()).unwrap();
    for gone in ["P 3", "P 4", "P 6"] {
        assert!(!text.contains(&format!(r#"name="{gone}""#)), "{text}");
    }
    for kept in ["P 2", "P 5", "P 7", "P 8"] {
        assert!(text.contains(&format!(r#"name="{kept}""#)), "{text}");
    }
    // nothing left to delete: a no-op, not an error (tool-design rule 3)
    let (again, _) = step(
        &after,
        "ppt_manage_slides",
        &json!({"doc": "d1", "action": "delete_empty_placeholders", "slide": format!("s:{s}")}),
    );
    assert_eq!(again.unwrap()["data"]["deleted"], json!([]));
}

/// 0.1's `layout_decks.build` with one empty slide on its first layout: the round-7 layouts
/// (`la`), and test_set_layout's FOLLOW layouts (`follow`).
const LAYOUT_DECKS: [(&str, &[u8]); 2] = [
    ("la", include_bytes!("layout-la.pptx")),
    ("follow", include_bytes!("layout-follow.pptx")),
];
/// 0.1.27's `ppt_manage_slides set_layout` on the round-7 decks of its test_set_layout.py
/// (ph4-t2/t5c1b/ref/ref_layout.py): each case's base deck and the parts it changed, its steps
/// and replies, and the parts the steps changed.
const LAYOUT_REFERENCE: &str = include_str!("layout-0.1.json");

/// A PNG's header only, `width` by `height` pixels, with a `pHYs` of `dpi` where given: what
/// the layout change reads of a picture (its CRCs are not read).
fn png_header(width: u32, height: u32, dpi: Option<f64>) -> Vec<u8> {
    let chunk = |tag: &[u8], data: &[u8]| -> Vec<u8> {
        let mut out = u32::try_from(data.len()).unwrap().to_be_bytes().to_vec();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        out.extend_from_slice(&[0; 4]);
        out
    };
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = width.to_be_bytes().to_vec();
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    out.extend(chunk(b"IHDR", &header));
    if let Some(dpi) = dpi {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let per_metre = (dpi / 0.0254).round_ties_even() as u32;
        let mut density = per_metre.to_be_bytes().to_vec();
        density.extend_from_slice(&per_metre.to_be_bytes());
        density.push(1);
        out.extend(chunk(b"pHYs", &density));
    }
    out.extend(chunk(b"IEND", b""));
    out
}

/// The reference case's input: its base deck with its parts.
fn layout_case(case: &Value) -> Package {
    let base = LAYOUT_DECKS.iter().find(|(k, _)| *k == case["base"]).unwrap().1;
    let mut package = Package::open(Arc::from(base), &Limits::default()).unwrap();
    for (part, content) in case["input"]["parts"].as_object().unwrap() {
        let bytes = if let Some(text) = content["text"].as_str() {
            text.as_bytes().to_vec()
        } else if let Some(entries) = content["append"].as_str() {
            let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
            text.replacen("</Types>", &format!("{entries}</Types>"), 1).into_bytes()
        } else {
            let spec = content["png"].as_array().unwrap();
            let number = |k: usize| u32::try_from(spec[k].as_u64().unwrap()).unwrap();
            png_header(number(0), number(1), spec[2].as_f64())
        };
        package = package.with_bytes(part, Arc::from(bytes));
    }
    for part in case["input"]["removed"].as_array().unwrap() {
        package = package.without(part.as_str().unwrap()).unwrap();
    }
    package
}

#[test]
fn a_slide_is_put_on_another_layout_as_0_1_puts_it() {
    let cases: Vec<Value> = serde_json::from_str(LAYOUT_REFERENCE).unwrap();
    assert_eq!(cases.len(), 106);
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let start = layout_case(&case);
        let package = replayed(name, &start, &case);
        parts_as_0_1_left_them(name, &start, &package, &case["parts"]);
    }
}

/// 0.1.27's `ppt_manage_slides import` (ph4-t2/t5c2/ref/ref_import.py, after 0.1's
/// test_import_slide.py): its made-up decks (a report deck, a deck of samples from the same
/// template, a plain new deck, one whose master has another name and colours, a report deck
/// with another accent), each case's steps and replies, and the parts the steps
/// changed in the target deck.
const IMPORT_REFERENCE: &str = include_str!("import-0.1.json");
const IMPORT_DECKS: [(&str, &[u8]); 5] = [
    ("report", include_bytes!("import-report.pptx")),
    ("samples", include_bytes!("import-samples.pptx")),
    ("plain", include_bytes!("import-plain.pptx")),
    ("other", include_bytes!("import-other.pptx")),
    ("themed", include_bytes!("import-themed.pptx")),
];

fn import_deck(name: &str) -> Package {
    let bytes = IMPORT_DECKS.iter().find(|(k, _)| *k == name).unwrap().1;
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

#[test]
fn a_slide_of_another_deck_is_imported_as_0_1_imports_it() {
    let cases: Vec<Value> = serde_json::from_str(IMPORT_REFERENCE).unwrap();
    assert_eq!(cases.len(), 22);
    let samples = vec![("d2".to_owned(), Deck::read(import_deck("samples")).unwrap())];
    let source_before = import_deck("samples").save().unwrap();
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let start = import_deck(case["target"].as_str().unwrap());
        let package = replayed_with(name, &start, &case, crate::call::DeckOthers::new(&samples));
        // (main's ruling follow-own-colours-2026-12-24: the copy records its sample's colours)
        parts_as_0_1_left_them(name, &start, &forgetting(&package), &case["parts"]);
    }
    // the source is only read
    assert_eq!(samples[0].1.package().save().unwrap(), source_before);
}

#[test]
fn an_open_document_that_is_not_a_deck_is_refused_as_a_source() {
    let (reply, _) = step_with(
        &import_deck("report"),
        "ppt_manage_slides",
        &json!({"doc": "d1", "action": "import", "source_doc": "d3", "slide": "s:256"}),
        crate::call::DeckOthers::NONE,
    );
    let error = reply.unwrap_err();
    assert_eq!(
        (error.message(), error.field()),
        ("d3 is not an open deck", Some("source_doc"))
    );
}

/// 0.1.27's `ppt_draft_slides` on made-up decks after its tests/test_outline.py and
/// test_tools.py (ph4-t2/t5c3/ref/ref_draft.py): a new deck, one whose layouts have Dutch
/// names, one with two slides and notes; each case's steps and replies, and the parts the
/// steps changed; the session's blobs b1 and b2 ([`test_blobs`]).
const DRAFT_REFERENCE: &str = include_str!("draft-0.1.json");
const DRAFT_DECKS: [(&str, &[u8]); 3] = [
    ("new", include_bytes!("draft-new.pptx")),
    ("dutch", include_bytes!("draft-dutch.pptx")),
    ("noted", include_bytes!("draft-noted.pptx")),
];

fn draft_deck(name: &str) -> Package {
    let bytes = DRAFT_DECKS.iter().find(|(k, _)| *k == name).unwrap().1;
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

#[test]
fn slides_are_drafted_from_an_outline_as_0_1_drafts_them() {
    let cases: Vec<Value> = serde_json::from_str(DRAFT_REFERENCE).unwrap();
    assert_eq!(cases.len(), 35);
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let start = draft_deck(case["deck"].as_str().unwrap());
        let package = replayed(name, &start, &case);
        parts_as_0_1_left_them(name, &start, &package, &case["parts"]);
    }
}

#[test]
fn an_outline_without_a_heading_first_is_refused_with_one_that_works() {
    let (reply, _) = step(
        &draft_deck("new"),
        "ppt_draft_slides",
        &json!({"doc": "d1", "markdown": "Text first\n\n# Then a slide\n"}),
    );
    let error = reply.unwrap_err();
    assert_eq!(
        error.message(),
        "an outline starts with a '#' heading: each slide is one"
    );
    // rule 2: the way out is an outline that starts as one must
    let options = error.way_out().map(|w| w.valid_options().to_vec()).unwrap_or_default();
    assert_eq!(options, [json!("# Title\n\n- a point")]);
}

#[test]
fn a_picture_naming_no_image_blob_is_refused_with_the_images_there_are() {
    let (reply, after) = step(
        &draft_deck("new"),
        "ppt_draft_slides",
        &json!({"doc": "d1", "markdown": "# Picture\n\n![x](missing.png)\n"}),
    );
    let error = reply.unwrap_err();
    assert!(error.message().starts_with("cannot read the image 'missing.png'"));
    // rule 2: the image blobs there are, and the call to send again with one of them
    let way_out = error.way_out().unwrap();
    assert_eq!(
        way_out.valid_options(),
        [json!("b1 (marker.png)"), json!("b2 (orange.png)")]
    );
    let again = way_out.try_call().unwrap();
    assert_eq!(
        (again.tool.as_str(), again.fill.as_slice()),
        ("ppt_draft_slides", ["markdown".to_owned()].as_slice())
    );
    assert!(after.part_names().iter().all(|n| !n.starts_with("ppt/slides/")));
}

/// 0.1.27's `ppt_edit_master` (every action) and `ppt_set_theme` on made-up decks after
/// its tests' `template` (test_masters.py) and `run_deck` (test_layout_placeholders.py)
/// (ph4-t2/t5d1/ref/ref_master.py), at the harness's call date. Not 0.1's: the content areas, which end above the
/// master's legal line (decision template-text-covered-2026-12-29).
const MASTER_REFERENCE: &str = include_str!("master-0.1.json");
const MASTER_DECKS: [(&str, &[u8]); 2] = [
    ("template", include_bytes!("master-template.pptx")),
    ("run", include_bytes!("master-run.pptx")),
];

#[test]
fn masters_layouts_and_the_theme_are_edited_as_0_1_edits_them() {
    let cases: Vec<Value> = serde_json::from_str(MASTER_REFERENCE).unwrap();
    assert_eq!(cases.len(), 112);
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let bytes = MASTER_DECKS.iter().find(|(k, _)| *k == case["deck"]).unwrap().1;
        let start = Package::open(Arc::from(bytes), &Limits::default()).unwrap();
        let package = replayed(name, &start, &case);
        parts_as_0_1_left_them(name, &start, &package, &case["parts"]);
    }
}

#[test]
fn a_prompt_on_a_slide_is_refused_with_a_layout_placeholder_to_take() {
    // 0.1 failed here (an internal error: a slide has no `kind`); the refusal says what it is
    let deck = Package::open(Arc::from(MASTER_DECKS[0].1), &Limits::default()).unwrap();
    let (reply, _) = step(
        &deck,
        "ppt_edit_master",
        &json!({"doc": "d1", "action": "set_prompt", "target": "257.2", "text": "x"}),
    );
    let error = reply.unwrap_err();
    assert_eq!(
        error.message(),
        "257.2: a prompt belongs to a layout's placeholder; this is on a slide"
    );
    assert_eq!(error.code().as_str(), "invalid_arguments");
    assert!(error.way_out().is_some());
}

/// The call a refusal's way out offers (rule 2).
fn retry_of(error: &ToolError) -> Map<String, Value> {
    error.way_out().and_then(|w| w.try_call()).unwrap().arguments.clone()
}

#[test]
fn a_layout_in_use_or_a_taken_name_is_refused_with_a_call_that_works() {
    let deck = Package::open(Arc::from(MASTER_DECKS[0].1), &Limits::default()).unwrap();
    let delete = json!({"doc": "d1", "action": "delete_layout", "target": "L2"});
    let error = step(&deck, "ppt_edit_master", &delete).0.unwrap_err();
    let retry = retry_of(&error);
    assert_eq!(retry["reassign_to"], json!("L1"));
    let (moved, after) = step(&deck, "ppt_edit_master", &Value::Object(retry));
    assert_eq!(moved.unwrap()["data"]["moved"], json!(["s:257", "s:258"]));
    assert!(!after.has_part("ppt/slideLayouts/slideLayout2.xml"));

    let taken = json!({"doc": "d1", "action": "duplicate_layout", "target": "L2", "text": "Blank"});
    let retry = retry_of(&step(&deck, "ppt_edit_master", &taken).0.unwrap_err());
    assert_eq!(retry["text"], json!("1_Blank"));
    let (copy, _) = step(&deck, "ppt_edit_master", &Value::Object(retry));
    assert_eq!(copy.unwrap()["summary"], json!("Duplicated L2 as L12 '1_Blank'"));
}

#[test]
fn a_theme_colour_that_is_no_rgb_is_refused_with_one_that_is() {
    let deck = Package::open(Arc::from(MASTER_DECKS[0].1), &Limits::default()).unwrap();
    let given = json!({"doc": "d1", "colors": [{"slot": "tx2", "hex": "navy"}]});
    let retry = retry_of(&step(&deck, "ppt_set_theme", &given).0.unwrap_err());
    let (done, _) = step(&deck, "ppt_set_theme", &Value::Object(retry));
    assert_eq!(done.unwrap()["data"]["colors"]["tx2"], json!("#1F4E79"));
}
