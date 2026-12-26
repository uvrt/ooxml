//! `ppt_follow_sample` and the formats of a copy's text (made-up data, main's ruling
//! `follow-own-text-2026-12-25`): a size, a weight, a face, an alignment, a margin the sample's
//! revision changed follows on every copy that did not set its own, by the value it replaced
//! where the copy's text is laid out unlike the sample's; what is kept is said, and a copy that
//! kept some is never counted as one that follows already.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_follow::{follow, ok, on, package, reopened, save, with_record, DECK};
use crate::slides_follow_boxes::{duplicate, local_ids, set};
use crate::slides_host::session;
use ooxml_host::HostSession;
use ooxml_slides::provenance::tags::slide_value;
use ooxml_slides::sample_colours::{LIMIT, SAMPLE_TAG};
use ooxml_slides::Deck;
use serde_json::{json, Value};

const HOLDERS: [&str; 3] = ["box", "placeholder", "cell"];

/// A text on the sample (slide 258) and its place there: a box, the title, or a table's cell.
struct Text {
    s: HostSession,
    local: String,
    cell: &'static str,
}

/// Paragraphs of runs, each its text and its size (0: none stated).
fn runs(paragraphs: &[&[(&str, f64)]]) -> Value {
    let run = |(text, size): &(&str, f64)| match *size {
        0.0 => json!({"text": text}),
        size => json!({"text": text, "size": size}),
    };
    paragraphs
        .iter()
        .map(|p| json!({"runs": p.iter().map(run).collect::<Vec<_>>()}))
        .collect()
}

impl Text {
    fn new(holder: &str, paragraphs: &Value) -> Text {
        let s = session(DECK);
        let at = json!({"x": 300, "y": 250, "w": 300, "h": 120});
        let (local, cell) = match holder {
            "placeholder" => ("2".to_owned(), ""),
            "cell" => {
                let table =
                    json!({"slide": "s:258", "box": at, "rows": 2, "columns": 2, "data": [["a", "b"], ["c", "d"]]});
                (local_ids(&ok(&s, "ppt_add_table", table)).remove(0), "/cell0,0")
            }
            _ => {
                let shape = json!({"slide": "s:258", "items": [{"preset": "rect", "text": "x", "box": at}]});
                (local_ids(&ok(&s, "ppt_add_shape", shape)).remove(0), "")
            }
        };
        let text = Text { s, local, cell };
        text.write(258, paragraphs);
        text
    }

    fn at(&self, slide: u32) -> String {
        format!("{}{}", on(slide, &self.local), self.cell)
    }

    fn write(&self, slide: u32, paragraphs: &Value) {
        let item = json!({"target": self.at(slide), "paragraphs": paragraphs});
        ok(&self.s, "ppt_set_text", json!({"items": [item]}));
    }

    /// The text at `part` (`/p0`, `/p1/r0`, or all) of `slide` given `format`.
    fn format(&self, slide: u32, part: &str, format: Value) {
        let mut item = format;
        item["target"] = json!(format!("{}{part}", self.at(slide)));
        ok(&self.s, "ppt_format_text", json!({"items": [item]}));
    }

    /// Its XML on `slide`, its runs' language left out.
    fn xml(&self, slide: u32) -> String {
        let deck = Deck::read(package(&save(&self.s))).unwrap();
        let part = deck.slide(slide).unwrap().part.clone();
        let xml = String::from_utf8(deck.package().read(&part).unwrap().unwrap().to_vec()).unwrap();
        let rest = &xml[xml.find(&format!("<p:cNvPr id=\"{}\"", self.local)).unwrap()..];
        let end = if self.cell.is_empty() { "</p:txBody>" } else { "</a:tc>" };
        rest[..rest.find(end).unwrap()].replace(" lang=\"en-US\"", "")
    }

    /// What each run on `slide` states as `name`.
    fn runs(&self, slide: u32, name: &str) -> Vec<String> {
        let xml = self.xml(slide);
        let runs = xml.split("<a:r>").skip(1);
        runs.map(|run| {
            let run = &run[..run.find("<a:t").unwrap()];
            let at = run.find(&format!(" {name}=\"")).map(|at| at + name.len() + 3);
            at.map_or(String::new(), |at| run[at..].split('"').next().unwrap().to_owned())
        })
        .collect()
    }

