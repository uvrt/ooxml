//! Any text as a shape's path data (`ppt_add_shape`'s `path`), and stretched into a box: an
//! error with its place, or a path of finite coordinates whose geometry can be written; never a
//! panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_drawingml::freeform::Freeform;
use ooxml_xml::QName;
use std::sync::Arc;

fuzz_target!(|text: &str| {
    let path = match Freeform::parse(text) {
        Ok(path) => path,
        Err(error) => return assert!(!error.message.is_empty()),
    };
    let name = Arc::new(QName::new(Some("a"), "a", Some("urn:a")));
    for shape in [path.fitted((10.0, 10.0, 300.0, 0.0)).0, path] {
        let (x0, y0, x1, y1) = shape.extent();
        assert!([x0, y0, x1, y1].iter().all(|v| v.is_finite()) && x0 <= x1 && y0 <= y1);
        let _ = shape.geometry(&name);
    }
});
