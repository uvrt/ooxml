//! References to values (`{{d:made/a_b/note}}`) in the Markdown of `ppt_draft_slides` (made-up data):
//! a draft that names its values is the draft with them typed in, but for the record each shape
//! keeps of them; no code and no stand-in of one is left in the deck or the reply; what cannot be
//! filled in is refused at once with nothing made.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use crate::slides_tiles::{ok, part, DECK};
use ooxml_host::HostSession;
use ooxml_session::datasets::DatasetEntry;
use ooxml_tools::datasets::Dataset;
use ooxml_tools::sources::Cell;
use serde_json::{json, Value};
use std::sync::Arc;

const PHOTO: &[u8] = include_bytes!("../data/icons/photo.png");
const LONG: &str = "The north gate was painted in spring and the south gate after it, so both are dry by summer. ";

/// Each row's key, its note, and how that is typed in Markdown.
fn rows() -> Vec<(&'static str, String, String)> {
    let long = LONG.repeat(6).trim_end().to_owned();
    let same = |key, note: &str| (key, note.to_owned(), note.to_owned());
    vec![
        same("plain", "Access"),
        same("a_b_c", "Under"),
        same("x*y*z", "Stars"),
        ("p|q", "Bar | bar".into(), "Bar \\| bar".into()),
        (
            "marks",
            "# *a* **b** `c` [d](e) <f> &amp;".into(),
            "\\# \\*a\\* \\*\\*b\\*\\* \\`c\\` \\[d](e) \\<f> &amp;amp;".into(),
        ),
        ("long", long.clone(), long),
        ("lines", "One\nTwo\r\nThree\n".into(), "One<br>Two<br>Three".into()),
        ("blank", " \n ".into(), String::new()),
        ("list", "- no list".into(), "\\- no list".into()),
    ]
}

fn host() -> HostSession {
    let s = session(DECK);
    let text = |t: &str| Cell::Text(t.to_owned());
    let made = rows().into_iter().map(|(key, note, _)| vec![text(key), text(&note)]);
    let made = Dataset::new(["key", "note"].map(str::to_owned).to_vec(), made.collect()).unwrap();
    s.keep_datasets(vec![DatasetEntry::new(
        "made",
        Arc::new(made.with_keys(1).unwrap()),
        None,
    )])
    .unwrap();
    s.add_blob(Arc::from(PHOTO), "photo.png", None).unwrap();
    s
}

fn draft(s: &HostSession, markdown: &str) -> Value {
    call(s, "ppt_draft_slides", json!({"doc": "d1", "markdown": markdown}))
}

/// `@key@` in `markdown` as the reference to its note, and as the note typed.
fn both(markdown: &str) -> (String, String) {
    rows().into_iter().fold(
        (markdown.to_owned(), markdown.to_owned()),
        |(coded, typed), (key, _, note)| {
            let slot = format!("@{key}@");
            (
                coded.replace(&slot, &format!("{{{{d:made/{key}/note}}}}")),
                typed.replace(&slot, &note),
            )
        },
    )
}

/// The deck's slides and notes without what a shape keeps of its values: its tags, and the id they
/// know it by.
fn drawn(s: &HostSession) -> String {
    let mut out = part(s, "/slides/") + &part(s, "/notesSlides/");
    for (open, close) in [
        ("<p:custDataLst>", "</p:custDataLst>"),
        ("<a:extLst><a:ext uri=\"{4D9F3A21-", "</a:extLst>"),
    ] {
        while let Some(from) = out.find(open) {
            let to = from + out[from..].find(close).unwrap() + close.len();
            out.replace_range(from..to, "");
        }
    }
    out.replace("<p:nvPr></p:nvPr>", "<p:nvPr/>")
        .replace("></p:cNvPr>", "/>")
}

fn no_stand_in(text: &str) {
    let left = text.chars().find(|c| ('\u{fdd0}'..='\u{fdef}').contains(c));
    assert!(
        left.is_none() && !text.contains("%EF%B7") && !text.contains("{{d:"),
        "{text}"
    );
}

