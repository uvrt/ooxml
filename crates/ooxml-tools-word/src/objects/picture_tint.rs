//! Owns: an SVG picture's tint (`word_drawings insert_picture color`, docx-agent 0.1's
//! `_tint` and `_svg_picture`): `color` read as a theme colour or `RRGGBB` ([`tint`]), a
//! theme colour's value read from the document's theme on the edit's version with
//! PowerPoint's class for it (`MsftOfcThm_Accent2_Fill_v2`: Word resolves it against the
//! document's theme), and the SVG recoloured as a Graphics Fill (`ooxml_drawingml::
//! svg_recolour`) with its PNG fallback drawn from the tinted SVG ([`tinted`]).
//!
//! Must not: recolour any other way than `svg_recolour`, or change the document.

use super::picture_source::drawn;
use crate::review::{edit_refusal, Editing};
use ooxml_drawingml::svg_picture;
use ooxml_drawingml::svg_recolour::{recolour, theme_class, Paint, Recolour};
use ooxml_store::Txn;
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use ooxml_word_edit::{theme_colour_in, tint_of, EditError, SvgOriginal, Tint, WordDoc};
use std::sync::Arc;

/// Word's theme colour names (`w:themeColor`) to DrawingML's scheme names, which name a
/// recoloured SVG's class; accents are the same (docx-agent's `_SCHEME_NAMES`).
const SCHEME_NAMES: [(&str, &str); 10] = [
    ("text1", "tx1"),
    ("background1", "bg1"),
    ("text2", "tx2"),
    ("background2", "bg2"),
    ("dark1", "dk1"),
    ("light1", "lt1"),
    ("dark2", "dk2"),
    ("light2", "lt2"),
    ("hyperlink", "hlink"),
    ("followedHyperlink", "folHlink"),
];

/// The fill `color` tints with, on the edit's version (its theme read there): a theme
/// colour's value and class, or `#RRGGBB` with none.
///
/// # Errors
/// `color` is neither form, or the document's theme gives no value for it
/// (`invalid_arguments` at `color`, docx-agent's messages).
pub(super) fn tint(tx: &mut Txn<'_, WordDoc>, color: &str, list: &TryCall) -> Result<Paint, ToolError> {
    let refused = |message: String| {
        ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(list.clone())).at("color")
    };
    let (colour, class) = match tint_of(color).map_err(|e| refused(message(e)))? {
        Tint::Rgb(value) => (value, None),
        Tint::Theme(name) => {
            let value = theme_colour_in(tx, name)
                .map_err(|e| edit_refusal(e, "", list.clone()))?
                .ok_or_else(|| {
                    refused(format!(
                        "the document's theme gives no value for {}",
                        ooxml_base::pyfmt::repr_str(color)
                    ))
                })?;
            let scheme = SCHEME_NAMES.iter().find(|(w, _)| *w == name).map_or(name, |(_, s)| *s);
            (value, theme_class(scheme, false))
        }
    };
    Ok(Paint {
        colour: format!("#{colour}"),
        class,
        opacity: 1.0,
    })
}

/// A refusal's own message.
fn message(error: EditError) -> String {
    match error {
        EditError::Refused(message) => message,
        other => other.to_string(),
    }
}

/// The SVG `data` tinted with `fill` -- its own size checked first, as docx-agent reads it
/// before recolouring -- and its PNG fallback drawn from the tinted SVG.
///
/// # Errors
/// The SVG cannot be read or states no size, has nothing to recolour or styles that cannot
/// be carried over, or its fallback cannot be drawn.
pub(super) fn tinted(
    data: &Arc<[u8]>,
    fill: Paint,
    editing: &Editing<'_>,
    list: &TryCall,
) -> Result<(SvgOriginal, Arc<[u8]>), ToolError> {
    let refused = |message: String| edit_refusal(EditError::Refused(message), "", list.clone());
    svg_picture::check(data).map_err(|e| refused(e.0))?;
    let given = Recolour {
        fill: Some(fill),
        stroke: None,
        stroke_width: None,
        default_stroke: ("#000000".to_owned(), theme_class("tx1", true)),
    };
    let svg: Arc<[u8]> = Arc::from(recolour(data, &given).map_err(|e| refused(e.0))?);
    drawn(&svg, editing, list)
}
