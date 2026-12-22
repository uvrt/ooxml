//! The Word tools' allocations on small made-up documents, counted (efficiency audit E9,
//! PR-time guard): each tool's Rust allocations, counted by a counting global allocator, are
//! held to fixed bounds, and a small edit or read of the start must not follow the document's
//! size.  Deterministic: nothing is timed.
//!
//! A program of its own (not a module of tests/integration): the global allocator counts the
//! whole process, so this program runs one test, single-threaded, and nothing else.
//! Every name and figure here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "integration/common.rs"]
mod common;

use common::{Never, NoFonts, NoParts, Unlimited};
use ooxml_base::context::Timestamp;
use ooxml_base::{Clock, Context, Limits, Locale};
use ooxml_session::{CallContext, DocKind, Session, SessionConfig};
use ooxml_zip::{Method, NewEntry, Writer};
use serde_json::{json, Value};
use stats_alloc::{Region, StatsAlloc, INSTRUMENTED_SYSTEM};
use std::alloc::System;
use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

#[global_allocator]
static COUNTED: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

struct Still;
impl Clock for Still {
    fn now(&self) -> Timestamp {
        Timestamp {
            seconds: 1_795_000_000,
            nanos: 0,
        }
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}

fn session() -> Session {
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Still),
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    };
    Session::new(SessionConfig::default(), context, ooxml_session_word::formats(None))
}

const WORDS: [&str; 8] = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta"];

/// A made-up report of `paragraphs` paragraphs: a heading every 20, three runs each.
fn docx(paragraphs: u32) -> Arc<[u8]> {
    let ns = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml""#;
    let mut body = String::new();
    for i in 0..paragraphs {
        let id = format!("{:08X}", 0x1000_0000 + i);
        let style = if i % 20 == 0 {
            r#"<w:pPr><w:pStyle w:val="Heading1"/></w:pPr>"#
        } else {
            ""
        };
        body.push_str(&format!(r#"<w:p w14:paraId="{id}" w14:textId="77777777">{style}"#));
        for (k, rpr) in ["", "<w:rPr><w:b/></w:rPr>", "<w:rPr><w:i/></w:rPr>"]
            .iter()
            .enumerate()
        {
            let word = WORDS[(i as usize + k) % WORDS.len()];
            body.push_str(&format!(
                r#"<w:r>{rpr}<w:t xml:space="preserve">{word} {i} </w:t></w:r>"#
            ));
        }
        body.push_str("</w:p>");
    }
    let document = format!("<w:document {ns}><w:body>{body}<w:sectPr/></w:body></w:document>");
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let types = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let mut w = Writer::new();
    for (name, data) in [
        ("[Content_Types].xml", types.to_owned()),
        ("_rels/.rels", rels.to_owned()),
        ("word/document.xml", document),
    ] {
        let entry = NewEntry {
            name: name.into(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 33,
            external_attr: 0,
            create_system: 3,
        };
        w.add(&entry, data.as_bytes()).unwrap();
    }
    Arc::from(w.finish(b"").unwrap())
}

/// What one step allocated: bytes and allocations (reallocations included).
#[derive(Debug, Clone, Copy)]
struct Made {
    bytes: usize,
    allocations: usize,
}

fn counted<T>(step: impl FnOnce() -> T) -> (T, Made) {
    let region = Region::new(COUNTED);
    let out = step();
    let change = region.change();
    (
        out,
        Made {
            bytes: change.bytes_allocated,
            allocations: change.allocations + change.reallocations,
        },
    )
}

fn ok(reply: Value) -> Value {
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

/// Every step on a report of `paragraphs` paragraphs: (step, what it allocated).
fn steps(paragraphs: u32) -> Vec<(&'static str, Made)> {
    let bytes = docx(paragraphs);
    let s = session();
    let mut out = Vec::new();
    let (id, made) = counted(|| s.open(bytes.clone(), DocKind::Docx, "report.docx").unwrap());
    out.push(("open", made));
    let d = id.to_string();
    let mut step = |name: &'static str, tool: &str, args: Value| {
        let (_, made) = counted(|| ok(Value::Object(s.call(tool, args, &CallContext::default()).to_json())));
        out.push((name, made));
    };
    step("describe", "describe", json!({"doc": d}));
    step("word_read", "word_read", json!({"doc": d}));
    step(
        "word_set_text (first)",
        "word_set_text",
        json!({"doc": d, "target": "p:10000001", "text": "omega one"}),
    );
    step(
        "word_set_text (next)",
        "word_set_text",
        json!({"doc": d, "target": "p:10000002", "text": "omega two"}),
    );
    step("check", "check", json!({"doc": d, "include": ["validate", "fields"]}));
    s.close(&id).unwrap();
    out
}

/// The paragraphs of the small report (about 45 KB of document XML) and of the big one (four
/// times).
const PARAGRAPHS: u32 = 300;

/// Each step's most allocations and bytes on the small report: about 1.25 times the higher of
/// what was measured on macOS and on the Linux runner (2026-12-20, debug builds), rounded up.
const MOST: [(&str, usize, usize); 6] = [
    // measured 7,499 allocations, 768,529 bytes (2026-12-22); 11,180 and 1,297,645 with the
    // parser's `share-all`, which other crates' tests turn on in CI's build
    ("open", 14_000, 1_630_000),
    // measured 3,592 and 74,303
    ("describe", 4_500, 93_000),
    // measured 72,540 and 4,919,477
    ("word_read", 91_000, 6_150_000),
    // measured 7,332 and 679,073 (2026-12-22): the opened document is validated here, not at open
    ("word_set_text (first)", 9_200, 850_000),
    // measured 1,434 and 262,798
    ("word_set_text (next)", 1_800, 330_000),
    // measured 887 and 97,431
    ("check", 1_110, 122_000),
];

/// The steps whose allocations must not follow the document's size: at four times the
/// paragraphs at most this many times the small report's (measured 1.04 and 1.30).
const FLAT: [&str; 1] = ["word_set_text (next)"];
const FLAT_MOST: f64 = 1.5;

#[test]
fn each_tool_allocates_within_its_bound_on_a_small_report() {
    // Once before counting: what a process makes once (tables, caches) is not a call's.
    drop(steps(20));
    let small = steps(PARAGRAPHS);
    let big = steps(PARAGRAPHS * 4);
    let mut over = Vec::new();
    for (((name, made), (_, made4)), (named, most_allocations, most_bytes)) in small.iter().zip(&big).zip(MOST) {
        assert_eq!(*name, named);
        // Straight to stderr, past the test harness's capture: the counts are in every CI log.
        writeln!(
            std::io::stderr(),
            "{name}: {} allocations, {} bytes at {PARAGRAPHS} paragraphs; {} allocations, {} bytes at {}",
            made.allocations,
            made.bytes,
            made4.allocations,
            made4.bytes,
            PARAGRAPHS * 4
        )
        .unwrap();
        if made.allocations > most_allocations || made.bytes > most_bytes {
            over.push(format!(
                "{name}: {} allocations, {} bytes, past {most_allocations} and {most_bytes}",
                made.allocations, made.bytes
            ));
        }
        let grew = |a: usize, b: usize| b as f64 > a as f64 * FLAT_MOST;
        if FLAT.contains(name) && (grew(made.allocations, made4.allocations) || grew(made.bytes, made4.bytes)) {
            over.push(format!(
                "{name} follows the document's size: {made:?} at {PARAGRAPHS}, {made4:?} at four times"
            ));
        }
    }
    assert_eq!(small.len(), MOST.len());
    assert!(over.is_empty(), "{}", over.join("\n"));
}
