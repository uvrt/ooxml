//! Owns: the frames (`w:framePr`) of a header or footer (`story-frames-word.json`,
//! measured): which paragraphs stand in one, read from their resolved properties
//! ([`FrameProps::of`]: a paragraph's own full reset cancels its style's frame), the paragraphs
//! one frame holds ([`split`]), its size ([`FrameSize`]), where it goes on a page
//! ([`FramePage::place`]), what the story's own text keeps off it in mode 15
//! ([`FrameBox::wrap`]) and whether it would move the body's text ([`FrameBox::moves_body`]).
//!
//! `x`, and `y` against the page or the margin, count from 1 (1 is the edge itself), a `y`
//! against the text does not; either stated wins over its alignment. Left and right against
//! the page are just outside the text area. A vertical alignment against the text is no
//! alignment at all: its code is taken as a distance (-4 twips for the top).
//!
//! Must not: stack a story's own text (`crate::story_layout` does), or draw.

use crate::borders::{border_of, drawn};
use crate::flow::is_drop_cap;
use crate::px::Px;
use crate::wrap::Wrap;
use ooxml_base::Q;
use ooxml_word_model::model::{Block, SectionProps};
use ooxml_word_model::value::{Props, Value};
use ooxml_word_model::{Model, WordDocument};

/// How far past its `w:space` and width a side border keeps text off a frame, twips.
const BORDER_OUTSET: i64 = 30;

/// What a frame is positioned against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Against {
    /// The text: across, the text column; down, the paragraph after the frame.
    Text,
    /// The page's margins.
    Margin,
    /// The page.
    Page,
}

/// An alignment other than the default (left; none down the page).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// `top`.
    Top,
    /// `center`.
    Center,
    /// `right` or `bottom`.
    End,
    /// `inside`: the start on an odd page.
    Inside,
    /// `outside`: the end on an odd page.
    Outside,
}

impl Align {
    /// The alignment on an odd or even page.
    fn on(self, odd: bool) -> Align {
        match self {
            Align::Inside if odd => Align::Top,
            Align::Inside => Align::End,
            Align::Outside if odd => Align::End,
            Align::Outside => Align::Top,
            other => other,
        }
    }
}

/// How text goes around a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrapping {
    /// Beside it.
    Around,
    /// Above and below it only (`notBeside`).
    NotBeside,
    /// Over it (`none`).
    Over,
}

/// A paragraph's frame, as its resolved `w:framePr` states it; lengths in twips, 0 unstated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameProps {
    width: i64,
    height: i64,
    exact: bool,
    x: i64,
    y: i64,
    across: Against,
    down: Against,
    align_x: Option<Align>,
    align_y: Option<Align>,
    hspace: i64,
    vspace: i64,
    wrapping: Wrapping,
}

impl FrameProps {
    /// The frame a paragraph with the resolved properties `pp` stands in; `None` for an
    /// ordinary paragraph -- no `w:framePr`, or one that states nothing but the defaults --
    /// and for a drop cap's.
    pub fn of(pp: &Props) -> Option<FrameProps> {
        let Some(Value::Attrs(attrs)) = pp.get("framePr") else {
            return None;
        };
        if is_drop_cap(pp) {
            return None;
        }
        let get = |name: &str| attrs.iter().find(|(k, _)| &**k == name).map(|(_, v)| &**v);
        let int = |name: &str| get(name).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
        let align = |name: &str| match get(name) {
            Some("top") => Some(Align::Top),
            Some("center") => Some(Align::Center),
            Some("right" | "bottom") => Some(Align::End),
            Some("inside") => Some(Align::Inside),
            Some("outside") => Some(Align::Outside),
            _ => None,
        };
        let found = FrameProps {
            width: int("w").max(0),
            height: int("h").max(0),
            exact: get("hRule") == Some("exact"),
            x: int("x"),
            y: int("y"),
            across: match get("hAnchor") {
                Some("page") => Against::Page,
                Some("margin") => Against::Margin,
                _ => Against::Text,
            },
            down: match get("vAnchor") {
                Some("page") => Against::Page,
                Some("text") => Against::Text,
                _ => Against::Margin,
            },
            align_x: align("xAlign"),
            align_y: align("yAlign"),
            hspace: int("hSpace").max(0),
            vspace: int("vSpace").max(0),
            wrapping: match get("wrap") {
                Some("none") => Wrapping::Over,
                Some("notBeside") => Wrapping::NotBeside,
                _ => Wrapping::Around,
            },
        };
        let stated = [found.width, found.height, found.x, found.y].iter().any(|v| *v != 0)
            || found.align_x.is_some()
            || found.align_y.is_some()
            || found.across != Against::Text
            || found.down == Against::Text
            || get("wrap").is_some_and(|w| w != "auto");
        stated.then_some(found)
    }

