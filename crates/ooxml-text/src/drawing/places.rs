//! Owns: where a text's clusters start as a slide's text is laid out, and where a viewer has them
//! ([`Places`]), and how they add up for a measure that says no more than widths and kerning
//! ([`by_cluster`]).
//!
//! Must not: measure.

use crate::script::clusters;
use crate::setting::whole_eighths;

/// Where a text's clusters start ([`super::DrawingMeasure::places`]), px from the text's start, and last
/// where the text ends.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Places {
    /// As it is laid out: whole eighths of a point, and the layout's kerning.
    pub laid: Vec<f64>,
    /// As a viewer has them that lets the text flow in the same face: the face's own advances and,
    /// where the layout kerns anything in it, the face's OpenType kerning, which can differ.
    pub flowing: Vec<f64>,
    /// Whether the layout kerns anything in it.
    pub kerned: bool,
}

/// The places of `text`, from `of`: a cluster's width (`None` before it), or the kerning between the
/// one before it and it, counted where `kerned`; px.
pub(super) fn by_cluster(text: &str, kerned: bool, of: &dyn Fn(Option<&str>, &str) -> f64) -> Places {
    let (mut laid, mut flowing, mut previous) = (0.0, 0.0, None);
    let mut out = Places::default();
    for cluster in clusters(text) {
        if previous.is_some() && kerned {
            let kern = of(previous, cluster);
            out.kerned |= kern != 0.0;
            laid += kern;
            flowing += kern;
        }
        out.laid.push(laid);
        out.flowing.push(flowing);
        let advance = of(None, cluster);
        laid += whole_eighths(advance);
        flowing += advance;
        previous = Some(cluster);
    }
    out.laid.push(laid);
    out.flowing.push(flowing);
    out
}
