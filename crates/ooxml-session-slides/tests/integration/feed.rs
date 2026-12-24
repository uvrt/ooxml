//! A deck's changes feed (CSL2): a client that starts empty and applies each answer -- the
//! slide list, each changed slide's groups, removals and order -- rebuilds every slide as a
//! session that paints the deck afresh writes it, byte for byte, over seeded edits (shapes
//! added, moved and rewritten, slides added, moved and deleted, layouts drawn on, undos); a
//! stale `since` gets everything; an undo sends only its slide; a layout's change sends every
//! slide on it; readers on threads during writers each answered from one version; a shape
//! with no stamp keeps its address across another shape's edit on its slide.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{call, session, session_configured, DECK};
use ooxml_base::Limits;
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_numfmt::Locale;
use ooxml_opc::Package;
use ooxml_scene::feed::{feed_svg, FeedFrame, FeedGroup};
use ooxml_session::SessionConfig;
use ooxml_session::{CallContext, DocId, DocKind, Session};
use ooxml_session_slides::SlidesFormat;
use ooxml_slides::Deck;
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// xorshift64*: the test's own generator, seeded.
struct Rng(u64);

impl Rng {
    fn pick(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        usize::try_from(self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n.max(1) as u64).unwrap()
    }
}

fn feed(s: &Session, d: &DocId, since: Option<&str>) -> Map<String, Value> {
    s.feed(d, since, true, &CallContext::default()).unwrap().changes
}

/// One slide as the client holds it.
#[derive(Default, Clone)]
struct Slide {
    order: Vec<String>,
    groups: BTreeMap<String, FeedGroup>,
}

/// A client of the feed: the slide list (frames by `sldId`) and each slide's groups.
#[derive(Default)]
struct Client {
    list: Vec<(u32, FeedFrame)>,
    slides: BTreeMap<u32, Slide>,
    token: Option<String>,
}

impl Client {
    fn apply(&mut self, changes: &Map<String, Value>) {
        if changes["full"] == json!(true) {
            self.slides.clear();
        }
        let pages = &changes["pages"];
        let changed = pages["changed"].as_array().unwrap();
        if let Some(list) = pages.get("list").and_then(Value::as_array) {
            self.list = list
                .iter()
                .map(|f| (f["slide"].as_u64().unwrap() as u32, frame(f)))
                .collect();
            let kept: Vec<u32> = self.list.iter().map(|(k, _)| *k).collect();
            self.slides.retain(|k, _| kept.contains(k));
        }
        for page in changed {
            let key = page["slide"].as_u64().unwrap() as u32;
            let place = page["page"].as_u64().unwrap() as usize;
            assert_eq!(self.list[place - 1].0, key, "page {place} is slide {key}");
            let slide = self.slides.entry(key).or_default();
            for id in page["removed"].as_array().unwrap() {
                slide.groups.remove(id.as_str().unwrap());
            }
            assert_eq!(page["moved"], json!({}), "a shape is never offset");
            for (id, g) in page["groups"].as_object().unwrap() {
                assert_eq!(g["dy"], json!(0));
                slide.groups.insert(
                    id.clone(),
                    FeedGroup {
                        id: id.clone(),
                        dy: 0,
                        content: g["svg"].as_str().unwrap().to_owned(),
                        defs: page["defs"]
                            .get(id)
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        pictures: Vec::new(),
                    },
                );
            }
            if let Some(order) = page.get("order") {
                slide.order = order
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_owned())
                    .collect();
            }
        }
        self.token = Some(changes["token"].as_str().unwrap().to_owned());
    }

    /// Each slide's SVG, by `sldId`, in slide order.
    fn svgs(&self) -> Vec<(u32, String)> {
        self.list
            .iter()
            .map(|(key, frame)| {
                let slide = &self.slides[key];
                let groups: Vec<&FeedGroup> = slide.order.iter().map(|id| &slide.groups[id]).collect();
                (*key, feed_svg(frame, groups))
            })
            .collect()
    }
}