    fn follow(&self) -> Value {
        follow(&self.s, json!({}))
    }
}

/// The `text` entry of each copy that has one: its slide and why.
fn kept(reply: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for copy in reply["data"]["copies"].as_array().unwrap() {
        for entry in copy["not_followed"].as_array().into_iter().flatten() {
            if entry["kind"] == json!("text") {
                let text = |v: &Value| v.as_str().unwrap().to_owned();
                out.push((text(&copy["slide"]), text(&entry["why"])));
            }
        }
    }
    out
}

fn is_clean(reply: &Value) {
    assert_eq!(kept(reply), [], "{reply:#}");
    assert!(!reply["warnings"].to_string().contains("text formats"), "{reply:#}");
}

#[test]
fn a_format_the_copy_never_changed_follows_on_every_kind_of_text() {
    let insets = |n: i64| json!({"left": n, "top": n, "right": n, "bottom": n});
    for holder in HOLDERS {
        let text = Text::new(holder, &runs(&[&[("Alpha", 20.0)], &[("Beta", 20.0)]]));
        text.format(258, "", json!({"bold": false, "italic": false, "underline": false, "font": "Arial",
            "align": "left", "line_spacing": 1, "space_before": 2, "bullet": "none", "insets": insets(4), "anchor": "top"}));
        duplicate(&text.s, 2);
        let own = json!([{"target": text.at(260), "text": "Gamma\nDelta"}]);
        ok(&text.s, "ppt_set_text", json!({"items": own}));
        text.format(258, "", json!({"size": 28, "bold": true, "italic": true, "underline": true, "font": "Georgia",
            "align": "center", "line_spacing": 1.5, "space_before": 9, "bullet": "bullet", "insets": insets(12), "anchor": "middle"}));
        let reply = text.follow();
        assert_eq!(reply["data"]["followed"], json!(2), "{reply:#}");
        is_clean(&reply);
        assert_eq!(text.runs(259, "sz"), ["2800", "2800"], "{holder}");
        assert_eq!(text.xml(259), text.xml(258), "{holder}");
        let other = text.xml(260).replace("Gamma", "Alpha").replace("Delta", "Beta");
        assert_eq!(other, text.xml(258), "{holder}");
        // nothing changed since: nothing is written
        let before = save(&text.s);
        let again = text.follow();
        assert_eq!(again["data"]["unchanged"], json!(2), "{again:#}");
        assert_eq!(save(&text.s), before, "{holder}");
    }
}

#[test]
fn a_copy_keeps_its_own_the_other_follows_and_it_is_not_said_to_follow() {
    for holder in HOLDERS {
        let text = Text::new(holder, &runs(&[&[("Alpha", 20.0)]]));
        text.format(258, "", json!({"align": "left"}));
        duplicate(&text.s, 2);
        text.format(259, "", json!({"size": 11, "align": "right"}));
        text.format(258, "", json!({"size": 28, "align": "center"}));
        let reply = text.follow();
        assert_eq!(
            (text.runs(259, "sz"), text.runs(260, "sz")),
            (vec!["1100".into()], vec!["2800".into()])
        );
        assert!(text.xml(259).contains("algn=\"r\"") && text.xml(260).contains("algn=\"ctr\""));
        let why = format!("align, size ({}): own kept, the sample changed too", text.at(259));
        assert_eq!(kept(&reply), [("s:259".to_owned(), why)], "{reply:#}");
        let counts = ["followed", "unchanged", "text_kept"].map(|n| reply["data"][n].clone());
        assert_eq!(counts, [1, 0, 1].map(|n| json!(n)));
        let summary = reply["summary"].as_str().unwrap();
        assert!(
            summary.contains("1 followed, 0 already follow, 1 text kept"),
            "{summary}"
        );
        let take = on(258, &text.local);
        assert!(
            reply["warnings"]
                .to_string()
                .contains(&format!("take: [\\\"{take}\\\"]")),
            "{reply:#}"
        );
        // said once; the sample's by take, then nothing is left to say
        is_clean(&text.follow());
        let taken = follow(&text.s, json!({"take": [take]}));
        assert_eq!(text.xml(259), text.xml(258), "{holder}");
        assert!(taken["warnings"].to_string().contains("lost"), "{taken:#}");
        is_clean(&text.follow());
    }
}

