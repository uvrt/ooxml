//! `ppt_add_svg` through a host (made-up drawings, `tests/data/svg`): each drawn as an SVG and
//! as the slide its shapes make, the two compared; and what single elements become.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use crate::slides_tiles::{ok, part, DECK};
use ooxml_host::{CallAs, HostSession};
use ooxml_opc::{Limits, Package};
use ooxml_session::DocId;
use ooxml_slides_render::SlideRaster;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A deck with a blank slide `$s` last.
fn host() -> HostSession {
    let s = session(DECK);
    ok(&s, "ppt_add_slide", json!({"doc": "d1", "layout": "Blank", "ref": "s"}));
    s
}

pub fn add(s: &HostSession, svg: &str, more: Value) -> Value {
    let mut arguments = json!({"doc": "d1", "slide": "$s", "svg": svg});
    for (key, value) in more.as_object().unwrap() {
        arguments[key] = value.clone();
    }
    call(s, "ppt_add_svg", arguments)
}

fn fixtures() -> Vec<(String, String)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/svg");
    let mut out: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).collect();
    out.sort();
    let read = |p: &PathBuf| {
        (
            p.file_stem().unwrap().to_string_lossy().into_owned(),
            std::fs::read_to_string(p).unwrap(),
        )
    };
    out.iter().map(read).collect()
}

/// `svg` 960 pixels wide on white.
fn drawn(raster: &SlideRaster, svg: &str) -> tiny_skia::Pixmap {
    let png = raster.png(svg, ooxml_raster::Fit::Width(960)).unwrap();
    let picture = tiny_skia::Pixmap::decode_png(&png).unwrap();
    let mut out = tiny_skia::Pixmap::new(960, 540).unwrap();
    out.fill(tiny_skia::Color::WHITE);
    let top = (540 - i32::try_from(picture.height()).unwrap()) / 2;
    let paint = tiny_skia::PixmapPaint::default();
    out.draw_pixmap(0, top, picture.as_ref(), &paint, tiny_skia::Transform::identity(), None);
    out
}

/// The share of 4 by 4 blocks whose mean colour differs by more than a tenth.
fn apart(a: &tiny_skia::Pixmap, b: &tiny_skia::Pixmap) -> f64 {
    let mean = |p: &tiny_skia::Pixmap, x: u32, y: u32| -> [f64; 3] {
        let mut sum = [0.0; 3];
        for (dx, dy) in (0..16).map(|n| (n % 4, n / 4)) {
            let c = p.pixel(x * 4 + dx, y * 4 + dy).unwrap();
            for (s, v) in sum.iter_mut().zip([c.red(), c.green(), c.blue()]) {
                *s += f64::from(v) / 16.0;
            }
        }
        sum
    };
    let mut off = 0;
    for (x, y) in (0..135).flat_map(|y| (0..240).map(move |x| (x, y))) {
        let (p, q) = (mean(a, x, y), mean(b, x, y));
        off += u32::from(p.iter().zip(q).any(|(p, q)| (p - q).abs() > 25.5));
    }
    f64::from(off) / (240.0 * 135.0)
}

/// The slides of `s`'s deck as SVG.
pub fn slides(s: &HostSession) -> Vec<String> {
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap().data;
    let deck = ooxml_slides::Deck::read(Package::open(Arc::from(saved), &Limits::default()).unwrap()).unwrap();
    ooxml_oracle::slides_svg::deck_svgs(&deck).unwrap()
}

/// What a drawing says that the rasteriser does not read, as this deck has it.
const PLAIN: [(&str, &str); 10] = [
    ("var(--accent1, #333)", "#156082"),
    ("var(--accent2, #333)", "#E97132"),
    ("var(--accent3, #333)", "#196B24"),
    ("var(--accent1)", "#156082"),
    ("var(--tx1)", "#000"),
    ("var(--tx2)", "#0E2841"),
    ("var(--panel)", "#F3F4F6"),
    ("var(--ink)", "#111827"),
    ("+mn-lt, Arial", "Arial"),
    ("Arial", "Arimo"),
];

