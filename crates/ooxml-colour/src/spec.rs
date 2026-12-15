//! Owns: a colour specification as a tool or caller gives it -- `accent1 lumMod=75%`,
//! `Text 2`, `#1F4E79` -- read into the colour it names, unresolved (0.1's
//! `pptx_agent.edit.color.Color.parse` and `ooxml_edit.charts.format.color_element`, one
//! contract): a theme colour stays a theme colour, its modifiers in the order given.
//!
//! The theme colours a caller accepts are its own ([`DECK_SCHEMES`] with `phClr`,
//! [`CHART_SCHEMES`] without), as 0.1's `scheme_color(name, names)` takes them. Office's
//! names for the theme colours (`text1`, `Background 2`, `dark1`, `followedHyperlink`) are
//! read as the scheme names they mean.
//!
//! Must not: write XML (the caller builds `a:schemeClr` / `a:srgbClr` from [`ColourSpec`])
//! or resolve a colour against a theme ([`crate::ColourContext`] does).

use ooxml_base::pyfmt::{repr_str, round};
use ooxml_base::pystr::str_is_digit;
use ooxml_base::pystr::{py_flat, py_float, py_int};

/// The theme colours a deck may name (pptx-agent's `SCHEME_COLORS`), sorted as Python sorts
/// them.
pub const DECK_SCHEMES: &[&str] = &[
    "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "bg1", "bg2", "dk1", "dk2", "folHlink", "hlink",
    "lt1", "lt2", "phClr", "tx1", "tx2",
];

/// The theme colours a chart may name (ooxml-edit's `SCHEME_COLORS`), sorted as Python sorts
/// them.
pub const CHART_SCHEMES: &[&str] = &[
    "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "bg1", "bg2", "dk1", "dk2", "folHlink", "hlink",
    "lt1", "lt2", "tx1", "tx2",
];

/// Office's own names for the theme colours, folded (`THEME_COLOR_ALIASES`): PowerPoint's
/// and Word's (`ST_ThemeColor`), each naming the same slot.
const ALIASES: [(&str, &str); 10] = [
    ("text1", "tx1"),
    ("text2", "tx2"),
    ("background1", "bg1"),
    ("background2", "bg2"),
    ("dark1", "dk1"),
    ("light1", "lt1"),
    ("dark2", "dk2"),
    ("light2", "lt2"),
    ("hyperlink", "hlink"),
    ("followedhyperlink", "folHlink"),
];

/// `EG_ColorTransform` members that carry a `val`.
const VALUED: [&str; 23] = [
    "tint", "shade", "alpha", "alphaOff", "alphaMod", "hue", "hueOff", "hueMod", "sat", "satOff", "satMod", "lum",
    "lumOff", "lumMod", "red", "redOff", "redMod", "green", "greenOff", "greenMod", "blue", "blueOff", "blueMod",
];
/// `EG_ColorTransform` members with no value.
const FLAGS: [&str; 5] = ["comp", "inv", "gray", "gamma", "invGamma"];

/// What a specification names: a theme colour or an explicit RGB one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecKind {
    /// `a:schemeClr`.
    Scheme,
    /// `a:srgbClr`.
    Rgb,
}

impl SpecKind {
    /// The DrawingML element's local name.
    #[must_use]
    pub fn tag(self) -> &'static str {
        match self {
            SpecKind::Scheme => "schemeClr",
            SpecKind::Rgb => "srgbClr",
        }
    }
}

/// A colour specification read: its kind, its `val`, and each modifier in the order given
/// (`None`: a flag such as `inv`), values in thousandths of a percent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColourSpec {
    kind: SpecKind,
    value: String,
    modifiers: Vec<(&'static str, Option<i64>)>,
}

impl ColourSpec {
    /// What it names.
    #[must_use]
    pub fn kind(&self) -> SpecKind {
        self.kind
    }