fn frame(f: &Value) -> FeedFrame {
    FeedFrame {
        width: f["width"].as_str().unwrap().to_owned(),
        height: f["height"].as_str().unwrap().to_owned(),
        width_px: f["width_px"].as_i64().unwrap(),
        height_px: f["height_px"].as_i64().unwrap(),
    }
}

/// The deck as a session that opens its saved bytes afresh paints it, every slide.
fn afresh(s: &Session, d: &DocId) -> Vec<(u32, String)> {
    let bytes = s.save(d).unwrap();
    let other = session();
    let o = other
        .open(Arc::from(bytes.as_slice()), DocKind::Pptx, "again.pptx")
        .unwrap();
    let mut client = Client::default();
    client.apply(&feed(&other, &o, None));
    client.svgs()
}

fn shape(s: &Session, d: &str, slide: &str, n: usize) -> Value {
    let x = 20 + (n % 7) * 60;
    call(
        s,
        "ppt_add_shape",
        json!({"doc": d, "slide": slide, "items": [{"preset": "rect", "box": {"x": x, "y": 300, "w": 50, "h": 40}, "text": format!("shape {n}")}]}),
    )
}

/// A slide added on the deck's one layout.
fn add_slide(s: &Session, doc: &str) -> Value {
    let reply = call(
        s,
        "ppt_add_slide",
        json!({"doc": doc, "layout": "Authoring Contract Layout"}),
    );
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

fn slide_ids(s: &Session, d: &DocId) -> Vec<String> {
    let full = feed(s, d, None);
    full["pages"]["changed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["slide"].to_string())
        .collect()
}

#[test]
fn a_client_applying_the_feed_rebuilds_every_slide_over_seeded_edits() {
    for seed in [7_u64, 19, 41] {
        let s = session();
        let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
        let doc = d.to_string();
        let mut rng = Rng(seed);
        let mut client = Client::default();
        client.apply(&feed(&s, &d, None));
        for step in 0..14 {
            let slides = slide_ids(&s, &d);
            let slide = slides[rng.pick(slides.len())].clone();
            let reply = match rng.pick(7) {
                0 | 1 => shape(&s, &doc, &slide, step),
                2 => add_slide(&s, &doc),
                3 => call(&s, "undo", json!({"doc": doc})),
                4 => shape(&s, &doc, "L1", step),
                5 => call(
                    &s,
                    "ppt_set_text",
                    json!({"doc": doc, "items": [{"target": format!("{slide}.1"), "text": format!("title {step}")}]}),
                ),
                _ => call(
                    &s,
                    "ppt_manage_slides",
                    json!({"doc": doc, "action": "move", "slide": slide, "to": 1}),
                ),
            };
            assert!(
                reply["ok"] == json!(true) || reply["error"]["code"].is_string(),
                "{reply}"
            );
            let answer = feed(&s, &d, client.token.as_deref());
            assert_eq!(answer["full"], json!(false), "seed {seed} step {step}");
            client.apply(&answer);
            let (mine, fresh) = (client.svgs(), afresh(&s, &d));
            let keys = |v: &[(u32, String)]| v.iter().map(|(k, _)| *k).collect::<Vec<_>>();
            assert_eq!(keys(&mine), keys(&fresh), "seed {seed} step {step}");
            assert_eq!(mine, fresh, "seed {seed} step {step}: {reply}");
        }
    }
}

#[test]
fn a_stale_since_gets_everything_and_an_undo_only_its_slide() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let doc = d.to_string();
    let whole = s.feed(&d, None, true, &CallContext::default()).unwrap();
    // the deck's picture by its content address, its bytes beside the changes
    assert_eq!(whole.pictures.len(), 1);
    let address = format!("picture:{}", whole.pictures[0].hash);
    assert!(serde_json::to_string(&whole.changes).unwrap().contains(&address));
    let first = whole.changes;
    assert_eq!(first["full"], json!(true));
    assert_eq!(first["pages"]["changed"][0]["slide"], json!(256));
    assert_eq!(first["pages"]["changed"][0]["moved"], json!({}));
    let token = first["token"].as_str().unwrap().to_owned();
    let session_nonce = first["session"].as_str().unwrap().to_owned();
    // another session's token, and one past the head
    for stale in ["0123456789abcdef-1".to_owned(), format!("{session_nonce}-999999")] {
        let answer = feed(&s, &d, Some(&stale));
        assert_eq!(answer["full"], json!(true), "{stale}");
        assert!(answer["pages"]["list"].is_array());
    }
    add_slide(&s, &doc);
    let after_add = feed(&s, &d, Some(&token));
    let token = after_add["token"].as_str().unwrap().to_owned();
    assert_eq!(after_add["pages"]["list"].as_array().unwrap().len(), 2);
    let second = after_add["pages"]["changed"].as_array().unwrap().last().unwrap()["slide"].clone();
    assert_eq!(after_add["blocks"]["came"], json!([format!("s:{second}")]));
    shape(&s, &doc, &second.to_string(), 1);
    let token_shape = feed(&s, &d, Some(&token))["token"].as_str().unwrap().to_owned();
    call(&s, "undo", json!({"doc": doc}));
    let undone = feed(&s, &d, Some(&token_shape));
    assert_eq!(undone["full"], json!(false));
    let changed = undone["pages"]["changed"].as_array().unwrap();
    assert_eq!(changed.len(), 1, "{undone:?}");
    assert_eq!(changed[0]["slide"], second);
    assert_eq!(changed[0]["groups"], json!({}));
    assert_eq!(changed[0]["removed"].as_array().unwrap().len(), 1);
    // without pages: parts and shapes, nothing painted
    let parts = s
        .feed(&d, Some(&token_shape), false, &CallContext::default())
        .unwrap()
        .changes;
    assert!(parts.get("pages").is_none());
    assert_eq!(parts["blocks"]["gone"].as_array().unwrap().len(), 1, "{parts:?}");
}

#[test]
fn a_layout_change_sends_every_slide_on_it_and_a_shape_without_a_stamp_keeps_its_address() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let doc = d.to_string();
    add_slide(&s, &doc);
    let token = feed(&s, &d, None)["token"].as_str().unwrap().to_owned();
    shape(&s, &doc, "L1", 3);
    let answer = feed(&s, &d, Some(&token));
    let changed = answer["pages"]["changed"].as_array().unwrap();
    assert_eq!(changed.len(), 2, "{answer:?}");
    for page in changed {
        let groups: Vec<&String> = page["groups"].as_object().unwrap().keys().collect();
        assert_eq!(groups.len(), 1, "{page:?}");
        assert!(groups[0].starts_with("L1."), "{groups:?}");
    }
    // shape 1 of slide 256 has no stamp: another shape's edit on the slide leaves its address
    let token = answer["token"].as_str().unwrap().to_owned();
    let before = feed(&s, &d, None)["pages"]["changed"][0]["order"].clone();
    assert!(before.as_array().unwrap().contains(&json!("256.1")), "{before}");
    let reply = call(
        &s,
        "ppt_set_text",
        json!({"doc": doc, "items": [{"target": "256.2", "text": "other"}]}),
    );
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let answer = feed(&s, &d, Some(&token));
    let page = &answer["pages"]["changed"][0];
    assert_eq!(page["slide"], json!(256));
    assert!(page["groups"].get("256.1").is_none(), "{page:?}");
    assert_eq!(page["removed"], json!([]));
    let after = feed(&s, &d, None)["pages"]["changed"][0]["order"].clone();
    assert!(after.as_array().unwrap().contains(&json!("256.1")), "{after}");
}

