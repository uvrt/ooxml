//! Owns: where a paragraph's lines start and what leads its first one ([`Lead`]), as PowerPoint
//! for Windows has them (`powerpoint/observations/windows/bullets.json`, decision
//! text-bullets-2026-12-30): a bullet stands at the margin, or at the margin and a negative indent
//! together, never left of the text area; the first line's text starts the indent's length after
//! that, or the bullet's own width where that is more; the other lines start at the margin. Without
//! a bullet the first line starts at the margin and the indent.
//!
//! The height a text needs and the picture both ask here, so a first line has the same room in each.
//!
//! Must not: align a line, or draw a bullet.

use super::bullet::{bullet_setting, bullet_size_pt, bullet_text, is_picture, Counters, PictureBox};
use super::metrics::paragraph_font_size;
use super::{BlankParagraphs, FirstLine, LayoutRules};
use crate::drawable::{Paragraph, RunProperties};
use crate::units::emu_to_px;
use ooxml_text::{DrawingMeasure, LineWidths};

/// Where a paragraph's bullet stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Stands {
    /// So far from the text area's left, px, wherever the text is.
    At(f64),
    /// So far before the first line's text, px, wherever that is aligned.
    Before(f64),
}

/// A paragraph's starts, and its bullet.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Lead {
    /// Where its first line's text and the others' start, px from the text area's left.
    pub starts: (f64, f64),
    /// The widths they fill.
    pub widths: LineWidths,
    /// Its bullet's text; `None` for none or a picture.
    pub bullet: Option<String>,
    /// Its picture bullet's box.
    pub picture: Option<PictureBox>,
    /// Where its bullet stands, if it has one.
    pub stands: Stands,
}

/// Whether `paragraph` has text, and so a bullet and a number.
fn leads(paragraph: &Paragraph, rules: LayoutRules) -> bool {
    rules.blank_paragraphs == BlankParagraphs::Empty || paragraph.runs.iter().any(|r| !r.text.is_empty())
}

/// The lead of `paragraph` in a text area `text_width` px wide, counted by `counters`: a run that
/// states no size is `default` points, all at `scale`.
pub(super) fn lead(
    paragraph: &Paragraph,
    text_width: f64,
    (default, scale): (f64, f64),
    rules: LayoutRules,
    counters: &mut Counters,
    m: &dyn DrawingMeasure,
) -> Lead {
    let props = &paragraph.properties;
    let margin = emu_to_px(props.margin_left.unwrap_or(0.0));
    let indent = emu_to_px(props.indent.unwrap_or(0.0));
    let leads = leads(paragraph, rules);
    let bullet = leads.then(|| bullet_text(props, counters)).flatten();
    let bullet = bullet.filter(|b| !b.is_empty());
    let size = paragraph_font_size(paragraph, default) * scale;
    let empty = RunProperties::default();
    let text = paragraph.runs.iter().find(|r| !r.text.is_empty());
    let text = text.map_or(&empty, |r| &r.properties);
    let picture = (leads && is_picture(props)).then(|| match rules.first_line {
        FirstLine::Margin => PictureBox::square(bullet_size_pt(props, size)),
        FirstLine::Indented => PictureBox::measured(props, size, text, m),
    });
    let width = match (&bullet, &picture) {
        (Some(bullet), _) => Some(bullet_setting(props, size, text, bullet).width(bullet, m)),
        (None, picture) => picture.map(|picture| picture.width),
    };
    let (first, stands) = match (rules.first_line, width) {
        (FirstLine::Margin, _) => (margin, Stands::At(margin + indent)),
        (FirstLine::Indented, Some(width)) => {
            let at = (margin + indent.min(0.0)).max(0.0);
            let before = indent.abs().max(width);
            (at + before, Stands::Before(before))
        }
        (FirstLine::Indented, None) => ((margin + indent).max(0.0), Stands::Before(0.0)),
    };
    Lead {
        starts: (first, margin),
        widths: LineWidths {
            first: text_width - first,
            rest: text_width - margin,
        },
        bullet,
        picture,
        stands,
    }
}
