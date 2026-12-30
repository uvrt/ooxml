//! `ppt_add_svg`'s groups that place their children (`display: flex` and `grid`) through a host
//! (made-up drawings): boxes that follow their text, equal gaps in the file, panels, and what the
//! reply says of a group too small.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_add_svg::{add, lines, made, row, slide, slides, svg};
use crate::slides_host::session;
use crate::slides_tiles::{ok, DECK};
use ooxml_host::HostSession;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const ROOMS: &str =
    "Every room is open, clean and equipped with a screen, a table for six people and a telephone, and \
                     no one has to ask for a key before nine.";
const RULES: &str = "Nobody wrote down who goes first.";
const GERMAN: &str = "Die Geschwindigkeitsbegrenzung auf der Donaubrücke gilt auch für Straßenbahnen, und die \
                      Verkehrsüberwachung misst sie jede Nacht.";
const FRENCH: &str = "L’été dernier, « la rivière » a débordé : les élèves ont dû traverser à pied, où l’eau \
                      était la plus basse.";

type Drawing = (&'static str, String);

fn text(size: u32, more: &str, text: &str) -> String {
    format!("<text font-size='{size}' {more}>{text}</text>")
}

fn head(words: &str) -> String {
    text(14, "font-weight='bold'", words)
}

fn body(words: &str) -> String {
    text(12, "", words)
}

fn card(n: usize, words: &str) -> String {
    format!(
        "<g id='card{n}' style='display:flex; flex-direction:column; gap:6px; padding:14px; background:#EEF2F7; \
         border:1px solid #9AA8BC; border-radius:8px'>{}{}</g>",
        head(&format!("Card {n}")),
        body(words)
    )
}

fn column(more: &str, inner: &str) -> String {
    format!("<g style='display:flex; flex-direction:column; gap:6px; {more}'>{inner}</g>")
}

/// The drawings: each a name and what is in it.
fn drawings() -> Vec<Drawing> {
    [columns(), steps(), words()].concat()
}

fn columns() -> Vec<Drawing> {
    let rooms = format!(
        "{}{}{}{}",
        head("Rooms"),
        body(ROOMS),
        text(14, "id='rules' font-weight='bold' style='margin-top:12px'", "Rules"),
        body(RULES)
    );
    vec![
        (
            "floors",
            format!(
                "<g id='floors' transform='translate(40 60)' style='display:flex; gap:24px'>{}{}</g>",
                column("width:260px", &rooms),
                column("width:260px", &(head("Garden") + &body(RULES)))
            ),
        ),
        (
            "unequal columns",
            format!(
                "<g id='row' transform='translate(60 80)' style='display:flex; gap:20px; width:840px'>{}{}{}</g>",
                card(1, ROOMS).replace("padding:14px", "padding:14px; flex:1"),
                card(2, RULES).replace("padding:14px", "padding:14px; flex:1"),
                card(3, "Short.").replace("padding:14px", "padding:14px; flex:1")
            ),
        ),
        (
            "grid of cards",
            format!(
                "<g id='grid' transform='translate(60 60)' style='display:grid; grid-template-columns:repeat(3,1fr); \
                 gap:16px; width:840px'>{}</g>",
                [ROOMS, RULES, "Short.", RULES, GERMAN, RULES]
                    .iter()
                    .enumerate()
                    .map(|(n, t)| card(n + 1, t))
                    .collect::<String>()
            ),
        ),
    ]
}

fn steps() -> Vec<Drawing> {
    let step = |year: &str, t: &str, last: bool| {
        let line = if last {
            ""
        } else {
            "<rect height='2' fill='#9AA8BC' style='flex:1'/>"
        };
        format!(
            "<g style='display:flex; flex-direction:column; gap:8px; flex:1'><g style='display:flex; \
             align-items:center'><circle r='7' fill='var(--accent1)'/>{line}</g>{}{}</g>",
            head(year),
            text(12, "style='width:90%'", t)
        )
    };
    vec![
        (
            "timeline",
            format!(
                "<g id='time' transform='translate(60 200)' style='display:flex; width:840px'>{}{}{}</g>",
                step("2019", RULES, false),
                step("2022", "The first tram crosses the river on a morning in May.", false),
                step("2026", "All of it is open.", true)
            ),
        ),
        (
            "nested",
            format!(
                "<g id='outer' transform='translate(60 60)' style='display:flex; flex-direction:column; gap:16px; \
                 width:600px; padding:20px; background:var(--accent1)'><g style='display:flex; \
                 justify-content:space-between; align-items:baseline'><text font-size='28' \
                 fill='white'>42 %</text><text font-size='12' fill='white'>of all trips</text></g><g \
                 style='display:flex; gap:12px; align-items:center'><g><circle cx='14' cy='14' r='14' \
                 fill='white'/><text x='14' y='19' font-size='14' text-anchor='middle'>1</text></g><text \
                 font-size='12' fill='white'>{ROOMS}</text></g><g style='display:flex; gap:12px'>{}{}</g></g>",
                card(1, RULES).replace("padding:14px", "padding:14px; flex:1"),
                card(2, RULES).replace("padding:14px", "padding:14px; flex:2")
            ),
        ),
    ]
}

fn words() -> Vec<Drawing> {
    vec![
        (
            "too large",
            format!(
                "<g id='small' transform='translate(60 60)' style='display:flex; flex-direction:column; gap:6px; \
                 width:180px; height:90px; padding:10px; background:#FCE8E6'>{}{}</g>",
                head("Rooms"),
                body(ROOMS)
            ),
        ),
        (
            "too long for its cell",
            format!(
                "<g id='narrow' transform='translate(60 60)' style='display:flex; gap:10px; width:220px'>{}{}</g>",
                text(20, "style='flex:1'", "Geschwindigkeitsbegrenzung"),
                text(20, "style='flex:1'", "Verkehrsüberwachung")
            ),
        ),
        (
            "German and French",
            format!(
                "<g id='words' transform='translate(60 60)' style='display:grid; grid-template-columns:1fr 1fr; \
                 gap:24px; width:520px'>{}{}{}{}</g>",
                head("Verkehr"),
                head("Été"),
                body(GERMAN),
                body(FRENCH)
            ),
        ),
        (
            "faces and a turn",
            format!(
                "<g id='turned' transform='translate(200 80) rotate(12)' font-family='+mj-lt, Georgia' \
                 style='display:flex; flex-direction:column; gap:8px; width:300px; padding:16px; \
                 border:2px dashed var(--accent2); text-align:center'>{}<line x2='100%' stroke='var(--accent2)'/>{}</g>",
                head("The deck's heading face"),
                body(ROOMS)
            ),
        ),
    ]
}

/// Two more, as a slide is made of them: five rows of a number and its text over all of the slide,
/// and cards whose last line stands at the foot.
fn whole_slides() -> Vec<Drawing> {
    let row = |n: usize| {
        format!(
            "<g id='row{n}' style='display:flex; gap:20px; align-items:center'><g><circle cx='22' cy='22' r='22' \
             fill='var(--accent1)'/><text x='22' y='28' font-size='18' font-weight='bold' text-anchor='middle' \
             fill='white'>{n}</text></g><text font-size='16' style='flex:1'>{ROOMS} {RULES}</text></g>"
        )
    };
    let card = |n: usize, text: &str| {
        format!(
            "<g id='card{n}' style='display:flex; flex-direction:column; gap:8px; flex:1; padding:18px; \
             background:#EEF2F7; border-radius:10px'><text font-size='18' font-weight='bold'>Card {n}</text><text \
             font-size='14'>{text}</text><text id='foot{n}' font-size='12' fill='var(--accent1)' \
             style='margin-top:auto'>Read more</text></g>"
        )
    };
    vec![
        (
            "five rows",
            format!(
                "<text x='60' y='70' font-size='28' font-weight='bold'>Five things to know</text><g id='rows' \
                 transform='translate(60 100)' style='display:flex; flex-direction:column; \
                 justify-content:space-between; width:840px; height:380px'>{}</g>",
                (1..=5).map(row).collect::<String>()
            ),
        ),
        (
            "cards with a foot",
            format!(
                "<g id='cards' transform='translate(60 120)' style='display:flex; gap:24px; width:840px; \
                 height:260px'>{}{}{}</g>",
                card(1, ROOMS),
                card(2, RULES),
                card(3, GERMAN)
            ),
        ),
    ]
}

/// Every group is drawn; with `OOXML_SVG_OUT` as PNGs with the replies, and the deck.
#[test]
fn each_group_is_made() {
    let fonts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    let raster = ooxml_slides_render::SlideRaster::folders(&[fonts], false);
    let kept = std::env::var_os("OOXML_SVG_OUT").map(PathBuf::from);
    let s = session(DECK);
    let all: Vec<_> = drawings().into_iter().chain(whole_slides()).collect();
    let mut replies = Vec::new();
    for (name, inner) in &all {
        ok(&s, "ppt_add_slide", json!({"doc": "d1", "layout": "Blank", "ref": "s"}));
        let reply = add(&s, &svg(inner), json!({}));
        assert_eq!(reply["ok"], json!(true), "{name}: {reply:#}");
        replies.push(reply);
    }
    let pictures = slides(&s);
    let pictures = &pictures[pictures.len() - all.len()..];
    for (((name, _), picture), reply) in all.iter().zip(pictures).zip(replies) {
        if let Some(folder) = &kept {
            let png = raster.png(picture, ooxml_raster::Fit::Width(960)).unwrap();
            std::fs::write(folder.join(format!("{name}.png")), png).unwrap();
            std::fs::write(folder.join(format!("{name}.json")), format!("{reply:#}")).unwrap();
        }
    }
}

/// Each shape's place and size in the file, EMU, by its id.
fn frames(s: &HostSession) -> HashMap<String, [i64; 4]> {
    let xml = slide(s);
    let value = |from: &str, name: &str| -> i64 {
        let at = from.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
        from[at..].split('"').next().unwrap().parse().unwrap()
    };
    let mut out = HashMap::new();
    for shape in xml.split("<p:cNvPr ").skip(1) {
        let id = shape.split("id=\"").nth(1).unwrap().split('"').next().unwrap();
        if let Some(place) = shape.find("<a:off ").map(|at| &shape[at..]) {
            out.insert(id.to_owned(), ["x", "y", "cx", "cy"].map(|name| value(place, name)));
        }
    }
    out
}

/// The box in the file of the shape a row of the reply is of.
fn frame(all: &HashMap<String, [i64; 4]>, row: &Value) -> [i64; 4] {
    all[row[1].as_str().unwrap().split('.').nth(1).unwrap()]
}

pub fn drawing(name: &str) -> String {
    let all = drawings().into_iter().chain(whole_slides());
    all.into_iter().find(|(n, _)| *n == name).unwrap().1
}

/// Every row of the reply says where its shape is in the file.
#[test]
fn the_reply_says_where_each_shape_is() {
    for (name, inner) in drawings().into_iter().chain(whole_slides()) {
        let (s, reply) = made(&inner);
        let all = frames(&s);
        for row in reply["data"]["made"].as_array().unwrap() {
            // (a line's row is the box round it, a file has a turned one's before its turn)
            if row[2] == "line" || row[2] == "group" && name == "faces and a turn" {
                continue;
            }
            for (said, own) in row[3].as_array().unwrap().iter().zip(frame(&all, row)) {
                let own = own as f64 / 12_700.0;
                assert!((said.as_f64().unwrap() - own).abs() <= 0.051, "{name}: {row} {own}");
            }
        }
    }
}

/// A heading stands under however many lines the text before it takes, and `check` finds
/// nothing wrong.
#[test]
fn a_heading_follows_a_text_of_three_lines() {
    let inner = drawing("floors");
    let (s, reply) = made(&inner);
    assert_eq!(lines(&reply, "Every room is open, clea\u{2026}"), 3);
    let (all, own) = (frames(&s), |name: &str| row(&reply, name));
    let text = frame(&all, own("Every room is open, clea\u{2026}"));
    let next = frame(&all, own("$rules"));
    // (the gap and the margin)
    assert_eq!(next[1] - text[1] - text[3], 18 * 12_700);
    let checked = ok(&s, "check", json!({"doc": "d1"}));
    assert_eq!(checked["data"]["collisions"], json!([]), "{checked:#}");
    // in larger letters it takes more lines, and the heading is lower by them
    let larger = inner.replace("font-size='12'", "font-size='15'");
    let (s, reply) = made(&larger);
    let all = frames(&s);
    let text = frame(&all, row(&reply, "Every room is open, clea\u{2026}"));
    assert_eq!(frame(&all, row(&reply, "$rules"))[1] - text[1] - text[3], 18 * 12_700);
}

/// A text placed by its group and one set by its baseline are the same text box.
#[test]
fn a_placed_text_is_one_set_at_its_baseline() {
    let text = |at: &str| format!("<text id='t' {at} font-size='14' style='inline-size:200px'>{ROOMS}</text>");
    let (s, reply) = made(&format!(
        "<g transform='translate(50 90)' style='display:flex'>{}</g>",
        text("")
    ));
    let placed = frame(&frames(&s), row(&reply, "$t"));
    assert_eq!(placed[..3], [50 * 12_700, 90 * 12_700, 200 * 12_700]);
    let (s, reply) = made(&text("x='50' y='100'"));
    let set = frame(&frames(&s), row(&reply, "$t"));
    // where a typed text's box begins above its baseline, the placed one's first baseline is below its top
    let baseline = 90.0 + 100.0 - set[1] as f64 / 12_700.0;
    let (s, reply) = made(&text(&format!("x='50' y='{baseline}'")));
    let same = frame(&frames(&s), row(&reply, "$t"));
    assert!(
        same.iter().zip(placed).all(|(a, b)| (a - b).abs() <= 1),
        "{same:?} {placed:?}"
    );
}

/// Gaps that are equal are equal in the file, whatever the shares come to, and so are the widths.
#[test]
fn equal_gaps_are_equal_in_the_file() {
    let card = |n: usize| format!("<g id='c{n}' style='display:flex; flex:1; background:#ddd'><text>{n}</text></g>");
    for (count, more) in [
        (3, "gap:10px; width:500px"),
        (7, "gap:3.3px; width:611.7px"),
        (6, "gap:1em; width:77%"),
        (
            3,
            "display:grid; grid-template-columns:repeat(3,1fr); gap:7.77px; width:400px",
        ),
    ] {
        let cards: String = (0..count).map(card).collect();
        let (s, reply) = made(&format!(
            "<g transform='translate(33.333 41.1)' style='display:flex; {more}'>{cards}</g>"
        ));
        let all = frames(&s);
        let own: Vec<[i64; 4]> = (0..count)
            .map(|n| frame(&all, row(&reply, &format!("$c{n}"))))
            .collect();
        let gaps: Vec<i64> = own.windows(2).map(|p| p[1][0] - p[0][0] - p[0][2]).collect();
        assert!(gaps.iter().all(|g| *g == gaps[0]), "{more}: {gaps:?}");
        assert!(own.iter().all(|f| f[2] == own[0][2]), "{more}: {own:?}");
    }
    let (s, reply) = made(&drawing("five rows"));
    let all = frames(&s);
    let own: Vec<[i64; 4]> = (1..=5).map(|n| frame(&all, row(&reply, &format!("$row{n}")))).collect();
    let gaps: Vec<i64> = own.windows(2).map(|p| p[1][1] - p[0][1] - p[0][3]).collect();
    assert!(gaps.iter().all(|g| *g == gaps[0]), "{gaps:?}");
    let (s, reply) = made(&drawing("cards with a foot"));
    let all = frames(&s);
    let foot = |n: usize| frame(&all, row(&reply, &format!("$foot{n}")));
    assert!(
        (1..=3).all(|n| foot(n)[1] + foot(n)[3] == 362 * 12_700),
        "{:?}",
        foot(1)
    );
}

/// A group too small is told with what it needs; one with room for all is not.
#[test]
fn a_group_too_small_says_what_it_needs() {
    let (_, reply) = made(&drawing("too large"));
    let told = &reply["data"]["overflow"];
    assert_eq!(told[0]["group"], "$small");
    assert_eq!(told[0]["has"], json!([180, 90]));
    assert!(told[0]["needs"][1].as_f64().unwrap() > 100.0, "{told}");
    // given what it needs it is told no more
    let height = told[0]["needs"][1].as_f64().unwrap().ceil();
    let (_, reply) = made(&drawing("too large").replace("height:90px", &format!("height:{height}px")));
    assert_eq!(
        (&reply["data"]["overflow"], &reply["data"]["edges"]),
        (&Value::Null, &Value::Null)
    );
    let (_, reply) = made(&drawing("too long for its cell"));
    assert_eq!(reply["data"]["overflow"][0]["has"][0], 220, "{reply:#}");
    // without an id it goes by its element, at the slide's edge
    let (_, reply) = made(&format!(
        "<g transform='translate(860 500)' style='display:flex'><text font-size='12'>{ROOMS}</text></g>"
    ));
    assert_eq!(reply["data"]["overflow"][0]["group"], "g 1", "{reply:#}");
    assert_eq!(reply["data"]["overflow"][0]["has"], json!([100, 40]));
    // a word longer than a slide can have anything is told, though its text wraps at 10,000 points
    let word = "a".repeat(2100);
    let (_, reply) = made(&format!(
        "<g style='display:flex; width:300px'><text font-size='16'>{word} bb</text></g>"
    ));
    assert_eq!(reply["data"]["made"][0][3][2], 10_000, "{reply:#}");
    assert!(
        reply["data"]["overflow"][0]["needs"][0].as_f64().unwrap() > 15_000.0,
        "{reply:#}"
    );
    assert!(
        reply["checks"]["off_slide"][0]["past"].as_f64().unwrap() > 9_000.0,
        "{reply:#}"
    );
}

/// A typed text under placed ones is a collision the same call tells, and the reply says it stayed.
#[test]
fn a_typed_child_under_a_placed_one_is_told() {
    let (_, reply) = made(&format!(
        "<g transform='translate(60 60)' style='display:flex; width:300px'><text x='4' y='14' font-size='14'>Typed \
         words here</text><text font-size='14'>{ROOMS}</text></g>"
    ));
    assert_eq!(reply["checks"]["collisions"][0]["detail"], "text", "{reply:#}");
    let told = reply["data"]["approximated"].as_object().unwrap();
    assert!(told.keys().any(|k| k.contains("a place of their own")), "{told:?}");
}

/// One undo step, ids that are refs, and words centred in their panel are the panel's.
#[test]
fn a_group_is_edited_as_any_other_shapes() {
    let pill = "<g id='pill' transform='translate(60 60)' style='display:flex; align-items:center; \
                justify-content:center; width:120px; height:40px; background:var(--accent1); border-radius:20px'>\
                <text font-size='14' fill='white'>Open</text></g>";
    let (s, reply) = made(pill);
    assert_eq!(reply["created"].as_array().unwrap().len(), 1, "{reply:#}");
    assert_eq!(row(&reply, "$pill")[2], "roundRect");
    ok(
        &s,
        "ppt_set_shape",
        json!({"doc": "d1", "items": [{"target": "$pill", "fill": "accent2"}]}),
    );
    ok(&s, "undo", json!({"doc": "d1"}));
    ok(&s, "undo", json!({"doc": "d1"}));
    assert!(!slide(&s).contains("name=\"pill\""));
}

/// Two hundred texts in nested groups take about as long as the same drawing typed: with
/// `OOXML_SVG_OUT` the times are kept.
#[test]
fn a_large_drawing_is_laid_out_at_once() {
    let text = "<text font-size='6'>Rain falls on the meadow</text>";
    let stack = |inner: String| format!("<g style='display:flex; flex-direction:column; gap:1px'>{inner}</g>");
    let cell = stack(stack(text.repeat(2)) + &stack(text.repeat(3)));
    let grid = format!(
        "<g transform='translate(20 20)' style='display:flex; gap:6px; width:920px'>{}</g>",
        stack(cell.repeat(5)).repeat(8)
    );
    let typed: String = (0..200)
        .map(|n| {
            format!(
                "<text x='{}' y='{}' font-size='6'>Rain falls on the meadow</text>",
                20 + n / 25 * 115,
                30 + n % 25 * 8
            )
        })
        .collect();
    let time = |inner: &str| {
        let (s, _) = made("<rect width='1' height='1'/>");
        let begun = std::time::Instant::now();
        let reply = add(&s, &svg(inner), json!({}));
        assert_eq!(reply["created"].as_array().unwrap().len(), 200, "{reply:#}");
        begun.elapsed().as_secs_f64()
    };
    let (typed, placed) = (time(&typed), time(&grid));
    if let Some(folder) = std::env::var_os("OOXML_SVG_OUT").map(PathBuf::from) {
        std::fs::write(
            folder.join("times.txt"),
            format!("typed {typed:.2} s, placed {placed:.2} s\n"),
        )
        .unwrap();
    }
    // (the texts are laid out twice more; far more would be once per group)
    assert!(placed < 6.0 * typed + 1.0, "{typed} {placed}");
}
