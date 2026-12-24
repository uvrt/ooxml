//! Owns: the way in of a drawing's SVG to its rasteriser that docx2svg's and pptx2svg's
//! `svg_to_png` take --
//! a picture of a metafile drawn as SVG (its root marked `data-ooxml-metafile`) written
//! inline, as a nested `<svg>`, instead of as an `<image>` of an SVG, so its text is drawn
//! with the drawing's fonts (resvg draws no text in an SVG it reads through `<image>`); the
//! `<image>`'s own attributes but its box move to a group round it. ooxml-common's
//! `inline_metafile_images`, character for character; and the same for a picture a
//! document names by reference ([`crate::pictures`]), its parts read from its bytes
//! ([`Metafile`]).
//!
//! Must not: change the SVG handed out (only the copy drawn), or touch another picture.

use ooxml_scene::markup::PICTURE_SCHEME;
use std::borrow::Cow;
use std::sync::Arc;

/// The marker a metafile picture's root carries.
const MARKER: &str = "data-ooxml-metafile";
/// What [`from_outside`] writes in its place: as long, and no marker.
const UNMARKED: &str = "data-other-metafile";
const DATA: &str = "data:image/svg+xml;base64,";
/// A payload past this many characters is left as it is.
const LIMIT: usize = 64 * 1024 * 1024;
/// The characters of a payload read first, for its root.
const HEAD: usize = 1024;

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A picture an `<image>`'s `href` names: a `data:image/svg+xml;base64,` payload, or the
/// id of a picture held beside the document (`ooxml-picture:N`, [`crate::pictures`]).
pub(crate) enum Href<'s> {
    /// The base64 payload.
    Data(&'s str),
    /// The picture's id.
    Reference(u64),
}

/// `svg` with every metafile picture written inline.
pub fn inline_metafile_images(svg: &str) -> Cow<'_, str> {
    if !svg.contains(MARKER) && !svg.contains(DATA) {
        return Cow::Borrowed(svg);
    }
    inline_with(svg, |href| match href {
        Href::Data(payload) => inline_parts(payload),
        Href::Reference(_) => None,
    })
}