#[test]
fn readers_on_threads_during_writers_each_get_one_version() {
    let s = Arc::new(session());
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let done = Arc::new(AtomicBool::new(false));
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let (s, d, done) = (Arc::clone(&s), d.clone(), Arc::clone(&done));
            std::thread::spawn(move || {
                let mut client = Client::default();
                let mut last = 0;
                let mut answers = 0;
                while !done.load(Ordering::SeqCst) || answers == 0 {
                    let answer = feed(&s, &d, client.token.as_deref());
                    let version = answer["version"].as_u64().unwrap();
                    assert!(version >= last);
                    if let Some(head) = answer.get("behind") {
                        assert!(head.as_u64().unwrap() > version);
                    }
                    last = version;
                    client.apply(&answer);
                    answers += 1;
                }
                // the last answer at the head: none behind another reader's advance
                loop {
                    let answer = feed(&s, &d, client.token.as_deref());
                    client.apply(&answer);
                    if answer.get("behind").is_none() {
                        return client.svgs();
                    }
                }
            })
        })
        .collect();
    let writers: Vec<_> = (0..4)
        .map(|w| {
            let (s, doc) = (Arc::clone(&s), d.to_string());
            std::thread::spawn(move || {
                for n in 0..4 {
                    shape(&s, &doc, "256", w * 10 + n);
                }
            })
        })
        .collect();
    for w in writers {
        w.join().unwrap();
    }
    done.store(true, Ordering::SeqCst);
    let expected = afresh(&s, &d);
    for r in readers {
        assert_eq!(r.join().unwrap(), expected);
    }
}