    /// The width it states, twips.
    pub fn stated_width(&self) -> Option<i64> {
        (self.width > 0).then_some(self.width)
    }

    /// Its height, its text `content` high: at least what it states, or exactly it.
    pub fn height(&self, content: Px) -> Px {
        match Px::twips(self.height) {
            stated if self.height > 0 && self.exact => stated,
            stated => content.max(stated),
        }
    }

    /// Whether where it is down the page depends on where the text after it is.
    pub fn by_text(&self, mode15: bool) -> bool {
        self.down == Against::Text || (!mode15 && self.y == 0 && self.align_y.is_none())
    }

    /// Whether odd and even pages have it in different places.
    pub fn by_parity(&self) -> bool {
        let turns = |a: Option<Align>, stated: i64| stated == 0 && matches!(a, Some(Align::Inside | Align::Outside));
        turns(self.align_x, self.x) || (turns(self.align_y, self.y) && self.down != Against::Text)
    }
}

/// The frame each of a story's top-level blocks stands in (`None`: the story's own text).
pub fn frames_of(model: &mut Model, document: &WordDocument, blocks: &[Block]) -> Vec<Option<FrameProps>> {
    blocks
        .iter()
        .map(|block| match block {
            Block::Paragraph(p) => FrameProps::of(&model.resolve_paragraph_props(document, p)),
            Block::Table(_) => None,
        })
        .collect()
}

/// The runs of consecutive blocks alike in their frame: one frame each, or the story's own
/// text between them.
pub fn split(frames: &[Option<FrameProps>]) -> Vec<(std::ops::Range<usize>, Option<FrameProps>)> {
    let mut out: Vec<(std::ops::Range<usize>, Option<FrameProps>)> = Vec::new();
    for (k, frame) in frames.iter().enumerate() {
        match out.last_mut() {
            Some((range, last)) if last == frame => range.end = k + 1,
            _ => out.push((k..k + 1, *frame)),
        }
    }
    out
}

/// A frame's size, and how far its paragraphs' side borders reach past it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSize {
    /// Its width, twips.
    pub width: i64,
    /// Its height.
    pub height: Px,
    /// What its left and right borders add for the text beside it, twips.
    pub borders: (i64, i64),
}

/// How far the side borders of a paragraph reach past its text, twips.
pub fn side_borders(pp: &Props) -> (i64, i64) {
    let reach = |side: &str| {
        border_of(pp, side)
            .filter(|b| drawn(Some(b)))
            .map_or(0, |b| b.space * 20 + b.size * 20 / 8 + BORDER_OUTSET)
    };
    (reach("left"), reach("right"))
}

/// The page a frame is placed on.
#[derive(Debug, Clone, Copy)]
pub struct FramePage<'a> {
    /// Its section's properties.
    pub props: &'a SectionProps,
    /// Compatibility mode 15 or later.
    pub mode15: bool,
    /// Its place in the document is odd (from 1, whatever its number).
    pub odd: bool,
}

fn int(value: i64) -> Q {
    Q::from_integer(i128::from(value))
}

fn px(twips: Q) -> Q {
    twips * Q::new(300, 1440)
}