/// How much of a drawing may differ, and why where it is more than a hundredth.
fn known(name: &str) -> f64 {
    match name {
        // its text names no face of this deck: it is in the theme's
        "kpi-row" => 0.015,
        // its marker is larger than PowerPoint's largest head; two lines a point lower in a pill
        "process-arrows" => 0.015,
        // its numbers go into their cards and stand in the cards' middle, three points lower
        "cards-numbers" => 0.015,
        _ => 0.01,
    }
}

/// Every drawing looks the same as a slide as it does as an SVG. `OOXML_SVG_OUT` keeps both as
/// PNGs, the slide below the SVG, with the deck and the replies.
#[test]
fn each_drawing_looks_the_same_on_its_slide() {
    let fonts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    let raster = SlideRaster::folders(&[fonts], false);
    let kept = std::env::var_os("OOXML_SVG_OUT").map(PathBuf::from);
    let s = session(DECK);
    let drawings = fixtures();
    let mut replies = Vec::new();
    for (name, svg) in &drawings {
        ok(&s, "ppt_add_slide", json!({"doc": "d1", "layout": "Blank", "ref": "s"}));
        let reply = add(&s, svg, json!({}));
        assert_eq!(reply["ok"], json!(true), "{name}: {reply:#}");
        replies.push(reply);
    }
    let mut made = slides(&s);
    let made = made.split_off(made.len() - drawings.len());
    let mut wrong = Vec::new();
    for (((name, svg), slide), reply) in drawings.into_iter().zip(made).zip(replies) {
        let plain = PLAIN.iter().fold(svg, |svg, (from, to)| svg.replace(from, to));
        let (own, made) = (drawn(&raster, &plain), drawn(&raster, &slide));
        let off = apart(&own, &made);
        if let Some(folder) = &kept {
            let mut both = tiny_skia::Pixmap::new(960, 1084).unwrap();
            let paint = tiny_skia::PixmapPaint::default();
            for (picture, top) in [(&own, 0), (&made, 544)] {
                both.draw_pixmap(0, top, picture.as_ref(), &paint, tiny_skia::Transform::identity(), None);
            }
            std::fs::write(folder.join(format!("{name}.png")), both.encode_png().unwrap()).unwrap();
            std::fs::write(folder.join(format!("{name}.json")), format!("{off:.4}\n{reply:#}")).unwrap();
        }
        if off > known(&name) {
            wrong.push(format!("{name}: {:.2} %", off * 100.0));
        }
    }
    if let Some(folder) = &kept {
        let doc = s.save(&DocId::parse("d1").unwrap()).unwrap().data;
        std::fs::write(folder.join("all.pptx"), doc).unwrap();
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

pub fn svg(inner: &str) -> String {
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 960 540'>{inner}</svg>")
}

/// What `inner` makes on the blank slide of a deck of its own: the host and the reply.
pub fn made(inner: &str) -> (HostSession, Value) {
    let s = host();
    let reply = add(&s, &svg(inner), json!({}));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    (s, reply)
}

/// The reply's row of the shape `name` names (`$card`, a text's start).
pub fn row<'r>(reply: &'r Value, name: &str) -> &'r Value {
    let rows = reply["data"]["made"].as_array();
    let mut found = rows.into_iter().flatten().filter(|r| r[0] == name);
    let row = found.next();
    assert!(row.is_some() && found.next().is_none(), "{name}: {reply:#}");
    row.unwrap()
}

/// How many lines the reply gives the wrapped text `name`.
pub fn lines(reply: &Value, name: &str) -> usize {
    let look = row(reply, name)[4].as_str().unwrap();
    let count = look.split(", ").nth(1).and_then(|l| l.split(' ').next());
    count.unwrap().parse().unwrap()
}

/// The blank slide's part.
pub fn slide(s: &HostSession) -> String {
    let own = part(s, "/slides/");
    own.rsplit("<p:sld ").next().unwrap().to_owned()
}

