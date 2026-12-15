use super::*;

/// `text` from the hex of its UTF-8 bytes (`-`: empty).
fn unhex(hex: &str) -> String {
    if hex == "-" {
        return String::new();
    }
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect();
    String::from_utf8(bytes).expect("UTF-8")
}

#[test]
fn escapes_are_cpython_s() {
    // tools/pyfmt_cases.py: input, saxutils.escape, saxutils.quoteattr, html.escape
    let cases = include_str!("../tests/data/escape/cases.txt");
    let mut checked = 0;
    for line in cases.lines() {
        let parts: Vec<String> = line.split(' ').map(unhex).collect();
        let [given, sax, quoted, web] = parts.as_slice() else {
            panic!("{line}")
        };
        assert_eq!(&text(given), sax, "escape {given:?}");
        assert_eq!(&quoteattr(given), quoted, "quoteattr {given:?}");
        assert_eq!(&html(given), web, "html.escape {given:?}");
        checked += 1;
    }
    assert!(checked >= 500, "{checked}");
}

#[test]
fn attribute_values_escape_the_double_quote_too() {
    assert_eq!(attribute("a&b<c>\"d'\n"), "a&amp;b&lt;c&gt;&quot;d'\n");
    assert_eq!(attribute("plain"), "plain");
}

#[test]
fn lxml_forms_are_the_writer_s() {
    assert_eq!(lxml_text("a&<>\r\n\t\""), "a&amp;&lt;&gt;&#13;\n\t\"");
    assert_eq!(lxml_attribute("a&<>\r\n\t\"'"), "a&amp;&lt;&gt;&#13;&#10;&#9;&quot;'");
    let tree = crate::parse(b"<r a=\"x&#10;&quot;\">a&amp;b&#13;</r>", &crate::Limits::default()).expect("parses");
    let written = String::from_utf8(tree.root().write()).expect("UTF-8");
    assert_eq!(written, "<r a=\"x&#10;&quot;\">a&amp;b&#13;</r>");
}

#[test]
fn canonical_forms_are_c14n_s() {
    assert_eq!(c14n_text("a&<>\r\"\n"), "a&amp;&lt;&gt;&#xD;\"\n");
    assert_eq!(c14n_attribute("a&<>\"\t\n\r'"), "a&amp;&lt;>&quot;&#x9;&#xA;&#xD;'");
}

#[test]
fn the_five_entities_read_back_once() {
    assert_eq!(unescape("a&amp;b&quot;"), "a&b\"");
    assert_eq!(unescape("&lt;&gt;&apos;"), "<>'");
    assert_eq!(unescape("&amp;lt;"), "&lt;");
    assert_eq!(unescape("a & b &x; &"), "a & b &x; &");
    assert_eq!(unescape("plain"), "plain");
    for given in ["R&D <x> \"q\" 'a'", "&&amp;;", ""] {
        assert_eq!(unescape(&lxml_attribute(given)), given);
        assert_eq!(unescape(&attribute(given)), given);
    }
}
