//! Owns: the extension point a page's header and footer heights come through
//! ([`StoryHeights`]), and [`StoryTable`], which stacks each section's header and footer
//! of each kind as a page stacks paragraphs -- each story laid out as the body of one
//! section of one column (docx2svg's `paginate.story_document`, `stack_height`,
//! `story_references`, `_stories`).
//!
//! A story's list items are counted from scratch in it; its tables are placed by the
//! table layout as a page places them.
//!
//! A paragraph holding a floating drawing text wraps around is stacked as docx2svg's
//! estimated stand-in for it; a story holding one is reported in
//! [`StoryTable::unsupported`], since Word lays its text out beside the drawing.
//!
//! A story with frames (`w:framePr`) is laid out by [`crate::story_layout`]; one it cannot
//! lay out with them is laid out without and listed in [`StoryTable::frame_limits`].
//!
//! Must not: draw a story.

use crate::flow::{FlowContext, FlowItem, FlowMaker, FlowState, Labels, ParaItem};
use crate::paragraph::MeasuredParagraph;
use crate::px::Px;
use crate::sections::{Sections, StoryKind};
use crate::story_layout::{FrameLimit, Story, StoryPlace, StoryText};
use crate::vertical::{keeps_space_before_at_page_top, page_top_gap, paragraph_gap};
use crate::{faces::Faces, table::TableLayout};
use ooxml_base::Locale;
use ooxml_word_model::model::Paragraph;
use ooxml_word_model::model::{Block, Section, SectionProps};
use ooxml_word_model::value::{Text, Value};
use ooxml_word_model::{Model, WordDocument};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// The heights a page's header and footer reach from their edge distances.
pub trait StoryHeights {
    /// `(header, footer)` of `kind` in `section`.
    fn heights(&self, section: usize, kind: StoryKind) -> (Px, Px);
}

/// No headers or footers.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoStories;

impl StoryHeights for NoStories {
    fn heights(&self, _section: usize, _kind: StoryKind) -> (Px, Px) {
        (Px::ZERO, Px::ZERO)
    }
}

/// Each section's header and footer heights by kind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoryTable {
    by_section: Vec<BTreeMap<StoryKind, (Px, Px)>>,
    /// The stories holding what this layout does not lay out in one, by relationship id.
    pub unsupported: Vec<String>,
    /// The stories laid out as if they had no frames, by section and relationship id, and
    /// why.
    pub frame_limits: BTreeMap<(usize, Text), FrameLimit>,
}

impl StoryTable {
    /// Whether story `id` is laid out with its frames in `section`.
    pub fn frames(&self, section: usize, id: &Text) -> bool {
        // Most documents have none: no key is made for them.
        self.frame_limits.is_empty() || !self.frame_limits.contains_key(&(section, id.clone()))
    }
}

impl StoryHeights for StoryTable {
    fn heights(&self, section: usize, kind: StoryKind) -> (Px, Px) {
        self.by_section
            .get(section)
            .and_then(|kinds| kinds.get(&kind))
            .copied()
            .unwrap_or((Px::ZERO, Px::ZERO))
    }
}

/// What laying out stories needs.
pub struct StoryContext<'a> {
    /// The document.
    pub document: &'a WordDocument,
    /// The faces.
    pub faces: &'a dyn Faces,
    /// The locale.
    pub locale: &'a Locale,
    /// The decimal separator decimal stops line up.
    pub decimal: char,
    /// The table layout.
    pub tables: &'a dyn TableLayout,
}

/// Per section, its header and footer relationship id of each type: what it states, and
/// what it does not state inherited from the section before (`story_references`).
pub fn story_references(sections: &[Section]) -> Vec<(BTreeMap<Text, Text>, BTreeMap<Text, Text>)> {
    let mut headers: BTreeMap<Text, Text> = BTreeMap::new();
    let mut footers: BTreeMap<Text, Text> = BTreeMap::new();
    let mut out = Vec::with_capacity(sections.len());
    for section in sections {
        for (kind, id) in section.properties.headers.iter() {
            headers.insert(kind.clone(), id.clone());
        }
        for (kind, id) in section.properties.footers.iter() {
            footers.insert(kind.clone(), id.clone());
        }
        out.push((headers.clone(), footers.clone()));
    }
    out
}

/// A story's one section: the page's size and margins, one text column.
pub(crate) fn story_section(props: &SectionProps, paragraphs: usize) -> Section {
    let mut one = props.clone();
    one.column_count = 1;
    one.columns = Arc::from(Vec::new());
    one.start_type = None;
    one.headers = Arc::from(Vec::new());
    one.footers = Arc::from(Vec::new());
    one.title_page = false;
    Section {
        properties: Arc::new(one),
        first_paragraph: 0,
        last_paragraph: paragraphs,
    }
}

/// What in a story this layout does not lay out: a floating drawing text wraps around.
fn unsupported_in(blocks: &[Block]) -> Option<&'static str> {
    let wraps = |p: &ooxml_word_model::model::Paragraph| {
        p.runs.iter().any(|r| r.anchors.iter().any(crate::floating::moves_text))
    };
    blocks
        .iter()
        .any(|b| matches!(b, Block::Paragraph(p) if wraps(p)))
        .then_some("a floating drawing text wraps around")
}