#[test]
fn an_own_alignment_or_margin_stays_when_the_sample_changed_something_else() {
    for holder in HOLDERS {
        let text = Text::new(holder, &runs(&[&[("Alpha", 20.0)]]));
        duplicate(&text.s, 1);
        let insets = json!({"left": 20, "top": 20, "right": 20, "bottom": 20});
        text.format(
            259,
            "",
            json!({"align": "right", "insets": insets, "anchor": "bottom", "line_spacing": 2}),
        );
        text.format(258, "", json!({"italic": true, "space_after": 7}));
        let own = text.xml(259);
        let reply = text.follow();
        is_clean(&reply);
        let new = text.xml(259);
        assert_eq!(text.runs(259, "i"), ["1"], "{holder}");
        assert!(new.contains("<a:spcAft>"), "{new}");
        for held in [
            "algn=\"r\"",
            "=\"254000\"",
            "anchor=\"b\"",
            "<a:lnSpc><a:spcPct val=\"200000\"/></a:lnSpc>",
        ] {
            assert!(own.contains(held) && new.contains(held), "{holder} {held}: {new}");
        }
    }
}

#[test]
fn one_changed_paragraph_is_not_spread_over_its_level() {
    // (as many paragraphs, other runs)
    let text = Text::new("box", &runs(&[&[("Head", 20.0)], &[("Body", 20.0), (" end", 20.0)]]));
    duplicate(&text.s, 1);
    text.write(259, &runs(&[&[("Own", 20.0)], &[("one run", 20.0)]]));
    text.format(258, "/p0", json!({"size": 28, "align": "right", "color": "#AA0000"}));
    is_clean(&text.follow());
    assert_eq!(text.runs(259, "sz"), ["2800", "2000"]);
    assert_eq!(text.xml(259).matches("AA0000").count(), 1);
    assert_eq!(text.xml(259).matches("algn=\"r\"").count(), 1);
    // a run the copy has no one place for: named
    text.format(258, "/p1/r1", json!({"size": 9}));
    let reply = text.follow();
    assert_eq!(text.runs(259, "sz"), ["2800", "2000"]);
    let why = "changed on a part of the sample's text this copy's has no one place for";
    let said = format!("size ({}): {why}", text.at(259));
    assert_eq!(kept(&reply), [("s:259".to_owned(), said)], "{reply:#}");
    assert_eq!(reply["data"]["unchanged"], json!(0));
}

#[test]
fn another_number_of_paragraphs_follows_by_the_value_replaced() {
    let five = |head: f64, line: f64| {
        let line = [("Own", line)];
        runs(&[&[("Head", head)], &line, &line, &line, &line])
    };
    let text = Text::new("box", &runs(&[&[("Head", 28.0)], &[("One", 14.0)], &[("Two", 14.0)]]));
    duplicate(&text.s, 1);
    text.write(259, &five(28.0, 14.0));
    text.format(258, "/p0", json!({"size": 32}));
    is_clean(&text.follow());
    assert_eq!(text.runs(259, "sz"), ["3200", "1400", "1400", "1400", "1400"]);
    // two alike, one changed: which of the copy's is meant is not known
    let text = Text::new("box", &runs(&[&[("One", 20.0)], &[("Two", 20.0)]]));
    duplicate(&text.s, 1);
    text.write(259, &five(20.0, 20.0));
    text.format(258, "/p0", json!({"size": 28}));
    let reply = text.follow();
    assert_eq!(text.runs(259, "sz"), ["2000"; 5]);
    assert!(kept(&reply)[0].1.contains("no one place"), "{reply:#}");
    // what was 28 and what was 20 both 32 now: the copy's 20 has one new value
    text.format(258, "", json!({"size": 32}));
    let reply = text.follow();
    is_clean(&reply);
    assert_eq!(text.runs(259, "sz"), ["3200"; 5]);
}

