//! Owns: the Markdown model written as text (docx-agent's `markdown/render.py`): blocks
//! separated by blank lines with an id comment directly above its block; text escaped so
//! it reads back as text; emphasis delimiters never touching whitespace; a block whose marks
//! would not read back as meant written without them (strikethrough first, then emphasis).
//!
//! The read-back check is CommonMark's flanking rules for the delimiters written here
//! (`*`, `**`, `~~`); docx-agent parses the line back with markdown-it, which also applies
//! the rule of three -- the two agree on every delimiter run this writer makes except runs
//! of three or more stars beside punctuation, which it does not make.
//!
//! Must not: read a document.

use crate::markdown::model::{Block, Inline, ListBlock, Mark, Marks, Table};

/// The blocks as Markdown, ending in one newline.
#[must_use]
pub fn render(blocks: &[Block]) -> String {
    let mut writer = BlockWriter::default();
    let mut out: String = blocks.iter().map(|block| writer.push(block)).collect();
    out.push_str(&writer.finish());
    out
}

/// Markdown written block by block: what [`render`] writes of the blocks together, in
/// pieces, each final once given (trailing blank lines held back until text follows them).
#[derive(Debug, Default, Clone)]
pub struct BlockWriter {
    separator: Separator,
    /// Blank lines given but not yet written: the end drops them.
    held: usize,
    /// Whether a line has been written.
    written: bool,
}

impl BlockWriter {
    /// The text `block` adds after the blocks given before it.
    pub fn push(&mut self, block: &Block) -> String {
        let lines = self.separator.lines(block);
        self.write(lines)
    }

    /// A block whose lines come one at a time starts ([`BlockWriter::line`],
    /// [`BlockWriter::end_block`]): any block but a comment or a footnote.
    pub(crate) fn begin_block(&mut self) {
        self.separator.owed = false;
    }

    /// The text the started block's next line adds.
    pub(crate) fn line(&mut self, line: String) -> String {
        self.write(vec![line])
    }

    /// The started block ends, having written `lines` lines.
    pub(crate) fn end_block(&mut self, lines: usize) {
        if lines > 0 {
            self.held += 1;
        }
    }

    /// The text that ends the Markdown: one newline where nothing was written, else none.
    pub fn finish(&mut self) -> String {
        let lines = self.separator.end();
        let mut out = self.write(lines);
        if !self.written {
            out.push('\n');
            self.written = true;
        }
        self.held = 0;
        out
    }

    fn write(&mut self, lines: Vec<String>) -> String {
        let mut out = String::new();
        for line in lines {
            if line.is_empty() {
                self.held += 1;
                continue;
            }
            out.push_str(&"\n".repeat(std::mem::take(&mut self.held)));
            out.push_str(&line);
            out.push('\n');
            self.written = true;
        }
        out
    }
}

/// The blank line between blocks: after each block that writes lines, except a comment
/// directly above the block it names (any block after it but a comment or a footnote).
#[derive(Debug, Default, Clone)]
struct Separator {
    /// The last block that wrote lines is a comment, its blank line waiting on the next block.
    owed: bool,
}

impl Separator {
    /// The lines `block` adds: the blank line the block before it owes, then its own.
    fn lines(&mut self, block: &Block) -> Vec<String> {
        let mut out = Vec::new();
        if std::mem::take(&mut self.owed) && matches!(block, Block::Comment(_) | Block::Footnote(..)) {
            out.push(String::new());
        }
        let lines = render_block(block);
        if lines.is_empty() {
            return out;
        }
        out.extend(lines);
        if matches!(block, Block::Comment(_)) {
            self.owed = true;
        } else {
            out.push(String::new());
        }
        out
    }

    /// The blank line a last comment owes.
    fn end(&mut self) -> Vec<String> {
        if std::mem::take(&mut self.owed) {
            vec![String::new()]
        } else {
            Vec::new()
        }
    }
}

fn render_blocks(blocks: &[Block]) -> Vec<String> {
    let mut separator = Separator::default();
    let mut out: Vec<String> = blocks.iter().flat_map(|block| separator.lines(block)).collect();
    out.extend(separator.end());
    out
}

