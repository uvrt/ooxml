//! Owns: the lookup a tool makes of the inputs a host registered for its session
//! (docx-agent's `session.blob`: `not_found` listing the handles there are); the inputs
//! themselves are format-neutral ([`ooxml_tools::blobs`], re-exported here); and what a
//! call placing a picture reads beside them ([`PictureInputs`]: the application's asset
//! catalogue, the bytes the session keeps once per content, the faces an SVG's fallback is
//! drawn with).
//!
//! Must not: keep blobs (the host keeps them, and checks their size and type when they are
//! registered), or decode them.

pub use ooxml_tools::blobs::{Blob, BlobList, Blobs};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};

/// What a call placing a picture reads beside the session's blobs, where the host hands it.
#[derive(Clone, Copy, Default)]
pub struct PictureInputs<'a> {
    /// The application's asset catalogue (`docx_format(assets=...)`); `None`: none.
    pub assets: Option<&'a dyn ooxml_tools::assets::Assets>,
    /// The bytes the session keeps once per content (an SVG's drawn fallback); `None`:
    /// each call draws its own.
    pub kept: Option<&'a dyn ooxml_tools::blobs::Kept>,
    /// The faces an SVG's PNG fallback is drawn with: the host's page raster's; `None`: none
    /// (an SVG's text is then not drawn in the fallback).
    pub fonts: Option<&'a ooxml_raster::FontSet>,
}

/// The blob `handle` names; `not_found` listing `"handle (name)"` of every blob there is.
pub(crate) fn blob(blobs: &dyn Blobs, handle: &str, call: &TryCall) -> Result<Blob, ToolError> {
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
