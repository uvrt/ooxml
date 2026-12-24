//! What a tool placing a picture reads, for every format (docx-agent's `word_drawings` and
//! Markdown pictures, pptx-agent's `ppt_add_picture`).
//!
//! Owns: what the host hands such a call beside the session's blobs ([`PictureInputs`]: the
//! application's asset catalogue, the bytes the session keeps once per content, the faces an
//! SVG's fallback is drawn with); the blob a handle names ([`blob`], ooxml-edit's
//! `session.blob`: `not_found` listing the handles there are) and an image blob's bytes
//! ([`image_blob`]: refused where the blob is not an image); and an SVG's PNG fallback
//! ([`fallback`]): its size in pixels ([`fallback_pixels`], the longer side at most
//! [`FALLBACK_MAX_PX`]), the root's size restated in pixels for the rasteriser
//! (`ooxml_drawingml::svg_picture::with_pixel_size`), drawn by `ooxml-raster` with the faces
//! handed over, and kept once per SVG and size where the session keeps bytes.
//!
//! Must not: change a document, decide the size a format draws its fallback at (each format
//! hands it), or read the machine's fonts (the host hands the faces).
#![forbid(unsafe_code)]

use ooxml_drawingml::svg_picture;
use ooxml_raster::{rasterise, Fit, FontSet, RasterOptions};
use ooxml_tools::blobs::{Blob, Blobs, Kept};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use std::sync::Arc;

/// The longest side of an SVG's fallback PNG, pixels.
pub const FALLBACK_MAX_PX: f64 = 4096.0;

/// What a call placing a picture reads beside the session's blobs, where the host hands it.
#[derive(Clone, Copy, Default)]
pub struct PictureInputs<'a> {
    /// The application's asset catalogue (`docx_format(assets=...)`, `deck_format(assets=...)`);
    /// `None`: none.
    pub assets: Option<&'a dyn ooxml_tools::assets::Assets>,
    /// The bytes the session keeps once per content (an SVG's drawn fallback); `None`: each
    /// call draws its own.
    pub kept: Option<&'a dyn Kept>,
    /// The faces an SVG's PNG fallback is drawn with (the host's raster's); `None`: none (an
    /// SVG's text is then not drawn in the fallback).
    pub fonts: Option<&'a FontSet>,
}

/// The blob `handle` names; `not_found` listing `"handle (name)"` of every blob there is.
///
/// # Errors
/// No blob `handle`, with the way out `call`.
pub fn blob(blobs: &dyn Blobs, handle: &str, call: &TryCall) -> Result<Blob, ToolError> {
    blobs.blob(handle).ok_or_else(|| {
        let listed = blobs.listed().into_iter().map(|(h, n)| format!("{h} ({n})"));
        let way_out = WayOut::names(listed).map_or_else(|| WayOut::call(call.clone()), |n| n.and_call(call.clone()));
        ToolError::refusal(
            Refusal::NotFound,
            format!("no blob {}", ooxml_base::pyfmt::repr_str(handle)),
            way_out,
        )
    })
}

/// The bytes of the image blob `handle` names (at the call's `image`).
///
/// # Errors
/// As [`blob`]; a blob that is not an image (`"b1 is text/plain, not an image"`).
pub fn image_blob(blobs: &dyn Blobs, handle: &str, call: &TryCall) -> Result<Arc<[u8]>, ToolError> {
    let found = blob(blobs, handle, call)?;
    if !found.mime.starts_with("image/") {
        let message = format!("{handle} is {}, not an image", found.mime);
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(call.clone())).at("image"));
    }
    Ok(found.data)
}

