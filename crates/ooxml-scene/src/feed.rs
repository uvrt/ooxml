//! Owns: a page or slide as the changes feed writes it (phase 3 changes-feed design, section
//! 3), whatever format drew it: its frame ([`FeedFrame`]), its groups in drawing order
//! ([`FeedGroup`]: an id durable across versions, an offset, its content in its own
//! coordinates, its resources under ids of its own scope, its pictures by content address,
//! [`FeedPicture`]), and the page written whole from them ([`feed_svg`]), what a client that
//! applies the feed rebuilds byte for byte.
//!
//! Must not: paint, gather a format's groups (its painter does), or read a picture part.

use ooxml_xml::escape::quoteattr;
use std::sync::Arc;

/// A page's frame as the feed writes it: its size in points and device px.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedFrame {
    /// Its width, as the SVG writes it (`816pt`).
    pub width: String,
    /// Its height.
    pub height: String,
    /// Its width, device px.
    pub width_px: i64,
    /// Its height, device px.
    pub height_px: i64,
}

/// One group of a page as the feed writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedGroup {
    /// Its id: its block's, durable across versions.
    pub id: String,
    /// Its offset, device px: what its content is moved up by.
    pub dy: i64,
    /// Its content in its own coordinates: each element on a line of its own.
    pub content: String,
    /// Its resources (gradients, patterns, markers, filters), under ids of its own scope.
    pub defs: String,
    /// The pictures it draws, by content address.
    pub pictures: Vec<FeedPicture>,
}

/// A page as the feed writes it: its frame, and its groups in drawing order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedPage {
    /// Its frame.
    pub frame: FeedFrame,
    /// Its groups, in drawing order.
    pub groups: Vec<FeedGroup>,
}

/// The page as one SVG document, from its frame and its groups in drawing order: what the
/// feed's client writes from what it was sent.
pub fn feed_svg<'g>(frame: &FeedFrame, groups: impl IntoIterator<Item = &'g FeedGroup>) -> String {
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">\n<rect width=\"{}\" height=\"{}\" fill=\"#FFFFFF\"/>",
        frame.width, frame.height, frame.width_px, frame.height_px, frame.width_px, frame.height_px
    );
    for g in groups {
        out.push_str("\n<g data-feed-group=");
        out.push_str(&quoteattr(&g.id));
        out.push_str(&format!(" transform=\"translate(0,{})\">", g.dy));
        if !g.defs.is_empty() {
            out.push_str("\n<defs>");
            out.push_str(&g.defs);
            out.push_str("</defs>");
        }
        out.push_str(&g.content);
        out.push_str("\n</g>");
    }
    out.push_str("\n</svg>\n");
    out
}

impl FeedPage {
    /// The page as one SVG document ([`feed_svg`]).
    #[must_use]
    pub fn svg(&self) -> String {
        feed_svg(&self.frame, &self.groups)
    }
}

/// A picture the feed draws by its content address (`href="picture:<hash>"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedPicture {
    /// Its address: the first 32 hex digits of its bytes' SHA-256 (pptx2svg's live view's
    /// `img/<hash>`).
    pub hash: String,
    /// Its media type.
    pub mime: String,
    /// Its bytes.
    pub bytes: Arc<[u8]>,
}

impl FeedPicture {
    /// The address of a picture of `bytes`.
    #[must_use]
    pub fn address(bytes: &[u8]) -> String {
        use std::fmt::Write;
        let digest = ooxml_base::sha256::sha256(bytes);
        digest.iter().take(16).fold(String::with_capacity(32), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
    }
}
