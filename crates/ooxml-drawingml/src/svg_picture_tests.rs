#![allow(clippy::unwrap_used)]

use super::*;

const ICON: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\">\
<circle cx=\"12\" cy=\"12\" r=\"10\"/></svg>";

#[test]
fn an_svg_is_told_and_its_size_read() {
    assert!(looks_like_svg(b"\xEF\xBB\xBF  <?xml version=\"1.0\"?>\n<svg>"));
    assert!(!looks_like_svg(b"\x89PNG\r\n"));
    assert!(!looks_like_svg(b"<svgx/>"));
    assert_eq!(check(ICON).unwrap(), (24.0, 24.0));
    let wide = b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 40 20\"><rect/></svg>";
    assert_eq!(check(wide).unwrap(), (40.0, 20.0));
    let points = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\" 18pt \" viewBox=\"0,0,2,1\"/>";
    assert_eq!(check(points).unwrap(), (24.0, 12.0));
}

#[test]
fn what_is_unsafe_or_unsized_is_refused() {
    let message = |data: &[u8]| check(data).unwrap_err().0;
    assert_eq!(
        message(b"<!DOCTYPE svg><svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
        "the SVG contains a document type or entity declaration"
    );
    assert_eq!(
        message(b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect/></svg>"),
        "the SVG states no size (width, height or viewBox)"
    );
    assert_eq!(
        message(b"<svg width=\"2\" height=\"2\"/>"),
        "not an SVG document: the root is 'svg', not svg in the namespace http://www.w3.org/2000/svg"
    );
    assert!(message(b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\"")
        .starts_with("the SVG is not well-formed XML: "));
    assert_eq!(
        message(b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"5%\" viewBox=\",0 0 1 1\"/>"),
        "the SVG states no size (width, height or viewBox)",
        "a percentage, and a viewBox Python splits into five parts"
    );
}

#[test]
fn the_size_is_restated_in_pixels() {
    assert_eq!(with_pixel_size(ICON), None, "already in pixels");
    let points =
        b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"18pt\" height='1in'><g/></svg>";
    let out = String::from_utf8(with_pixel_size(points).unwrap()).unwrap();
    assert_eq!(
        out,
        "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"96\" viewBox=\"0 0 24 96\"><g/></svg>"
    );
    let em = b"<svg xmlns=\"http://www.w3.org/2000/svg\" style=\"fill:red; font-size: 10px !important\" width=\"2em\" viewBox=\"0 0 4 1\"/>";
    let out = String::from_utf8(with_pixel_size(em).unwrap()).unwrap();
    assert!(
        out.contains("width=\"20\"") && out.ends_with(" height=\"5\"/>"),
        "{out}"
    );
    let bare = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"50%\"/>";
    let out = String::from_utf8(with_pixel_size(bare).unwrap()).unwrap();
    assert_eq!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"250\" height=\"500\" viewBox=\"0 0 250 500\"/>"
    );
    let bom = b"\xEF\xBB\xBF<?xml version='1.0' encoding='utf-8'?><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\" height=\"2\" viewBox=\"0 0 1 1\"/>";
    let out = String::from_utf8(with_pixel_size(bom).unwrap()).unwrap();
    assert!(
        out.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?><svg"),
        "{out}"
    );
}
