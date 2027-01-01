//! Character spacing (`a:rPr@spc`) through a host and against PowerPoint
//! (`powerpoint/observations/text-spacing.json`, decision text-spacing-2026-12-25): lines break
//! where PowerPoint's do; `ppt_add_svg` writes `letter-spacing` as it; text edits, copies and a
//! followed sample keep it; and the same text with and without it in one deck is laid out
//! each as its own, in either order.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_add_svg::{add, lines, made, named, slide, svg};
use crate::slides_follow::{follow, ok, on, save, DECK};
use crate::slides_follow_boxes::{duplicate, local_ids};
use crate::slides_host::session;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_text::{wrap, DrawRun, Faces, Setting, Style};
use serde_json::{json, Value};
use std::sync::Arc;

/// The boxes of a quarter point's steps in which PowerPoint put a text on one line fewer are
/// ours, within a step.
#[test]
fn spaced_lines_break_where_powerpoint_breaks_them() {
    let observed: Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/text-spacing.json")).unwrap();
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let mut checked = 0;
    for (name, seen) in observed["wrap"].as_object().unwrap() {
        let spacing: f64 = name.split('@').nth(1).unwrap().parse().unwrap_or(0.0) / 100.0;
        for one in seen.as_array().unwrap().iter().skip(1) {
            let count = one["lines"].as_array().unwrap().len();
            let text: String = one["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l.as_str().unwrap())
                .collect();
            let run = DrawRun {
                text: &text,
                setting: Setting {
                    size: 24.0,
                    style: Style::REGULAR,
                    faces: Faces {
                        latin: Some("Calibri"),
                        ..Faces::default()
                    },
                    spacing: spacing / 0.75,
                    advances: ooxml_text::Advances::Eighths {
                        kerned: true,
                        stated: 24.0,
                    },
                },
                hanging: ooxml_text::script::HangingMarks::None,
            };
            let from = one["from"].as_f64().unwrap();
            let lines = |width: f64| wrap(&[run], width / 0.75, &measure).len();
            assert_eq!(
                (lines(from + 0.3), lines(from - 0.55)),
                (count, count + 1),
                "{name} {from}"
            );
            checked += 1;
        }
    }
    assert!(checked >= 6, "{checked}");
}

/// The `spc` of each run of the shape `name`, in order.
fn spacings(xml: &str, name: &str) -> Vec<Option<i64>> {
    let runs = named(xml, name).split("<a:rPr").skip(1);
    runs.map(|r| {
        let tag = r.split('>').next().unwrap();
        let value = tag.split(" spc=\"").nth(1)?;
        value.split('"').next().unwrap().parse().ok()
    })
    .collect()
}

/// A length in the units of the element that says it, inherited as the length it comes to
/// (CSS), times the drawing's scale; 0 and `normal` say nothing in the file.
#[test]
fn an_svgs_letter_spacing_is_the_runs() {
    let of = |inner: &str| {
        let (s, reply) = made(inner);
        assert!(!reply.to_string().contains("letter-spacing"), "{reply:#}");
        spacings(&slide(&s), "t")
    };
    let text = |more: &str| {
        of(&format!(
            "<text id='t' x='20' y='90' font-size='20' {more}>WORDS</text>"
        ))
    };
    assert_eq!(text("letter-spacing='2'"), [Some(200)]);
    assert_eq!(text("style='letter-spacing:0.08em'"), [Some(160)]);
    assert_eq!(text("letter-spacing='-.5px'"), [Some(-50)]);
    assert_eq!(text("letter-spacing='1.5pt'"), [Some(200)]);
    assert_eq!(text("letter-spacing='10%'"), [Some(200)]);
    assert_eq!(text("letter-spacing='normal'"), [None]);
    assert_eq!(text(""), [None]);
    let nested = "<g transform='scale(2)' font-size='10' letter-spacing='.1em'><text id='t' x='9' y='40' \
                  font-size='20'>One<tspan letter-spacing='0'>two</tspan><tspan font-size='30'>three</tspan></text></g>";
    assert_eq!(of(nested), [Some(200), None, Some(200)]);
    let (_, reply) = made("<text x='9' y='40' letter-spacing='wide'>a</text>");
    assert!(reply.to_string().contains("letter-spacing cannot be read"), "{reply:#}");
}

/// A spaced label in the middle of a card goes into it, as wide as its letters with their
/// spacing: one too wide for the card stays apart.
#[test]
fn a_spaced_label_is_as_wide_as_it_is_drawn() {
    let card = |spacing: f64| {
        let inner = format!(
            "<rect id='card' x='100' y='100' width='120' height='60' fill='#eee'/><text id='t' x='160' y='135' \
             text-anchor='middle' font-size='20' letter-spacing='{spacing}'>WATER</text>"
        );
        named(&slide(&made(&inner).0), "card").contains("WATER")
    };
    assert!(card(2.0) && !card(20.0));
}

/// The part of slide `id`.
fn part(s: &HostSession, id: u32) -> String {
    let deck = ooxml_slides::Deck::read(Package::open(Arc::from(save(s)), &Limits::default()).unwrap()).unwrap();
    let name = &deck.slide(id).unwrap().part;
    String::from_utf8(deck.package().read(name).unwrap().unwrap().to_vec()).unwrap()
}

/// The sample with a spaced heading, two copies of it; the heading's id.
fn deck() -> (HostSession, String) {
    let s = session(DECK);
    let heading = "<text id='head' x='40' y='500' font-size='20' letter-spacing='3'>RIVER</text>";
    let reply = ok(&s, "ppt_add_svg", json!({"slide": "s:258", "svg": svg(heading)}));
    let id = local_ids(&reply).remove(0);
    duplicate(&s, 2);
    (s, id)
}

#[test]
fn edits_and_copies_keep_the_spacing() {
    let (s, id) = deck();
    assert_eq!(spacings(&part(&s, 259), "head"), [Some(300)]);
    let text = |target: String, text: &str| {
        ok(&s, "ppt_set_text", json!({"items": [{"target": target, "text": text}]}));
    };
    text(on(259, &id), "LAKE");
    ok(
        &s,
        "ppt_format_text",
        json!({"items": [{"targets": [on(259, &id)], "bold": true}]}),
    );
    let after = part(&s, 259);
    assert_eq!(spacings(&after, "head"), [Some(300)]);
    assert!(named(&after, "head").contains("LAKE"), "{after}");
    ok(&s, "ppt_replace_text", json!({"find": "LAKE", "replace": "POND"}));
    let after = part(&s, 259);
    assert!(named(&after, "head").contains("POND"), "{after}");
    assert_eq!(spacings(&after, "head"), [Some(300)]);
    // the sample's heading moved: its copies' are made anew from it, spaced as it is
    ok(
        &s,
        "ppt_set_shape",
        json!({"items": [{"target": on(258, &id), "x": 80}]}),
    );
    let reply = follow(&s, json!({}));
    assert_eq!(reply["data"]["followed"], json!(2), "{reply:#}");
    for (copy, text) in [(259, "POND"), (260, "RIVER")] {
        let xml = part(&s, copy);
        assert_eq!(spacings(&xml, "head"), [Some(300)]);
        assert!(named(&xml, "head").contains(text) && named(&xml, "head").contains("x=\"1016000\""));
    }
}

/// The same words spaced and unspaced: what one is laid out to is not given to the other,
/// whichever is first.
#[test]
fn the_same_text_with_and_without_it_is_laid_out_apart() {
    let word = |id: &str, y: u32, spacing: u32| {
        format!(
            "<text id='{id}' x='40' y='{y}' font-size='20' style='inline-size:200px' \
             letter-spacing='{spacing}'>Water in the mill pond</text>"
        )
    };
    for spacings in [[0, 9], [9, 0]] {
        let (s, reply) = made(&format!(
            "{}{}",
            word("a", 60, spacings[0]),
            word("b", 200, spacings[1])
        ));
        let (a, b) = (lines(&reply, "$a"), lines(&reply, "$b"));
        assert_eq!(a < b, spacings[0] < spacings[1], "{a} {b}");
        // and again in the same session, where the first is kept laid out
        let again = add(&s, &svg(&word("c", 320, spacings[1])), json!({}));
        assert_eq!(lines(&again, "$c"), b);
    }
}
