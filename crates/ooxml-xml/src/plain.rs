//! Owns: markup recognised as the write contract's plainest form from its characters alone,
//! without the scanner ([`plain_tag`], [`plain_text`]): what a reader that keeps text as it
//! is ([`crate::Verbatim`]'s users) can take without tokenizing it, where nearly every part
//! is written this way.
//!
//! **The form accepted**, and nothing else:
//! - a start tag `<name>`, `<name/>` or `<name a="v" b="w">`: one space before each
//!   attribute and none anywhere else, double quotes, no namespace declaration, no two
//!   attributes with one local name;
//! - an end tag `</name>`;
//! - text, and attribute values, of characters XML 1.0 allows, every character the writer
//!   escapes written as it escapes it (the writer's own tables, [`crate::escape`]'s
//!   `lxml_text_table` and `lxml_attribute_table`), and no other reference;
//! - names as the scanner reads them (the same character classes, at most one colon), and
//!   every length within the limits the scanner applies.
//!
//! Each is a subset of what the scanner reads, and reads as the scanner reads it: what it
//! accepts, the scanner reads without an error, as the same tag or text, and [`crate::Verbatim`]
//! finds in the writer's form. A caller still checks what spans tags (balance, depth,
//! namespaces in scope, a start tag written `>` with no child before its end).
//!
//! **The rule for anything else**: `None` (or `false`), never a second reading. A caller then
//! reads the text with the scanner, which gives what it gives today, an error included.
//!
//! Must not: accept text the scanner reads otherwise or refuses, or that the writer would write
//! otherwise; build a node; allocate (a plain text read back, [`plain_text_into`], goes into
//! the caller's buffer).

use crate::encoding::first_invalid_char;
use crate::escape::{lxml_attribute_table, lxml_text_table};
use crate::parse::chars::{is_qname, name_len};
use crate::Limits;

/// The most attributes a plain start tag has (more: not taken as plain).
const MOST_ATTRIBUTES: usize = 32;

/// What a plain tag is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlainKind {
    /// A start tag written `>`.
    Start,
    /// A start tag written `/>`: the element is empty.
    Empty,
    /// An end tag.
    End,
}

/// A tag in the plainest form; see the module.
#[derive(Debug, Clone, Copy)]
pub struct PlainTag<'a> {
    name: &'a str,
    /// The text after the name up to the tag's end: ` a="v"` for each attribute.
    attributes: &'a str,
    kind: PlainKind,
    len: usize,
}

impl<'a> PlainTag<'a> {
    /// Its qualified name, as written.
    #[must_use]
    pub fn name(&self) -> &'a str {
        self.name
    }

    /// What it is.
    #[must_use]
    pub fn kind(&self) -> PlainKind {
        self.kind
    }

    /// Its length in bytes, `<` to `>`.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Never: a tag has at least `<` and `>`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Its attributes, each its qualified name and its value as written (escaped).
    pub fn attributes(&self) -> impl Iterator<Item = (&'a str, &'a str)> + 'a {
        let mut rest = self.attributes;
        std::iter::from_fn(move || {
            // plain: ` name="value"`, so the name ends at the first `=` and the value at the
            // next `"`
            let (name, after) = rest.strip_prefix(' ')?.split_once('=')?;
            let (value, after) = after.strip_prefix('"')?.split_once('"')?;
            rest = after;
            Some((name, value))
        })
    }

    /// Whether an attribute has a prefixed name.
    #[must_use]
    pub fn has_prefixed(&self) -> bool {
        self.attributes.contains(':') && self.attributes().any(|(name, _)| name.contains(':'))
    }

    /// The value, as written (escaped), of its attribute named `name` (a qualified name).
    #[must_use]
    pub fn attribute(&self, name: &str) -> Option<&'a str> {
        self.attributes().find(|(n, _)| *n == name).map(|(_, v)| v)
    }
}

/// The tag `text` starts with, where it is in the plainest form (see the module); `None`
/// otherwise, or where `text` does not start with a whole tag.
#[must_use]
pub fn plain_tag<'a>(text: &'a str, limits: &Limits) -> Option<PlainTag<'a>> {
    let end = text.as_bytes().iter().position(|&b| b == b'>')?;
    let inner = text.get(1..end).filter(|_| text.starts_with('<'))?;
    if let Some(name) = inner.strip_prefix('/') {
        return plain_name(name, limits).then_some(PlainTag {
            name,
            attributes: "",
            kind: PlainKind::End,
            len: end + 1,
        });
    }
    let (inner, kind) = match inner.strip_suffix('/') {
        Some(inner) => (inner, PlainKind::Empty),
        None => (inner, PlainKind::Start),
    };
    let n = name_len(inner);
    let (name, attributes) = (inner.get(..n)?, inner.get(n..)?);
    if !plain_name(name, limits) {
        return None;
    }
    let tag = PlainTag {
        name,
        attributes,
        kind,
        len: end + 1,
    };
    plain_attributes(attributes, limits).then_some(tag)
}

