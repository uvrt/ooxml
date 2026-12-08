//! Owns: what Word draws automatic text in, measured in Word 16.106 (probe C1, lane ph4-wf,
//! `crates/ooxml-oracle/word/observations/contrast-word.json`): white where the topmost
//! shading behind it is dark ([`white_on`]) -- the run's, else the paragraph's, else the
//! cell's -- else what its text box gives it; a highlight never changes it.
//!
//! Must not: find what is behind a span (its line's paint does), or paint.

use super::Span;

/// Whether Word draws automatic text white on `fill` (`RRGGBB`, a `#` allowed): where
/// 30 R + 59 G + 11 B is below 6000, in integers. Measured on paragraph, run and cell
/// shading and on a text box's fill alike: grey 3B is dark and 3C is not, red C7 / C8, green
/// 65 / 66 (Rec. 601's weights put C8 and 66 below 60, where Word keeps black text).
/// `false` for what is not six hex digits.
#[must_use]
pub fn white_on(fill: &str) -> bool {
    let fill = fill.trim_start_matches('#');
    let channel = |k: usize| {
        fill.get(k..k + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .map(i64::from)
    };
    match (fill.len(), channel(0), channel(2), channel(4)) {
        (6, Some(r), Some(g), Some(b)) => 30 * r + 59 * g + 11 * b < 6000,
        _ => false,
    }
}

/// What is under a line's spans that decides their automatic colour, below each span's own
/// run shading.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Under<'a> {
    /// The paragraph's shading fill.
    pub paragraph: Option<&'a str>,
    /// Whether the line is in a cell whose fill is dark.
    pub dark_cell: bool,
    /// What a text box draws its automatic text in, where no shading decides (`RRGGBB`).
    pub text_box: Option<&'a str>,
}

/// `spans` whose colour is automatic given the colour Word draws them in: white on the
/// topmost dark shading, black on a light one, else the text box's colour.
pub(super) fn colour_automatic(spans: &mut [Span], under: Under<'_>) {
    for span in spans.iter_mut().filter(|s| s.color.is_none()) {
        span.automatic = true;
        let white = match span.shading.as_deref().or(under.paragraph) {
            Some(fill) => white_on(fill),
            None if under.dark_cell => true,
            None => {
                span.color = under.text_box.map(str::to_owned);
                continue;
            }
        };
        if white {
            span.color = Some("FFFFFF".to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_text_turns_white_where_word_measured() {
        assert!(white_on("3B3B3B") && !white_on("3C3C3C"));
        assert!(white_on("C70000") && !white_on("#C80000"));
        assert!(white_on("006500") && !white_on("006600"));
        assert!(white_on("0000FF") && !white_on("auto"));
    }
}