/// The shape of `xml` named `name`, from its name to the end of it.
pub fn named<'x>(xml: &'x str, name: &str) -> &'x str {
    let from = xml.find(&format!(" name=\"{name}\"")).unwrap();
    let rest = &xml[from..];
    &rest[..rest.find("</p:sp>").unwrap_or(rest.len())]
}

/// Whether one of the reply's warnings holds `what`.
fn warned(reply: &Value, what: &str) -> bool {
    let warnings = reply["warnings"].as_array();
    warnings
        .into_iter()
        .flatten()
        .any(|w| w.as_str().unwrap().contains(what))
}

const CARD: &str = "<rect id='card' x='100' y='100' width='300' height='100' fill='#eee'/>\
                    <text id='head' x='250' y='156' font-size='20' text-anchor='middle'>Water</text>";

/// A later op of the same batch names what the SVG made by its ids, and the whole is one step.
#[test]
fn a_batch_addresses_the_shapes_by_their_ids() {
    let s = host();
    let before = slide(&s);
    let ops = json!([
        {"tool": "ppt_add_svg", "arguments": {"doc": "d1", "slide": "$s", "svg": svg(&format!("{CARD}<circle id='sunDisc' cx='700' cy='200' r='40'/>"))}},
        {"tool": "ppt_set_shape", "arguments": {"doc": "d1", "items": [{"targets": ["$card"], "fill": "accent2"}]}},
        {"tool": "ppt_set_shape", "arguments": {"doc": "d1", "items": [{"targets": ["$sun_disc"], "fill": "accent3"}]}},
        {"tool": "ppt_set_text", "arguments": {"doc": "d1", "items": [{"target": "$head", "text": "Clean water"}]}},
    ]);
    let reply = ok(&s, "batch", json!({"ops": ops}));
    let after = slide(&s);
    assert!(
        named(&after, "card").contains("<a:schemeClr val=\"accent2\"/>"),
        "{reply:#}"
    );
    assert!(named(&after, "card").contains("Clean water"));
    assert!(named(&after, "sunDisc").contains("<a:schemeClr val=\"accent3\"/>"));
    ok(&s, "undo", json!({"doc": "d1"}));
    assert_eq!(slide(&s), before);
}