/// `svg` with every `<image>` whose `href` names a picture (a `data:image/svg+xml` payload,
/// or a picture handed beside it) that `parts` gives a metafile's `(viewBox, content)` for
/// written inline.
pub(crate) fn inline_with(svg: &str, parts: impl Fn(Href<'_>) -> Option<(Option<String>, String)>) -> Cow<'_, str> {
    let mut out = String::with_capacity(svg.len());
    let mut done = 0;
    let mut from = 0;
    let mut changed = false;
    while let Some(found) = svg.get(from..).and_then(|s| s.find("<image")) {
        let start = from + found;
        let after = start + "<image".len();
        from = after;
        if svg.get(after..).and_then(|s| s.chars().next()).is_some_and(word) {
            continue;
        }
        let Some(close) = svg.get(after..).and_then(|s| s.find('>')) else {
            break;
        };
        let end = after + close;
        let tag = svg.get(after..end).unwrap_or("");
        let Some(inner) = tag.strip_suffix('/') else {
            continue;
        };
        let Some((before, payload, rest)) = split_href(inner) else {
            continue;
        };
        let Some(written) = parts(payload).map(|(view_box, content)| {
            let mut pairs = attributes(&format!("{before} {rest}"));
            let mut boxed = Vec::new();
            for name in ["x", "y", "width", "height"] {
                if let Some(at) = pairs.iter().position(|(n, _)| n == name) {
                    let (n, v) = pairs.remove(at);
                    boxed.push(format!("{n}=\"{v}\""));
                }
            }
            pairs.retain(|(n, _)| n != "preserveAspectRatio");
            let outer: String = pairs.iter().map(|(n, v)| format!(" {n}=\"{v}\"")).collect();
            let view = view_box.map(|v| format!(" viewBox=\"{v}\"")).unwrap_or_default();
            format!(
                "<g{outer}><svg {}{view} preserveAspectRatio=\"none\" overflow=\"hidden\">{content}</svg></g>",
                boxed.join(" ")
            )
        }) else {
            continue;
        };
        out.push_str(svg.get(done..start).unwrap_or(""));
        out.push_str(&written);
        done = end + 1;
        from = done;
        changed = true;
    }
    if !changed {
        return Cow::Borrowed(svg);
    }
    out.push_str(svg.get(done..).unwrap_or(""));
    Cow::Owned(out)
}

/// The tag's text before `href="data:image/svg+xml;base64,`, the payload, and the text
/// after its closing quote: the first such `href` (a whole word) followed by a payload; else
/// the first `href="ooxml-picture:N"` and its place.
fn split_href(tag: &str) -> Option<(&str, Href<'_>, &str)> {
    let needle = format!("href=\"{DATA}");
    let mut from = 0;
    while let Some(found) = tag.get(from..).and_then(|t| t.find(&needle)) {
        let at = from + found;
        from = at + 1;
        if tag.get(..at).and_then(|t| t.chars().last()).is_some_and(word) {
            continue;
        }
        let payload_at = at + needle.len();
        let rest = tag.get(payload_at..)?;
        let length = rest
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
            .count();
        if length == 0 || rest.as_bytes().get(length) != Some(&b'"') {
            continue;
        }
        return Some((tag.get(..at)?, Href::Data(rest.get(..length)?), rest.get(length + 1..)?));
    }
    split_reference(tag)
}

/// [`split_href`] for a picture handed beside the document.
fn split_reference(tag: &str) -> Option<(&str, Href<'_>, &str)> {
    let needle = format!("href=\"{PICTURE_SCHEME}");
    let mut from = 0;
    while let Some(found) = tag.get(from..).and_then(|t| t.find(&needle)) {
        let at = from + found;
        from = at + 1;
        if tag.get(..at).and_then(|t| t.chars().last()).is_some_and(word) {
            continue;
        }
        let rest = tag.get(at + needle.len()..)?;
        let length = rest.bytes().take_while(u8::is_ascii_digit).count();
        let Some(place) = rest.get(..length).and_then(|n| n.parse::<u64>().ok()) else {
            continue;
        };
        if rest.as_bytes().get(length) != Some(&b'"') {
            continue;
        }
        return Some((tag.get(..at)?, Href::Reference(place), rest.get(length + 1..)?));
    }
    None
}

/// `name="value"` pairs as a regular expression finds them, a name met again keeping its
/// first place and its last value.
fn attributes(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut k = 0;
    while k < chars.len() {
        let name_char = |c: char| word(c) || c == ':' || c == '-';
        let run = chars.iter().skip(k).take_while(|(_, c)| name_char(*c)).count();
        if run == 0 {
            k += 1;
            continue;
        }
        let (Some(&(name_at, _)), after) = (chars.get(k), chars.get(k + run)) else {
            break;
        };
        let value_from = after.map(|(i, _)| *i).unwrap_or(text.len());
        let quoted = text.get(value_from..).is_some_and(|t| t.starts_with("=\""));
        let close = quoted
            .then(|| text.get(value_from + 2..).and_then(|t| t.find('"')))
            .flatten();
        let Some(close) = close else {
            k += 1;
            continue;
        };
        let name = text.get(name_at..value_from).unwrap_or("").to_owned();
        let value = text
            .get(value_from + 2..value_from + 2 + close)
            .unwrap_or("")
            .to_owned();
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some(pair) => pair.1 = value,
            None => out.push((name, value)),
        }
        let next = value_from + 2 + close + 1;
        k = chars.iter().position(|(i, _)| *i >= next).unwrap_or(chars.len());
    }
    out
}

/// A metafile picture's `(viewBox, the content inside its root)` from its base64
/// payload; `None` for any other picture.
pub(crate) fn inline_parts(encoded: &str) -> Option<(Option<String>, String)> {
    if encoded.len() > LIMIT {
        return None;
    }
    if encoded.len() > HEAD && !drawn_here(&ooxml_base::base64::decode(encoded.get(..HEAD)?)?) {
        return None;
    }
    parts_of(&ooxml_base::base64::decode(encoded)?)
}

/// A metafile picture written inline: its root's `viewBox` and what its root holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metafile {
    view_box: Option<String>,
    content: String,
}

impl Metafile {
    /// The metafile picture `data` is, decided as for those bytes written in base64
    /// ([`inline_metafile_images`]); `None` for any other picture.
    #[must_use]
    pub fn of(data: &[u8]) -> Option<Metafile> {
        metafile_parts(data).map(|(view_box, content)| Metafile { view_box, content })
    }

