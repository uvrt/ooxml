//! Owns: the text size a new table gets where its call gives none ([`default_size`]): the deck's default text
//! size (`ppt_set_theme`'s `default_text`), which is what the theme's default text box states (`a:txDef`), a
//! template's own too. PowerPoint gives no table it, so it is written on the table's text
//! (decision table-default-size-2027-01-02).
//!
//! Must not: take the presentation's default text style, which PowerPoint gives no cell either.

use crate::edit::Working;
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_slides::default_text::{DefaultText, Made};
use ooxml_tools::ToolError;

/// The size, hundredths of a point, a new table gets on a slide, layout or master drawn with
/// `theme` (its part); `None`: that states none, and the table's text states none.
///
/// # Errors
/// The theme's part cannot be read.
pub(crate) fn default_size(working: &mut Working, theme: Option<&str>) -> Result<Option<u32>, ToolError> {
    let Some(theme) = theme else {
        return Ok(None);
    };
    let stated = DefaultText::of(working.tree(theme)?.root(), Made::TextBox).size;
    Ok(stated
        .and_then(|size| u32::try_from(size).ok())
        .filter(|size| *size >= 100))
}

/// The clause of a summary that says a table got `size` so; empty where it got none.
pub(super) fn said(size: Option<u32>) -> String {
    size.map_or_else(String::new, |size| {
        let points = fixed6_trimmed(f64::from(size) / 100.0);
        format!("; text {points} pt, the deck's default")
    })
}