/// The size in pixels an SVG's fallback is drawn at: `size` (pixels) scaled by `most` at
/// most, the longer side at most [`FALLBACK_MAX_PX`], each side rounded half to even and at
/// least 1 (docx-agent's `_fallback` with `most` 2, pptx-agent's `rasterise` with 1).
#[must_use]
pub fn fallback_pixels(size: (f64, f64), most: f64) -> (u32, u32) {
    let scale = (FALLBACK_MAX_PX / size.0.max(size.1).max(1.0)).min(most);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pixels = |side: f64| (side * scale).round_ties_even().max(1.0) as u32;
    (pixels(size.0), pixels(size.1))
}

/// An SVG's PNG fallback drawn at `pixels` with the faces `inputs` hands over; kept once per
/// SVG and size where the session keeps bytes.
///
/// # Errors
/// The SVG is not UTF-8 text, or cannot be drawn (the message says why).
pub fn fallback(svg: &Arc<[u8]>, pixels: (u32, u32), inputs: &PictureInputs<'_>) -> Result<Arc<[u8]>, String> {
    let mut keyed = format!("svg-fallback\0{}x{}\0", pixels.0, pixels.1).into_bytes();
    keyed.extend_from_slice(svg);
    let key = ooxml_base::sha256::sha256(&keyed);
    if let Some(found) = inputs.kept.and_then(|k| k.get(&key)) {
        return Ok(found);
    }
    let rewritten = svg_picture::with_pixel_size(svg);
    let bytes = rewritten.as_deref().unwrap_or(svg);
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| "the SVG is not UTF-8 text".to_owned())?;
    let empty = FontSet::empty();
    let options = RasterOptions {
        fit: Fit::Size(pixels.0, pixels.1),
        ..RasterOptions::default()
    };
    let png = rasterise(text, inputs.fonts.unwrap_or(&empty), &options)
        .and_then(|raster| raster.png())
        .map_err(|e| format!("the SVG could not be drawn: {e}"))?;
    let png: Arc<[u8]> = Arc::from(png);
    Ok(match inputs.kept {
        Some(kept) => kept.keep(key, png),
        None => png,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fallback_is_scaled_and_capped() {
        assert_eq!(fallback_pixels((48.0, 24.0), 2.0), (96, 48));
        assert_eq!(fallback_pixels((150.0, 75.0), 1.0), (150, 75));
        assert_eq!(fallback_pixels((8192.0, 100.0), 1.0), (4096, 50));
        assert_eq!(fallback_pixels((0.2, 0.2), 1.0), (1, 1));
    }

    #[test]
    fn an_svg_is_drawn_at_its_size() {
        let svg: Arc<[u8]> = Arc::from(
            &b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"2\"><rect width=\"4\" height=\"2\"/></svg>"[..],
        );
        let png = fallback(&svg, (8, 4), &PictureInputs::default()).unwrap_or_default();
        assert_eq!(ooxml_drawingml::picture_header::image_pixel_size(&png), Some((8, 4)));
    }

    /// A 4 x 4 px green PNG.
    const GREEN: &str =
        "iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAYAAACp8Z5+AAAAEUlEQVR4nGNgaGD4j4JJFwAAGmkX8QJJHLYAAAAASUVORK5CYII=";

    /// A picture the SVG links to outside itself is not in the PNG stored for it.
    #[test]
    fn a_linked_file_is_not_in_the_fallback() {
        let file = std::env::temp_dir().join(format!("ooxml-fallback-link-{}.png", std::process::id()));
        let written = std::fs::write(&file, ooxml_base::base64::decode(GREEN).unwrap_or_default());
        assert!(written.is_ok());
        let drawn = |href: &str| {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><image width="8" height="8" href="{href}"/></svg>"#
            );
            fallback(&Arc::from(svg.into_bytes()), (8, 8), &PictureInputs::default()).unwrap_or_default()
        };
        let (nothing, linked) = (drawn(""), drawn(&file.display().to_string()));
        let held = drawn(&format!("data:image/png;base64,{GREEN}"));
        let _ = std::fs::remove_file(&file);
        assert!(!nothing.is_empty() && held != nothing);
        assert_eq!(linked, nothing);
    }
}
