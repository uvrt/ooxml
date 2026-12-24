//! Owns: an SVG picture as Office 2016 and later stores one (ooxml-edit 0.1's Python SVG picture
//! and ooxml-common's `svgimage.with_pixel_size`, ported for R136): the bitmap every reader
//! draws in `a:blip@r:embed`, the SVG behind the blip's extension
//! ([`SVG_BLIP_EXT_URI`], `asvg:svgBlip`, [`ASVG_NS`]) as a part of its own
//! ([`SVG_CONTENT_TYPE`]); whether bytes are meant as an SVG ([`looks_like_svg`]); an SVG
//! read as untrusted data -- no document type, no entity, at most [`SVG_LIMIT`] bytes, an
//! `svg` root in the SVG namespace -- and its own size ([`read`], [`check`]); and the SVG with that
//! size restated in pixels for a rasteriser ([`with_pixel_size`]).
//!
//! Must not: draw the SVG (a rasteriser does), write a document's parts, or recolour
//! (`svg_recolour` does).

use ooxml_xml::{Element, Node};

/// The `a:ext` URI of the blip's SVG extension.
pub const SVG_BLIP_EXT_URI: &str = "{96DAC541-7B7A-43D3-8B79-37D633B846F1}";
/// The `asvg:` namespace of `svgBlip`.
pub const ASVG_NS: &str = "http://schemas.microsoft.com/office/drawing/2016/SVG/main";
/// The SVG part's content type.
pub const SVG_CONTENT_TYPE: &str = "image/svg+xml";
/// SVG's namespace.
pub const SVG_NS: &str = "http://www.w3.org/2000/svg";
/// The largest SVG stored as a picture, in bytes.
pub const SVG_LIMIT: usize = 16 * 1024 * 1024;
/// The largest SVG [`with_pixel_size`] rewrites, in bytes.
const REWRITE_LIMIT: usize = 32 * 1024 * 1024;

/// An SVG refused, with why.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SvgError(pub String);

/// Whether `data` is meant as an SVG: markup with an `<svg` tag in its first 4 KiB (a
/// declaration, a comment or a document type may come first). [`check`] decides whether it
/// is one.
#[must_use]
pub fn looks_like_svg(data: &[u8]) -> bool {
    let head = data.get(..4096).unwrap_or(data);
    let start = head
        .iter()
        .position(|b| !matches!(b, 0xEF | 0xBB | 0xBF | b' ' | b'\t' | b'\r' | b'\n'))
        .unwrap_or(head.len());
    let head = head.get(start..).unwrap_or_default();
    head.starts_with(b"<")
        && head.windows(5).any(|w| {
            w.starts_with(b"<svg") && matches!(w.get(4), Some(b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'>' | b'/'))
        })
}

/// Whether `data` declares a document type or an entity (`<!DOCTYPE`, `<! ENTITY`, any case).
fn declares(data: &[u8]) -> bool {
    data.windows(2).enumerate().any(|(at, w)| {
        w == b"<!"
            && data.get(at + 2..).is_some_and(|rest| {
                let rest = rest
                    .get(rest.iter().take_while(|b| b.is_ascii_whitespace()).count()..)
                    .unwrap_or_default();
                let word = |w: &[u8]| rest.get(..w.len()).is_some_and(|r| r.eq_ignore_ascii_case(w));
                word(b"DOCTYPE") || word(b"ENTITY")
            })
    })
}

fn has_entity(element: &Element) -> bool {
    element.children().iter().any(|node| match node {
        Node::EntityRef(_) => true,
        Node::Element(child) => has_entity(child),
        _ => false,
    })
}

/// `data` read as an SVG: its own size in pixels at 96 dpi ([`native_size`]).
///
/// # Errors
/// As [`read`]; no size stated.
pub fn check(data: &[u8]) -> Result<(f64, f64), SvgError> {
    read(data)?.ok_or_else(|| SvgError("the SVG states no size (width, height or viewBox)".to_owned()))
}

/// `data` read as an SVG as untrusted data: its own size in pixels at 96 dpi
/// ([`native_size`]), `None` where it states none.
///
/// # Errors
/// More than [`SVG_LIMIT`] bytes, a document type or entity, XML that is not well-formed, or
/// a root that is not `svg` in the SVG namespace.
pub fn read(data: &[u8]) -> Result<Option<(f64, f64)>, SvgError> {
    Ok(native_size(parse_svg(data)?.root()))
}