const DRAFTS: [(&str, &str, usize); 14] = [
    ("a title and a list", "# Level @plain@\n\n- One @plain@\n- @plain@ and @a_b_c@\n  - @x*y*z@\n", 5),
    ("the first slide's look", "# @plain@\n\n@long@\n", 2),
    ("a title alone", "# @long@\n", 1),
    ("a title and nothing named", "# @blank@\n\n- One\n", 0),
    ("nothing at all", "# @blank@\n", 0),
    ("a paragraph of nothing", "# A\n\n@blank@\n\n- One\n", 0),
    ("only a paragraph of nothing", "# A\n\n@blank@\n", 0),
    ("two lists", "# A\n\n- @long@\n- b\n\n1. @plain@\n2. @lines@\n", 3),
    ("marks", "# **@a_b_c@** x\n\n- **@x*y*z@**, *@plain@*, ~~@plain@~~, **so @p|q@!**\n- `@plain@` [@plain@](https://example.com/a)\n", 7),
    ("what looks like Markdown", "# @marks@\n\n@list@\n\n- @marks@\n- @list@\n\n> @marks@\n", 5),
    ("lines", "# @lines@\n\n- a @lines@ b\n- c\n", 2),
    ("a table", "# T\n\n| Name | @plain@ |\n|---|---|\n| @p|q@ | @long@ |\n| **@a_b_c@** | @long@ |\n| @blank@ | @lines@ |\n", 6),
    ("notes", "# A\n\n- One\n\nNotes: Say @plain@\n\n- and @lines@\n", 0),
    ("a picture", "# A\n\n![Seen: @plain@ @p|q@](b1)\n\n- @plain@\n", 1),
];

#[test]
fn a_draft_is_that_with_its_values_typed() {
    for (name, markdown, kept) in DRAFTS {
        let (coded, typed) = both(markdown);
        let (with, without) = (host(), host());
        let mut reply = draft(&with, &coded);
        let expected = draft(&without, &typed);
        assert_eq!(expected["ok"], json!(true), "{name}: {expected:#}");
        assert_eq!(reply["ok"], json!(true), "{name}: {reply:#}");
        let facts = reply["data"].as_object_mut().unwrap().remove("facts");
        assert!(!facts.unwrap().as_array().unwrap().is_empty(), "{name}");
        assert_eq!(reply, expected, "{name}");
        let (one, other) = (drawn(&with), drawn(&without));
        let same = one.bytes().zip(other.bytes()).take_while(|(a, b)| a == b).count();
        let tail = |text: &str| {
            String::from_utf8_lossy(&text.as_bytes()[same..])
                .chars()
                .take(300)
                .collect::<String>()
        };
        assert!(one == other, "{name}: {}\n{}", tail(&one), tail(&other));
        no_stand_in(&reply.to_string());
        no_stand_in(&part(&with, ""));
        // each value's record, in its shape's own
        let records = part(&with, "/tags/");
        assert_eq!(records.matches("d:made/").count(), kept, "{name}: {records}");
        ok(&with, "undo", json!({"doc": "d1"}));
        assert_eq!(part(&with, "/slides/"), part(&host(), "/slides/"), "{name}");
    }
}

/// Where a record says a value is, it is: another text written over the rest keeps it.
#[test]
fn a_value_keeps_its_source_where_it_stands() {
    let s = host();
    let (coded, _) = both("# Level @plain@\n\n- One\n- so @lines@ and @a_b_c@\n\n| A |\n|---|\n| x @plain@ |\n");
    ok(&s, "ppt_draft_slides", json!({"doc": "d1", "markdown": coded}));
    for key in ["plain", "lines", "a_b_c"] {
        let scale = json!({"targets": [format!("{{{{d:made/{key}/note}}}}")], "steps": [{"fill": "63BE7B", "value": rows().iter().find(|r| r.0 == key).unwrap().1}]});
        let styled = ok(&s, "style_by_value", json!({"doc": "d1", "scale": scale}));
        let count = if key == "plain" { 2 } else { 1 };
        assert_eq!(styled["changed"].as_array().unwrap().len(), count, "{key}: {styled:#}");
    }
}