impl FramePage<'_> {
    /// The text column's edges, twips.
    fn column(&self) -> (i64, i64) {
        let m = &self.props.margins;
        (m.left + m.gutter, self.props.page_size.width - m.right)
    }

    /// Frame `frame` of size `size` on the page, `text_top` where the paragraph after it is.
    pub fn place(&self, frame: &FrameProps, size: &FrameSize, text_top: Px) -> FrameBox {
        let left = px(self.left(frame, size.width).max(int(0)));
        let page = Px::twips(self.props.page_size.height);
        // One past the page's foot moves up onto it.
        let top = self
            .top(frame, size.height, text_top)
            .min(page - size.height)
            .max(Px::ZERO);
        let beyond = |border: i64| px(int(border + frame.hspace));
        FrameBox {
            left,
            top,
            keeps: (
                left - beyond(size.borders.0),
                left + px(int(size.width)) + beyond(size.borders.1),
            ),
            down: (
                top - Px::twips(frame.vspace),
                top + size.height + Px::twips(frame.vspace),
            ),
            wrapping: frame.wrapping,
        }
    }

    fn left(&self, frame: &FrameProps, width: i64) -> Q {
        let (left, right) = self.column();
        let page = frame.across == Against::Page;
        if frame.x != 0 {
            return int(if page { 0 } else { left } + frame.x - 1);
        }
        match frame.align_x.map(|a| a.on(self.odd)) {
            Some(Align::Center) if page => int(self.props.page_size.width - width) / int(2),
            Some(Align::Center) => int(left + right - width) / int(2),
            Some(Align::End) if page => int(right + frame.hspace),
            Some(Align::End) => int(right - width),
            _ if page => int(left - width - frame.hspace),
            _ => int(left),
        }
    }

    fn top(&self, frame: &FrameProps, height: Px, text_top: Px) -> Px {
        let m = &self.props.margins;
        let page = self.props.page_size.height;
        let (start, end) = match frame.down {
            Against::Text => return text_top + Px::twips(text_offset(frame)),
            Against::Page => (0, page),
            Against::Margin => (m.top.abs(), page - m.bottom.abs()),
        };
        if frame.y != 0 {
            return Px::twips(start + frame.y - 1);
        }
        let across = frame.down == Against::Page;
        match frame.align_y {
            None if self.mode15 => Px::twips(start),
            // Below mode 15 one with no place of its own is where the text is.
            None => text_top,
            Some(Align::Center) => {
                Px::from((Px::twips(start).value() + Px::twips(end).value() - height.value()) / int(2))
            }
            Some(turned @ (Align::Inside | Align::Outside)) if across => match turned.on(self.odd) {
                Align::Top => Px::from(px(int(m.header) / int(2))),
                _ => Px::twips(end) - Px::from(px(int(m.footer) / int(2))) - height,
            },
            Some(a) if a.on(self.odd) == Align::Top => Px::twips(start),
            Some(_) => Px::twips(end) - height,
        }
    }
}

/// How far below the text a frame positioned against it is, twips.
fn text_offset(frame: &FrameProps) -> i64 {
    match frame.align_y {
        _ if frame.y != 0 => frame.y,
        None => 0,
        Some(Align::Top) => -4,
        Some(Align::Center) => -8,
        Some(Align::End) => -12,
        Some(Align::Inside) => -16,
        Some(Align::Outside) => -20,
    }
}

/// A frame placed on a page, device px.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameBox {
    /// Where its text starts, exact.
    pub left: Q,
    /// Its top.
    pub top: Px,
    /// Across, what it keeps text off: its borders and distances in.
    keeps: (Q, Q),
    /// Down, the same.
    down: (Px, Px),
    wrapping: Wrapping,
}

impl FrameBox {
    /// Its left edge as drawn, on a whole pixel.
    pub fn drawn_left(&self) -> Px {
        Px::int(Px::from(self.left).round_half_up()).quantise()
    }

