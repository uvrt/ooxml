//! Owns: a glyph's outline as path data in font units (y down, as SVG draws it), its
//! definition's id -- made of the outline itself, so the same glyph has the same id on every
//! page and in every document, wherever its face was read from -- the set of definitions
//! many pages share ([`GlyphSet`]), and that set written once for an HTML page
//! ([`glyph_sheet`]) or a page's own put back into it ([`embed_glyphs`]).
//!
//! Must not: shape or place a glyph (usvg's layout does), or read a face but through the
//! database usvg laid the text out with.

use skrifa::instance::Size;
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{MetadataProvider, Tag};
use std::collections::BTreeMap;
use usvg::tiny_skia_path::{Path, PathBuilder, PathSegment, Transform};

/// The digits a glyph id starts with (36 bits); more only where a shorter one is already
/// another outline's.
pub const ID_DIGITS: usize = 6;
const DIGITS62: &[u8; 62] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// Glyph definitions by id (`<path id="g…" d="…"/>`), shared by a document's pages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GlyphSet {
    /// Each definition's element, by its id.
    pub definitions: BTreeMap<String, String>,
}

impl GlyphSet {
    /// The id of the glyph whose path data is `data`, its definition added where it is not
    /// there yet: `g` and the first [`ID_DIGITS`] base-62 digits of the data's SHA-1; an id
    /// already another outline's takes one more digit, and so on.
    pub fn id_of(&mut self, data: &str) -> String {
        let digest = hash62(data);
        for length in ID_DIGITS..=digest.len() {
            let id = format!("g{}", &digest[..length]);
            let element = format!("<path id=\"{id}\" d=\"{data}\"/>");
            match self.definitions.get(&id) {
                None => {
                    self.definitions.insert(id.clone(), element);
                    return id;
                }
                Some(found) if *found == element => return id,
                Some(_) => {}
            }
        }
        // 27 digits of SHA-1 taken by another outline: two outlines with one digest
        format!("g{digest}x{}", self.definitions.len())
    }
}

/// `data`'s SHA-1 in base 62, least significant digit first, 27 digits.
fn hash62(data: &str) -> String {
    let digest = ooxml_base::sha1::digest(data.as_bytes());
    let mut number: Vec<u8> = digest.to_vec();
    let mut digits = Vec::with_capacity(27);
    while number.iter().any(|&b| b != 0) {
        let mut remainder = 0u32;
        for byte in &mut number {
            let value = (remainder << 8) | u32::from(*byte);
            *byte = u8::try_from(value / 62).unwrap_or(0);
            remainder = value % 62;
        }
        digits.push(DIGITS62.get(remainder as usize).copied().unwrap_or(b'0'));
    }
    while digits.len() < 27 {
        digits.push(b'0');
    }
    String::from_utf8(digits).unwrap_or_default()
}

/// A glyph's outline drawn as usvg draws it (unhinted, at the face's own units, at
/// `variations`), y up as the face states it.
pub(crate) fn outline(
    database: &usvg::fontdb::Database,
    font: usvg::fontdb::ID,
    glyph: usvg::GlyphId,
    variations: &[usvg::FontVariation],
) -> Option<Path> {
    database
        .with_face_data(font, |data, index| {
            let face = skrifa::FontRef::from_index(data, index).ok()?;
            let outline = face.outline_glyphs().get(glyph.into())?;
            let location = face
                .axes()
                .location(variations.iter().map(|v| (Tag::from_be_bytes(v.tag), v.value)));
            let mut pen = Pen::default();
            outline
                .draw(DrawSettings::unhinted(Size::unscaled(), &location), &mut pen)
                .ok()?;
            pen.0.finish()
        })
        .flatten()
}

/// Whether the face has an `opsz` axis (usvg sets it from the size where the span asks).
pub(crate) fn has_optical_size(database: &usvg::fontdb::Database, font: usvg::fontdb::ID) -> bool {
    database
        .with_face_data(font, |data, index| {
            let face = skrifa::FontRef::from_index(data, index).ok()?;
            Some(face.axes().get_by_tag(Tag::from_be_bytes(*b"opsz")).is_some())
        })
        .flatten()
        .unwrap_or(false)
}

#[derive(Default)]
struct Pen(PathBuilder);

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to(cx0, cy0, x, y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.cubic_to(cx0, cy0, cx1, cy1, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// A number as SVG reads it back to the same `f32` (shortest form; no `-0`).
pub(crate) fn num(value: f32) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    format!("{value}")
}

/// `path`'s data, each point through `ts`: absolute commands, numbers in their shortest
/// form.
pub(crate) fn path_data(path: &Path, ts: Transform) -> String {
    let mut out = String::new();
    let point = |out: &mut String, p: usvg::tiny_skia_path::Point| {
        let mut p = p;
        ts.map_point(&mut p);
        out.push_str(&num(p.x));
        out.push(' ');
        out.push_str(&num(p.y));
    };
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                out.push('M');
                point(&mut out, p);
            }
            PathSegment::LineTo(p) => {
                out.push('L');
                point(&mut out, p);
            }
            PathSegment::QuadTo(c, p) => {
                out.push('Q');
                point(&mut out, c);
                out.push(' ');
                point(&mut out, p);
            }
            PathSegment::CubicTo(c1, c2, p) => {
                out.push('C');
                point(&mut out, c1);
                out.push(' ');
                point(&mut out, c2);
                out.push(' ');
                point(&mut out, p);
            }
            PathSegment::Close => out.push('Z'),
        }
    }
    out
}

