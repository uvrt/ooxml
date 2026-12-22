//! Owns: a header or footer laid out whole ([`Story`]): its own text and its frames
//! (`w:framePr`, [`crate::story_frames`]), each a flow of its own, and where they all go on
//! a page ([`Story::place`]) -- the one layout both the story's height ([`Story::height`])
//! and its drawing are read from.
//!
//! A frame adds no height. In mode 15 the story's own lines go beside or below the frames,
//! below it they take no notice of them. Where the text starts with a frame, the space
//! before of the paragraph after it is less by the default paragraph style's space after
//! (every mode). A footer is laid down from the body's foot, then from where that has it
//! end at its distance, and stands where the second has it end there. All of it measured:
//! `story-frames-word.json`.
//!
//! What was not measured, or would move the body's text, is a [`FrameLimit`]: the story is
//! then laid out as if it had no frames.
//!
//! Must not: draw, or say what a story it cannot lay out means for the document.

use crate::faces::Faces;
use crate::flow::{body_paragraphs, Flow, FlowItem, FlowState, ParaItem, TableItem};
use crate::geometry::footnotes::column_props;
use crate::geometry::walk::{walk, walk_around, Obstacles, WalkFrom, Walked};
use crate::input::{char_format, RunFormatter};
use crate::paginate::{wrap_column, LineStore};
use crate::px::Px;
use crate::rebreak::{Beside, Breaker, Lines, Rebroken};
use crate::sections::{edges, SectionGeometry};
use crate::stories::{flow_of, stacked_height, story_labels, StoryContext};
use crate::story_frames::{frames_of, side_borders, split, FrameBox, FramePage, FrameProps, FrameSize};
use crate::wrap::{free_spans, units, Column, Wrap};
use ooxml_base::Q;
use ooxml_text::{CharFormat, Units};
use ooxml_word_model::model::{Block, Paragraph, SectionProps};
use ooxml_word_model::value::{Props, Value};
use ooxml_word_model::Model;
use std::sync::Arc;

/// Why a story's frames are not laid out: the frame, and what about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameLimit {
    /// The frame's first paragraph: its top-level block in the story.
    pub block: usize,
    /// Why.
    pub why: &'static str,
    /// A paragraph of the story states a frame itself (else only its styles do).
    pub declared: bool,
}

/// The body's text would be laid out around the frame.
const REACHES_BODY: &str = "it reaches the body's text, which Word lays out around it";
/// An inside or outside frame that makes the story taller on one side than the other.
const BY_PARITY: &str = "it is aligned inside or outside, which makes its header or footer taller on every other page";
/// A table Word lays out again beside the frame.
const TABLE_BESIDE: &str = "a table goes beside it, laid out in the room it leaves";
/// A floating drawing is anchored in the frame.
const DRAWING_INSIDE: &str = "a floating drawing is anchored in it (not measured)";

/// Blocks laid out as a flow of their own.
#[derive(Debug, Clone)]
pub struct StoryText {
    /// The blocks.
    pub blocks: Arc<[Block]>,
    /// Their flow.
    pub flow: Flow,
}

/// One frame of a story.
#[derive(Debug, Clone)]
struct Frame {
    text: StoryText,
    props: FrameProps,
    size: FrameSize,
    /// Its first paragraph's block in the story.
    block: usize,
    /// The block of the story's own text it stands before.
    before: usize,
}

/// A header or footer laid out: its own text and its frames, not yet on a page.
#[derive(Debug, Clone)]
pub struct Story {
    /// The text outside its frames.
    own: StoryText,
    frames: Vec<Frame>,
}

/// Which story it is and the page it is on.
#[derive(Debug, Clone, Copy)]
pub struct StoryPlace<'a> {
    /// The section's properties.
    pub props: &'a SectionProps,
    /// A header (else a footer).
    pub header: bool,
    /// The page's place in the document is odd (from 1).
    pub odd: bool,
    /// Where the text column starts, as drawn.
    pub left: Px,
}

/// Text placed on a page.
#[derive(Debug, Clone)]
pub struct PlacedText {
    /// Its blocks.
    pub blocks: Arc<[Block]>,
    /// Its flow, a paragraph broken again beside a frame as it was.
    pub flow: Flow,
    /// Its lines and rows.
    pub walked: Walked,
    /// What its lines broken again carry.
    pub broken: LineStore,
    /// A frame's width; `None` for the story's own text, as wide as the text column.
    pub width: Option<Px>,
}

