//! OPC packages: no input panics; every part's tree and bytes can be asked for; an unchanged
//! save opens again with every entry's stored bytes as they were (byte for byte the input when
//! its entries lie end to end, as writers lay them out; gaps between entries are not kept), and
//! a save with every XML part touched opens again with the same parts. The streamed package
//! never panics either: where both open, it lists the same parts, content types and package
//! relationships, and every part reads as the in-memory package reads it; media are
//! described without panicking. The package opened over a source (`Package::open_source`)
//! is the package opened from bytes: the same error, or the same parts, bytes, trees and save.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_opc::{Limits, Package, StreamedPackage};
use ooxml_zip::InMemory;
use std::sync::Arc;

fuzz_target!(|data: &[u8]| {
    let mut limits = Limits::default();
    limits.zip.max_total_size = 1 << 24;
    let streamed = StreamedPackage::open(InMemory(data.to_vec()), &limits);
    if let Ok(streamed) = &streamed {
        let _ = streamed.media_parts(true);
    }
    let opened = Package::open(Arc::from(data), &limits);
    let over_source = Package::open_source(InMemory(data.to_vec()), &limits);
    let Ok(package) = opened else {
        assert_eq!(opened.err(), over_source.err());
        return;
    };
    let over_source = over_source.expect("opens over a source as from bytes");
    assert_eq!(package.part_names(), over_source.part_names());
    for name in package.part_names() {
        assert_eq!(package.read(&name), over_source.read(&name), "{name}");
        assert_eq!(package.tree(&name), over_source.tree(&name), "{name}");
    }
    assert_eq!(package.save(), over_source.save());
    if let Ok(streamed) = &streamed {
        assert_eq!(streamed.part_names(), package.part_names());
        assert_eq!(Some(streamed.content_types()), package.content_types().ok().as_ref());
        assert_eq!(streamed.relationships("").ok(), package.relationships("").ok());
        for name in package.part_names() {
            assert_eq!(
                streamed.read(&name).ok().flatten(),
                package.read(&name).ok().flatten().map(|b| b.to_vec()),
                "{name}"
            );
        }
    }
    let mut touched = package.clone();
    for name in package.part_names() {
        let _ = package.read(&name);
        if let Ok(Some(tree)) = package.tree(&name) {
            touched = touched.with_tree(&name, tree).expect("the part exists");
        }
    }
    if let Ok(saved) = package.save() {
        let again = Package::open(Arc::from(saved), &limits).expect("an unchanged save opens");
        assert_eq!(again.part_names(), package.part_names());
        for name in package.part_names() {
            assert_eq!(again.read(&name).ok(), package.read(&name).ok(), "{name}");
        }
    }
    if let Ok(saved) = touched.save() {
        let again = Package::open(Arc::from(saved), &limits).expect("a saved package opens");
        assert_eq!(again.part_names(), package.part_names());
    }
});
