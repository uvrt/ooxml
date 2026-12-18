//! Owns: [`Verbatim`] -- whether a run of a part's text, read as tokens by [`crate::scan`],
//! is already in the write contract's form ([`crate::Tree::write`]): the bytes the writer
//! would write for the nodes the run reads as are the run's own bytes. A reader that keeps
//! such a run as it is (a sheet's rows, spliced into a part written again) saves what a
//! written tree would.
//!
//! Each token is weighed against the text it was read from (its span, between
//! [`crate::Scan::offset`] before it and [`crate::Scan::next_spanned`]'s end): a start tag written as the contract writes
//! it (its namespace declarations, then its attributes, double quotes, the contract's
//! escapes, `/>` exactly where the element turns out empty), a text escaped as the contract
//! escapes it (so no CDATA, no character reference, no other line end), an end tag as
//! `</name>`, a comment, processing instruction or entity reference as written.
//!
//! Must not: build a node, or say a run is verbatim that the writer would write otherwise.

use crate::escape::{lxml_attribute_table, lxml_text_table, write_with};
use crate::parse::Token;

/// Weighs tokens against the text they were read from; see the module.
#[derive(Debug)]
pub struct Verbatim {
    written: Vec<u8>,
    /// The length of each open element's name as written.
    open: Vec<usize>,
    /// Whether the last token was a start tag written with `>` (its end is owed next as
    /// `/>`, which it was not).
    started: bool,
    /// Whether the last token was a start tag written `/>`: its end is read from no text.
    empty: bool,
    holds: bool,
}

impl Default for Verbatim {
    fn default() -> Verbatim {
        Verbatim::new()
    }
}

impl Verbatim {
    /// A check with nothing weighed yet (it holds).
    #[must_use]
    pub fn new() -> Verbatim {
        Verbatim {
            written: Vec::new(),
            open: Vec::new(),
            started: false,
            empty: false,
            holds: true,
        }
    }

    /// Whether every token weighed so far was read from the text the contract writes for it.
    #[must_use]
    pub fn holds(&self) -> bool {
        self.holds
    }

    /// Weigh `token`, read from `span`.
    pub fn token(&mut self, token: &Token<'_>, span: &[u8]) {
        if !self.holds {
            return;
        }
        let (started, empty) = (self.started, self.empty);
        self.started = false;
        self.empty = false;
        let ok = match token {
            Token::Start(tag) => {
                self.written.clear();
                self.written.push(b'<');
                let name = tag.name().qualified();
                self.written.extend_from_slice(name.as_bytes());
                for (prefix, uri) in tag.namespaces() {
                    match prefix {
                        Some(p) => {
                            self.written.extend_from_slice(b" xmlns:");
                            self.written.extend_from_slice(p.as_bytes());
                        }
                        None => self.written.extend_from_slice(b" xmlns"),
                    }
                    self.quoted(uri);
                }
                for (attribute, value) in tag.attributes() {
                    self.written.push(b' ');
                    self.written.extend_from_slice(attribute.qualified().as_bytes());
                    self.quoted(value);
                }
                self.open.push(name.len());
                let head = &self.written[..];
                if span.len() == head.len() + 2 && span.ends_with(b"/>") {
                    self.empty = true;
                    span.starts_with(head)
                } else {
                    self.started = true;
                    span.len() == head.len() + 1 && span.ends_with(b">") && span.starts_with(head)
                }
            }
            Token::End => {
                let name = self.open.pop().unwrap_or(0);
                if empty {
                    span.is_empty()
                } else {
                    // an element with no children is written `/>`, not as a start and an end
                    !started && span.len() == name + 3 && span.starts_with(b"</") && span.ends_with(b">")
                }
            }
            Token::Text(text) => {
                self.written.clear();
                write_with(text, &mut self.written, lxml_text_table);
                self.written == span
            }
            Token::Comment(comment) => {
                span.len() == comment.len() + 7 && span.starts_with(b"<!--") && span.ends_with(b"-->")
            }
            Token::Pi { target, data } => {
                let written = if data.is_empty() {
                    format!("<?{target}?>")
                } else {
                    format!("<?{target} {data}?>")
                };
                written.as_bytes() == span
            }
            Token::Entity(name) => span.len() == name.len() + 2 && span.starts_with(b"&") && span.ends_with(b";"),
        };
        self.holds = ok;
    }

    /// `="value"` with the contract's attribute escapes.
    fn quoted(&mut self, value: &str) {
        self.written.extend_from_slice(b"=\"");
        write_with(value, &mut self.written, lxml_attribute_table);
        self.written.push(b'"');
    }
}

#[cfg(test)]
mod tests {
    use super::Verbatim;
    use crate::{parse, scan, Limits};

    /// Whether the whole root element of `xml` is verbatim, and whether writing its tree
    /// gives its bytes back (the two must agree).
    fn weighed(xml: &str) -> (bool, bool) {
        let mut check = Verbatim::new();
        let start = scan(xml.as_bytes(), &Limits::default(), |s| {
            let start = s.offset();
            let mut before = start;
            while let Some((token, after)) = s.next_spanned()? {
                check.token(&token, &xml.as_bytes()[before..after]);
                before = after;
            }
            Ok(start)
        })
        .unwrap();
        let tree = parse(xml.as_bytes(), &Limits::default()).unwrap();
        let written = tree.root().write();
        let end = xml.rfind('>').unwrap() + 1;
        (check.holds(), written == xml.as_bytes()[start..end])
    }

    #[test]
    fn agrees_with_the_writer() {
        for xml in [
            r#"<a xmlns="u" xmlns:x="v"><b r="1" x:s="2">t &amp; &lt;u&gt;</b><c/></a>"#,
            r#"<a><b>"quoted" 'single'</b><!--note--><?pi data?><?pi?></a>"#,
            r#"<a v="&quot;&#10;&#9;&amp;"/>"#,
            r#"<a><b v="a&gt;b"/></a>"#,
        ] {
            assert_eq!(weighed(xml), (true, true), "{xml}");
        }
        for xml in [
            r#"<a><b></b></a>"#,
            r#"<a><b r='1'/></a>"#,
            r#"<a><b r="1" /></a>"#,
            r#"<a><b>x</b ></a>"#,
            r#"<a><b><![CDATA[x]]></b></a>"#,
            r#"<a><b>&#65;</b></a>"#,
            r#"<a><b>a>b</b></a>"#,
            r#"<a><b>&quot;</b></a>"#,
            "<a>\r\n<b/></a>",
            r#"<a r="1" xmlns="u"/>"#,
        ] {
            assert_eq!(weighed(xml), (false, false), "{xml}");
        }
    }

    #[test]
    fn writes_around_a_child() {
        let xml = r#"<a xmlns="u"><d/><s x="1"><r/></s><t>z</t></a>"#;
        let tree = parse(xml.as_bytes(), &Limits::default()).unwrap();
        let (before, after) = tree.write_around(1).unwrap();
        let mut whole = before;
        whole.extend_from_slice(b"<r/>");
        whole.extend_from_slice(&after);
        assert_eq!(whole, tree.write());
        assert!(tree.write_around(5).is_none());
        assert_eq!(crate::text_start(b"\xEF\xBB\xBF<a/>"), Some(3));
        assert_eq!(
            crate::text_start(br#"<?xml version="1.0" encoding="ISO-8859-1"?><a/>"#),
            None
        );
    }
}
