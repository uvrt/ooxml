//! Owns: the outline `ppt_draft_slides` drafts from, read as pptx-agent 0.1.27's
//! `outline/markdown.py` (`parse`) and `outline/draft.py` (`read_outline`) read it: the
//! Markdown's blocks ([`Block`], markdown-it's tokens in the outline's dialect), the slides
//! they make ([`SlideDraft`]: a `#` heading starts each, a comment above it names its layout
//! and whether it is hidden, `Notes:` starts its speaker notes, a shape comment names a
//! placeholder), and the content rules' layout role ([`choose_role`]).
//!
//! Must not: read a deck.

use crate::read::markdown::{normalise, read_inline, Inline, NOTES_MARKER};
use ooxml_base::pystr::py_space;
use ooxml_base::pystr::{casefold, decimal_value, is_decimal};
use ooxml_markdown::{parse_outline, Kind, Token, Value};

/// A block of the outline (0.1's normalised AST).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Block {
    /// An HTML block that is only comments: one per comment, its text stripped.
    Comment(String),
    Html,
    /// A paragraph's inline items and its first source line, stripped.
    P(Vec<Inline>, String),
    /// A heading's level and inline items.
    H(usize, Vec<Inline>),
    Code(String),
    Quote(Vec<Block>),
    List {
        ordered: bool,
        start: i64,
        items: Vec<Vec<Block>>,
    },
    /// A table's header cells and rows.
    Table(Vec<Vec<Inline>>, Vec<Vec<Vec<Inline>>>),
    Hr,
}

/// What a shape comment says (0.1's `Hint`): `ph: <type> <idx>`, a kind, `empty`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Hint {
    pub kind: HintKind,
    /// The placeholder's type (`None` for a content placeholder) and idx.
    pub placeholder: Option<(Option<String>, Option<i64>)>,
    pub empty: bool,
}

/// What a shape comment says the shape is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum HintKind {
    #[default]
    Text,
    Table,
    Picture,
    Chart,
    SmartArt,
}

/// What an item of a slide is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemKind {
    Text,
    Table,
    Picture,
}

/// One item of a slide (0.1's `Item`): text blocks, a table or a picture, with its hint.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Item {
    pub kind: ItemKind,
    pub blocks: Vec<Block>,
    pub hint: Option<Hint>,
}

impl Item {
    fn new(kind: ItemKind, blocks: Vec<Block>) -> Item {
        Item {
            kind,
            blocks,
            hint: None,
        }
    }
}

/// One slide of the outline (0.1's `SlideDraft`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct SlideDraft {
    pub heading: Vec<Inline>,
    /// Its heading carried a shape id: an empty title is written.
    pub title_named: bool,
    pub layout: Option<String>,
    pub hidden: bool,
    pub items: Vec<Item>,
    pub notes: Vec<Block>,
    /// What it holds that is not drafted: `chart`, `smartart`.
    pub skipped: Vec<&'static str>,
}

/// Why an outline is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NoHeading;

/// `text`'s blocks (0.1's `parse`).
pub(crate) fn parse(text: &str) -> Vec<Block> {
    let lines = split_lines(text);
    let tokens = parse_outline(text);
    blocks(&tokens, 0, None, &lines).0
}

/// Python's `str.splitlines`.
fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if matches!(
            c,
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        ) {
            lines.push(text.get(start..at).unwrap_or_default());
            if c == '\r' && chars.peek().is_some_and(|(_, n)| *n == '\n') {
                chars.next();
            }
            start = chars.peek().map_or(text.len(), |(k, _)| *k);
        }
    }
    if start < text.len() {
        lines.push(text.get(start..).unwrap_or_default());
    }
    lines
}

fn children(tokens: &[Token], at: usize) -> Vec<Inline> {
    tokens
        .get(at)
        .and_then(|t| t.children.as_deref())
        .map(read_inline)
        .unwrap_or_default()
}