/// A slide that is not a whole number of points (595.25 x 841.875 pt) is fed on the page render
/// draws it on, its size in whole points (595 x 842 pt), halves up, as PowerPoint pages it
/// (decision slide-page-whole-points-2026-12-10): the frame's size is render's root size in
/// points and its viewBox render's, in the feed's whole pixels.
#[test]
fn the_feed_frame_is_the_page_render_draws_on() {
    let given = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let name = "ppt/presentation.xml";
    let presentation = String::from_utf8(given.read(name).unwrap().unwrap().to_vec()).unwrap();
    let start = presentation.find("<p:sldSz ").unwrap();
    let end = start + presentation[start..].find("/>").unwrap() + 2;
    let presentation = format!(
        r#"{}<p:sldSz cx="7559675" cy="10691813"/>{}"#,
        &presentation[..start],
        &presentation[end..]
    );
    let bytes = given
        .with_bytes(name, Arc::from(presentation.into_bytes()))
        .save()
        .unwrap();
    let s = session();
    let d = s.open(Arc::from(bytes.clone()), DocKind::Pptx, "deck.pptx").unwrap();
    let changes = feed(&s, &d, None);
    let fed = frame(&changes["pages"]["list"][0]);
    assert_eq!((fed.width.as_str(), fed.height.as_str()), ("595pt", "842pt"));
    assert_eq!((fed.width_px, fed.height_px), (793, 1123));
    // render's drawing of the same slide
    let deck = Deck::read(Package::open(Arc::from(bytes), &Limits::default()).unwrap()).unwrap();
    let drawn = render_slide(
        &deck,
        &deck.slides()[0],
        &SlideFonts::of_deck(&deck, repo_office()),
        &RenderOptions::at(ooxml_tools_slides::clock_at("2026-03-04T09:00:00Z")),
    )
    .unwrap()
    .unwrap();
    let attr = |name: &str| -> f64 {
        let root = &drawn.svg[..drawn.svg.find('>').unwrap()];
        let key = format!(" {name}=\"");
        let from = root.find(&key).unwrap() + key.len();
        root[from..from + root[from..].find('"').unwrap()].parse().unwrap()
    };
    let view: Vec<f64> = {
        let root = &drawn.svg[..drawn.svg.find('>').unwrap()];
        let from = root.find("viewBox=\"").unwrap() + 9;
        root[from..from + root[from..].find('"').unwrap()]
            .split(' ')
            .map(|v| v.parse().unwrap())
            .collect()
    };
    let points = |px: f64| format!("{}pt", (px * 0.75).round());
    assert_eq!((points(attr("width")), points(attr("height"))), (fed.width, fed.height));
    #[allow(clippy::cast_possible_truncation)]
    let whole = |px: f64| px.round() as i64;
    assert_eq!((whole(view[2]), whole(view[3])), (fed.width_px, fed.height_px));
    assert_eq!((view[2], view[3]), (attr("width"), attr("height")));
}

