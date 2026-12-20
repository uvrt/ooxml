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

use common::{call, new_deck, session};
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

/// Every step on a deck of `slides` slides: (step, what it allocated).
fn steps(slides: u32) -> Vec<(&'static str, Made)> {
    let bytes = deck(slides);
    println!("deck of {slides} slides: {} bytes", bytes.len());
    let s = session();
    let mut out = Vec::new();
    let (id, made) = counted(|| s.open(bytes.clone(), DocKind::Pptx, "deck.pptx").unwrap());
    out.push(("open", made));
    let d = id.to_string();
    let mut step = |name: &'static str, tool: &str, args: Value| {
        let (_, made) = counted(|| ok(call(&s, tool, args)));
        out.push((name, made));
    };
    step("describe", "describe", json!({"doc": d}));
    step(
        "ppt_read_slides",
        "ppt_read_slides",
        json!({"doc": d, "slides": [2], "detail": "compact"}),
    );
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

/// The slides of the small deck and of the big one (four times).
const SLIDES: u32 = 10;

/// Each step's most allocations and bytes on the small deck: about 1.25 times the higher of
/// what was measured on macOS and on the Linux runner (2026-12-20, debug builds; within 0.1%
/// of each other), rounded up.
const MOST: [(&str, usize, usize); 5] = [
    // measured 29,101 allocations, 5,262,622 bytes (macOS); 29,097 and 5,262,182 (Linux)
    ("open", 36_500, 6_600_000),
    // measured 9,699 and 703,493 on both
    ("describe", 12_200, 880_000),
    // measured 1,028 and 125,502 on both
    ("ppt_read_slides", 1_300, 157_000),
    // measured 8,262 and 744,099; 8,257 and 743,763
    ("ppt_add_slide", 10_400, 940_000),
    // measured 7,997 and 712,253; 7,996 and 712,181
    ("ppt_add_slide (next)", 10_000, 900_000),
];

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
    assert!(over.is_empty(), "{}", over.join("\n"));
}