    /// `(viewBox, content)`.
    pub(crate) fn parts(&self) -> (Option<String>, String) {
        (self.view_box.clone(), self.content.clone())
    }

    /// The bytes it holds.
    pub(crate) fn size(&self) -> usize {
        self.content.len() + self.view_box.as_ref().map_or(0, String::len)
    }
}

/// Where `data` holds the marker of a drawing of ours: these very bytes, anywhere.
fn marker(data: &[u8]) -> Option<usize> {
    find(data, MARKER.as_bytes())
}

/// A picture part's bytes as a page may hold them: an SVG without the marker of a drawing of
/// ours, so that only what this library drew from a metafile is ever written inline, among the
/// page's own elements; any other picture, and an SVG that carries none, as it is.
///
/// Only a drawing's copy is changed, never the part. What is replaced is every place [`marker`]
/// finds, wherever it stands, and [`marker`] is what decides that a picture is written inline: a
/// spelling it does not find is not a marker to either.
#[must_use]
pub fn from_outside(mime: &str, data: Arc<[u8]>) -> Arc<[u8]> {
    if !mime.to_ascii_lowercase().contains("svg") || marker(&data).is_none() {
        return data;
    }
    let mut out = data.to_vec();
    let mut from = 0;
    while let Some(at) = out.get(from..).and_then(marker) {
        let end = from + at + MARKER.len();
        if let Some(marker) = out.get_mut(from + at..end) {
            marker.copy_from_slice(UNMARKED.as_bytes());
        }
        from = end;
    }
    Arc::from(out)
}

/// [`inline_parts`] of a picture's bytes, decided as for those bytes in base64: a
/// metafile picture's `(viewBox, content)`; `None` for any other picture.
fn metafile_parts(data: &[u8]) -> Option<(Option<String>, String)> {
    let encoded = data.len().div_ceil(3) * 4;
    if encoded > LIMIT {
        return None;
    }
    // the payload's first HEAD characters are its first HEAD / 4 * 3 bytes
    if encoded > HEAD && !drawn_here(data.get(..HEAD / 4 * 3)?) {
        return None;
    }
    parts_of(data)
}

/// A metafile picture's `(viewBox, content)` from its bytes; `None` for any other.
fn parts_of(data: &[u8]) -> Option<(Option<String>, String)> {
    let (root_at, root_end) = root(data)?;
    let root_tag = data.get(root_at..root_end)?;
    let trimmed = trim_end(data);
    if root_at > 64 || marker(root_tag).is_none() || !trimmed.ends_with(b"</svg>") {
        return None;
    }
    let close = trimmed.len() - b"</svg>".len();
    let view_box = view_box(root_tag);
    let content = String::from_utf8_lossy(data.get(root_end..close)?).into_owned();
    Some((view_box, content))
}

/// Whether a payload whose first bytes are `data` may be a metafile picture
/// (`_drawn_here`).
fn drawn_here(data: &[u8]) -> bool {
    match root(data) {
        None => contains(data, b"<svg"),
        Some((at, end)) => at <= 64 && data.get(at..end).is_some_and(|t| marker(t).is_some()),
    }
}

/// The first `<svg ...>` tag (`<svg\b[^>]*>`): its start and end.
fn root(data: &[u8]) -> Option<(usize, usize)> {
    let mut from = 0;
    loop {
        let at = from + find(data.get(from..)?, b"<svg")?;
        from = at + 1;
        let next = data.get(at + 4).copied();
        if next.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_') {
            continue;
        }
        let end = at + find(data.get(at..)?, b">")? + 1;
        return Some((at, end));
    }
}

fn view_box(tag: &[u8]) -> Option<String> {
    let at = find(tag, b"viewBox=\"")? + b"viewBox=\"".len();
    let rest = tag.get(at..)?;
    let close = find(rest, b"\"")?;
    Some(String::from_utf8_lossy(rest.get(..close)?).into_owned())
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    find(hay, needle).is_some()
}