/// One pass over a story's own text and its frames.
struct Stacked {
    own: Walked,
    broken: LineStore,
    boxes: Vec<Option<FrameBox>>,
    another_room: bool,
    height: Px,
}

impl Story {
    /// `blocks` laid out as a header or footer in a section of `props`; with `frames` not
    /// set, as if no paragraph stood in a frame.
    pub fn new(
        cx: &StoryContext<'_>,
        model: &mut Model,
        state: &mut FlowState,
        (blocks, frames): (&Arc<[Block]>, bool),
        props: &SectionProps,
    ) -> Story {
        let labels = story_labels(model, cx.document, blocks);
        let found = if frames {
            frames_of(model, cx.document, blocks)
        } else {
            Vec::new()
        };
        if found.iter().all(Option::is_none) {
            let flow = flow_of(cx, (model, state), (blocks, &labels), props, false);
            let own = StoryText {
                blocks: Arc::clone(blocks),
                flow,
            };
            return Story {
                own,
                frames: Vec::new(),
            };
        }
        let firsts = body_paragraphs(blocks).1;
        // The blocks of `range` and their paragraphs' labels, counted over the whole story.
        let part = |range: &std::ops::Range<usize>| {
            let from = firsts.get(range.start).copied().unwrap_or(labels.len());
            let to = firsts.get(range.end).copied().unwrap_or(labels.len());
            let blocks = blocks.get(range.clone()).unwrap_or_default();
            (blocks, labels.get(from..to).unwrap_or_default())
        };
        let (mut own, mut own_labels, mut out) = (Vec::new(), Vec::new(), Vec::new());
        for (range, frame) in split(&found) {
            let (blocks, labels) = part(&range);
            match frame {
                None => {
                    own.extend_from_slice(blocks);
                    own_labels.extend_from_slice(labels);
                }
                Some(frame) => {
                    let (text, size) = framed(cx, (model, state), (blocks, labels), props, &frame);
                    out.push(Frame {
                        text,
                        props: frame,
                        size,
                        block: range.start,
                        before: own.len(),
                    });
                }
            }
        }
        let own: Arc<[Block]> = own.into();
        let mut flow = flow_of(cx, (model, state), (&own, &own_labels), props, true);
        if let Some(Frame { text, .. }) = out.iter().rfind(|f| f.before == 0) {
            let above = text.blocks.last().and_then(paragraph_of);
            less_space_before(cx, model, &mut flow, above);
        }
        Story {
            own: StoryText { blocks: own, flow },
            frames: out,
        }
    }

    /// Whether any of its paragraphs stands in a frame.
    pub fn framed(&self) -> bool {
        !self.frames.is_empty()
    }

    /// How far it reaches from its edge distance (`story_height`).
    pub fn height(&self, cx: &StoryContext<'_>, model: &mut Model, place: &StoryPlace<'_>) -> Px {
        if self.framed() {
            self.settled(cx, place).1
        } else {
            stacked_height(cx, model, &self.own, place.props)
        }
    }

    /// Why it cannot be laid out with its frames where `body` is the body's text area, down
    /// the page; `None` where it can.
    pub fn limit(&self, cx: &StoryContext<'_>, place: &StoryPlace<'_>, body: (Px, Px)) -> Option<FrameLimit> {
        let first = self.frames.first()?;
        let declared = self.frames.iter().any(|f| f.text.blocks.iter().any(states_frame));
        let limit = |frame: &Frame, why| {
            Some(FrameLimit {
                block: frame.block,
                why,
                declared,
            })
        };
        if let Some(frame) = self.frames.iter().find(|f| f.text.blocks.iter().any(holds_floating)) {
            return limit(frame, DRAWING_INSIDE);
        }
        let mut heights = Vec::new();
        for odd in [true, false] {
            let (laid, height) = self.settled(cx, &StoryPlace { odd, ..*place });
            if laid.another_room {
                return limit(first, TABLE_BESIDE);
            }
            let placed = self.frames.iter().zip(&laid.boxes);
            for (frame, at) in placed {
                if at.as_ref().is_some_and(|at| at.moves_body(place.props, body)) {
                    return limit(frame, REACHES_BODY);
                }
            }
            heights.push(height);
        }
        let turning = self.frames.iter().find(|f| f.props.by_parity())?;
        (heights.first() != heights.last())
            .then(|| limit(turning, BY_PARITY))
            .flatten()
    }

