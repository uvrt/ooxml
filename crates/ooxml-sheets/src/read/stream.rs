//! Owns: reading an element straight from the scanner's tokens (`ooxml_xml::scan`), with no
//! tree built and nothing interned: its text as lxml's `.text` holds it ([`lead`]), a string
//! item's text as xlsx-agent 0.1 reads it ([`item`]). (A sheet row's cells are read by
//! `store`'s blocks.)
//!
//! Each reader is called right after the element's start was handed out, and reads up to and
//! with its end; what it does not need inside is read past.
//!
//! Must not: type a value or say what a cell means (that is `cells`').

use crate::items::is_tag;
use ooxml_xml::{Scan, Token, XmlError};

/// The next token inside an element: its end comes before the scanner runs out.
fn next<'s>(reader: &'s mut Scan<'_>) -> Result<Token<'s>, XmlError> {
    reader.next()?.ok_or(XmlError::Syntax {
        offset: 0,
        message: "premature end of data",
    })
}

/// The element's text as lxml's `.text` holds it -- the text right after its start tag,
/// before any child node -- appended to `out`, read up to and with its end; whether there was
/// any.
///
/// # Errors
/// The part's XML error.
pub(crate) fn lead(reader: &mut Scan<'_>, out: &mut String) -> Result<bool, XmlError> {
    let start = out.len();
    loop {
        match next(reader)? {
            Token::Text(run) => out.push_str(run),
            Token::End => break,
            Token::Start(_) => {
                reader.skip()?;
                reader.skip()?;
                break;
            }
            Token::Comment(_) | Token::Pi { .. } | Token::Entity(_) => {
                reader.skip()?;
                break;
            }
        }
    }
    Ok(out.len() > start)
}

/// A string item's text (a shared string's `si`, or a cell's `is`) as 0.1 reads it, before
/// its escapes are decoded, appended to `out`: each child `t`'s text and each child run's `t`,
/// in order, joined; phonetic runs (`rPh`) left out. Read up to and with the item's end.
///
/// # Errors
/// The part's XML error.
pub(crate) fn item(reader: &mut Scan<'_>, out: &mut String) -> Result<(), XmlError> {
    loop {
        match next(reader)? {
            Token::End => return Ok(()),
            Token::Start(tag) if is_tag(&tag, "t") => {
                lead(reader, out)?;
            }
            Token::Start(tag) if is_tag(&tag, "r") => loop {
                match next(reader)? {
                    Token::End => break,
                    Token::Start(tag) if is_tag(&tag, "t") => {
                        lead(reader, out)?;
                    }
                    Token::Start(_) => reader.skip()?,
                    _ => {}
                }
            },
            Token::Start(_) => reader.skip()?,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_xml::{scan, Limits};

    const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

    /// `read` on the root of `<root NS>{body}</root>`'s first child, then the root's end.
    fn first_child<T>(body: &str, read: impl FnOnce(&mut Scan<'_>) -> Result<T, XmlError>) -> T {
        let xml = format!("<root {NS}>{body}</root>");
        scan(xml.as_bytes(), &Limits::default(), |reader| {
            let Some(Token::Start(_)) = reader.next()? else {
                panic!("no root")
            };
            let Some(Token::Start(_)) = reader.next()? else {
                panic!("no child")
            };
            let out = read(reader)?;
            assert!(
                matches!(reader.next()?, Some(Token::End)),
                "the element was read to its end"
            );
            assert!(reader.next()?.is_none());
            Ok(out)
        })
        .unwrap()
    }

    fn lead_of(body: &str) -> Option<String> {
        first_child(body, |r| {
            let mut out = String::new();
            Ok(lead(r, &mut out)?.then_some(out))
        })
    }

    #[test]
    fn lead_is_the_text_before_the_first_child_node() {
        assert_eq!(lead_of("<v>12</v>").as_deref(), Some("12"));
        assert_eq!(lead_of("<v>1<!--c-->2</v>").as_deref(), Some("1"));
        assert_eq!(lead_of("<v>1<?p x?>2</v>").as_deref(), Some("1"));
        assert_eq!(lead_of("<v>a<x>b<y/></x>c</v>").as_deref(), Some("a"));
        assert_eq!(lead_of("<v><x/>1</v>"), None);
        assert_eq!(lead_of("<v/>"), None);
        assert_eq!(lead_of("<v>a<![CDATA[<b>]]>&amp;c</v>").as_deref(), Some("a<b>&c"));
    }

    fn item_of(body: &str) -> String {
        first_child(body, |r| {
            let mut out = String::new();
            item(r, &mut out)?;
            Ok(out)
        })
    }

    #[test]
    fn an_item_is_its_t_and_its_runs_t_phonetics_left_out() {
        assert_eq!(item_of("<si><t>plain</t></si>"), "plain");
        assert_eq!(
            item_of("<si><t>a</t><r><rPr/><t>b</t><rPh><t>x</t></rPh></r><rPh><t>y</t></rPh><t>c</t></si>"),
            "abc"
        );
        // only a run's own `t`: one nested deeper is left out
        assert_eq!(item_of("<si><r><r><t>z</t></r><t>w</t></r></si>"), "w");
        // the strict namespace's `t` and `r` count too; another namespace's do not
        let strict =
            r#"<si><t xmlns="http://purl.oclc.org/ooxml/spreadsheetml/main">s</t><o:t xmlns:o="urn:o">o</o:t></si>"#;
        assert_eq!(item_of(strict), "s");
        assert_eq!(item_of("<si><t>a<!--c-->b</t><t/></si>"), "a");
    }
}
