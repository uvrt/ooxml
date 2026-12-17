//! Owns: the style a run of text asks its face in ([`Style`]): bold, italic, both or neither --
//! what a measure and a face's tables are asked for, in place of a bare `bold` flag.
//!
//! Must not: say which cut a face answers a style with (a face's tables do), or how a face
//! with no such cut is widened or slanted (the measure's rules do).

/// A run's style: bold and italic. Made with [`Style::new`] or its constants, never spelled
/// out field by field outside this crate (`non_exhaustive`), so a later axis (a weight or a
/// width value) is a field added, not a change to every caller.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Style {
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
}

impl Style {
    /// Neither bold nor italic.
    pub const REGULAR: Style = Style {
        bold: false,
        italic: false,
    };
    /// Bold, upright.
    pub const BOLD: Style = Style {
        bold: true,
        italic: false,
    };
    /// Italic, not bold.
    pub const ITALIC: Style = Style {
        bold: false,
        italic: true,
    };
    /// Bold and italic.
    pub const BOLD_ITALIC: Style = Style {
        bold: true,
        italic: true,
    };

    /// The style `bold` and `italic` say.
    #[must_use]
    pub const fn new(bold: bool, italic: bool) -> Style {
        Style { bold, italic }
    }
}

#[cfg(test)]
mod tests {
    use super::Style;

    #[test]
    fn the_four_styles() {
        assert_eq!(Style::default(), Style::REGULAR);
        assert_eq!(Style::new(true, true), Style::BOLD_ITALIC);
        assert_eq!(Style::new(false, true), Style::ITALIC);
        assert_eq!(Style::new(true, false), Style::BOLD);
    }
}
