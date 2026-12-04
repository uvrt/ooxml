//! Owns: a drawing's SVG pictures with their roots' sizes restated in pixels on the way in to
//! the rasteriser ([`PixelSizedPictures`], ooxml-common's `svgimage.with_pixel_sized_images`):
//! each `data:image/svg+xml;base64,` picture through `ooxml_drawingml::svg_picture::
//! with_pixel_size`, as PowerPoint sizes an SVG before stretching it -- resvg draws nothing
//! for a root whose size has another unit than px.
//!
//! Must not: change another picture, or a picture `with_pixel_size` leaves as it is.

use crate::data_uri::{decode_base64, encode_base64, rewrite, Kept};
use std::borrow::Cow;

/// SVG pictures sized in pixels, the last 64 kept.
#[derive(Debug, Default)]
pub struct PixelSizedPictures {
    kept: Kept,
}

impl PixelSizedPictures {
    /// `svg` with every SVG picture whose root is sized otherwise than in pixels restated in
    /// pixels; `svg` itself where none is.
    pub fn convert<'s>(&self, svg: &'s str) -> Cow<'s, str> {
        rewrite(svg, &["svg+xml;base64,"], |encoded| {
            self.kept
                .get_or_make(encoded, || {
                    let data = decode_base64(encoded)?;
                    ooxml_drawingml::svg_picture::with_pixel_size(&data).map(|sized| encode_base64(&sized))
                })
                .map(|text| format!("data:image/svg+xml;base64,{text}"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture sized in points is restated in pixels; one in pixels, and a PNG, stay.
    #[test]
    fn a_picture_sized_in_points_is_restated_in_pixels() {
        let points =
            encode_base64(br#"<svg xmlns="http://www.w3.org/2000/svg" width="72pt" height="36pt"><rect/></svg>"#);
        let pixels = encode_base64(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="48" viewBox="0 0 96 48"><rect/></svg>"#,
        );
        let svg = format!(
            r#"<svg><image href="data:image/svg+xml;base64,{points}"/><image href="data:image/svg+xml;base64,{pixels}"/><image href="data:image/png;base64,AAAA"/></svg>"#
        );
        let pictures = PixelSizedPictures::default();
        let out = pictures.convert(&svg);
        let first = out
            .split("base64,")
            .nth(1)
            .and_then(|t| t.split('"').next())
            .unwrap_or_default();
        let sized = String::from_utf8(decode_base64(first).unwrap_or_default()).unwrap_or_default();
        assert!(
            sized.contains(r#"width="96""#) && sized.contains(r#"height="48""#),
            "{sized}"
        );
        assert!(out.contains(&pixels) && out.contains("data:image/png;base64,AAAA"));
        assert!(matches!(pictures.convert("<svg/>"), Cow::Borrowed(_)));
    }
}