/// Whether `attributes` (the text after a start tag's name) are plain: each ` name="value"`.
fn plain_attributes(attributes: &str, limits: &Limits) -> bool {
    let mut rest = attributes;
    let mut count = 0;
    // the local names read so far
    let mut locals: [&str; MOST_ATTRIBUTES] = [""; MOST_ATTRIBUTES];
    while !rest.is_empty() {
        if count >= MOST_ATTRIBUTES || count >= limits.max_attributes {
            return false;
        }
        let Some(after) = rest.strip_prefix(' ') else {
            return false;
        };
        let n = name_len(after);
        let (Some(name), Some(after)) = (after.get(..n), after.get(n..)) else {
            return false;
        };
        let Some(after) = after.strip_prefix("=\"") else {
            return false;
        };
        let Some((value, after)) = after.split_once('"') else {
            return false;
        };
        if !plain_name(name, limits)
            || name == "xmlns"
            || name.starts_with("xmlns:")
            || value.len() > limits.max_attribute_len
            || !plain_run(value, lxml_attribute_table)
        {
            return false;
        }
        // two attributes with one local name: the scanner may refuse them (by namespace)
        let mine = name.split_once(':').map_or(name, |(_, local)| local);
        if locals.get(..count).unwrap_or_default().contains(&mine) {
            return false;
        }
        if let Some(slot) = locals.get_mut(count) {
            *slot = mine;
        }
        count += 1;
        rest = after;
    }
    true
}

/// Whether `name` is a whole name as the scanner reads one, within the limits.
fn plain_name(name: &str, limits: &Limits) -> bool {
    !name.is_empty() && name.len() <= limits.max_name_len && name_len(name) == name.len() && is_qname(name)
}

/// Whether the text run `text` (all of it, up to the next tag) is plain: see the module.
#[must_use]
pub fn plain_text(text: &str, limits: &Limits) -> bool {
    text.len() <= limits.max_text_len && plain_run(text, lxml_text_table)
}