    /// Its texts on the page -- its own, then each frame's, in order -- and whether a frame
    /// reaches the body's text area `body` there.
    pub fn place(self, cx: &StoryContext<'_>, place: &StoryPlace<'_>, body: (Px, Px)) -> (Vec<PlacedText>, bool) {
        let mode15 = crate::input::rules(cx.document).mode15();
        if !self.framed() {
            // Stacked as `height` has it but for the stand-ins it takes.
            let height = crate::stories::stack_height(&self.own.flow.items, mode15);
            let from = WalkFrom {
                top: place.top(height),
                left: place.left,
                mode15,
                bottom: None,
            };
            let walked = walk(&self.own.flow.items, &from);
            return (vec![PlacedText::new(self.own, walked, LineStore::new(), None)], false);
        }
        let (laid, _) = self.settled(cx, place);
        let mut reaches = false;
        let mut out = Vec::with_capacity(self.frames.len() + 1);
        if !self.own.blocks.is_empty() {
            out.push(PlacedText::new(self.own, laid.own, laid.broken, None));
        }
        for (frame, at) in self.frames.into_iter().zip(laid.boxes) {
            let Some(at) = at else { continue };
            reaches |= at.moves_body(place.props, body);
            let from = WalkFrom {
                top: at.top,
                left: at.drawn_left(),
                mode15,
                bottom: None,
            };
            let walked = walk(&frame.text.flow.items, &from);
            let width = Px::twips(frame.size.width);
            out.push(PlacedText::new(frame.text, walked, LineStore::new(), Some(width)));
        }
        (out, reaches)
    }

    /// Its own text and its frames where they stand on the page, and its height.
    fn settled(&self, cx: &StoryContext<'_>, place: &StoryPlace<'_>) -> (Stacked, Px) {
        if place.header {
            let laid = self.stacked(cx, place, place.top(Px::ZERO));
            let height = laid.height;
            return (laid, height);
        }
        let page = place.props.page_size.height;
        let foot = Px::twips(page - place.props.margins.bottom.abs());
        let mut height = self.stacked(cx, place, foot).height;
        if place.top(height) < foot {
            height = self.stacked(cx, place, place.top(height)).height;
        }
        (self.stacked(cx, place, place.top(height)), height)
    }

    /// Its own text laid down from `top`, each frame placed as the text reaches it.
    fn stacked(&self, cx: &StoryContext<'_>, place: &StoryPlace<'_>, top: Px) -> Stacked {
        let mode15 = crate::input::rules(cx.document).mode15();
        let section = SectionGeometry {
            props: Arc::new(place.props.clone()),
            first_paragraph: 0,
            last_paragraph: 0,
        };
        let page = FramePage {
            props: place.props,
            mode15,
            odd: place.odd,
        };
        let mut around = Around {
            frames: &self.frames,
            items: &self.own.flow.items,
            page,
            breaker: Breaker {
                document: cx.document,
                faces: cx.faces,
                locale: cx.locale,
                decimal: cx.decimal,
            },
            column: wrap_column(&section, mode15, None),
            boxes: vec![None; self.frames.len()],
            wraps: Vec::new(),
            broken: LineStore::new(),
            another_room: false,
        };
        around.stand(top);
        let from = WalkFrom {
            top,
            left: place.left,
            mode15,
            bottom: None,
        };
        let walked = walk_around(&self.own.flow.items, &from, &mut around);
        let after = match self.own.flow.items.last() {
            Some(FlowItem::Para(p)) => Px::twips(p.after),
            _ => Px::ZERO,
        };
        let end = walked.end + after;
        around.reach(usize::MAX, end);
        Stacked {
            own: walked,
            broken: around.broken,
            boxes: around.boxes,
            another_room: around.another_room,
            height: end - top,
        }
    }
}

impl PlacedText {
    fn new(text: StoryText, walked: Walked, broken: LineStore, width: Option<Px>) -> PlacedText {
        let mut flow = text.flow;
        for (item, again) in &broken {
            if let Some(FlowItem::Para(p)) = flow.items.get_mut(*item) {
                *p = Arc::new(ParaItem {
                    measured: Arc::clone(&again.measured),
                    anchors: again.anchors.clone(),
                    ..(**p).clone()
                });
            }
        }
        PlacedText {
            blocks: text.blocks,
            flow,
            walked,
            broken,
            width,
        }
    }
}