/// The blocks from `i` up to the token `until` (0.1's `_blocks`), and where they end.
fn blocks(tokens: &[Token], mut i: usize, until: Option<Kind>, lines: &[&str]) -> (Vec<Block>, usize) {
    let mut out = Vec::new();
    while let Some(token) = tokens.get(i) {
        if Some(token.kind) == until {
            return (out, i + 1);
        }
        match token.kind {
            Kind::HtmlBlock => {
                out.extend(html_block(&token.content));
                i += 1;
            }
            Kind::ParagraphOpen => {
                let inline = children(tokens, i + 1);
                let first = token
                    .map
                    .and_then(|(line, _)| lines.get(line))
                    .map(|l| l.trim_matches(py_space).to_owned())
                    .unwrap_or_default();
                if !inline.is_empty() {
                    out.push(Block::P(inline, first));
                }
                i += 3;
            }
            Kind::HeadingOpen => {
                let level = token.tag.strip_prefix('h').and_then(|l| l.parse().ok()).unwrap_or(1);
                out.push(Block::H(level, children(tokens, i + 1)));
                i += 3;
            }
            Kind::Fence | Kind::CodeBlock => {
                out.push(Block::Code(token.content.clone()));
                i += 1;
            }
            Kind::BlockquoteOpen => {
                let (inner, next) = blocks(tokens, i + 1, Some(Kind::BlockquoteClose), lines);
                out.push(Block::Quote(inner));
                i = next;
            }
            Kind::BulletListOpen | Kind::OrderedListOpen => {
                let (block, next) = list(tokens, i, lines);
                out.push(block);
                i = next;
            }
            Kind::TableOpen => {
                let (table, next) = table(tokens, i + 1);
                out.push(table);
                i = next;
            }
            Kind::Hr => {
                out.push(Block::Hr);
                i += 1;
            }
            _ => i += 1,
        }
    }
    (out, i)
}

/// The list opened at `i` and where it ends.
fn list(tokens: &[Token], mut i: usize, lines: &[&str]) -> (Block, usize) {
    let ordered = tokens.get(i).is_some_and(|t| t.kind == Kind::OrderedListOpen);
    // `int(token.attrGet("start") or 1)`: a list from 0 starts at 1
    let start = match tokens.get(i).and_then(|t| t.attr("start")) {
        Some(Value::Number(n)) if ordered && *n != 0 => *n,
        _ => 1,
    };
    let close = if ordered {
        Kind::OrderedListClose
    } else {
        Kind::BulletListClose
    };
    let mut items = Vec::new();
    i += 1;
    while tokens.get(i).is_some_and(|t| t.kind != close) {
        let (inner, next) = blocks(tokens, i + 1, Some(Kind::ListItemClose), lines);
        items.push(inner);
        i = next;
    }
    (Block::List { ordered, start, items }, i + 1)
}

/// An HTML block: its comments where it holds nothing else (0.1's `_html_block`).
fn html_block(content: &str) -> Vec<Block> {
    let stripped = content.trim_matches(py_space);
    let mut comments = Vec::new();
    let mut rest = String::new();
    let mut tail = stripped;
    while let Some(at) = tail.find("<!--") {
        let after = tail.get(at + 4..).unwrap_or_default();
        let Some(end) = after.find("-->") else { break };
        rest.push_str(tail.get(..at).unwrap_or_default());
        comments.push(after.get(..end).unwrap_or_default().trim_matches(py_space).to_owned());
        tail = after.get(end + 3..).unwrap_or_default();
    }
    rest.push_str(tail);
    if !comments.is_empty() && rest.trim_matches(py_space).is_empty() {
        comments.into_iter().map(Block::Comment).collect()
    } else {
        vec![Block::Html]
    }
}

/// The table whose rows start at `i` (0.1's `_table`), and where it ends.
fn table(tokens: &[Token], mut i: usize) -> (Block, usize) {
    let mut header: Vec<Vec<Vec<Inline>>> = Vec::new();
    let mut rows = Vec::new();
    let mut current: Vec<Vec<Inline>> = Vec::new();
    while let Some(token) = tokens.get(i).filter(|t| t.kind != Kind::TableClose) {
        match token.kind {
            Kind::TrOpen => current = Vec::new(),
            Kind::TrClose if header.is_empty() => header.push(std::mem::take(&mut current)),
            Kind::TrClose => rows.push(std::mem::take(&mut current)),
            Kind::ThOpen | Kind::TdOpen => {
                current.push(children(tokens, i + 1));
                i += 2;
            }
            _ => {}
        }
        i += 1;
    }
    (Block::Table(header.into_iter().next().unwrap_or_default(), rows), i + 1)
}

