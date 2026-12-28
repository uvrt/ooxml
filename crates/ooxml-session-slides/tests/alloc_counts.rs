//! The deck tools' allocations on small made-up decks, counted (efficiency audit E9, PR-time
//! guard): each tool's Rust allocations, counted by a counting global allocator, are held to
//! fixed bounds, and a read or edit of one slide must not follow the deck's size.  Parse
//! tables sized for a whole package on every part (H1: about 2.5 MB a part) fail the open's
//! bound here.  Deterministic: nothing is timed.
//!
//! A program of its own (not a module of tests/integration): the global allocator counts the
//! whole process, so this program runs one test, single-threaded, and nothing else.
//! Every name and figure here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "integration/common.rs"]
#[allow(dead_code)]
mod common;

use common::{call, new_deck, session, session_of};
use ooxml_session::DocKind;
use serde_json::{json, Value};
use stats_alloc::{Region, StatsAlloc, INSTRUMENTED_SYSTEM};
use std::alloc::System;
use std::io::Write;
use std::sync::Arc;

#[global_allocator]
static COUNTED: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn ok(reply: Value) -> Value {
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

/// A made-up deck of `slides` slides (new_document's deck, a title and three bullets each).
fn deck(slides: u32) -> Arc<[u8]> {
    let s = session();
    let d = new_deck(&s);
    for k in 1..=slides {
        ok(call(
            &s,
            "ppt_add_slide",
            json!({"doc": d.to_string(), "layout": "Title and Content", "title": format!("Quarter {k} review"),
                   "body": "Orders up\nReturns down\n  Mostly in the north"}),
        ));
    }
    Arc::from(s.save(&d).unwrap())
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

/// A session whose decks are drawn with the ooxml-fonts bundle's faces (`render`).
fn drawing_session() -> ooxml_session::Session {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    session_of(ooxml_session_slides::SlidesFormat {
        raster: Some(Arc::new(ooxml_slides_render::SlideRaster::folders(
            &[root.join("python/ooxml-fonts/src/ooxml_fonts/files")],
            false,
        ))),
        ..ooxml_session_slides::SlidesFormat::new(ooxml_fonts::testing::repo_office_tables())
    })
}

/// Every step on a deck of `slides` slides: (step, what it allocated).
fn steps(slides: u32) -> Vec<(&'static str, Made)> {
    let bytes = deck(slides);
    println!("deck of {slides} slides: {} bytes", bytes.len());
    let s = drawing_session();
    let mut out = Vec::new();
    let (id, made) = counted(|| s.open(bytes.clone(), DocKind::Pptx, "deck.pptx").unwrap());
    out.push(("open", made));
    let d = id.to_string();
    let mut step = |name: &'static str, tool: &str, args: Value| {
        let (_, made) = counted(|| ok(call(&s, tool, args)));
        out.push((name, made));
    };
    step(
        "ppt_read_slides",
        "ppt_read_slides",
        json!({"doc": d, "slides": [2], "detail": "compact"}),
    );
    // the first call to need the problems the deck opened with finds them (E10): render's
    // facts count the new ones; the next render validates only what changed (nothing)
    step("render", "render", json!({"doc": d, "slides": [1], "width": 200}));
    step(
        "render (other slide)",
        "render",
        json!({"doc": d, "slides": [2], "width": 200}),
    );
    step("describe", "describe", json!({"doc": d}));
    step(
        "ppt_add_slide",
        "ppt_add_slide",
        json!({"doc": d, "layout": "Title Only", "at": 2, "title": "Added"}),
    );
    step(
        "ppt_add_slide (next)",
        "ppt_add_slide",
        json!({"doc": d, "layout": "Title Only", "at": 3, "title": "Added again"}),
    );
    s.close(&id).unwrap();
    out
}

/// The bytes live now.
fn live() -> usize {
    let stats = COUNTED.stats();
    stats.bytes_allocated - stats.bytes_deallocated
}

/// What 60 edits of one slide (a made-up table of 40 cells, a text box) leave behind after the
/// first 20, 20 of them taken back and made again among them, in bytes: undo's steps, and no
/// model of the slide as each edit left it (12,606,484 bytes before those were let go).
fn left_by_edits() -> usize {
    let s = session();
    let d = new_deck(&s);
    let slide = ok(call(
        &s,
        "ppt_add_slide",
        json!({"doc": d.to_string(), "layout": "Title Only"}),
    ));
    let slide = slide["created"][0].clone();
    let data: Vec<Vec<String>> = (0..10)
        .map(|r| (0..4).map(|c| format!("Item {r}.{c}")).collect())
        .collect();
    let place = json!({"x": 40, "y": 100, "w": 640, "h": 300});
    let table = json!({"doc": d.to_string(), "slide": slide, "box": place, "data": data});
    ok(call(&s, "ppt_add_table", table));
    let item = json!({"preset": "textbox", "box": {"x": 40, "y": 40, "w": 200, "h": 30}, "text": "Box"});
    let made = ok(call(
        &s,
        "ppt_add_shape",
        json!({"doc": d.to_string(), "slide": slide, "items": [item]}),
    ));
    let target = made["created"][0].clone();
    let edit = |k: usize| {
        let item = json!({"target": target, "text": format!("Box {k}")});
        ok(call(&s, "ppt_set_text", json!({"doc": d.to_string(), "items": [item]})));
    };
    (0..20).for_each(edit);
    let before = live();
    (20..60).for_each(edit);
    ok(call(&s, "undo", json!({"doc": d.to_string(), "steps": 20})));
    ok(call(
        &s,
        "undo",
        json!({"doc": d.to_string(), "steps": 20, "redo": true}),
    ));
    let left = live().saturating_sub(before);
    s.close(&d).unwrap();
    left
}

/// The most those 40 edits leave, about 1.4 times what was measured (361,068 bytes, macOS).
const LEFT_BY_EDITS: usize = 500_000;

/// The slides of the small deck and of the big one (four times).
const SLIDES: u32 = 10;

/// Each step's most allocations and bytes on the small deck: about 1.25 times the higher of
/// what was measured on macOS and on the Linux runner (debug builds), rounded up. Measured
/// 2026-12-21 (E10: open reads the deck's structure only, its problems found by the first
/// call that needs them, here render; parts inflated by each thread's one inflater).
const MOST: [(&str, usize, usize); 7] = [
    // measured 3,813 allocations, 483,318 bytes (macOS); before E10 29,101 and 5,262,622
    ("open", 4_800, 605_000),
    // measured 6,174 and 698,239: its slide parsed by the read now, not by open
    ("ppt_read_slides", 7_800, 873_000),
    // measured 37,494 and 4,798,878: the problems the deck opened with found here
    ("render", 46_900, 6_000_000),
    // measured 17,097 and 3,398,145: validated where the deck changed only (nothing)
    ("render (other slide)", 21_400, 4_250_000),
    // measured 7,011 and 527,966
    ("describe", 8_800, 660_000),
    // measured 7,284 and 712,541
    ("ppt_add_slide", 9_200, 891_000),
    // measured 7,048 and 653,166
    ("ppt_add_slide (next)", 8_900, 817_000),
];

/// Before E10 (unchanged main 2545a301b, macOS, the same steps): open and the first render
/// together allocated 8,745,519 bytes (open 5,261,845, its problems found there; render
/// 3,483,674); the second render 22,740 allocations and 3,546,707 bytes (the whole deck
/// validated again). The open and first render together, and the second render, stay below.
const BEFORE_OPEN_AND_RENDER_BYTES: usize = 8_745_519;
const BEFORE_SECOND_RENDER: (usize, usize) = (22_740, 3_546_707);

/// The steps whose allocations must not follow the deck's size: at four times the slides at
/// most this many times the small deck's (measured 1.00 and 1.01).
const FLAT: [&str; 1] = ["ppt_read_slides"];
const FLAT_MOST: f64 = 1.5;

#[test]
fn each_tool_allocates_within_its_bound_on_a_small_deck() {
    // Once before counting: what a process makes once (tables, caches) is not a call's.
    drop(steps(2));
    let small = steps(SLIDES);
    let big = steps(SLIDES * 4);
    let mut over = Vec::new();
    for (((name, made), (_, made4)), (named, most_allocations, most_bytes)) in small.iter().zip(&big).zip(MOST) {
        assert_eq!(*name, named);
        // Straight to stderr, past the test harness's capture: the counts are in every CI log.
        writeln!(
            std::io::stderr(),
            "{name}: {} allocations, {} bytes at {SLIDES} slides; {} allocations, {} bytes at {}",
            made.allocations,
            made.bytes,
            made4.allocations,
            made4.bytes,
            SLIDES * 4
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
                "{name} follows the deck's size: {made:?} at {SLIDES} slides, {made4:?} at four times"
            ));
        }
    }
    assert_eq!(small.len(), MOST.len());
    let made = |name: &str| small.iter().find(|(n, _)| *n == name).map(|(_, m)| *m).unwrap();
    let opened_and_drawn = made("open").bytes + made("render").bytes;
    if opened_and_drawn >= BEFORE_OPEN_AND_RENDER_BYTES {
        over.push(format!(
            "open and the first render: {opened_and_drawn} bytes, not below {BEFORE_OPEN_AND_RENDER_BYTES}"
        ));
    }
    let second = made("render (other slide)");
    if second.allocations >= BEFORE_SECOND_RENDER.0 || second.bytes >= BEFORE_SECOND_RENDER.1 {
        over.push(format!(
            "the second render: {second:?}, not below {BEFORE_SECOND_RENDER:?}"
        ));
    }
    let left = left_by_edits();
    writeln!(
        std::io::stderr(),
        "40 edits of one slide, 20 undone and redone: {left} bytes left"
    )
    .unwrap();
    if left > LEFT_BY_EDITS {
        over.push(format!("40 edits of one slide left {left} bytes, past {LEFT_BY_EDITS}"));
    }
    assert!(over.is_empty(), "{}", over.join("\n"));
}