impl StoryPlace<'_> {
    /// Where a story `height` high starts: a header at its distance from the page's top, a
    /// footer ending at its distance above the page's foot.
    fn top(&self, height: Px) -> Px {
        let m = &self.props.margins;
        if self.header {
            Px::twips(m.header)
        } else {
            Px::twips(self.props.page_size.height - m.footer) - height
        }
    }

    /// The body's text area down the page, its header and footer `heights` high.
    pub fn body(&self, heights: (Px, Px)) -> (Px, Px) {
        edges(self.props, heights.0, heights.1)
    }
}

/// The frames of a story while its own text is laid down: those placed, and the text's
/// lines beside or below them.
struct Around<'a> {
    frames: &'a [Frame],
    items: &'a [FlowItem],
    page: FramePage<'a>,
    breaker: Breaker<'a>,
    column: Column,
    boxes: Vec<Option<FrameBox>>,
    wraps: Vec<Wrap>,
    broken: LineStore,
    another_room: bool,
}

impl Around<'_> {
    /// Places the frames that stand where they do whatever the text does.
    fn stand(&mut self, top: Px) {
        let mode15 = self.page.mode15;
        self.put(top, |f| !f.props.by_text(mode15));
    }

    fn put(&mut self, top: Px, which: impl Fn(&Frame) -> bool) {
        for (frame, slot) in self.frames.iter().zip(&mut self.boxes) {
            if slot.is_some() || !which(frame) {
                continue;
            }
            let at = self.page.place(&frame.props, &frame.size, top);
            if self.page.mode15 {
                self.wraps.extend(at.wrap());
            }
            *slot = Some(at);
        }
    }
}

impl Obstacles for Around<'_> {
    /// The text has come to item `index`, `top` down the page: the frames before it are
    /// there.
    fn reach(&mut self, index: usize, top: Px) {
        let body = self.items.get(index).map_or(usize::MAX, FlowItem::body);
        self.put(top, |f| f.before <= body);
    }

    /// Line `number` of paragraph `p` (item `index`, its lines as they stand `lines`), `y`
    /// down the page with `above` over it, kept off the frames: where it goes, and the
    /// lines broken again.
    fn line(
        &mut self,
        (index, p): (usize, &ParaItem),
        lines: &Lines<'_>,
        number: usize,
        (y, above): (Px, Px),
    ) -> (Px, Option<Arc<Rebroken>>) {
        let Some(source) = p.source.as_ref().filter(|_| !self.wraps.is_empty()) else {
            return (y, None);
        };
        let beside = Beside {
            number,
            last: number + 1 == lines.count(),
            after: Px::twips(p.after).value(),
            above: above.value(),
            wraps: &self.wraps,
            column: self.column,
        };
        let (y, found) = self.breaker.fit_beside(source, lines, &beside, y.value());
        let found = found.map(Arc::new);
        if let Some(found) = &found {
            self.broken.insert(index, Arc::clone(found));
        }
        (Px::from(y), found)
    }

    /// Where a table goes that would be from `y` down to `end`: there, where it fits beside
    /// the frames as it is, else below them.
    fn table(&mut self, t: &TableItem, (mut y, mut end): (Px, Px)) -> Px {
        let twip = Q::new(300, 1440);
        loop {
            let (free, beside) = free_spans(&self.wraps, (y.value(), end.value(), None), &self.column);
            let Some(below) = beside.iter().map(|w| Px::from(w.bottom)).min() else {
                return y;
            };
            let mut rooms = free.iter().filter(|(a, b, _)| t.flow.fits((*b - *a) / twip)).peekable();
            match rooms.peek() {
                Some((_, _, None)) => return y,
                Some(_) => self.another_room = true,
                None => {}
            }
            if below <= y {
                return y;
            }
            end += below - y;
            y = below;
        }
    }
}

fn paragraph_of(block: &Block) -> Option<&Arc<Paragraph>> {
    match block {
        Block::Paragraph(p) => Some(p),
        Block::Table(_) => None,
    }
}

/// Whether a block is a paragraph stating a frame itself.
fn states_frame(block: &Block) -> bool {
    paragraph_of(block)
        .and_then(|p| p.properties.as_ref())
        .is_some_and(|p| p.declared.contains_key("framePr"))
}

/// Whether a block is a paragraph a floating drawing is anchored in.
fn holds_floating(block: &Block) -> bool {
    paragraph_of(block).is_some_and(|p| p.runs.iter().any(|r| !r.anchors.is_empty()))
}