/// The deck with a short date field (`datetime1`) on its slide in a run of no language, so
/// the caller's language decides how it is written.
fn deck_with_a_date_field() -> Vec<u8> {
    let given = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let slide = String::from_utf8(given.read("ppt/slides/slide1.xml").unwrap().unwrap().to_vec()).unwrap();
    let field = r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="Date box"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="6000000" y="400000"/><a:ext cx="2000000" cy="420000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr wrap="square" lIns="0" rIns="0" tIns="0" bIns="0"/><a:lstStyle/><a:p><a:fld id="{B2C3D4E5-0000-4000-8000-000000000001}" type="datetime4"><a:rPr sz="1800"/><a:t>1/1/70</a:t></a:fld></a:p></p:txBody></p:sp></p:spTree>"#;
    let slide = slide.replacen("</p:spTree>", field, 1);
    given
        .with_bytes("ppt/slides/slide1.xml", Arc::from(slide.into_bytes()))
        .save()
        .unwrap()
}

/// The text `svg` draws: each `<text>`'s content, in order.
pub(crate) fn texts(svg: &str) -> Vec<String> {
    svg.split("<text")
        .skip(1)
        .filter_map(|t| {
            let body = &t[t.find('>')? + 1..t.find("</text>")?];
            let mut out = String::new();
            let mut inside = false;
            for c in body.chars() {
                match c {
                    '<' => inside = true,
                    '>' => inside = false,
                    c if !inside => out.push(c),
                    _ => {}
                }
            }
            Some(out)
        })
        .collect()
}

/// The ruling on CSL3: the feed paints a date field as `render` draws it -- at the call's
/// date, in the call's language, else the session's -- so two views of one slide agree.
#[test]
fn the_feed_writes_a_date_field_as_render_draws_it_in_the_call_or_session_language() {
    let date = "2026-03-04T09:00:00Z";
    let german = Locale::new(',', '.', "dmy", "de-DE", ';').unwrap();
    let french = Locale::new(',', ' ', "dmy", "fr-FR", ';').unwrap();
    // (the session's locale, the call's, the language render draws in)
    let cases = [
        (Some(german.clone()), None, "de-DE"),
        (Some(german), Some(french), "fr-FR"),
        (None, None, "en-US"),
    ];
    let mut seen = Vec::new();
    for (session_locale, call_locale, language) in cases {
        let s = session_configured(
            SlidesFormat::new(repo_office_tables()),
            SessionConfig {
                locale: session_locale,
                ..SessionConfig::default()
            },
        );
        let d = s
            .open(Arc::from(deck_with_a_date_field()), DocKind::Pptx, "deck.pptx")
            .unwrap();
        let context = CallContext {
            date: Some(date.to_owned()),
            locale: call_locale,
            ..CallContext::default()
        };
        let mut client = Client::default();
        client.apply(&s.feed(&d, None, true, &context).unwrap().changes);
        let fed = texts(&client.svgs()[0].1);
        // render's drawing of the slide: the call's clock, in the call's language
        let deck = Deck::read(Package::open(Arc::from(deck_with_a_date_field()), &Limits::default()).unwrap()).unwrap();
        let options = RenderOptions {
            language: Some(language.to_owned()),
            ..RenderOptions::at(ooxml_tools_slides::clock_at(date))
        };
        let drawn = render_slide(
            &deck,
            &deck.slides()[0],
            &SlideFonts::of_deck(&deck, repo_office()),
            &options,
        )
        .unwrap()
        .unwrap();
        assert_eq!(fed, texts(&drawn.svg), "{language}");
        seen.push(fed);
    }
    // the languages write the date differently: the test tells them apart
    assert_ne!(seen[0], seen[1]);
    assert_ne!(seen[0], seen[2]);
}

/// A call dated `date` in `locale`.
fn asked(date: &str, locale: &Locale) -> CallContext {
    CallContext {
        date: Some(date.to_owned()),
        locale: Some(locale.clone()),
        ..CallContext::default()
    }
}

fn german() -> Locale {
    Locale::new(',', '.', "dmy", "de-DE", ';').unwrap()
}

fn french() -> Locale {
    Locale::new(',', ' ', "dmy", "fr-FR", ';').unwrap()
}