    /// Its `val`: the scheme name, or six upper-case hex digits.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Its modifiers, in the order given.
    #[must_use]
    pub fn modifiers(&self) -> &[(&'static str, Option<i64>)] {
        &self.modifiers
    }
}

/// Why a specification names no colour: the message the caller says.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SpecError(pub String);

/// The colour `spec` names, its theme colours among `schemes` (sorted as the message lists
/// them).
///
/// # Errors
/// [`SpecError`] for a blank specification, a base that is neither a hex colour nor one of
/// `schemes`, an unknown modifier, or a modifier value that is not a finite percentage or an
/// integer.
pub fn parse(spec: &str, schemes: &[&'static str]) -> Result<ColourSpec, SpecError> {
    let flat = py_flat(spec);
    if flat.is_empty() {
        return Err(SpecError(format!(
            "{} is not a colour; give a theme colour such as accent1 or tx2 (with modifiers like lumMod=75%), or a hex colour such as 1F4E79",
            repr_str(spec)
        )));
    }
    let mut parts: Vec<&str> = flat.split(' ').collect();
    let mut base = parts.remove(0).to_owned();
    // a theme colour written with a space before its number (`Accent 1`, `Text 2`)
    if let Some(first) = parts.first() {
        let joined = format!("{base}{first}");
        if str_is_digit(first) && scheme_colour(&joined, schemes).is_some() {
            base = joined;
            parts.remove(0);
        }
    }
    let (kind, value) = if let Some(scheme) = scheme_colour(&base, schemes) {
        (SpecKind::Scheme, scheme.to_owned())
    } else {
        let hex = base.strip_prefix('#').unwrap_or(&base);
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(SpecError(format!(
                "{} is neither a hex colour nor a theme colour ({}; Office's names such as text1 or background2 are read as these)",
                repr_str(&base),
                schemes.join(", ")
            )));
        }
        (SpecKind::Rgb, hex.to_ascii_uppercase())
    };
    let modifiers = parts.into_iter().map(modifier).collect::<Result<_, _>>()?;
    Ok(ColourSpec { kind, value, modifiers })
}

/// The scheme name `name` means among `schemes` (`scheme_color`): itself, the same ignoring
/// case and spaces, or the one an Office name stands for.
#[must_use]
pub fn scheme_colour(name: &str, schemes: &[&'static str]) -> Option<&'static str> {
    if let Some(exact) = schemes.iter().find(|s| **s == name) {
        return Some(exact);
    }
    let folded: String = py_flat(name).replace(' ', "").to_lowercase();
    if let Some(found) = schemes.iter().find(|s| s.to_lowercase() == folded) {
        return Some(found);
    }
    let meant = ALIASES.iter().find(|(k, _)| *k == folded).map(|(_, v)| *v)?;
    schemes.iter().find(|s| **s == meant).copied()
}

/// One modifier: `lumMod=75%` (thousandths of a percent), `alpha=50000`, a flag (`inv`).
fn modifier(text: &str) -> Result<(&'static str, Option<i64>), SpecError> {
    let unknown = || SpecError(format!("unknown colour modifier {}", repr_str(text)));
    let Some((name, raw)) = text.split_once('=') else {
        return FLAGS
            .iter()
            .find(|f| **f == text)
            .map(|f| (*f, None))
            .ok_or_else(unknown);
    };
    let name = VALUED.iter().find(|v| **v == name).ok_or_else(unknown)?;
    let value = match raw.strip_suffix('%') {
        Some(number) => py_float(number)
            .map(|v| round(v * 1000.0, 0))
            .filter(|v| v.is_finite() && v.abs() < 9.0e18)
            .map(|v| {
                #[allow(clippy::cast_possible_truncation)] // whole, and within i64
                let whole = v as i64;
                whole
            }),
        None => py_int(raw),
    };
    let value = value.ok_or_else(|| {
        SpecError(format!(
            "colour modifier {}: a percentage or an integer",
            repr_str(text)
        ))
    })?;
    Ok((name, Some(value)))
}

#[cfg(test)]
mod tests;