/// The characters of inline items: text, and a break as `\n` (0.1's `plain`).
pub(crate) fn plain(inline: &[Inline]) -> String {
    inline
        .iter()
        .map(|i| match i {
            Inline::Text(t, ..) => t.as_str(),
            Inline::Br => "\n",
            Inline::Html(_) | Inline::Img(..) => "",
        })
        .collect()
}

/// `s:256 hidden layout: Name` (any part optional): (hidden, layout); `None` for another
/// comment (0.1's `_slide_meta`).
fn slide_meta(text: &str) -> Option<(bool, Option<String>)> {
    let mut words: Vec<&str> = text.split(py_space).filter(|w| !w.is_empty()).collect();
    if words
        .first()
        .and_then(|w| w.strip_prefix("s:"))
        .is_some_and(|d| !d.is_empty() && d.chars().all(is_decimal))
    {
        words.remove(0);
    }
    let hidden = words.first() == Some(&"hidden");
    let words: Vec<&str> = words.into_iter().skip_while(|w| *w == "hidden").collect();
    match words.split_first() {
        None => Some((hidden, None)),
        Some((&"layout:", rest)) => Some((hidden, (!rest.is_empty()).then(|| rest.join(" ")))),
        Some(_) => None,
    }
}

/// `^\d+\.\S+$`: a shape id.
fn is_shape_id(word: &str) -> bool {
    let Some((number, rest)) = word.split_once('.') else {
        return false;
    };
    !number.is_empty() && number.chars().all(is_decimal) && !rest.is_empty() && !rest.chars().any(py_space)
}

/// A shape comment's hint; `None` for a comment that is not one (0.1's `_hint`).
fn hint(text: &str) -> Option<Hint> {
    let mut words: Vec<&str> = text.split(py_space).filter(|w| !w.is_empty()).collect();
    if words.first().is_some_and(|w| is_shape_id(w)) {
        words.remove(0);
    }
    let mut hint = Hint::default();
    let mut k = 0;
    while let Some(word) = words.get(k) {
        match *word {
            "table" => hint.kind = HintKind::Table,
            "picture" => hint.kind = HintKind::Picture,
            "chart" => hint.kind = HintKind::Chart,
            "smartart" => hint.kind = HintKind::SmartArt,
            "empty" => hint.empty = true,
            "svg" => {}
            "ph:" if k + 1 < words.len() => {
                let kind = words.get(k + 1).copied().unwrap_or_default();
                let idx = words.get(k + 2).and_then(|w| digits(w));
                if idx.is_some() {
                    k += 1;
                }
                hint.placeholder = Some(((kind != "obj").then(|| kind.to_owned()), idx));
                k += 1;
            }
            _ => return None,
        }
        k += 1;
    }
    Some(hint)
}

/// The number `word` is where it is all decimal digits.
fn digits(word: &str) -> Option<i64> {
    word.chars()
        .try_fold(0i64, |n, c| {
            decimal_value(c).and_then(|d| n.checked_mul(10)?.checked_add(i64::from(d)))
        })
        .filter(|_| !word.is_empty())
}

/// A heading's items without its id comment, and whether it had one (0.1's
/// `_strip_title_id`).
fn strip_title_id(inline: &[Inline]) -> (Vec<Inline>, bool) {
    let mut named = false;
    let mut kept = Vec::new();
    for item in inline {
        if let Inline::Html(html) = item {
            let inner = html
                .trim_matches(py_space)
                .strip_prefix("<!--")
                .and_then(|t| t.strip_suffix("-->"))
                .map(|t| t.trim_matches(py_space));
            if inner.is_some_and(is_shape_id) {
                named = true;
            }
            continue;
        }
        kept.push(item.clone());
    }
    (normalise(&kept), named)
}