/// No id is ever a silent wrong target: one used twice has no ref, one a shape of the slide is
/// named by names the new shape only, and a ref another caller has stays that caller's.
#[test]
fn an_id_that_would_mislead_is_said() {
    let twice = "<rect id='a' width='50' height='50'/><rect id='a' x='100' width='50' height='50'/>";
    let (s, reply) = made(twice);
    assert!(warned(&reply, "no $ref for an id used twice"), "{reply:#}");
    let wrong = call(
        &s,
        "ppt_set_shape",
        json!({"doc": "d1", "items": [{"targets": ["$a"], "fill": "accent2"}]}),
    );
    assert_eq!(wrong["ok"], json!(false));

    let (s, _) = made(CARD);
    let again = add(&s, &svg(&CARD.replace("Water", "Again")), json!({}));
    assert!(warned(&again, "card is \"card 2\""), "{again:#}");
    assert!(warned(&again, "now name what this call made: $card (was "), "{again:#}");
    ok(
        &s,
        "ppt_set_text",
        json!({"doc": "d1", "items": [{"target": "$card", "text": "New"}]}),
    );
    let xml = slide(&s);
    assert!(named(&xml, "card").contains("Water") && named(&xml, "card 2").contains("New"));

    let s = host();
    let by = |name: &str, tool: &str, arguments: Value| {
        let context = json!({"agent": name}).as_object().unwrap().clone();
        let how = CallAs {
            context: Some(context),
            ..CallAs::default()
        };
        Value::Object(s.call(tool, arguments, &how).unwrap().to_json())
    };
    let first = json!({"doc": "d1", "layout": "Blank", "ref": "page"});
    by("one", "ppt_add_slide", first);
    let arguments = |slide: &str| json!({"doc": "d1", "slide": slide, "svg": svg(CARD)});
    let one = by("one", "ppt_add_svg", arguments("$page"));
    let two = by("two", "ppt_add_svg", arguments("s:258"));
    assert!(
        warned(&two, "names another caller has already, left to it: $card"),
        "{two:#}"
    );
    // (nor does the reply show it as this drawing's: the row has the id; a batch's too, and a repeat's)
    assert_eq!(row(&one, "$card")[1], one["created"][0]);
    let unnamed = |reply: &Value, data: &Value| {
        assert_eq!(data["made"][0][0], "", "{reply:#}");
        assert_eq!(data["made"][0][1], reply["created"][0], "{reply:#}");
    };
    unnamed(&two, &two["data"]);
    let mut keyed = arguments("s:258");
    keyed["key"] = json!("k1");
    let op = json!({"tool": "ppt_add_svg", "arguments": arguments("s:258")});
    let batch = by("two", "batch", json!({"ops": [op]}));
    unnamed(&batch, &batch["data"]["ops"][0]["data"]);
    for _ in 0..2 {
        let reply = by("two", "ppt_add_svg", keyed.clone());
        unnamed(&reply, &reply["data"]);
    }
    by(
        "one",
        "ppt_set_text",
        json!({"doc": "d1", "items": [{"target": "$card", "text": "Mine"}]}),
    );
    // (the shape of the caller's own drawing, not the other's on the same deck)
    let id = one["created"][0]
        .as_str()
        .unwrap()
        .rsplit('.')
        .next()
        .unwrap()
        .to_owned();
    let xml = slide(&s);
    let own = &xml[xml.find(&format!("<p:cNvPr id=\"{id}\" name=\"card\"")).unwrap()..];
    assert!(own[..own.find("</p:sp>").unwrap()].contains("Mine"), "{xml}");
}

/// Text in the middle of a shape is the shape's, and its lines stay its lines when the shape is
/// made wider; a text left over a shape is counted with why, and `separate` moves none.
#[test]
fn text_goes_into_the_shape_it_stands_in() {
    let lines = "<rect id='box' x='100' y='100' width='200' height='100' fill='#eee'/><text x='200' y='145' \
                 font-size='16' text-anchor='middle'>Two words<tspan x='200' dy='20'>and two</tspan></text>";
    let (s, reply) = made(lines);
    assert!(
        reply["summary"]
            .as_str()
            .unwrap()
            .contains("Made 1 shape(s), 1 text(s) in their shapes"),
        "{reply:#}"
    );
    assert_eq!(reply["created"].as_array().unwrap().len(), 1);
    ok(
        &s,
        "ppt_set_shape",
        json!({"doc": "d1", "items": [{"targets": ["$box"], "w": 500}]}),
    );
    let xml = slide(&s);
    let own = named(&xml, "box");
    assert_eq!(own.matches("<a:br>").count(), 1);
    assert!(
        own.contains("anchor=\"ctr\"") && !own.contains("wrap=\"none\""),
        "{own}"
    );

    let apart = |inner: &str| made(inner).1["data"]["text_apart"].clone();
    let text = |x: u32, y: u32, more: &str| {
        format!("<text x='{x}' y='{y}' font-size='16' text-anchor='middle' {more}>Some words</text>")
    };
    let rect = "<rect x='100' y='100' width='200' height='100' fill='#eee'/>";
    let turned = text(200, 155, "transform='rotate(20 200 155)'");
    for (inner, why) in [
        (
            format!("{rect}{}{}", text(200, 130, ""), text(200, 180, "")),
            "several texts stand over the shape",
        ),
        (
            format!("{rect}{}", text(180, 125, "")),
            "it is not centred in the shape",
        ),
        (format!("{rect}{turned}"), "it or the shape is turned"),
        (
            format!(
                "{rect}<line x1='190' y1='110' x2='190' y2='190' stroke='red'/>{}",
                text(200, 155, "")
            ),
            "something is drawn between it and the shape",
        ),
        (
            format!("<circle cx='200' cy='150' r='40' fill='#eee'/>{}", text(200, 155, "")),
            "it does not fit in the shape's text area",
        ),
    ] {
        let said = apart(&inner);
        assert!(
            said.as_object().unwrap().keys().any(|k| k.contains(why)),
            "{why}: {said:#}"
        );
    }
    let s = host();
    let reply = add(&s, &svg(lines), json!({"text": "separate"}));
    assert_eq!(reply["created"].as_array().unwrap().len(), 2);
}