/// `data` parsed as an SVG, as untrusted data.
///
/// # Errors
/// As [`read`].
pub fn parse_svg(data: &[u8]) -> Result<ooxml_xml::Tree, SvgError> {
    let refused = |m: String| Err(SvgError(m));
    if data.len() > SVG_LIMIT {
        return refused(format!("the SVG is {} bytes; the limit is {SVG_LIMIT}", data.len()));
    }
    if declares(data) {
        return refused("the SVG contains a document type or entity declaration".to_owned());
    }
    let tree = match ooxml_xml::parse(data, &ooxml_xml::Limits::default()) {
        Ok(tree) => tree,
        Err(error) => return refused(format!("the SVG is not well-formed XML: {error}")),
    };
    if tree.doctype().is_some() {
        return refused("the SVG declares a document type".to_owned());
    }
    let root = tree.root();
    if has_entity(root) {
        return refused("the SVG contains an entity reference".to_owned());
    }
    let name = root.name();
    if name.local() != "svg" || name.namespace() != Some(SVG_NS) {
        let tag = match name.namespace() {
            Some(ns) => format!("{{{ns}}}{}", name.local()),
            None => name.local().to_owned(),
        };
        return refused(format!(
            "not an SVG document: the root is {}, not svg in the namespace {SVG_NS}",
            ooxml_base::pyfmt::repr_str(&tag)
        ));
    }
    Ok(tree)
}

/// The number at the start of `text` (`[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?`, a `-` only
/// where `signed`) and what follows it.
fn number(text: &str, signed: bool) -> Option<(f64, &str)> {
    let bytes = text.as_bytes();
    let mut at = usize::from(matches!(bytes.first(), Some(b'+')) || (signed && bytes.first() == Some(&b'-')));
    let digits = |from: usize| {
        bytes
            .get(from..)
            .map_or(0, |r| r.iter().take_while(|b| b.is_ascii_digit()).count())
    };
    let whole = digits(at);
    at += whole;
    if bytes.get(at) == Some(&b'.') {
        let fraction = digits(at + 1);
        if whole == 0 && fraction == 0 {
            return None;
        }
        at += 1 + fraction;
    } else if whole == 0 {
        return None;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(at + 1), Some(b'+' | b'-')));
        let exponent = digits(at + 1 + sign);
        if exponent > 0 {
            at += 1 + sign + exponent;
        }
    }
    let value = text.get(..at)?.parse().ok()?;
    Some((value, text.get(at..)?))
}

/// An SVG length in pixels at 96 dpi as ooxml-edit's `_length` reads one: a positive number
/// in px, pt, pc, in, cm or mm (or none), spaces around allowed.
fn length(value: Option<&str>) -> Option<f64> {
    let (n, unit) = number(value?.trim_start(), false)?;
    let per_inch = match unit.trim() {
        "px" | "" => 96.0,
        "pt" => 72.0,
        "pc" => 6.0,
        "in" => 1.0,
        "cm" => 2.54,
        "mm" => 25.4,
        _ => return None,
    };
    (n > 0.0).then_some(n * 96.0 / per_inch)
}

/// A `viewBox`'s four numbers, where it states four with a positive width and height.
fn view_box(value: Option<&str>) -> Option<[f64; 4]> {
    let numbers: Vec<f64> = separated(value?.trim())
        .iter()
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let box_: [f64; 4] = numbers.try_into().ok()?;
    (box_[2] > 0.0 && box_[3] > 0.0).then_some(box_)
}

/// A `viewBox`'s width and height, where it states four numbers with a positive width and
/// height.
pub(crate) fn view_box_size(value: Option<&str>) -> Option<(f64, f64)> {
    view_box(value).map(|b| (b[2], b[3]))
}

/// `text` split at runs of spaces and commas as Python's `re.split(r"[\s,]+", text)` splits
/// it: a run at either end makes an empty part there.
fn separated(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut in_run) = (0, false);
    for (at, c) in text.char_indices() {
        let separator = c.is_whitespace() || c == ',';
        if separator && !in_run {
            out.push(text.get(start..at).unwrap_or_default());
            in_run = true;
        } else if !separator && in_run {
            start = at;
            in_run = false;
        }
    }
    out.push(if in_run {
        ""
    } else {
        text.get(start..).unwrap_or_default()
    });
    out
}

/// The SVG's own size in pixels at 96 dpi (what Word and PowerPoint insert it at): the
/// root's `width` and `height`, one of them with the `viewBox`'s proportions, or the
/// `viewBox` alone; `None` when it states none.
#[must_use]
pub fn native_size(root: &Element) -> Option<(f64, f64)> {
    let width = length(root.attribute(None, "width"));
    let height = length(root.attribute(None, "height"));
    let box_ = view_box(root.attribute(None, "viewBox"));
    match (width, height, box_) {
        (Some(w), Some(h), _) => Some((w, h)),
        (Some(w), None, Some(b)) => Some((w, w * b[3] / b[2])),
        (None, Some(h), Some(b)) => Some((h * b[2] / b[3], h)),
        (None, None, Some(b)) => Some((b[2], b[3])),
        _ => None,
    }
}

#[cfg(test)]
#[path = "svg_picture_tests.rs"]
mod tests;

pub use pixel::with_pixel_size;

#[path = "svg_pixel.rs"]
mod pixel;