/// The first paragraph after frames the text starts with: its space before is less by the
/// default paragraph style's space after, and nothing where it leaves out the space between
/// paragraphs of its style and the frame's last is of it.
fn less_space_before(cx: &StoryContext<'_>, model: &mut Model, flow: &mut Flow, above: Option<&Arc<Paragraph>>) {
    let default = model.resolve_paragraph_props(cx.document, &Paragraph::default());
    let after = default.get("spacing.after").and_then(Value::int).unwrap_or(0);
    let Some(FlowItem::Para(first)) = flow.items.first_mut() else {
        return;
    };
    let style = above
        .and_then(|p| p.properties.as_ref())
        .and_then(|p| p.style_id.as_ref());
    let before = if first.contextual && first.style.as_ref() == style {
        0
    } else {
        (first.before - after).max(0)
    };
    if before != first.before {
        *first = Arc::new(ParaItem {
            before,
            ..(**first).clone()
        });
    }
}

/// A frame's paragraphs laid out in its width -- what it states; else what its one line
/// takes, or the text column where it has several -- and its size.
fn framed(
    cx: &StoryContext<'_>,
    (model, state): (&mut Model, &mut FlowState),
    (blocks, labels): (&[Block], &[Option<String>]),
    props: &SectionProps,
    frame: &FrameProps,
) -> (StoryText, FrameSize) {
    let m = &props.margins;
    let column = props.page_size.width - m.left - m.right - m.gutter;
    let mut width = frame.stated_width().unwrap_or(column);
    let mut flow = flow_of(
        cx,
        (&mut *model, &mut *state),
        (blocks, labels),
        &column_props(props, width),
        false,
    );
    if frame.stated_width().is_none() {
        if let [FlowItem::Para(p)] = flow.items.as_slice() {
            if let Some(natural) = natural_width(cx, model, blocks, p).filter(|w| *w < column) {
                width = natural;
                flow = flow_of(
                    cx,
                    (&mut *model, &mut *state),
                    (blocks, labels),
                    &column_props(props, width),
                    false,
                );
            }
        }
    }
    let from = WalkFrom {
        top: Px::ZERO,
        left: Px::ZERO,
        mode15: crate::input::rules(cx.document).mode15(),
        bottom: None,
    };
    let after = flow.items.last().and_then(FlowItem::para).map_or(0, |p| p.after);
    let content = walk(&flow.items, &from).end + Px::twips(after);
    let borders = blocks.iter().filter_map(paragraph_of).fold((0, 0), |(l, r), p| {
        let (left, right) = side_borders(&model.resolve_paragraph_props(cx.document, p));
        (left.max(l), right.max(r))
    });
    let size = FrameSize {
        width,
        height: frame.height(content),
        borders,
    };
    let text = StoryText {
        blocks: blocks.into(),
        flow,
    };
    (text, size)
}

/// The advance of `ch` in `format`, layout units; `None` where its face is not known.
fn character_width(faces: &dyn Faces, format: &CharFormat, ch: char) -> Option<Units> {
    let found = faces.advance(format.face.as_ref()?, ch)?;
    let points = Q::new(i128::from(format.half_points), 2);
    let em = Q::new(i128::from(found.advance), i128::from(found.units_per_em));
    Some(units(Px::points(points * em).value() / Px::layout_unit()))
}

/// What a paragraph of one line takes across, its indents in, in whole twips; `None` for
/// one of several lines. An empty one takes its paragraph mark's room.
fn natural_width(cx: &StoryContext<'_>, model: &mut Model, blocks: &[Block], item: &ParaItem) -> Option<i64> {
    let measured = &item.measured;
    let [line] = measured.measured.lines.as_slice() else {
        return None;
    };
    let paragraph = blocks.get(item.body).and_then(paragraph_of)?;
    let mut end = crate::paint::positions::natural_end(&measured.measured.pieces, line, &measured.geometry);
    if measured.measured.pieces.is_empty() {
        let mark =
            char_format(RunFormatter::new(cx.document, &model.resolve_mark(cx.document, paragraph)).format('\u{b6}'));
        end += character_width(cx.faces, &mark, '\u{b6}')?;
    }
    let props: Arc<Props> = model.resolve_paragraph_props(cx.document, paragraph);
    let indent = props.get("ind.right").and_then(Value::int).unwrap_or(0);
    let (n, d) = end.parts();
    let twips = Q::new(n, d) * Px::layout_unit() / Q::new(300, 1440);
    Some((i64::try_from(twips.ceil().to_integer()).ok()? + indent).max(0))
}