/// So it does in a shape whose text area begins inside it: round corners, an ellipse, a diamond.
#[test]
fn text_goes_into_shapes_with_an_area_of_their_own() {
    let forms = [
        "<rect x='60' y='60' width='240' height='90' rx='10'/>",
        "<rect x='60' y='60' width='240' height='90' rx='45'/>",
        "<ellipse cx='180' cy='105' rx='120' ry='45'/>",
        "<circle cx='180' cy='105' r='45'/>",
        "<polygon points='180,40 320,105 180,170 40,105'/>",
    ];
    for form in forms {
        let (s, reply) = made(&format!(
            "<g fill='red'>{form}</g><text x='180' y='111' text-anchor='middle'>Made up</text>"
        ));
        assert_eq!(reply["created"].as_array().unwrap().len(), 1, "{form}: {reply:#}");
        assert!(reply["data"].get("text_apart").is_none(), "{form}: {reply:#}");
        assert_eq!(slide(&s).matches("Made up").count(), 1, "{form}");
    }
}

/// A hex that is one theme colour's is that colour; one no slot has stays; text the SVG gives
/// no colour is the slide's text colour, and shapes keep the SVG's black and white.
#[test]
fn colours_are_the_themes_where_they_are_the_same() {
    let inner = "<rect id='same' width='50' height='50' fill='#156082'/><rect id='near' x='100' width='50' \
                 height='50' fill='#156083'/><rect id='named' x='200' width='50' height='50' fill='var(--accent2)' \
                 fill-opacity='.5'/><text id='plain' y='300'>Words</text>";
    let (s, reply) = made(inner);
    let xml = slide(&s);
    assert!(named(&xml, "same").contains("<a:schemeClr val=\"accent1\"/>"));
    assert!(named(&xml, "near").contains("<a:srgbClr val=\"156083\"/>"));
    assert!(named(&xml, "named").contains("<a:schemeClr val=\"accent2\"><a:alpha val=\"50000\"/></a:schemeClr>"));
    assert!(named(&xml, "plain").contains("<a:schemeClr val=\"tx1\"/>"));
    assert_eq!(reply["data"]["theme_colours"], json!(2));
}

/// On a dark deck text without a fill is the deck's light text, but black, as the SVG draws it,
/// over a shape of the drawing; a stated black or white stays that.
#[test]
fn a_dark_deck_keeps_the_drawing_readable() {
    let deck = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let name = "ppt/slideMasters/slideMaster1.xml";
    let name = deck.part_names().into_iter().find(|n| n.ends_with(name)).unwrap();
    let master = String::from_utf8(deck.read(&name).unwrap().unwrap().to_vec()).unwrap();
    let dark = master.replace("bg1=\"lt1\" tx1=\"dk1\"", "bg1=\"dk1\" tx1=\"lt1\"");
    assert_ne!(dark, master);
    let s = session(&deck.with_bytes(&name, Arc::from(dark.as_bytes())).save().unwrap());
    ok(&s, "ppt_add_slide", json!({"doc": "d1", "layout": "Blank", "ref": "s"}));
    let inner = "<text id='free' x='20' y='40'>Free</text><rect id='pale' y='100' width='200' height='90' \
                 fill='#FFF8E7'/><text id='on' x='20' y='140'>On it</text><text id='said' x='20' y='300' \
                 fill='white'>Said</text>";
    assert_eq!(add(&s, &svg(inner), json!({}))["ok"], json!(true));
    let xml = slide(&s);
    let has = |shape: &str, slot: &str| named(&xml, shape).contains(&format!("<a:schemeClr val=\"{slot}\"/>"));
    assert!(has("free", "tx1") && has("on", "bg1") && has("said", "tx1"), "{xml}");
}