#[test]
fn a_code_written_as_text_stays_one() {
    let s = host();
    let markdown = "# A \\{{d:made/plain/note}}\n\n- {{name}} and \\{{name}} <!-- {{d:made/none/note}} -->\n\n<!-- layout: {{d:made/none/note}} -->\n# B\n\n<!-- ph: body 7 -->\n- One\n";
    let reply = draft(&s, markdown);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let slides = part(&s, "/slides/");
    assert!(slides.contains("A {{d:made/plain/note}}") && slides.contains("{{name}} and {{name}}"));
    assert!(!slides.contains("none"));
    assert_eq!(
        reply["checks"]["unresolved_references"].as_array().unwrap().len(),
        1,
        "{reply:#}"
    );
}

/// Every one in one refusal, and those in an address, where no value goes.
#[test]
fn what_cannot_be_filled_in_is_refused_at_once() {
    let s = host();
    let before = part(&s, "");
    let refused = |markdown: &str, says: &[&str]| {
        let reply = draft(&s, markdown);
        assert_eq!(reply["ok"], json!(false), "{markdown}: {reply:#}");
        for said in says {
            let message = reply["error"]["message"].as_str().unwrap();
            assert!(message.contains(said), "{said}: {message}");
        }
        no_stand_in(&reply["error"]["message"].as_str().unwrap().replace("{{d:", ""));
        assert_eq!(part(&s, ""), before);
    };
    refused("# {{d:made/none/note}}\n", &["none"]);
    let all = "# {{d:made/none/note}}\n\n- {{d:made/plain/size}} {{d:made/plain/note}}\n\n| {{d:gone/1/a}} |\n|---|\n| b |\n\nNotes: {{d:made/never/note}}\n";
    refused(
        all,
        &[
            "4 reference(s)",
            "{{d:made/none/note}}: ",
            "{{d:made/plain/size}}: ",
            "{{d:gone/1/a}}: ",
            "{{d:made/never/note}}: ",
        ],
    );
    for address in [
        "[a]({{d:made/plain/note}})",
        "[a](https://{{d:made/plain/note}}/x)",
        "[a](https://example.com/{{d:made/plain/note}})",
        "![a]({{d:made/plain/note}})",
    ] {
        refused(
            &format!("# A\n\n{address}\n"),
            &["{{d:made/plain/note}}", "address of a link"],
        );
    }
    let many = |n: usize| format!("# A\n\n- One\n{}", "- {{d:made/plain/note}}\n".repeat(n));
    refused(&many(51), &["more than 50 references in one text"]);
    assert_eq!(draft(&s, &many(50))["ok"], json!(true));
}

/// The tool takes no retry key of its own; the batch it is in does.
#[test]
fn a_batch_reads_what_it_made_and_repeated_with_its_key_drafts_once() {
    let s = host();
    let ops = json!([
        {"tool": "ppt_add_slide", "arguments": {"doc": "d1", "layout": "Blank", "ref": "made"}},
        {"tool": "ppt_draft_slides", "arguments": {"doc": "d1", "markdown": "# See slide {{slide:$made}}\n\n- {{d:made/a_b_c/note}}\n"}},
    ]);
    let reply = ok(&s, "batch", json!({"ops": ops, "key": "k1"}));
    let described = ok(&s, "describe", json!({"doc": "d1"}));
    let at = described["data"]["slides"].as_array().unwrap().len() - 1;
    let slides = part(&s, "/slides/");
    assert!(
        slides.contains(&format!("See slide {at}<")) && slides.contains(">Under<"),
        "{reply:#}"
    );
    ok(&s, "batch", json!({"ops": ops, "key": "k1"}));
    assert_eq!(part(&s, "/slides/"), slides);
    ok(&s, "undo", json!({"doc": "d1"}));
    assert!(!part(&s, "/slides/").contains("See slide"));
}