/// The outline's slides: `#` starts each one (0.1's `read_outline`).
///
/// # Errors
/// [`NoHeading`] for content before the first heading.
pub(crate) fn read_outline(text: &str) -> Result<Vec<SlideDraft>, NoHeading> {
    let blocks = parse(text);
    let mut slides: Vec<SlideDraft> = Vec::new();
    let mut reader = Reader::default();
    let mut k = 0;
    while let Some(block) = blocks.get(k) {
        k += 1;
        if let (Block::Comment(text), Some(Block::H(1, _))) = (block, blocks.get(k)) {
            if let Some(meta) = slide_meta(text) {
                reader.meta = Some(meta);
                continue;
            }
        }
        if let Block::H(1, inline) = block {
            reader.finish(&mut slides);
            let (heading, title_named) = strip_title_id(inline);
            let (hidden, layout) = reader.meta.take().unwrap_or_default();
            slides.push(SlideDraft {
                heading,
                title_named,
                layout,
                hidden,
                ..SlideDraft::default()
            });
            continue;
        }
        reader.meta = None;
        let Some(current) = slides.last_mut() else {
            if matches!(block, Block::Comment(_) | Block::Html) {
                continue;
            }
            return Err(NoHeading);
        };
        reader.read(current, block);
    }
    reader.finish(&mut slides);
    Ok(slides)
}

/// What [`read_outline`] keeps between blocks.
#[derive(Default)]
struct Reader {
    meta: Option<(bool, Option<String>)>,
    units: Vec<(Option<Hint>, Vec<Block>)>,
    /// A unit is open (its blocks the last of `units`).
    open: bool,
    in_notes: bool,
}

impl Reader {
    fn finish(&mut self, slides: &mut [SlideDraft]) {
        if let Some(current) = slides.last_mut() {
            current.items = items(std::mem::take(&mut self.units), current);
        }
        self.units.clear();
        self.open = false;
        self.in_notes = false;
    }

    fn read(&mut self, current: &mut SlideDraft, block: &Block) {
        if self.in_notes {
            if !matches!(block, Block::Comment(_) | Block::Html | Block::Hr) {
                current.notes.push(block.clone());
            }
            return;
        }
        match block {
            Block::P(inline, first) if casefold(first) == casefold(NOTES_MARKER) => {
                self.in_notes = true;
                let rest = after_marker(inline);
                if !rest.is_empty() {
                    current.notes.push(Block::P(rest, String::new()));
                }
            }
            Block::Comment(text) => {
                if let Some(hint) = hint(text) {
                    self.units.push((Some(hint), Vec::new()));
                    self.open = true;
                }
            }
            Block::Hr => self.open = false,
            Block::Html => {}
            _ => {
                if !self.open {
                    self.units.push((None, Vec::new()));
                    self.open = true;
                }
                if let Some((_, unit)) = self.units.last_mut() {
                    unit.push(block.clone());
                }
            }
        }
    }
}

/// The paragraph after its `Notes:` line (0.1's `_after_marker`).
fn after_marker(inline: &[Inline]) -> Vec<Inline> {
    let mut items = inline.to_vec();
    if let Some(Inline::Text(text, ..)) = items.first_mut() {
        let length = NOTES_MARKER.chars().count();
        let head: String = text.chars().take(length).collect();
        if casefold(&head) == casefold(NOTES_MARKER) {
            *text = text.chars().skip(length).collect();
        }
    }
    normalise(&items)
}

/// `[chart: ...]`, the line a chart is read as.
fn is_chart(text: &str) -> bool {
    text.starts_with("[chart: ") && text.ends_with(']') && text.len() > "[chart: ".len()
}