/// The plain text run `text` ([`plain_text`]) as the scanner reads it, into `out` (cleared):
/// each of the writer's escapes read back as the character it escapes (the same table).
/// Only for text [`plain_text`] took: anything else is copied as it is.
pub fn plain_text_into(text: &str, out: &mut String) {
    out.clear();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(rest.get(..at).unwrap_or_default());
        let tail = rest.get(at..).unwrap_or_default();
        match (0..128u8).find_map(|c| lxml_text_table(c).filter(|e| tail.starts_with(*e)).map(|e| (c, e))) {
            Some((c, escape)) => {
                out.push(char::from(c));
                rest = tail.get(escape.len()..).unwrap_or_default();
            }
            None => {
                out.push('&');
                rest = tail.get(1..).unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
}

/// Whether `run` holds only characters XML allows, each one `table` escapes escaped as it
/// escapes it, and no other reference.
#[inline]
fn plain_run(run: &str, table: impl Fn(u8) -> Option<&'static str>) -> bool {
    if first_invalid_char(run).is_some() {
        return false;
    }
    let bytes = run.as_bytes();
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'&' {
            let rest = bytes.get(i..).unwrap_or_default();
            // one of the table's own escapes, read back as the character it escapes
            match (0..128u8).find_map(|c| table(c).filter(|e| rest.starts_with(e.as_bytes()))) {
                Some(escape) => i += escape.len(),
                None => return false,
            }
        } else if table(b).is_some() {
            return false;
        } else {
            i += 1;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{plain_tag, plain_text, plain_text_into, PlainKind};
    use crate::{scan, Limits, Token, Verbatim};

    /// Whether the scanner reads `xml` (a root element) without an error and Verbatim finds
    /// every token in the writer's form.
    fn verbatim(xml: &str) -> bool {
        let mut check = Verbatim::new();
        scan(xml.as_bytes(), &Limits::default(), |s| {
            let mut before = s.offset();
            while let Some((token, after)) = s.next_spanned()? {
                check.token(&token, &xml.as_bytes()[before..after]);
                before = after;
            }
            Ok(())
        })
        .is_ok()
            && check.holds()
    }

    /// Whether every tag and text of `xml` is plain.
    fn plain(xml: &str) -> bool {
        let limits = Limits::default();
        let mut rest = xml;
        while !rest.is_empty() {
            if rest.starts_with('<') {
                let Some(tag) = plain_tag(rest, &limits) else {
                    return false;
                };
                rest = &rest[tag.len()..];
            } else {
                let n = rest.find('<').unwrap_or(rest.len());
                if !plain_text(&rest[..n], &limits) {
                    return false;
                }
                rest = &rest[n..];
            }
        }
        true
    }

    #[test]
    fn what_is_plain_the_scanner_reads_as_verbatim() {
        for xml in [
            r#"<a><b r="1" x:s="2" xmlns:x="u"/></a>"#.replace(r#" xmlns:x="u""#, ""),
            r#"<a><b v="&quot;&#10;&#9;&amp;&gt;'"/>t &amp; &lt;u&gt; "q" 'q'&#13;</a>"#.to_owned(),
            "<a>\u{e9}t\u{e9}\n\t<c/></a>".to_owned(),
        ] {
            assert!(plain(&xml), "{xml}");
            let declared = xml.replacen("<a>", r#"<a xmlns:x="u">"#, 1);
            assert!(verbatim(&declared), "{declared}");
        }
    }

    #[test]
    fn anything_else_is_not() {
        for xml in [
            r#"<a><b r='1'/></a>"#,
            r#"<a><b r="1" /></a>"#,
            r#"<a><b  r="1"/></a>"#,
            r#"<a><b r = "1"/></a>"#,
            r#"<a><b>x</b ></a>"#,
            r#"<a><b><![CDATA[x]]></b></a>"#,
            r#"<a><b>&#65;</b></a>"#,
            r#"<a><b>a>b</b></a>"#,
            r#"<a><b>&quot;</b></a>"#,
            "<a>\r\n<b/></a>",
            r#"<a><b r="1" xmlns="u"/></a>"#,
            r#"<a><b r="1" x:r="2"/></a>"#,
            r#"<a><b r="1" r="2"/></a>"#,
            r#"<a><b v="a>b"/></a>"#,
            r#"<a><b v="a&#x9;"/></a>"#,
            "<a><b v=\"a\tb\"/></a>",
            "<a>\u{1}</a>",
            "<a>\u{fffe}</a>",
            r#"<a><!--c--></a>"#,
            r#"<a><?p?></a>"#,
            r#"<a>&nbsp;</a>"#,
            r#"<a><1b/></a>"#,
            r#"<a><x:y:z/></a>"#,
        ] {
            assert!(!plain(xml), "{xml}");
        }
    }

    #[test]
    fn plain_text_reads_as_the_scanner_reads_it() {
        let mut out = String::new();
        for text in [
            "t &amp; &lt;u&gt; \"q\" 'q'&#13;",
            "plain",
            "",
            "&amp;&amp;",
            "\u{e9}&gt;",
        ] {
            assert!(plain_text(text, &Limits::default()), "{text}");
            plain_text_into(text, &mut out);
            let xml = format!("<a>{text}</a>");
            let mut read = String::new();
            scan(xml.as_bytes(), &Limits::default(), |s| {
                while let Some(token) = s.next()? {
                    if let Token::Text(t) = token {
                        read.push_str(t);
                    }
                }
                Ok(())
            })
            .unwrap();
            assert_eq!(out, read, "{text}");
        }
    }

    #[test]
    fn reads_a_tag() {
        let limits = Limits::default();
        let tag = plain_tag(r#"<c r="B2" t="s">rest"#, &limits).unwrap();
        assert_eq!((tag.name(), tag.kind(), tag.len()), ("c", PlainKind::Start, 16));
        assert_eq!(tag.attribute("t"), Some("s"));
        assert_eq!(tag.attributes().collect::<Vec<_>>(), [("r", "B2"), ("t", "s")]);
        assert_eq!(plain_tag("<v/>", &limits).unwrap().kind(), PlainKind::Empty);
        assert_eq!(plain_tag("</row>", &limits).unwrap().kind(), PlainKind::End);
        assert!(plain_tag("<row", &limits).is_none());
        let tight = Limits {
            max_attributes: 1,
            ..Limits::default()
        };
        assert!(plain_tag(r#"<c r="B2" t="s">"#, &tight).is_none());
        // a token as the scanner reads it
        scan(br#"<c r="B2" t="s"/>"#, &limits, |s| {
            let Some(Token::Start(tag)) = s.next()? else { panic!() };
            assert_eq!(tag.attribute(None, "t"), Some("s"));
            Ok(())
        })
        .unwrap();
    }
}