    /// What lines are laid out beside or below; `None` where text goes over it.
    pub fn wrap(&self) -> Option<Wrap> {
        let zero = int(0);
        let (left, right) = match self.wrapping {
            Wrapping::Over => return None,
            Wrapping::Around => self.keeps,
            // No room beside it: as wide as any page.
            Wrapping::NotBeside => (int(-1_000_000), int(1_000_000)),
        };
        Some(Wrap {
            top: self.down.0.value(),
            bottom: self.down.1.value(),
            left,
            right,
            dist_left: zero,
            dist_right: zero,
            side: "bothSides".to_owned(),
            y: self.top.value(),
            polygon: None,
            dist_top: zero,
            dist_bottom: zero,
            half_up: false,
            text_shift: None,
            drop_cap: None,
            table: None,
            drawing: None,
        })
    }

    /// Whether the body's text, between `body.0` and `body.1` down the page of `props`, is
    /// laid out around it: it reaches into the text area, across too, and text does not go
    /// over it.
    pub fn moves_body(&self, props: &SectionProps, body: (Px, Px)) -> bool {
        let m = &props.margins;
        let across = (px(int(m.left + m.gutter)), px(int(props.page_size.width - m.right)));
        let beside = match self.wrapping {
            Wrapping::Over => return false,
            Wrapping::NotBeside => true,
            Wrapping::Around => self.keeps.0 < across.1 && self.keeps.1 > across.0,
        };
        beside && self.down.0 < body.1 && self.down.1 > body.0
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::borrow::Cow;
    use std::sync::Arc;

    fn stated(attrs: &[(&str, &str)]) -> Option<FrameProps> {
        let attrs: Vec<_> = attrs.iter().map(|(k, v)| (Arc::from(*k), Arc::from(*v))).collect();
        let mut pp = Props::new();
        pp.insert(Cow::Borrowed("framePr"), Value::Attrs(attrs.into()));
        FrameProps::of(&pp)
    }

    /// Where a frame 1000 twips wide and 40 px high goes on an A4 page of 1 inch margins, the
    /// text at 200 px: its left in twips and its top.
    fn placed(attrs: &[(&str, &str)], (mode15, odd): (bool, bool)) -> (Q, Px) {
        let mut props = ooxml_word_model::docx::sections::unstated();
        (props.page_size.width, props.page_size.height) = (11906, 16838);
        let m = &mut props.margins;
        (m.left, m.right, m.top, m.bottom) = (1440, 1440, 1440, 1440);
        (m.header, m.footer) = (720, 720);
        let page = FramePage {
            props: &props,
            mode15,
            odd,
        };
        let size = FrameSize {
            width: 1000,
            height: Px::int(40),
            borders: (0, 0),
        };
        let at = page.place(&stated(attrs).unwrap(), &size, Px::int(200));
        (at.left * Q::new(1440, 300), at.top)
    }

    #[test]
    fn a_frame_that_states_only_defaults_is_none() {
        for none in [
            &[("w", "0"), ("wrap", "auto"), ("vAnchor", "margin"), ("hAnchor", "text")][..],
            &[("vAnchor", "page")],
            &[("hSpace", "180")],
            &[("x", "0"), ("y", "0"), ("xAlign", "left"), ("yAlign", "inline")],
            &[("dropCap", "drop"), ("wrap", "around"), ("vAnchor", "text")],
        ] {
            assert_eq!(stated(none), None, "{none:?}");
        }
        for some in [
            ("w", "1"),
            ("h", "1"),
            ("x", "1"),
            ("y", "-1"),
            ("xAlign", "center"),
            ("yAlign", "top"),
            ("hAnchor", "margin"),
            ("vAnchor", "text"),
            ("wrap", "around"),
        ] {
            assert!(stated(&[some]).is_some(), "{some:?}");
        }
    }

    #[test]
    fn consecutive_paragraphs_of_one_frame_are_one() {
        let (a, b) = (stated(&[("x", "1")]), stated(&[("x", "2")]));
        assert_eq!(
            split(&[a, a, None, None, a, b]),
            [(0..2, a), (2..4, None), (4..5, a), (5..6, b)]
        );
    }

    #[test]
    fn across_a_position_counts_from_one_and_wins_over_an_alignment() {
        let left = |attrs: &[(&str, &str)], odd| placed(attrs, (true, odd)).0;
        let twips = |t: i64| Q::from_integer(i128::from(t));
        for (attrs, odd, expected) in [
            (&[("x", "501"), ("xAlign", "right")][..], true, 1440 + 500),
            (&[("x", "501"), ("hAnchor", "page")], true, 500),
            (&[("x", "-3000")], true, 0),
            (&[("xAlign", "right")], true, 11906 - 1440 - 1000),
            (&[("xAlign", "center")], true, 5953 - 500),
            // Against the page, just outside the text and its own distance.
            (
                &[("xAlign", "left"), ("hAnchor", "page"), ("hSpace", "100")],
                true,
                1440 - 1000 - 100,
            ),
            (&[("xAlign", "right"), ("hAnchor", "page")], true, 11906 - 1440),
            (&[("xAlign", "inside"), ("w", "1000")], true, 1440),
            (&[("xAlign", "inside"), ("w", "1000")], false, 11906 - 1440 - 1000),
            (&[("xAlign", "outside"), ("w", "1000")], false, 1440),
        ] {
            assert_eq!(left(attrs, odd), twips(expected), "{attrs:?} odd {odd}");
        }
    }

    #[test]
    fn down_the_page_only_a_position_against_the_text_counts_from_zero() {
        let page = Px::twips(16838);
        let text = Px::int(200);
        for (attrs, mode15, expected) in [
            (&[("vAnchor", "text"), ("y", "20")][..], true, text + Px::twips(20)),
            (&[("vAnchor", "page"), ("y", "21")], true, Px::twips(20)),
            (&[("vAnchor", "margin"), ("y", "21")], true, Px::twips(1440 + 20)),
            (&[("vAnchor", "page"), ("yAlign", "bottom")], true, page - Px::int(40)),
            (
                &[("vAnchor", "margin"), ("yAlign", "bottom")],
                true,
                page - Px::twips(1440) - Px::int(40),
            ),
            (&[("vAnchor", "page"), ("y", "16838")], true, page - Px::int(40)),
            (&[("vAnchor", "page"), ("y", "-50")], true, Px::ZERO),
            // Nowhere stated: the anchor's top, below mode 15 the text's.
            (&[("vAnchor", "page"), ("w", "9")], true, Px::ZERO),
            (&[("vAnchor", "page"), ("w", "9")], false, text),
            (&[("vAnchor", "text"), ("yAlign", "bottom")], true, text - Px::twips(12)),
        ] {
            assert_eq!(placed(attrs, (mode15, true)).1, expected, "{attrs:?} mode 15 {mode15}");
        }
    }

    #[test]
    fn a_frame_moves_the_body_only_in_its_text_area() {
        let mut props = ooxml_word_model::docx::sections::unstated();
        (props.page_size.width, props.page_size.height) = (11906, 16838);
        (props.margins.left, props.margins.right) = (1440, 1440);
        let page = FramePage {
            props: &props,
            mode15: true,
            odd: true,
        };
        let size = FrameSize {
            width: 900,
            height: Px::int(40),
            borders: (0, 0),
        };
        let body = (Px::int(300), Px::int(3000));
        let moves = |attrs: &[(&str, &str)]| {
            let mut all = vec![("hAnchor", "page"), ("vAnchor", "page")];
            all.extend_from_slice(attrs);
            let at = page.place(&stated(&all).unwrap(), &size, Px::ZERO);
            at.moves_body(&props, body)
        };
        assert!(moves(&[("x", "2000"), ("y", "4000")]));
        assert!(!moves(&[("x", "2000"), ("y", "700")]), "above it");
        assert!(!moves(&[("x", "300"), ("y", "4000")]), "in the margin");
        assert!(moves(&[("x", "400"), ("y", "4000"), ("hSpace", "300")]), "its distance");
        assert!(!moves(&[("x", "2000"), ("y", "4000"), ("wrap", "none")]), "over it");
    }
}
