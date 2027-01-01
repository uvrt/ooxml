//! Owns: bold text in a face that has no bold of its own, as PowerPoint and Word draw it: the
//! face's own letters with a line of their colour round them. Which faces get the line
//! ([`thickened`]) and how wide it is ([`bold_line_pt`]); measured, decision
//! bold-without-cut-2026-12-25 (`crates/ooxml-oracle/powerpoint/observations/bold-without-cut.json`).
//! Office also squeezes such letters to 1/1.02 of their height and lifts them half the line:
//! measured, and not drawn.
//!
//! A face held as a file says itself whether its family has a bold; of one known by its widths,
//! they do ([`has_bold`]).
//!
//! Must not: find a face, or draw.

use crate::css::weight_named;
use crate::office::OfficeFace;
use crate::substitutes::family_key;

/// The weight class from which a face is bold enough as it is.
const BOLD_ENOUGH: u16 = 600;
/// The line's width: hundredths of a point, and hundredths of the text's size.
pub const BOLD_LINE_HUNDREDTHS: (u8, u8) = (12, 2);
/// Whether PowerPoint thickens each of Office's faces whose name, or class (400 beside a heavier
/// name), tells otherwise: as measured, and of the ones whose name hides a class of 600 or more by
/// that class.
const MEASURED: [(&str, bool); 24] = [
    ("arial rounded mt bold", true),
    ("avenir next lt pro demi", false),
    ("bahnschrift semibold condensed", false),
    ("britannic bold", true),
    ("convection extra bold", false),
    ("cooper black", true),
    ("copperplate gothic bold", true),
    ("eras bold itc", false),
    ("eras demi itc", false),
    ("fave script bold pro", false),
    ("franklin gothic demi", false),
    ("franklin gothic demi cond", false),
    ("franklin gothic heavy", false),
    ("gill sans nova cond xbd", false),
    ("gill sans ultra bold", true),
    ("kermit extrabold condensed", false),
    ("kermit extrabold expanded", false),
    ("kermit semibold condensed", false),
    ("kermit semibold expanded", false),
    ("nanumgothicextrabold", false),
    ("the hand extrablack", false),
    ("the serif hand extrablack", false),
    ("trade gothic next hvycd", false),
    ("tw cen mt condensed extra bold", false),
];

/// The families whose bold is as wide as their regular (most of one width throughout), read from
/// Office's own files: every other table that repeats the regular's widths for bold is of a face
/// with no bold.
const AS_WIDE_IN_BOLD: [&str; 22] = [
    "aptos mono",
    "atkinson hyperlegible mono",
    "bahnschrift condensed",
    "bahnschrift rounded",
    "bahnschrift semicondensed",
    "bembo",
    "consolas",
    "courier new",
    "cousine",
    "fira code",
    "fira mono",
    "grandview",
    "ibm plex mono",
    "ligconsolata",
    "lucida sans typewriter",
    "nanumgothiccoding",
    "roboto mono",
    "roboto serif 20pt semibold",
    "roboto slab semibold",
    "source code pro",
    "ubuntu mono",
    "yu gothic ui semibold",
];

/// Whether `family`, known by its widths (`table`, measured in Office) only, has a bold of its own.
pub(crate) fn has_bold(family: &str, table: &OfficeFace) -> bool {
    let distinct = table.has_bold_widths() && !table.bold_is_indistinguishable();
    distinct || AS_WIDE_IN_BOLD.contains(&family_key(family).as_str())
}

/// Whether bold text in `family`, which has no bold of its own, is thickened: unless its weight
/// class (`class`, a variable face's: the weight drawn; the one its name tells where no file is
/// held) is that of a bold face.
pub(crate) fn thickened(family: &str, class: Option<u16>) -> bool {
    let key = family_key(family);
    MEASURED.iter().find(|(name, _)| *name == key).map_or_else(
        || class.or_else(|| weight_named(family)).unwrap_or(400) < BOLD_ENOUGH,
        |(_, thickened)| *thickened,
    )
}

/// The width of the line round the letters of text `size_pt` points large, points.
#[must_use]
pub fn bold_line_pt(size_pt: f64) -> f64 {
    let (fixed, share) = BOLD_LINE_HUNDREDTHS;
    f64::from(fixed) / 100.0 + f64::from(share) / 100.0 * size_pt
}

#[cfg(test)]
mod tests {
    use super::has_bold;
    use crate::office::office_own_face;

    /// Each bold is measured from its own font of the family's collection
    /// (`powerpoint/observations/windows/cut-widths.json`: the font PowerPoint names for it).
    #[test]
    fn a_bold_in_a_collection_is_the_familys_own() {
        let bold = |family: &str| has_bold(family, office_own_face(family).unwrap());
        for family in [
            "Cordia New",
            "CordiaUPC",
            "PT Sans",
            "PT Sans Narrow",
            "PT Sans Caption",
            "PT Serif",
        ] {
            assert!(bold(family), "{family}");
        }
        for family in ["PT Serif Caption", "Papyrus"] {
            assert!(!bold(family), "{family}");
        }
    }
}