/// A slide's items from its units (0.1's `_items`).
fn items(units: Vec<(Option<Hint>, Vec<Block>)>, slide: &mut SlideDraft) -> Vec<Item> {
    let mut items = Vec::new();
    for (hint, blocks) in units {
        match hint.as_ref().map(|h| h.kind) {
            Some(HintKind::Chart) => {
                slide.skipped.push("chart");
                continue;
            }
            Some(HintKind::SmartArt) => {
                slide.skipped.push("smartart");
                continue;
            }
            _ => {}
        }
        let mut found: Vec<Item> = Vec::new();
        let mut text = Vec::new();
        for block in blocks {
            match block {
                Block::Table(..) => found.push(Item::new(ItemKind::Table, vec![block])),
                Block::P(inline, first) => {
                    let images: Vec<Inline> = inline
                        .iter()
                        .filter(|i| matches!(i, Inline::Img(..)))
                        .cloned()
                        .collect();
                    let rest: Vec<Inline> = inline
                        .iter()
                        .filter(|i| !matches!(i, Inline::Img(..) | Inline::Html(_)))
                        .cloned()
                        .collect();
                    let rest = normalise(&rest);
                    if images.is_empty() && is_chart(&plain(&rest)) {
                        slide.skipped.push("chart");
                        continue;
                    }
                    if !rest.is_empty() {
                        text.push(Block::P(rest, first));
                    }
                    for image in images {
                        found.push(Item::new(ItemKind::Picture, vec![Block::P(vec![image], String::new())]));
                    }
                }
                other => text.push(other),
            }
        }
        if !text.is_empty() {
            found.insert(0, Item::new(ItemKind::Text, text));
        }
        if let Some(hint) = hint {
            let wanted = match hint.kind {
                HintKind::Table => ItemKind::Table,
                HintKind::Picture => ItemKind::Picture,
                _ => ItemKind::Text,
            };
            let at = found.iter().position(|i| i.kind == wanted).unwrap_or(0);
            if let Some(target) = found.get_mut(at) {
                target.hint = Some(hint);
            } else if hint.placeholder.is_some() || hint.empty {
                found.push(Item {
                    hint: Some(hint),
                    ..Item::new(ItemKind::Text, Vec::new())
                });
            }
        }
        items.extend(found);
    }
    items
}

/// The layout role the content rules choose (0.1's `choose_role`): `title`, `secHead`,
/// `obj`, `twoObj`, `titleOnly` or `blank`.
pub(crate) fn choose_role(slide: &SlideDraft, first: bool) -> &'static str {
    let texts: Vec<&Item> = slide
        .items
        .iter()
        .filter(|i| i.kind == ItemKind::Text && !i.blocks.is_empty())
        .collect();
    let objects = slide.items.iter().filter(|i| i.kind != ItemKind::Text).count();
    let has_title = !plain(&slide.heading).trim_matches(py_space).is_empty();
    match (texts.as_slice(), objects) {
        ([], 0) if !has_title => "blank",
        ([], 0) if first => "title",
        ([], 0) => "secHead",
        ([one], 0) => {
            let lists = one.blocks.iter().any(|b| matches!(b, Block::List { .. }));
            if first && !lists {
                "title"
            } else {
                "obj"
            }
        }
        ([_, _], 0) | ([_], 1) => "twoObj",
        ([], _) => "titleOnly",
        _ => "obj",
    }
}

/// One unhinted text item holding exactly two lists is two columns: the first list (and
/// what precedes it) and the rest (0.1's `_split_two_lists`).
pub(crate) fn split_two_lists(slide: &mut SlideDraft) {
    let texts: Vec<usize> = (0..slide.items.len())
        .filter(|k| {
            slide
                .items
                .get(*k)
                .is_some_and(|i| i.kind == ItemKind::Text && !i.blocks.is_empty())
        })
        .collect();
    let ([position], false) = (texts.as_slice(), slide.items.iter().any(|i| i.hint.is_some())) else {
        return;
    };
    let Some(blocks) = slide.items.get(*position).map(|i| i.blocks.clone()) else {
        return;
    };
    let lists: Vec<usize> = (0..blocks.len())
        .filter(|k| matches!(blocks.get(*k), Some(Block::List { .. })))
        .collect();
    let [first, _] = lists.as_slice() else { return };
    let cut = first + 1;
    if cut >= blocks.len() {
        return;
    }
    let (head, tail) = blocks.split_at(cut);
    slide.items.splice(
        *position..=*position,
        [
            Item::new(ItemKind::Text, head.to_vec()),
            Item::new(ItemKind::Text, tail.to_vec()),
        ],
    );
}