/// The text `render` draws on the first slide of `s`'s deck `d` as it now stands, at `date`
/// in `locale`'s language.
fn rendered(s: &Session, d: &DocId, date: &str, locale: &Locale) -> Vec<String> {
    let bytes = s.save(d).unwrap();
    let deck = Deck::read(Package::open(Arc::from(bytes.as_slice()), &Limits::default()).unwrap()).unwrap();
    let options = RenderOptions {
        language: Some(locale.language.to_string()),
        ..RenderOptions::at(ooxml_tools_slides::clock_at(date))
    };
    let drawn = render_slide(
        &deck,
        &deck.slides()[0],
        &SlideFonts::of_deck(&deck, repo_office()),
        &options,
    )
    .unwrap()
    .unwrap();
    texts(&drawn.svg)
}

/// `client`'s answer since its token, asked in `context`, applied; the answer.
fn update(s: &Session, d: &DocId, client: &mut Client, context: &CallContext) -> Map<String, Value> {
    let answer = s.feed(d, client.token.as_deref(), true, context).unwrap().changes;
    client.apply(&answer);
    answer
}

/// Each changed slide's groups sent whole, by `sldId`.
fn groups_sent(answer: &Map<String, Value>) -> Vec<(u64, usize)> {
    answer["pages"]["changed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["slide"].as_u64().unwrap(), p["groups"].as_object().unwrap().len()))
        .collect()
}

/// The ruling on the CSL3 follow-up: one client's view follows each ask's language and date
/// in one session -- the slide with the date field sent again with only its date's group,
/// as `render` draws it each time -- and an edit after keeps it so.
#[test]
fn a_client_view_follows_each_asks_language_and_date() {
    let s = session();
    let d = s
        .open(Arc::from(deck_with_a_date_field()), DocKind::Pptx, "deck.pptx")
        .unwrap();
    let (day, next_day) = ("2026-03-04T09:00:00Z", "2026-03-05T09:00:00Z");
    let mut client = Client::default();
    let first = update(&s, &d, &mut client, &asked(day, &german()));
    assert!(first["token"].as_str().unwrap().contains('~'));
    assert_eq!(texts(&client.svgs()[0].1), rendered(&s, &d, day, &german()));
    let before = texts(&client.svgs()[0].1);
    for (date, locale) in [(day, french()), (next_day, french()), (next_day, german())] {
        let answer = update(&s, &d, &mut client, &asked(date, &locale));
        assert_eq!(answer["full"], json!(false));
        assert_eq!(groups_sent(&answer), vec![(256, 1)], "{date} {}", locale.language);
        assert_eq!(texts(&client.svgs()[0].1), rendered(&s, &d, date, &locale));
    }
    assert_ne!(texts(&client.svgs()[0].1), before);
    // an edit on the slide, asked in French: the slide's drawings under other keys were let
    // go with its old painting, so it is sent whole
    shape(&s, &d.to_string(), "256", 1);
    let answer = update(&s, &d, &mut client, &asked(next_day, &french()));
    assert_eq!(groups_sent(&answer), vec![(256, client.slides[&256].groups.len())]);
    assert_eq!(texts(&client.svgs()[0].1), rendered(&s, &d, next_day, &french()));
    assert_eq!(client.svgs(), afresh_at(&s, &d, next_day, &french()));
}

/// The deck as a session that opens its saved bytes afresh paints it at `date` in `locale`.
fn afresh_at(s: &Session, d: &DocId, date: &str, locale: &Locale) -> Vec<(u32, String)> {
    let bytes = s.save(d).unwrap();
    let other = session();
    let o = other
        .open(Arc::from(bytes.as_slice()), DocKind::Pptx, "again.pptx")
        .unwrap();
    let mut client = Client::default();
    update(&other, &o, &mut client, &asked(date, locale));
    client.svgs()
}

/// A clock that moved without changing what the date fields show sends nothing, and keeps
/// the token's key.
#[test]
fn a_clock_that_moved_without_changing_the_dates_sends_nothing() {
    let s = session();
    let d = s
        .open(Arc::from(deck_with_a_date_field()), DocKind::Pptx, "deck.pptx")
        .unwrap();
    let mut client = Client::default();
    let first = update(&s, &d, &mut client, &asked("2026-03-04T09:00:00Z", &german()));
    let later = update(&s, &d, &mut client, &asked("2026-03-04T17:45:12Z", &german()));
    assert_eq!(later["full"], json!(false));
    assert_eq!(groups_sent(&later), vec![]);
    assert_eq!(later["token"], first["token"]);
}

/// Two clients in different languages, asking in turn over edits, each see their own
/// language's dates, as `render` draws them.
#[test]
fn two_clients_in_different_languages_alternating_each_see_their_own() {
    let s = session();
    let d = s
        .open(Arc::from(deck_with_a_date_field()), DocKind::Pptx, "deck.pptx")
        .unwrap();
    let day = "2026-03-04T09:00:00Z";
    let mut clients = [(Client::default(), german()), (Client::default(), french())];
    for round in 0..3 {
        for (client, locale) in &mut clients {
            let answer = update(&s, &d, client, &asked(day, locale));
            if round > 0 {
                // only the edit's groups: the date's are the client's own already
                assert_eq!(groups_sent(&answer), vec![(256, 1)], "round {round}");
            }
            assert_eq!(texts(&client.svgs()[0].1), rendered(&s, &d, day, locale));
            assert_eq!(client.svgs(), afresh_at(&s, &d, day, locale));
        }
        shape(&s, &d.to_string(), "256", round + 1);
    }
}

/// A token of an older deck feed, with no field key: the slides that may show a date field
/// are sent whole, under the ask's key.
#[test]
fn an_old_token_without_a_key_gets_the_date_field_slides() {
    let s = session();
    let d = s
        .open(Arc::from(deck_with_a_date_field()), DocKind::Pptx, "deck.pptx")
        .unwrap();
    let day = "2026-03-04T09:00:00Z";
    let mut client = Client::default();
    update(&s, &d, &mut client, &asked(day, &german()));
    let groups = client.slides[&256].groups.len();
    let token = client.token.clone().unwrap();
    client.token = Some(token.split('~').next().unwrap().to_owned());
    let answer = update(&s, &d, &mut client, &asked(day, &french()));
    assert_eq!(answer["full"], json!(false));
    assert_eq!(groups_sent(&answer), vec![(256, groups)]);
    assert_eq!(texts(&client.svgs()[0].1), rendered(&s, &d, day, &french()));
    assert!(answer["token"].as_str().unwrap().contains('~'));
}

/// The live view's page, which is not the slide's own, holds the texts `render` draws, each
/// saying of ligatures what it says there.
#[test]
fn the_feed_draws_text_with_its_letters_apart_as_render_does() {
    let given = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let part = "ppt/slides/slide1.xml";
    let slide = String::from_utf8(given.read(part).unwrap().unwrap().to_vec()).unwrap();
    let made = r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="Made"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="600000" y="400000"/><a:ext cx="2000000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr tIns="711200" bIns="0" anchor="ctr"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1800"/><a:t>titan office</a:t></a:r></a:p></p:txBody></p:sp></p:spTree>"#;
    let slide = slide.replacen("</p:spTree>", made, 1);
    let bytes = given.with_bytes(part, Arc::from(slide.into_bytes())).save().unwrap();
    let s = session();
    let d = s.open(Arc::from(bytes.as_slice()), DocKind::Pptx, "made.pptx").unwrap();
    // each text's own attributes, and its content
    let said = |svg: &str| -> Vec<String> {
        svg.split("<text ")
            .skip(1)
            .map(|t| t[..t.find("</text>").unwrap()].to_owned())
            .collect()
    };
    let mut client = Client::default();
    client.apply(&feed(&s, &d, None));
    let fed = said(&client.svgs()[0].1);
    let deck = Deck::read(Package::open(Arc::from(bytes.as_slice()), &Limits::default()).unwrap()).unwrap();
    let options = RenderOptions::at(ooxml_tools_slides::clock_at("1970-01-01"));
    let fonts = SlideFonts::of_deck(&deck, repo_office());
    let drawn = render_slide(&deck, &deck.slides()[0], &fonts, &options)
        .unwrap()
        .unwrap();
    assert_eq!(fed, said(&drawn.svg));
    assert!(
        fed.iter().all(|t| t.contains("style=\"font-variant-ligatures:none\"")),
        "{fed:?}"
    );
}