#[test]
fn a_value_is_matched_as_drawn_inherited_or_stated() {
    // (a run that states no size is drawn at 18 points here)
    let text = Text::new("box", &runs(&[&[("One", 18.0)], &[("Two", 0.0)], &[("Three", 12.0)]]));
    duplicate(&text.s, 1);
    text.write(259, &runs(&[&[("Own", 18.0)], &[("own", 12.0)]]));
    text.format(258, "/p0", json!({"size": 24}));
    text.format(258, "/p1", json!({"size": 24}));
    is_clean(&text.follow());
    assert_eq!(text.runs(259, "sz"), ["2400", "1200"]);
}

/// `text` reopened with every run of it on `slide` stating `cap`, which no tool sets.
fn capitals(text: &mut Text, slide: u32, cap: &str) {
    let package = package(&save(&text.s));
    let part = Deck::read(package.clone()).unwrap().slide(slide).unwrap().part.clone();
    let xml = String::from_utf8(package.read(&part).unwrap().unwrap().to_vec()).unwrap();
    let from = xml.find(&format!("<p:cNvPr id=\"{}\"", text.local)).unwrap();
    let (before, shape) = xml.split_at(from);
    let changed = format!(
        "{before}{}",
        shape.replace("<a:rPr ", &format!("<a:rPr cap=\"{cap}\" "))
    );
    let changed = package.with_bytes(&part, std::sync::Arc::from(changed.into_bytes()));
    text.s = session(&changed.save().unwrap());
}

#[test]
fn capitals_are_matched_as_drawn_and_follow() {
    let mut text = Text::new("box", &runs(&[&[("One", 20.0)], &[("Two", 20.0)], &[("Three", 20.0)]]));
    duplicate(&text.s, 2);
    text.write(259, &runs(&[&[("Own", 20.0)]]));
    text.write(260, &runs(&[&[("Own", 20.0)]]));
    capitals(&mut text, 259, "none");
    capitals(&mut text, 260, "small");
    capitals(&mut text, 258, "all");
    let reply = text.follow();
    // the first is drawn as the sample was, the second in capitals of its own
    assert_eq!(text.runs(259, "cap"), ["all"], "{reply:#}");
    assert_eq!(text.runs(260, "cap"), ["small"], "{reply:#}");
    assert!(kept(&reply)[0].1.starts_with("capitals ("), "{reply:#}");
}

#[test]
fn an_agents_bold_words_stay_while_the_size_follows() {
    let text = Text::new("box", &runs(&[&[("Alpha beta", 20.0)]]));
    duplicate(&text.s, 2);
    let words = |size: Value| {
        let mut each = [
            json!({"text": "Own "}),
            json!({"text": "bold", "bold": true}),
            json!({"text": " words"}),
        ];
        for run in each.iter_mut().filter(|_| !size.is_null()) {
            run["size"] = size.clone();
        }
        json!([{"runs": each}])
    };
    text.write(259, &words(json!(20)));
    text.write(260, &words(Value::Null));
    text.format(258, "", json!({"size": 28}));
    is_clean(&text.follow());
    for slide in [259, 260] {
        assert_eq!(text.runs(slide, "sz"), ["2800"; 3], "{slide}");
        assert_eq!(text.runs(slide, "b"), ["", "1", ""], "{slide}");
    }
}

#[test]
fn two_revisions_are_followed_across_a_save() {
    let mut text = Text::new("box", &runs(&[&[("Alpha", 20.0)]]));
    duplicate(&text.s, 1);
    text.s = reopened(&text.s);
    for size in [28, 12] {
        text.format(258, "", json!({"size": size}));
        is_clean(&text.follow());
        assert_eq!(text.runs(259, "sz"), [format!("{size}00")]);
        text.s = reopened(&text.s);
    }
}

/// The deck of `text` with the texts' formats taken out of the record of slide 259, as an
/// earlier release wrote it.
fn forgotten(text: &mut Text) {
    let package = package(&save(&text.s));
    let part = Deck::read(package.clone()).unwrap().slide(259).unwrap().part.clone();
    let record = slide_value(&package, &part, SAMPLE_TAG).unwrap().unwrap();
    let mut record: Value = serde_json::from_str(&record).unwrap();
    for of in record["of"].as_array_mut().unwrap() {
        assert!(of.as_object_mut().unwrap().remove("text").is_some());
    }
    text.s = with_record(&text.s, 259, Some(&record.to_string()));
}

