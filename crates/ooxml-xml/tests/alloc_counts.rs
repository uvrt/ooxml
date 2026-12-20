//! The parser's allocations for a tiny part, counted (efficiency audit E9, PR-time guard):
//! a part of about 1 KB is parsed and its Rust allocations, counted by a counting global
//! allocator, are held to fixed bounds.  Sharing tables sized for a whole package rather than
//! the part (H1: about 2.5 MB allocated and zeroed per parse) or a per-node allocation added
//! fail here, deterministically, without timing anything.
//!
//! A program of its own (not a module of tests/integration): the global allocator counts the
//! whole process, so this program runs one test, single-threaded, and nothing else.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use stats_alloc::{Region, StatsAlloc, INSTRUMENTED_SYSTEM};
use std::alloc::System;

#[global_allocator]
static COUNTED: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

/// A made-up part of about 1 KB: a paragraph list of six runs each.
fn tiny_part() -> Vec<u8> {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for i in 0..4 {
        xml.push_str(r#"<w:p><w:pPr><w:pStyle w:val="Body"/></w:pPr>"#);
        for word in ["alpha", "beta", "gamma"] {
            xml.push_str(&format!(
                r#"<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">{word} {i} </w:t></w:r>"#
            ));
        }
        xml.push_str("</w:p>");
    }
    xml.push_str("</w:body></w:document>");
    xml.into_bytes()
}

#[test]
fn a_tiny_part_parses_in_few_small_allocations() {
    let part = tiny_part();
    let limits = ooxml_xml::Limits::default();
    // Once before counting: anything made once per process (none expected) is not the parse's.
    drop(ooxml_xml::parse(&part, &limits).unwrap());
    let region = Region::new(COUNTED);
    let tree = ooxml_xml::parse(&part, &limits).unwrap();
    let made = region.change();
    drop(tree);
    let allocations = made.allocations + made.reallocations;
    let kb = part.len() as f64 / 1024.0;
    println!(
        "parse of {} bytes: {} allocations ({:.1} per KB), {} bytes allocated ({:.2} per part byte)",
        part.len(),
        allocations,
        allocations as f64 / kb,
        made.bytes_allocated,
        made.bytes_allocated as f64 / part.len() as f64,
    );
    assert!(part.len() > 900 && part.len() < 1600, "{}", part.len());
    assert!(
        allocations <= MOST_ALLOCATIONS,
        "{allocations} allocations, past {MOST_ALLOCATIONS}"
    );
    assert!(
        made.bytes_allocated <= MOST_BYTES,
        "{} bytes allocated, past {MOST_BYTES}",
        made.bytes_allocated
    );
}

/// The most allocations the tiny part's parse may make: 154 measured (2026-12-20, 151 in a
/// release build), about 125 per KB.
const MOST_ALLOCATIONS: usize = 200;
/// The most bytes it may allocate: 14,600 measured (about 12 per part byte).  Sharing tables
/// sized for a whole package allocated about 2.5 MB here (H1); the plan's nightly floor for any
/// parse, 4 per part byte and 64 KB, is far above.
const MOST_BYTES: usize = 20_000;
