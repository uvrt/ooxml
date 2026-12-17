//! OPC import: no source package panics an import; every part an import copies is in the
//! package it returns, held to the target's limits, and an XML part copied parses under them.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_opc::import::{Importer, Rules};
use ooxml_opc::{Limits, Package};
use std::sync::Arc;

fuzz_target!(|data: &[u8]| {
    let mut limits = Limits::default();
    limits.zip.max_total_size = 1 << 24;
    let Ok(source) = Package::open(Arc::from(data), &limits) else {
        return;
    };
    let rules = Rules {
        refused: &|r| r.rel_type.ends_with("/slide"),
        shared_by_bytes: &|p| p.starts_with("ppt/media/"),
    };
    let Ok(mut importer) = Importer::new(&source, rules) else {
        return;
    };
    // the source as its own target: every name taken, so each copy gets a new one
    let mut target = source.clone();
    for name in source.part_names() {
        let Ok((out, copy)) = importer.part(&target, &name) else {
            continue;
        };
        assert!(out.has_part(&copy), "{copy}");
        if importer.content_type(&name).is_some_and(|t| t.ends_with("xml")) {
            assert!(out.tree(&copy).is_ok(), "{copy}");
        }
        target = out;
    }
    let _ = target.save();
});