#[test]
fn a_record_of_an_earlier_release_keeps_a_stated_size_says_so_once_and_records() {
    let mut text = Text::new("box", &runs(&[&[("Alpha", 20.0)]]));
    duplicate(&text.s, 1);
    forgotten(&mut text);
    text.format(258, "", json!({"size": 28, "align": "right"}));
    let reply = text.follow();
    assert_eq!(text.runs(259, "sz"), ["2000"]);
    assert!(text.xml(259).contains("algn=\"r\""), "a paragraph's follows as before");
    let why = format!("size ({}): own kept, nothing records what the sample had", text.at(259));
    assert_eq!(kept(&reply), [("s:259".to_owned(), why)], "{reply:#}");
    is_clean(&text.follow());
    text.format(258, "", json!({"bold": true}));
    is_clean(&text.follow());
    assert_eq!(
        (text.runs(259, "sz"), text.runs(259, "b")),
        (vec!["2000".into()], vec!["1".into()])
    );
}

/// A copy (259) of an earlier release's record, and a revision of its sample beside it (260)
/// with another size; what `between` does to the old version in the meantime.
fn beside(between: impl Fn(&Text)) -> (Text, Value) {
    let mut text = Text::new("box", &runs(&[&[("Alpha", 20.0)]]));
    duplicate(&text.s, 1);
    forgotten(&mut text);
    duplicate(&text.s, 1);
    text.format(260, "", json!({"size": 28}));
    between(&text);
    let reply = ok(
        &text.s,
        "ppt_follow_sample",
        json!({"sample": "s:260", "copies": ["s:259"]}),
    );
    (text, reply)
}

#[test]
fn the_old_version_beside_its_revision_tells_what_an_earlier_record_does_not() {
    let (text, reply) = beside(|_| {});
    assert_eq!(text.runs(259, "sz"), ["2800"]);
    is_clean(&reply);
    // its text was changed since, also to the revision's size: the copy keeps its own, said
    for size in [16, 28] {
        let (text, reply) = beside(|text| text.format(258, "", json!({"size": size})));
        assert_eq!(text.runs(259, "sz"), ["2000"], "{size}");
        assert!(kept(&reply)[0].1.contains("nothing records"), "{size}: {reply:#}");
    }
    // a colour or a number of it is not as recorded: it tells nothing
    let (text, reply) = beside(|text| set(&text.s, &on(258, &text.local), json!({"w": 90})));
    assert_eq!(text.runs(259, "sz"), ["2000"]);
    assert!(kept(&reply)[0].1.contains("nothing records"), "{reply:#}");
}

/// The record's cost: 40 shapes of two paragraphs each, their texts' formats in characters.
#[test]
fn the_formats_of_forty_shapes_take_little_of_a_record() {
    let s = session(DECK);
    let shape = |n: usize| {
        let at = json!({"x": 10 + 60 * (n % 10), "y": 100 + 60 * (n / 10), "w": 50, "h": 50});
        json!({"preset": "rect", "text": format!("Item {n}\nmore"), "box": at})
    };
    let shapes: Vec<Value> = (0..40).map(shape).collect();
    let made = local_ids(&ok(&s, "ppt_add_shape", json!({"slide": "s:258", "items": shapes})));
    let sizes = made
        .iter()
        .enumerate()
        .map(|(n, id)| json!({"target": on(258, id), "size": 10 + n % 4}));
    ok(&s, "ppt_format_text", json!({"items": sizes.collect::<Vec<_>>()}));
    duplicate(&s, 1);
    let package = package(&save(&s));
    let part = Deck::read(package.clone()).unwrap().slide(259).unwrap().part.clone();
    let record = slide_value(&package, &part, SAMPLE_TAG).unwrap().unwrap();
    let value: Value = serde_json::from_str(&record).unwrap();
    let text = value["of"][0]["text"].to_string().len();
    println!("record {} characters, texts {text}", record.len());
    assert!(text < 1500 && record.len() < LIMIT / 4, "{text} of {}", record.len());
    assert!(!record.contains("Item"));
}