/// What was not made, or not exactly, and each family the deck has not is in the reply by the
/// element's id or place.
#[test]
fn the_reply_says_what_the_slide_has_not() {
    let inner = "<rect id='back' width='960' height='540' fill='#fee'/><image id='logo' width='9' height='9'/><rect \
                 x='20' width='50' height='50' clip-path='url(#c)'/><text y='300' font-family='Nosuchface, Arial' \
                 word-spacing='2'>Words</text>";
    let (_, reply) = made(inner);
    assert_eq!(
        reply["data"]["not_made"]["no address is fetched or opened: name an image blob the application gives (b1)"],
        json!("logo")
    );
    assert_eq!(
        reply["data"]["not_made"]["clip-path is not made: the shape is whole"],
        json!("rect 2")
    );
    assert_eq!(
        reply["data"]["approximated"]["word-spacing is left out"],
        json!("text 1")
    );
    assert!(reply["data"]["fonts"]["Nosuchface"].is_string(), "{reply:#}");
    assert!(warned(&reply, "covers the whole slide"), "{reply:#}");
}

/// Outlines, lights and blurs as PowerPoint draws the SVG's
/// (powerpoint/observations/svg-paint.json).
#[test]
fn rings_dashes_lights_and_blurs_are_the_slides_own() {
    let (s, reply) = made(
        "<radialGradient id='g' cx='.25' cy='.25'><stop stop-color='red'/><stop offset='1' stop-color='blue'/>\
         </radialGradient><linearGradient id='l'><stop stop-color='red'/><stop offset='1' stop-color='red' \
         stop-opacity='0'/></linearGradient><filter id='f'><feGaussianBlur stdDeviation='4'/></filter>\
         <circle id='ring' cx='100' cy='100' r='50' fill='none' stroke='red' stroke-width='12' pathLength='100' \
         stroke-dasharray='25 75' transform='rotate(-90 100 100)'/>\
         <circle id='none' cx='300' cy='100' r='50' fill='none' stroke='red' pathLength='100' stroke-dasharray='0 100'/>\
         <line id='rule' x1='20' y1='200' x2='300' y2='200' stroke='url(#l)' stroke-width='2'/>\
         <path id='road' d='M20 300 H300' stroke='red' stroke-width='2' stroke-dasharray='20 4 2 4'/>\
         <rect id='lit' x='400' y='300' width='100' height='100' fill='url(#g)'/>\
         <circle id='glow' cx='600' cy='100' r='30' fill='red' filter='url(#f)'/>",
    );
    let xml = slide(&s);
    let has = |name: &str, what: &str| {
        let own = named(&xml, name);
        assert!(own.contains(what), "{name}: {own}");
    };
    has(
        "ring",
        r#"<a:prstGeom prst="arc"><a:avLst><a:gd name="adj1" fmla="val 16200000"/><a:gd name="adj2" fmla="val 0"/>"#,
    );
    has("ring", "<a:noFill/><a:ln");
    has("rule", r#"<a:ln w="25400"><a:gradFill rotWithShape="1">"#);
    has("rule", r#"<a:lin ang="0" scaled="0"/>"#);
    has(
        "road",
        r#"<a:custDash><a:ds d="1000000" sp="200000"/><a:ds d="100000" sp="200000"/></a:custDash>"#,
    );
    has(
        "lit",
        r#"<a:path path="circle"><a:fillToRect l="25000" t="25000" r="75000" b="75000"/></a:path><a:tileRect l="-50000" t="-50000" r="0" b="0"/>"#,
    );
    has("glow", r#"<a:softEdge rad="152400"/>"#);
    assert_eq!(
        reply["data"]["not_made"]["its dash is 0 long: its outline is not made"],
        json!("none")
    );
}

/// A line's `color` of several colours is a gradient along it, down an outline; it reads back as
/// it is given, and what is no colour is refused with one that is.
#[test]
fn a_line_fades_along_itself() {
    let s = host();
    let fade = json!({"color": "accent1 > accent1 alpha=0%", "width": 3});
    let ends = json!({"kind": "straight", "from": {"x": 300, "y": 200}, "to": {"x": 100, "y": 300}, "line": fade});
    let reply = call(&s, "ppt_add_connector", {
        let mut one = json!({"doc": "d1", "slide": "$s"});
        one["items"] = json!([ends]);
        one
    });
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let xml = slide(&s);
    let line = xml.rsplit("<p:cxnSp>").next().unwrap();
    // its own frame is flipped: from its start to its end, 26.565 degrees down
    assert!(
        line.contains(r#"flipH="1""#) && line.contains(r#"<a:lin ang="1593903" scaled="0"/>"#),
        "{line}"
    );
    let shape = json!({"doc": "d1", "slide": "$s", "items": [{"preset": "rect", "box": {"x": 9, "y": 9, "w": 90, "h": 50},
        "line": {"color": "accent1 > accent2 > 1F4E79"}, "ref": "r"}]});
    let reply = call(&s, "ppt_add_shape", shape);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let xml = slide(&s);
    assert!(
        xml.contains(r#"<a:gs pos="50000"><a:schemeClr val="accent2"/></a:gs>"#),
        "{xml}"
    );
    assert!(xml.contains(r#"<a:lin ang="5400000" scaled="0"/>"#), "{xml}");
    let read = call(
        &s,
        "ppt_read_slides",
        json!({"doc": "d1", "slides": ["$s"], "detail": "geometry"}),
    );
    assert!(read.to_string().contains("accent1 > accent2 > #1F4E79"), "{read:#}");
    let guess =
        json!({"doc": "d1", "items": [{"targets": ["$r"], "line": {"color": "linear-gradient(accent1, accent2)"}}]});
    let refused = call(&s, "ppt_set_shape", guess);
    assert!(
        refused.to_string().contains("accent1 > accent1 alpha=0%"),
        "{refused:#}"
    );
}

/// The view box goes where `box` says; what cannot be drawn is refused with an SVG that can,
/// and changes nothing.
#[test]
fn a_box_places_it_and_a_refusal_changes_nothing() {
    let s = host();
    let square = "<svg viewBox='0 0 100 100'><rect id='all' width='100' height='100'/></svg>";
    ok(
        &s,
        "ppt_add_svg",
        json!({"doc": "d1", "slide": "$s", "svg": square, "box": {"x": 100, "y": 50, "w": 400, "h": 200}}),
    );
    let place = "<a:off x=\"2540000\" y=\"635000\"/><a:ext cx=\"2540000\" cy=\"2540000\"/>";
    assert!(named(&slide(&s), "all").contains(place));
    let before = slide(&s);
    let long = format!("<svg><!--{}--></svg>", "a".repeat(1024 * 1024));
    for (markup, why) in [
        ("a rectangle", "not an SVG"),
        ("<svg viewBox='0 0 9 9'><rect></svg>", "not well-formed"),
        (
            "<!DOCTYPE svg [<!ENTITY a 'b'>]><svg viewBox='0 0 9 9'/>",
            "document type or entity",
        ),
        ("<svg viewBox='0 0 9 9'/>", "draws nothing"),
        ("<svg><rect width='9' height='9'/></svg>", "states no size"),
        (long.as_str(), "the limit is 1048576"),
    ] {
        let reply = add(&s, markup, json!({}));
        assert!(
            reply["error"]["message"].as_str().unwrap().contains(why),
            "{why}: {reply:#}"
        );
        assert_eq!(reply["error"]["field"], json!("svg"));
    }
    assert_eq!(slide(&s), before);
}
