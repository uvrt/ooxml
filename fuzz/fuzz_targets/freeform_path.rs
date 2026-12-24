//! Any text as a shape's path data (`ppt_add_shape`'s `path`), and stretched into a box: an
//! error with its place, or a path within the limit for coordinates whose geometry can be written; never a
//! panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_drawingml::freeform::{Freeform, MAX_COORDINATE};
use ooxml_xml::QName;
use std::sync::Arc;

fuzz_target!(|text: &str| {
    let path = match Freeform::parse(text) {
        Ok(path) => path,
        Err(error) => return assert!(!error.message.is_empty()),
    };
    let name = Arc::new(QName::new(Some("a"), "a", Some("urn:a")));
    let fitted = match path.fitted((10.0, 10.0, 300.0, 0.0)) {
        Ok((fitted, _)) => Some(fitted),
        Err(error) => {
            assert!(!error.message.is_empty());
            None
        }
    };
    for shape in fitted.into_iter().chain([path]) {
        let (x0, y0, x1, y1) = shape.extent();
        assert!([x0, y0, x1, y1].iter().all(|v| v.abs() <= MAX_COORDINATE + 1e-6) && x0 <= x1 && y0 <= y1);
        let _ = shape.geometry(&name);
    }
});
