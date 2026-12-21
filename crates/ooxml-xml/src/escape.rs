//! Text escaped for XML (and HTML) by hand-written markup, the one home of every escape
//! rule a crate writes a part, an SVG or a page with.
//!
//! Owns: each rule, named by the writer it matches --
//! - [`text`] and [`quoteattr`]: Python's `xml.sax.saxutils.escape` and `quoteattr`;
//! - [`attribute`]: `&`, `<`, `>` and `"`, for a value between double quotes;
//! - [`lxml_text`] and [`lxml_attribute`]: libxml2's (lxml's) serialiser, the form
//!   [`Tree::write`](crate::Tree::write) writes;
//! - [`c14n_text`] and [`c14n_attribute`]: W3C Canonical XML 1.0;
//! - [`html`]: Python's `html.escape(text, quote=True)`;
//! - [`unescape`]: the five predefined entities read back.
//!
//! Every rule replaces ASCII characters only, so it works on the UTF-8 bytes. xtask's
//! `check-helpers` refuses an escape table anywhere else.
//!
//! Must not: escape anything but these characters, or check that the text is allowed in XML.

/// The bytes of `s` with those `table` maps replaced, appended to `out`.
pub(crate) fn write_with(s: &str, out: &mut Vec<u8>, table: fn(u8) -> Option<&'static str>) {
    let bytes = s.as_bytes();
    let mut last = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if let Some(r) = table(b) {
            out.extend_from_slice(bytes.get(last..i).unwrap_or_default());
            out.extend_from_slice(r.as_bytes());
            last = i + 1;
        }
    }
    out.extend_from_slice(bytes.get(last..).unwrap_or_default());
}

/// `s` with the characters `table` maps replaced.
fn with(s: &str, table: fn(u8) -> Option<&'static str>) -> String {
    if !s.bytes().any(|b| table(b).is_some()) {
        return s.to_owned();
    }
    let mut out = Vec::with_capacity(s.len() + 8);
    write_with(s, &mut out, table);
    // Only ASCII bytes were replaced by ASCII text: still UTF-8.
    String::from_utf8(out).unwrap_or_default()
}

#[inline]
fn sax(b: u8) -> Option<&'static str> {
    match b {
        b'&' => Some("&amp;"),
        b'<' => Some("&lt;"),
        b'>' => Some("&gt;"),
        _ => None,
    }
}

fn quoted(b: u8) -> Option<&'static str> {
    match b {
        b'"' => Some("&quot;"),
        _ => sax(b),
    }
}

#[inline]
fn sax_attribute(b: u8) -> Option<&'static str> {
    match b {
        b'\n' => Some("&#10;"),
        b'\r' => Some("&#13;"),
        b'\t' => Some("&#9;"),
        _ => sax(b),
    }
}

#[inline]
pub(crate) fn lxml_text_table(b: u8) -> Option<&'static str> {
    match b {
        b'\r' => Some("&#13;"),
        _ => sax(b),
    }
}

#[inline]
pub(crate) fn lxml_attribute_table(b: u8) -> Option<&'static str> {
    match b {
        b'"' => Some("&quot;"),
        _ => sax_attribute(b),
    }
}

fn c14n_text_table(b: u8) -> Option<&'static str> {
    match b {
        b'\r' => Some("&#xD;"),
        _ => sax(b),
    }
}

fn c14n_attribute_table(b: u8) -> Option<&'static str> {
    match b {
        b'&' => Some("&amp;"),
        b'<' => Some("&lt;"),
        b'"' => Some("&quot;"),
        b'\t' => Some("&#x9;"),
        b'\n' => Some("&#xA;"),
        b'\r' => Some("&#xD;"),
        _ => None,
    }
}

fn html_table(b: u8) -> Option<&'static str> {
    match b {
        b'\'' => Some("&#x27;"),
        _ => quoted(b),
    }
}

/// Python's `xml.sax.saxutils.escape(text)`: `&`, `<` and `>`.
#[must_use]
pub fn text(s: &str) -> String {
    with(s, sax)
}

/// `&`, `<`, `>` and `"`: a value to put between double quotes.
#[must_use]
pub fn attribute(s: &str) -> String {
    with(s, quoted)
}

/// Python's `xml.sax.saxutils.quoteattr(text)`: escaped as [`text`], line ends and tabs as
/// character references, between double quotes -- single ones where it holds a double quote
/// and no single one, else its double quotes escaped too.
#[must_use]
pub fn quoteattr(s: &str) -> String {
    let data = with(s, sax_attribute);
    if !data.contains('"') {
        format!("\"{data}\"")
    } else if !data.contains('\'') {
        format!("'{data}'")
    } else {
        format!("\"{}\"", data.replace('"', "&quot;"))
    }
}

/// Text content as libxml2 (lxml) writes it: `&`, `<`, `>`, and a carriage return as `&#13;`.
#[must_use]
pub fn lxml_text(s: &str) -> String {
    with(s, lxml_text_table)
}

/// An attribute's value as libxml2 (lxml) writes it: `&`, `<`, `>`, `"`, and a line feed,
/// carriage return or tab as a character reference.
#[must_use]
pub fn lxml_attribute(s: &str) -> String {
    with(s, lxml_attribute_table)
}

/// Text content in Canonical XML 1.0: `&`, `<`, `>`, and a carriage return as `&#xD;`.
#[must_use]
pub fn c14n_text(s: &str) -> String {
    with(s, c14n_text_table)
}

/// An attribute's value in Canonical XML 1.0: `&`, `<`, `"`, and a tab, line feed or
/// carriage return as a hexadecimal character reference (`>` kept).
#[must_use]
pub fn c14n_attribute(s: &str) -> String {
    with(s, c14n_attribute_table)
}

/// Python's `html.escape(text, quote=True)`: `&`, `<`, `>`, `"` and `'` (as `&#x27;`).
#[must_use]
pub fn html(s: &str) -> String {
    with(s, html_table)
}

/// `s` with the five predefined entities (`&lt;`, `&gt;`, `&quot;`, `&apos;`, `&amp;`) read
/// back; any other `&` kept as it is.
#[must_use]
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(rest.get(..at).unwrap_or_default());
        let tail = rest.get(at..).unwrap_or_default();
        let found = [
            ("&lt;", '<'),
            ("&gt;", '>'),
            ("&quot;", '"'),
            ("&apos;", '\''),
            ("&amp;", '&'),
        ]
        .into_iter()
        .find(|(entity, _)| tail.starts_with(entity));
        match found {
            Some((entity, c)) => {
                out.push(c);
                rest = tail.get(entity.len()..).unwrap_or_default();
            }
            None => {
                out.push('&');
                rest = tail.get(1..).unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
#[path = "escape_tests.rs"]
mod tests;