/// A story's paragraphs' list labels, document order (cells included), counted from
/// scratch in the story (`flow`'s `ListCounters` over a story document).
pub fn story_labels(model: &mut Model, document: &WordDocument, blocks: &[Block]) -> Vec<Option<String>> {
    let (paragraphs, _) = crate::flow::body_paragraphs(blocks);
    let mut counters = ooxml_word_model::labels::Counters::default();
    paragraphs
        .iter()
        .map(|p| {
            let pp = model.resolve_paragraph_props(document, p);
            let num_id = pp.get("numPr.numId").and_then(Value::int).unwrap_or(0);
            if num_id == 0 {
                return None;
            }
            let ilvl = pp.get("numPr.ilvl").and_then(Value::int).unwrap_or(0);
            counters.item(&document.context.numbering, num_id, ilvl)
        })
        .collect()
}

/// How far a story's items reach stacked from its edge distance (`stack_height`): the
/// first paragraph's space before kept, the gaps and borders between them, and the last
/// paragraph's space after; a table's rows as placed. A stop ends the stack.
pub fn stack_height(items: &[FlowItem], mode15: bool) -> Px {
    let mut y = Px::ZERO;
    let mut previous: Option<&FlowItem> = None;
    let mut first = true;
    for item in items {
        let p = match item {
            FlowItem::Para(p) => p,
            FlowItem::Table(t) => {
                // Its rows as a page places them, from where the stack is.
                if !first {
                    y += crate::paginate::table_gap(previous, t);
                }
                let request = crate::table::TableRequest {
                    y,
                    bottom: y + Px::int(10_000_000),
                    row: 0,
                    part: Vec::new(),
                    first_on_page: first,
                    mode15,
                    split_kept: false,
                    stop: None,
                };
                match t.flow.place(&request) {
                    Ok(laid) => y = laid.end,
                    Err(_) => break,
                }
                first = false;
                previous = Some(item);
                continue;
            }
            FlowItem::Stop(_) => break,
        };
        for (number, height) in p.measured.heights.iter().enumerate() {
            if number == 0 {
                let gap = if first {
                    let keeps = keeps_space_before_at_page_top(true, false, mode15);
                    page_top_gap(p.before, keeps, 0).0
                } else {
                    match previous {
                        Some(FlowItem::Para(before)) => {
                            let same = p.style == before.style;
                            let own = if p.contextual && same { 0 } else { p.before };
                            let after = if before.contextual && same { 0 } else { before.after };
                            paragraph_gap(after, own).0
                        }
                        _ => Px::twips(p.before),
                    }
                };
                y += gap + p.top_border;
            }
            y += height.pitch();
            first = false;
        }
        y += p.border;
        previous = Some(item);
    }
    if let Some(FlowItem::Para(p)) = previous {
        y += Px::twips(p.after);
    }
    y
}

/// What a story's layout depends on beyond its blocks: the page's size and margins.
pub(crate) type StoryKey = (Text, i64, i64, [i64; 7]);

/// The [`StoryKey`] of story `id` in a section of `props`.
pub(crate) fn story_key(id: &Text, props: &SectionProps) -> StoryKey {
    let m = &props.margins;
    (
        id.clone(),
        props.page_size.width,
        props.page_size.height,
        [m.top, m.right, m.bottom, m.left, m.header, m.footer, m.gutter],
    )
}

/// How far a story without frames reaches from its edge distance: its blocks laid out as
/// the body of one section of one column with the page's size and margins, stacked
/// (`story_height`).
pub(crate) fn stacked_height(cx: &StoryContext<'_>, model: &mut Model, story: &StoryText, props: &SectionProps) -> Px {
    let m = &props.margins;
    let width = props.page_size.width - m.left - m.right - m.gutter;
    let mode15 = crate::input::rules(cx.document).mode15();
    let paragraph = |item: &FlowItem| match story.blocks.get(item.body()) {
        Some(Block::Paragraph(p)) if wraps_text(p) => Some(Arc::clone(p)),
        _ => None,
    };
    if !story.flow.items.iter().any(|item| paragraph(item).is_some()) {
        return stack_height(&story.flow.items, mode15);
    }
    let items: Vec<FlowItem> = story
        .flow
        .items
        .iter()
        .map(|item| match (item, paragraph(item)) {
            (FlowItem::Para(p), Some(paragraph)) => {
                FlowItem::Para(Arc::new(stand_in(cx.document, model, &paragraph, p, width)))
            }
            _ => item.clone(),
        })
        .collect();
    stack_height(&items, mode15)
}