/// `bytes.rstrip()`: ASCII whitespace off the end.
fn trim_end(data: &[u8]) -> &[u8] {
    let keep = data
        .iter()
        .rposition(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c));
    data.get(..keep.map_or(0, |k| k + 1)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(text: &str) -> String {
        ooxml_base::base64::encode(text.as_bytes())
    }

    /// Only a drawing of ours is written inline: an SVG part from outside is not, however it
    /// spells the marker, whatever its media type's spelling; other pictures, and an SVG without
    /// it, are the same bytes, not copied.
    #[test]
    fn a_marker_from_outside_is_not_kept() {
        let end = r#" viewBox="0 0 1 1"><rect/></svg>"#;
        let mut parts: Vec<Vec<u8>> = [
            r#"<svg data-ooxml-metafile="gdi""#,
            "<svg data-ooxml-metafile='gdi'",
            "<svg\n\tdata-ooxml-metafile = \"gdi\"",
            r#"<svg DATA-OOXML-METAFILE="gdi""#,
            r#"<svg xmlns:x="urn:x" x:data-ooxml-metafile="gdi""#,
            r#"<svg data-ooxml-metafile="gdi" data-ooxml-metafile="gdi""#,
            r#"<svg id="data-ooxml-metafile""#,
            r#"<svg id="data-ooxml-data-ooxml-metafilemetafile""#,
            "\u{feff}<svg data-ooxml-metafile=\"gdi\"",
            r#"<?xml version="1.0"?><!-- <svg --><svg data-ooxml-metafile="gdi""#,
            r#"<!-- <svg data-ooxml-metafile> --><svg"#,
        ]
        .iter()
        .map(|start| format!("{start}{end}").into_bytes())
        .collect();
        parts.push(br#"<svg><g data-ooxml-metafile="gdi"/></svg>"#.to_vec());
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        parts.push(wide("\u{feff}<svg data-ooxml-metafile=\"gdi\"></svg>"));
        // a compressed SVG (its magic): its bytes are not markup to either
        parts.push(b"\x1f\x8b<svg".to_vec());
        for part in parts {
            let part: Arc<[u8]> = Arc::from(part);
            for mime in ["image/svg+xml", "Image/SVG+XML", "image/svg+xml; charset=utf-8"] {
                let taken = from_outside(mime, Arc::clone(&part));
                let shown = String::from_utf8_lossy(&taken);
                assert!(Metafile::of(&taken).is_none(), "{mime} {shown}");
                assert_eq!(taken.len(), part.len(), "{shown}");
                let page = format!(
                    r#"<svg><image href="{DATA}{}"/></svg>"#,
                    ooxml_base::base64::encode(&taken)
                );
                assert_eq!(inline_metafile_images(&page), page, "{mime} {shown}");
            }
        }
        let marked: Arc<[u8]> = Arc::from(&br#"<svg data-ooxml-metafile="gdi"></svg>"#[..]);
        assert!(Metafile::of(&marked).is_some());
        assert!(Arc::ptr_eq(&from_outside("image/png", Arc::clone(&marked)), &marked));
        let taken = from_outside("image/svg+xml", marked);
        assert!(Arc::ptr_eq(&from_outside("image/svg+xml", Arc::clone(&taken)), &taken));
    }

    #[test]
    fn a_metafile_picture_goes_inline_and_another_stays() {
        let drawn = encode(
            r#"<svg xmlns="http://www.w3.org/2000/svg" data-ooxml-metafile="emf" viewBox="0 0 10 5"><text>A</text></svg>"#,
        );
        let other = encode(r#"<svg xmlns="http://www.w3.org/2000/svg"><rect/></svg>"#);
        let svg = format!(
            r#"<svg><image data-docx-path="p" x="1" y="2" width="3" height="4" preserveAspectRatio="none" href="data:image/svg+xml;base64,{drawn}"/><image href="data:image/svg+xml;base64,{other}"/></svg>"#
        );
        let out = inline_metafile_images(&svg);
        assert_eq!(
            out,
            format!(
                r#"<svg><g data-docx-path="p"><svg x="1" y="2" width="3" height="4" viewBox="0 0 10 5" preserveAspectRatio="none" overflow="hidden"><text>A</text></svg></g><image href="data:image/svg+xml;base64,{other}"/></svg>"#
            )
        );
        assert!(matches!(inline_metafile_images("<svg/>"), Cow::Borrowed(_)));
    }
}