fn trim_blank_end(mut lines: Vec<String>) -> Vec<String> {
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

fn render_block(block: &Block) -> Vec<String> {
    match block {
        Block::Comment(text) => vec![format!("<!-- {text} -->")],
        Block::Paragraph(inline) => {
            let inline = settle(inline, false, false);
            let text = inline_text(&inline, true, false);
            if text.is_empty() {
                Vec::new()
            } else {
                text.split('\n').map(str::to_owned).collect()
            }
        }
        Block::Heading(level, inline) => {
            let inline = settle(inline, true, false);
            let mut text = inline_text(&inline, false, false);
            if text.ends_with('#') {
                text.pop();
                text.push_str("\\#");
            }
            let marker = "#".repeat(usize::try_from(*level).unwrap_or(1));
            vec![format!("{marker} {text}").trim_end().to_owned()]
        }
        Block::Code(text) => {
            let fence = code_fence(text);
            let body = if text.ends_with('\n') || text.is_empty() {
                text.clone()
            } else {
                format!("{text}\n")
            };
            let mut out = vec![fence.clone()];
            let parts: Vec<&str> = body.split('\n').collect();
            out.extend(
                parts
                    .iter()
                    .take(parts.len().saturating_sub(1))
                    .map(|s| (*s).to_owned()),
            );
            out.push(fence);
            out
        }
        Block::Quote(blocks) => {
            let mut quote = QuoteLines::default();
            let mut out = Vec::new();
            for block in blocks {
                quote.block(block, &mut out);
            }
            out
        }
        Block::List(list) => render_list(list),
        Block::Table(table) => render_table(table),
        Block::Html(text) => text.trim_end_matches('\n').split('\n').map(str::to_owned).collect(),
        Block::Rule => vec!["---".to_owned()],
        Block::Footnote(label, blocks) => {
            let inner = trim_blank_end(render_blocks(blocks));
            let Some((first, rest)) = inner.split_first() else {
                return vec![format!("[^{label}]:")];
            };
            let mut out = vec![format!("[^{label}]: {first}")];
            out.extend(rest.iter().map(|l| format!("    {l}").trim_end().to_owned()));
            out
        }
    }
}

fn render_list(list: &ListBlock) -> Vec<String> {
    let mut lines = ListLines::default();
    let mut out = Vec::new();
    walk_list(&mut lines, list, &mut out);
    out
}

fn walk_list(lines: &mut ListLines, list: &ListBlock, out: &mut Vec<String>) {
    lines.open(list.ordered, list.start, list.alternate);
    for item in &list.items {
        lines.item(out);
        for block in item {
            match block {
                Block::List(inner) => walk_list(lines, inner, out),
                other => lines.block(other, out),
            }
        }
    }
    lines.close(out);
}

/// Lists written a line at a time, as their items come (what [`render`] writes of a
/// [`ListBlock`], with no list held): each line final once given, but for the blank line
/// a loose item owes the item after it, written when that item starts.
#[derive(Debug, Default)]
pub(crate) struct ListLines {
    /// The lists open, outermost first.
    open: Vec<OpenList>,
}

/// A list open in [`ListLines`] and its current item.
#[derive(Debug)]
struct OpenList {
    ordered: bool,
    alternate: bool,
    /// The next item's number.
    number: i64,
    /// The current item, once one started.
    item: Option<OpenItem>,
}

/// An item's state: its marker, and what its lines so far were.
#[derive(Debug)]
struct OpenItem {
    marker: String,
    /// Whether its first line is written (after the marker).
    started: bool,
    /// Whether one of its lines is blank: the item is loose.
    loose: bool,
    /// Whether the last block it was given is a comment.
    after_comment: bool,
}

impl ListLines {
    /// A list opens: at the top, or as the next block of the current item.
    pub(crate) fn open(&mut self, ordered: bool, start: i64, alternate: bool) {
        if let Some(item) = self.open.last_mut().and_then(|l| l.item.as_mut()) {
            item.after_comment = false;
        }
        self.open.push(OpenList {
            ordered,
            alternate,
            number: start,
            item: None,
        });
    }

    /// The innermost list's next item starts (its lines follow, [`ListLines::block`]).
    pub(crate) fn item(&mut self, out: &mut Vec<String>) {
        let depth = self.open.len().saturating_sub(1);
        let loose = self.end_item(out);
        if loose {
            self.list_line(depth, String::new(), out);
        }
        let Some(list) = self.open.last_mut() else { return };
        let marker = if list.ordered {
            let m = format!("{}{} ", list.number, if list.alternate { ')' } else { '.' });
            list.number += 1;
            m
        } else if list.alternate {
            "* ".to_owned()
        } else {
            "- ".to_owned()
        };
        list.item = Some(OpenItem {
            marker,
            started: false,
            loose: false,
            after_comment: false,
        });
    }

    /// A block of the current item (any but a list: lists open with [`ListLines::open`]).
    pub(crate) fn block(&mut self, block: &Block, out: &mut Vec<String>) {
        let depth = self.open.len().saturating_sub(1);
        let Some(item) = self.open.last_mut().and_then(|l| l.item.as_mut()) else {
            return;
        };
        let blank = item.started && !item.after_comment;
        item.after_comment = matches!(block, Block::Comment(_));
        if blank {
            self.item_line(depth, String::new(), out);
        }
        for line in render_block(block) {
            self.item_line(depth, line, out);
        }
    }

    /// The innermost list ends.
    pub(crate) fn close(&mut self, out: &mut Vec<String>) {
        self.end_item(out);
        self.open.pop();
    }

    /// The indent of the current item's lines after its first (each open item's marker
    /// width, outermost to innermost): what keeps a block written after them in the item.
    pub(crate) fn continuation(&self) -> usize {
        self.open
            .iter()
            .filter_map(|l| l.item.as_ref())
            .map(|i| i.marker.chars().count())
            .sum()
    }

    /// Whether lists are open.
    pub(crate) fn is_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// The innermost list's current item ends: a bare marker where it wrote nothing.
    /// Whether it was loose.
    fn end_item(&mut self, out: &mut Vec<String>) -> bool {
        let depth = self.open.len().saturating_sub(1);
        let Some(item) = self.open.last_mut().and_then(|l| l.item.take()) else {
            return false;
        };
        if !item.started {
            self.list_line(depth, item.marker.trim_end().to_owned(), out);
        }
        item.loose
    }

    /// A line of the current item of the list at `depth`.
    fn item_line(&mut self, depth: usize, line: String, out: &mut Vec<String>) {
        let Some(item) = self.open.get_mut(depth).and_then(|l| l.item.as_mut()) else {
            return;
        };
        item.loose |= line.is_empty();
        let written = if !item.started {
            item.started = true;
            format!("{}{line}", item.marker)
        } else if line.is_empty() {
            line
        } else {
            let pad = " ".repeat(item.marker.chars().count());
            format!("{pad}{line}").trim_end().to_owned()
        };
        self.list_line(depth, written, out);
    }

    /// A line of the list at `depth`: the top list's is written, an inner one's is a line of
    /// its parent's item.
    fn list_line(&mut self, depth: usize, line: String, out: &mut Vec<String>) {
        match depth.checked_sub(1) {
            None => out.push(line),
            Some(parent) => {
                if let Some(item) = self.open.get_mut(parent).and_then(|l| l.item.as_mut()) {
                    item.after_comment = false;
                }
                self.item_line(parent, line, out);
            }
        }
    }
}

/// A block quote written a line at a time, as its blocks come (what [`render`] writes of a
/// [`Block::Quote`], with no block held): blank lines held until a line follows them, the
/// end dropping them.
#[derive(Debug, Default)]
pub(crate) struct QuoteLines {
    separator: Separator,
    held: usize,
}

impl QuoteLines {
    /// The lines `block`, the quote's next block, adds.
    pub(crate) fn block(&mut self, block: &Block, out: &mut Vec<String>) {
        for line in self.separator.lines(block) {
            if line.is_empty() {
                self.held += 1;
                continue;
            }
            out.extend(std::iter::repeat_n(">".to_owned(), std::mem::take(&mut self.held)));
            out.push(format!("> {line}").trim_end().to_owned());
        }
    }
}

pub(crate) fn render_table(table: &Table) -> Vec<String> {
    let header: Vec<Vec<Inline>> = if table.headed {
        table.header.iter().map(|c| settle(c, false, true)).collect()
    } else {
        table.aligns.iter().map(|_| Vec::new()).collect()
    };
    let row = |cells: &[Vec<Inline>]| {
        let texts: Vec<String> = cells.iter().map(|c| inline_text(c, false, true)).collect();
        format!("| {} |", texts.join(" | "))
    };
    let delimiter: Vec<&str> = table
        .aligns
        .iter()
        .map(|a| match a.as_deref() {
            Some("left") => ":---",
            Some("center") => ":---:",
            Some("right") => "---:",
            _ => "---",
        })
        .collect();
    let mut lines = vec![row(&header), format!("| {} |", delimiter.join(" | "))];
    for cells in &table.rows {
        let settled: Vec<Vec<Inline>> = cells.iter().map(|c| settle(c, false, true)).collect();
        lines.push(row(&settled));
    }
    lines
}

/// The fence of a code block holding `text`: three backticks, or one more than its longest
/// run of them.
pub(crate) fn code_fence(text: &str) -> String {
    "`".repeat(3.max(longest_run(text, '`') + 1))
}

/// Whether `line`, inside a code block opened by `fence`, would close it (CommonMark: up to
/// three spaces, a run of backticks at least as long as the fence, then only spaces or tabs).
pub(crate) fn closes_fence(line: &str, fence: &str) -> bool {
    let rest = line.trim_start_matches(' ');
    if line.len() - rest.len() > 3 {
        return false;
    }
    let after = rest.trim_start_matches('`');
    rest.len() - after.len() >= fence.len() && after.trim_matches([' ', '\t']).is_empty()
}

fn longest_run(text: &str, c: char) -> usize {
    let mut best = 0;
    let mut run = 0;
    for x in text.chars() {
        run = if x == c { run + 1 } else { 0 };
        best = best.max(run);
    }
    best
}

fn delimiter(mark: Mark) -> &'static str {
    match mark {
        Mark::Strong => "**",
        Mark::Em => "*",
        Mark::Strike => "~~",
        Mark::Code => "",
    }
}

fn marks_of(item: &Inline) -> Marks {
    match item {
        Inline::Text { marks, .. } => marks.iter().copied().filter(|m| *m != Mark::Code).collect(),
        _ => Marks::new(),
    }
}

fn href_of(item: &Inline) -> Option<&str> {
    match item {
        Inline::Text { href, .. } | Inline::Image { href, .. } => href.as_deref(),
        _ => None,
    }
}

mod inline;
mod settle;

pub(crate) use inline::destination;
use inline::inline_text;
use settle::settle;