/// The flow of `blocks` of a header or footer, their paragraphs' list labels `labels`: laid
/// out as the body of one section of one column with the page's size and margins
/// (`story_height`'s); `again` where its lines may be broken again.
pub(crate) fn flow_of(
    cx: &StoryContext<'_>,
    (model, state): (&mut Model, &mut FlowState),
    (blocks, labels): (&[Block], &[Option<String>]),
    props: &SectionProps,
    again: bool,
) -> crate::flow::Flow {
    let document = cx.document;
    let paragraphs = blocks.iter().filter(|b| matches!(b, Block::Paragraph(_))).count();
    let sections = Sections::new(&[story_section(props, paragraphs)], false);
    let fcx = FlowContext {
        document,
        blocks,
        sections: &sections,
        labels: Labels::Given(labels),
        faces: cx.faces,
        locale: cx.locale,
        decimal: cx.decimal,
        tables: cx.tables,
        roles: &[],
    };
    let maker = FlowMaker::new(&fcx, model, state);
    if again { maker.breaks_again() } else { maker }.build()
}

/// Whether a story paragraph holds a floating drawing text wraps around: docx2svg lays
/// it out as an estimated stand-in ([`stand_in`]).
fn wraps_text(paragraph: &Paragraph) -> bool {
    paragraph
        .runs
        .iter()
        .any(|r| r.anchors.iter().any(crate::floating::moves_text))
}

/// A story paragraph holding a floating drawing text wraps around as docx2svg stacks it:
/// its estimated lines ([`crate::placeholder::estimated_heights`]), its own space before
/// and after, no borders, no style.
fn stand_in(
    document: &WordDocument,
    model: &mut Model,
    paragraph: &Paragraph,
    item: &ParaItem,
    width: i64,
) -> ParaItem {
    let heights = crate::placeholder::estimated_heights(document, model, paragraph, width);
    let measured = MeasuredParagraph {
        heights,
        page_breaks: Vec::new(),
        column_breaks: Vec::new(),
        undrawn: Vec::new(),
        auto_hyphen_ends: Vec::new(),
        ..(*item.measured).clone()
    };
    let resolved = model.resolve_paragraph(document, paragraph);
    let spacing = |key: &str| resolved.paragraph.get(key).and_then(Value::int).unwrap_or(0);
    ParaItem {
        measured: Arc::new(measured),
        before: spacing("spacing.before"),
        after: spacing("spacing.after"),
        contextual: false,
        style: None,
        style_above: None,
        style_below: None,
        border: Px::ZERO,
        top_border: Px::ZERO,
        keep_next: false,
        keep_lines: false,
        page_break_before: false,
        widow: Some(false),
        ..item.clone()
    }
}

impl StoryTable {
    /// Every section's header and footer heights by kind.
    pub fn compute(cx: &StoryContext<'_>, model: &mut Model, state: &mut FlowState) -> StoryTable {
        let document = cx.document;
        let mut table = StoryTable::default();
        let mut memo: HashMap<StoryKey, (Px, Option<Arc<Story>>)> = HashMap::new();
        for (index, (headers, footers)) in story_references(&document.sections).into_iter().enumerate() {
            let Some(section) = document.sections.get(index) else {
                continue;
            };
            let props = &section.properties;
            let place = |header| StoryPlace {
                props,
                header,
                odd: true,
                left: Px::ZERO,
            };
            // Its height, and the story itself where it has frames.
            let mut laid = |references: &BTreeMap<Text, Text>, kind: StoryKind, header: bool| {
                let nothing = (Px::ZERO, None);
                let Some(id) = references.get(kind.name()) else {
                    return nothing;
                };
                let Some(blocks) = document.stories.get(id).filter(|b| !b.is_empty()) else {
                    return nothing;
                };
                let key = story_key(id, props);
                if let Some(found) = memo.get(&key) {
                    return found.clone();
                }
                if let Some(why) = unsupported_in(blocks) {
                    table.unsupported.push(format!("{id}: {why}"));
                }
                let story = Story::new(cx, model, state, (blocks, true), props);
                let height = story.height(cx, model, &place(header));
                let found = (height, story.framed().then(|| Arc::new(story)));
                memo.insert(key, found.clone());
                found
            };
            let mut stories = Vec::new();
            for kind in StoryKind::ALL {
                stories.push((kind, laid(&headers, kind, true), laid(&footers, kind, false)));
            }
            let mut kinds = BTreeMap::new();
            for (kind, header, footer) in stories {
                let mut heights = (header.0, footer.0);
                let body = place(true).body(heights);
                for (story, references, is_header) in [(header.1, &headers, true), (footer.1, &footers, false)] {
                    let limit = story.and_then(|s| s.limit(cx, &place(is_header), body));
                    let (Some(limit), Some(id)) = (limit, references.get(kind.name())) else {
                        continue;
                    };
                    let Some(blocks) = document.stories.get(id) else {
                        continue;
                    };
                    let plain = Story::new(cx, model, state, (blocks, false), props);
                    let height = plain.height(cx, model, &place(is_header));
                    *if is_header { &mut heights.0 } else { &mut heights.1 } = height;
                    table.frame_limits.insert((index, id.clone()), limit);
                }
                kinds.insert(kind, heights);
            }
            table.by_section.push(kinds);
        }
        table
    }
}