/// A glyph's definition data: its outline in font units, y down.
pub(crate) fn glyph_data(path: &Path) -> String {
    path_data(path, Transform::from_scale(1.0, -1.0))
}

/// The marker of the definitions block outlined pages carry.
pub const DEFS_MARK: &str = "<defs data-outline-glyphs=\"\">";

/// The glyph definitions of pages outlined with one [`GlyphSet`] as one `<svg>` element
/// that draws nothing and takes no room: put once in an HTML page, every page's references
/// resolve to it. Ordered by id, so the same glyphs write the same bytes whatever order the
/// pages were drawn in.
#[must_use]
pub fn glyph_sheet(glyphs: &GlyphSet) -> String {
    let definitions: String = glyphs.definitions.values().map(String::as_str).collect();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"0\" height=\"0\" style=\"position:absolute\" \
         aria-hidden=\"true\" data-outline-glyphs=\"\"><defs>{definitions}</defs></svg>"
    )
}

/// `svg`, outlined with a shared [`GlyphSet`], with the definitions it uses put back into
/// it -- into its `<defs data-outline-glyphs="">` (one made first in it where it has none),
/// in the order of their first use: the page outlined on its own, standalone. A reference
/// the set does not hold is left as it is; a page holding its definitions already is
/// returned as it is.
#[must_use]
pub fn embed_glyphs(svg: &str, glyphs: &GlyphSet) -> String {
    let mut wanted: Vec<&str> = Vec::new();
    let mut from = 0;
    while let Some(found) = svg.get(from..).and_then(|s| s.find("href=\"#g")) {
        let start = from + found + "href=\"#".len();
        let length = svg
            .get(start + 1..)
            .map_or(0, |s| s.bytes().take_while(u8::is_ascii_alphanumeric).count());
        from = start + 1 + length;
        let id = svg.get(start..start + 1 + length).unwrap_or("");
        if svg.as_bytes().get(start + 1 + length) == Some(&b'"')
            && glyphs.definitions.contains_key(id)
            && !wanted.contains(&id)
        {
            wanted.push(id);
        }
    }
    let missing: String = wanted
        .iter()
        .filter(|id| !svg.contains(&format!("<path id=\"{id}\"")))
        .filter_map(|id| glyphs.definitions.get(*id).map(String::as_str))
        .collect();
    if missing.is_empty() {
        return svg.to_owned();
    }
    if let Some(block) = svg.find(DEFS_MARK) {
        let at = block + DEFS_MARK.len();
        return format!("{}{missing}{}", &svg[..at], &svg[at..]);
    }
    match crate::outlines::source::root_start_end(svg) {
        Some(at) => format!("{}{DEFS_MARK}{missing}</defs>{}", &svg[..at], &svg[at..]),
        None => svg.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_another_outline_has_takes_another_digit() {
        let mut set = GlyphSet::default();
        let first = set.id_of("M0 0L10 0L10 10Z");
        assert_eq!(set.id_of("M0 0L10 0L10 10Z"), first);
        assert_eq!(first.len(), 1 + ID_DIGITS);
        assert_eq!(set.definitions.len(), 1);
        let mut taken = GlyphSet::default();
        taken
            .definitions
            .insert(first.clone(), format!("<path id=\"{first}\" d=\"M1 1Z\"/>"));
        let longer = taken.id_of("M0 0L10 0L10 10Z");
        assert!(longer.starts_with(&first) && longer.len() == first.len() + 1);
    }

    #[test]
    fn a_page_with_its_definitions_is_embedded_as_it_is() {
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"><use href=\"#gAbc123\"/></svg>";
        assert_eq!(embed_glyphs(svg, &GlyphSet::default()), svg);
        let mut set = GlyphSet::default();
        set.definitions
            .insert("gAbc123".into(), "<path id=\"gAbc123\" d=\"M0 0L1 1Z\"/>".into());
        let full = embed_glyphs(svg, &set);
        assert!(full.contains("<defs data-outline-glyphs=\"\"><path id=\"gAbc123\" d=\"M0 0L1 1Z\"/></defs>"));
        assert_eq!(embed_glyphs(&full, &set), full);
        let sheet = glyph_sheet(&set);
        assert!(sheet.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"0\" height=\"0\""));
    }
}
