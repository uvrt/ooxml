//! Owns: the outline's Markdown, written as pptx-agent 0.1.27's `outline/markdown.py` writes
//! it: inline text ([`Inline`]) written so it reads back as meant ([`inline_markdown`]),
//! escaped, delimiters kept off whitespace, and a block whose marks would read back otherwise
//! written without strikethrough, then without emphasis -- checked by parsing the line back
//! with markdown-it's rules (`ooxml_markdown::parse_inline`), as 0.1 does; paragraphs as
//! Markdown lines, lists nested by level ([`text_block`]); comments and link destinations;
//! and its inverse: whether text written into a deck holds what the escaper writes
//! ([`outline_escapes`], 0.1's `MarkdownEscapeWarning`).
//!
//! Must not: read a deck.

use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::py_space;
use ooxml_base::pystr::{is_decimal, is_word};
use ooxml_markdown::{parse_inline, Dialect, Kind, Token, Value};

/// The marks text may carry, in 0.1's order (`MARKS`): strike, strong, em, code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Marks(u8);

/// One mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Strike = 0,
    Strong = 1,
    Em = 2,
    Code = 3,
}

const ORDER: [Mark; 4] = [Mark::Strike, Mark::Strong, Mark::Em, Mark::Code];

impl Mark {
    fn delimiter(self) -> &'static str {
        match self {
            Mark::Strike => "~~",
            Mark::Strong => "**",
            Mark::Em => "*",
            Mark::Code => "",
        }
    }
}

impl Marks {
    pub fn with(self, mark: Mark) -> Marks {
        Marks(self.0 | 1 << mark as u8)
    }
    pub fn has(self, mark: Mark) -> bool {
        self.0 & 1 << mark as u8 != 0
    }
    fn without(self, other: Marks) -> Marks {
        Marks(self.0 & !other.0)
    }
    fn code_only(self) -> Marks {
        Marks(self.0 & 1 << Mark::Code as u8)
    }
    fn emphasis(self) -> Marks {
        self.without(Marks::default().with(Mark::Code))
    }
    fn is_empty(self) -> bool {
        self.0 == 0
    }
    fn subset_of(self, other: Marks) -> bool {
        self.0 & !other.0 == 0
    }
    fn iter(self) -> impl Iterator<Item = Mark> {
        ORDER.into_iter().filter(move |m| self.has(*m))
    }
}

/// An inline item (0.1's tuples): text with its marks and link, a line break, inline HTML
/// or an image (the last two only as a line reads back).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Inline {
    Text(String, Marks, Option<String>),
    Br,
    Html(String),
    Img(String, String, Option<String>),
}

/// The characters escaped wherever they are.
const ALWAYS: &str = "\\`*_[]<~";

/// Text Markdown reads back as itself, inline (0.1's `escape`): a line end read as a space.
pub(crate) fn escape(text: &str, table: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (k, &c) in chars.iter().enumerate() {
        if ALWAYS.contains(c) || (table && c == '|') {
            out.push('\\');
            out.push(c);
        } else if c == '&' && entity_at(&chars, k) {
            out.push_str("\\&");
        } else if c == '\n' {
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether an HTML entity starts at `k` (`&(?:#[0-9]{1,7}|#[xX][0-9a-fA-F]{1,6}|[A-Za-z][A-Za-z0-9]{1,31});`).
fn entity_at(chars: &[char], k: usize) -> bool {
    let rest = chars.get(k + 1..).unwrap_or(&[]);
    let run = |from: usize, ok: fn(char) -> bool, max: usize| {
        rest.iter()
            .skip(from)
            .take(max + 1)
            .take_while(|c| ok(**c))
            .count()
            .min(max)
    };
    let semi = |at: usize| rest.get(at) == Some(&';');
    match rest.first() {
        Some('#') => {
            let digits = run(1, |c| c.is_ascii_digit(), 7);
            if digits > 0 && semi(1 + digits) {
                return true;
            }
            if matches!(rest.get(1), Some('x' | 'X')) {
                let hex = run(2, |c| c.is_ascii_hexdigit(), 6);
                return hex > 0 && semi(2 + hex);
            }
            false
        }
        Some(c) if c.is_ascii_alphabetic() => {
            // greedy `[A-Za-z0-9]{1,31}` then `;`, backtracking shorter runs cannot reach a `;`
            let more = run(1, |c| c.is_ascii_alphanumeric(), 31);
            more >= 1 && semi(1 + more)
        }
        _ => false,
    }
}

/// A line's start escaped where Markdown would read a block there (0.1's
/// `_escape_line_start`); leading blanks dropped.
fn escape_line_start(text: &str) -> String {
    let stripped = text.trim_start_matches([' ', '\t']);
    let chars: Vec<char> = stripped.chars().collect();
    let ends = |at: usize| matches!(chars.get(at), None | Some(' ' | '\t'));
    let all = |from: usize, set: &[char]| chars.iter().skip(from).all(|c| set.contains(c));
    let block = match chars.first() {
        Some('>') => true,
        Some('#') => ends(chars.iter().take_while(|c| **c == '#').count()),
        Some('+') => ends(1),
        Some('-') => ends(1) || all(1, &['-', ' ', '\t']),
        Some('=') => all(1, &['=', ' ', '\t']),
        _ => false,
    };
    if block {
        return format!("\\{stripped}");
    }
    let digits = chars.iter().take_while(|c| c.is_ascii_digit()).count();
    if (1..=9).contains(&digits) && matches!(chars.get(digits), Some('.' | ')')) && ends(digits + 1) {
        let head: String = chars.iter().take(digits).collect();
        let tail: String = chars.iter().skip(digits).collect();
        return format!("{head}\\{tail}");
    }
    stripped.to_owned()
}

/// A link destination, in angle brackets where it holds a blank, a parenthesis or an angle.
pub(crate) fn destination(url: &str) -> String {
    if url.chars().any(|c| py_space(c) || matches!(c, '(' | ')' | '<' | '>')) {
        format!("<{}>", url.replace('<', "%3C").replace('>', "%3E"))
    } else {
        url.to_owned()
    }
}

/// An HTML comment holding `text`, which cannot end it early.
pub(crate) fn comment(text: &str) -> String {
    format!("<!-- {} -->", text.replace("--", "- -").replace('>', "&gt;"))
}

/// A code span around `text`.
fn code(text: &str) -> String {
    let longest = text
        .split(|c| c != '`')
        .map(|run| run.chars().count())
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let pad = text.starts_with('`')
        || text.ends_with('`')
        || (text.starts_with(' ') && text.ends_with(' ') && !text.trim_matches(' ').is_empty());
    if pad {
        format!("{fence} {text} {fence}")
    } else {
        format!("{fence}{text}{fence}")
    }
}

/// Python's `str.strip()` emptiness: whether the text is all whitespace.
fn blank(text: &str) -> bool {
    text.chars().all(py_space)
}

/// Items as 0.1's `normalise_inline` leaves them: alike texts merged, empty ones dropped,
/// blanks at the block's ends and around breaks forgotten, tabs and line ends as spaces.
pub(crate) fn normalise(items: &[Inline]) -> Vec<Inline> {
    let mut merged: Vec<Inline> = Vec::new();
    for item in items {
        if let Inline::Text(text, marks, href) = item {
            let text = text.replace(['\t', '\n'], " ");
            if let Some(Inline::Text(last, m, h)) = merged.last_mut() {
                if m == marks && h == href {
                    last.push_str(&text);
                    continue;
                }
            }
            merged.push(Inline::Text(text, *marks, href.clone()));
        } else {
            merged.push(item.clone());
        }
    }
    let n = merged.len();
    let breaks: Vec<bool> = merged.iter().map(|i| matches!(i, Inline::Br)).collect();
    for (k, item) in merged.iter_mut().enumerate() {
        if let Inline::Text(text, ..) = item {
            if k == 0 || breaks.get(k - 1) == Some(&true) {
                *text = text.trim_start_matches(' ').to_owned();
            }
            if k + 1 == n || breaks.get(k + 1) == Some(&true) {
                *text = text.trim_end_matches(' ').to_owned();
            }
        }
    }
    let mut out: Vec<Inline> = Vec::new();
    for item in merged {
        if let Inline::Text(text, marks, href) = &item {
            if text.is_empty() {
                continue;
            }
            if let Some(Inline::Text(last, m, h)) = out.last_mut() {
                if m == marks && h == href {
                    last.push_str(text);
                    continue;
                }
            }
        }
        out.push(item);
    }
    while matches!(out.last(), Some(Inline::Br)) {
        out.pop();
    }
    let lead = out.iter().take_while(|i| matches!(i, Inline::Br)).count();
    out.drain(..lead);
    out
}

/// `items` as Markdown that reads back as their normal form, marks the dialect cannot place
/// dropped (0.1's `inline_markdown`). In a table cell or a heading a break is `<br>`.
pub(crate) fn inline_markdown(items: &[Inline], line_start: bool, table: bool, heading: bool) -> String {
    let mut items = normalise(items);
    let one_line = table || heading;
    let drops = [
        Marks::default(),
        Marks::default().with(Mark::Strike),
        Marks::default().with(Mark::Strike).with(Mark::Strong).with(Mark::Em),
    ];
    let mut text = String::new();
    for dropped in drops {
        if !dropped.is_empty() {
            for item in &mut items {
                if let Inline::Text(_, marks, _) = item {
                    *marks = marks.without(dropped);
                }
            }
        }
        text = write_inline(&items, line_start, table, one_line);
        let marked = items
            .iter()
            .any(|i| matches!(i, Inline::Text(_, m, _) if !m.emphasis().is_empty()));
        if !marked || reads_back(&text, &items) {
            return text;
        }
    }
    text
}

fn reads_back(text: &str, items: &[Inline]) -> bool {
    read_inline(&parse_inline(text, Dialect::Document)) == normalise(items)
}

/// Inline tokens as items (0.1's `_inline`), normalised.
pub(crate) fn read_inline(tokens: &[Token]) -> Vec<Inline> {
    let mut items = Vec::new();
    let mut marks: Vec<Mark> = Vec::new();
    let mut hrefs: Vec<Option<String>> = Vec::new();
    let text_of = |value: Option<&Value>| match value {
        Some(Value::Text(t)) => Some(t.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        None => None,
    };
    for token in tokens {
        let href = hrefs.last().cloned().flatten();
        let now = marks.iter().fold(Marks::default(), |m, k| m.with(*k));
        match token.kind {
            Kind::Text => items.push(Inline::Text(token.content.clone(), now, href)),
            Kind::CodeInline => items.push(Inline::Text(token.content.clone(), now.with(Mark::Code), href)),
            Kind::Softbreak => items.push(Inline::Text("\n".into(), now, href)),
            Kind::Hardbreak => items.push(Inline::Br),
            Kind::HtmlInline => items.push(if is_break(&token.content) {
                Inline::Br
            } else {
                Inline::Html(token.content.clone())
            }),
            Kind::StrongOpen => marks.push(Mark::Strong),
            Kind::EmOpen => marks.push(Mark::Em),
            Kind::SOpen => marks.push(Mark::Strike),
            Kind::StrongClose | Kind::EmClose | Kind::SClose => {
                marks.pop();
            }
            Kind::LinkOpen => hrefs.push(text_of(token.attr("href"))),
            Kind::LinkClose => {
                hrefs.pop();
            }
            Kind::Image => {
                let alt = token
                    .children
                    .iter()
                    .flatten()
                    .filter(|c| matches!(c.kind, Kind::Text | Kind::CodeInline))
                    .map(|c| c.content.as_str())
                    .collect();
                let src = text_of(token.attr("src")).unwrap_or_default();
                items.push(Inline::Img(alt, src, text_of(token.attr("title"))));
            }
            _ => {}
        }
    }
    normalise(&items)
}

/// `<br>`, `<br/>`, `<br />` in any case, blanks around it allowed.
fn is_break(html: &str) -> bool {
    let lower = html.trim_matches(py_space).to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("<br") else {
        return false;
    };
    let rest = rest.trim_start_matches(py_space);
    rest == ">" || rest == "/>"
}

/// Whitespace moved out of marked text, so no delimiter touches it (0.1's `_spaced`).
fn spaced(items: &[Inline]) -> Vec<Inline> {
    let mut out = Vec::new();
    for item in items {
        match item {
            Inline::Text(text, marks, href) if !marks.emphasis().is_empty() && !text.is_empty() => {
                let core = text.trim_matches(' ');
                if core.is_empty() {
                    out.push(Inline::Text(text.clone(), marks.code_only(), href.clone()));
                    continue;
                }
                let lead = &text[..text.len() - text.trim_start_matches(' ').len()];
                let trail = &text[text.trim_end_matches(' ').len()..];
                if !lead.is_empty() {
                    out.push(Inline::Text(lead.to_owned(), marks.code_only(), href.clone()));
                }
                out.push(Inline::Text(core.to_owned(), *marks, href.clone()));
                if !trail.is_empty() {
                    out.push(Inline::Text(trail.to_owned(), marks.code_only(), href.clone()));
                }
            }
            _ => out.push(item.clone()),
        }
    }
    out
}

fn write_inline(items: &[Inline], line_start: bool, table: bool, one_line: bool) -> String {
    let mut out = String::new();
    let mut open: Vec<Mark> = Vec::new();
    let mut href: Option<String> = None;
    let mut at_start = line_start;
    let close_to = |open: &mut Vec<Mark>, out: &mut String, keep: Marks| {
        while let Some(last) = open.last() {
            let set = open.iter().fold(Marks::default(), |m, k| m.with(*k));
            if set.subset_of(keep) {
                break;
            }
            out.push_str(last.delimiter());
            open.pop();
        }
    };
    let close_link = |open: &mut Vec<Mark>, out: &mut String, href: &mut Option<String>| {
        if let Some(h) = href.take() {
            close_to(open, out, Marks::default());
            out.push_str("](");
            out.push_str(&destination(&h));
            out.push(')');
        }
    };
    let spaced = spaced(items);
    for (k, item) in spaced.iter().enumerate() {
        let item_href = match item {
            Inline::Text(_, _, h) => h.clone(),
            _ => None,
        };
        if item_href != href {
            close_link(&mut open, &mut out, &mut href);
            if item_href.is_some() {
                out.push('[');
                href = item_href;
            }
        }
        if let Inline::Text(text, marks, _) = item {
            let marks_now = marks.emphasis();
            close_to(&mut open, &mut out, marks_now);
            let mut new: Vec<Mark> = marks_now.iter().filter(|m| !open.contains(m)).collect();
            new.sort_by_key(|m| {
                let mut n = k;
                while matches!(spaced.get(n), Some(Inline::Text(_, ms, _)) if ms.has(*m)) {
                    n += 1;
                }
                (std::cmp::Reverse(n), *m as u8)
            });
            for mark in new {
                out.push_str(mark.delimiter());
                open.push(mark);
            }
            if marks.has(Mark::Code) {
                out.push_str(&code(text));
            } else {
                let mut written = escape(text, table);
                if at_start {
                    written = escape_line_start(&written);
                }
                out.push_str(&written);
            }
            at_start = at_start && blank(text);
            continue;
        }
        close_to(&mut open, &mut out, Marks::default());
        if matches!(item, Inline::Br) {
            close_link(&mut open, &mut out, &mut href);
            out.push_str(if one_line { "<br>" } else { "\\\n" });
            at_start = !one_line;
        }
    }
    close_link(&mut open, &mut out, &mut href);
    close_to(&mut open, &mut out, Marks::default());
    out
}

/// A paragraph as the outline reads it: plain, a bullet, or a number (with where its list
/// starts), its level, and its inline items.
pub(crate) struct Paragraph {
    pub kind: ListKind,
    pub level: usize,
    pub start: i64,
    pub inline: Vec<Inline>,
}

/// What a paragraph's bullet makes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListKind {
    Plain,
    Bullet,
    Number,
}

/// The speaker notes' marker.
pub(crate) const NOTES_MARKER: &str = "Notes:";

/// Paragraphs as Markdown lines: lists nested by level, other paragraphs apart by blank
/// lines (0.1's `text_block`).
pub(crate) fn text_block(found: &[Paragraph]) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    // (ordered, content column, next number)
    let mut stack: Vec<(bool, usize, i64)> = Vec::new();
    for paragraph in found {
        if paragraph.inline.is_empty() {
            continue;
        }
        if paragraph.kind == ListKind::Plain {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            stack.clear();
            let mut rendered = indented(&inline_markdown(&paragraph.inline, true, false, false), "", "");
            if let Some(first) = rendered.first_mut() {
                if first.trim_matches(py_space).to_lowercase() == NOTES_MARKER.to_lowercase() {
                    *first = first.replace(':', "\\:");
                }
            }
            lines.extend(rendered);
            continue;
        }
        let ordered = paragraph.kind == ListKind::Number;
        let level = paragraph.level.min(stack.len());
        if !stack.is_empty() && level < stack.len() {
            stack.truncate(level + 1);
            if stack.get(level).is_some_and(|s| s.0 != ordered) {
                stack.truncate(level);
            }
        }
        if stack.is_empty() && lines.last().is_some_and(|l| !l.is_empty()) {
            lines.push(String::new());
        }
        let column = if level > 0 && stack.len() >= level {
            stack.get(level - 1).map_or(0, |s| s.1)
        } else {
            0
        };
        let number = stack.get(level).map_or(paragraph.start, |s| s.2);
        let marker = if ordered {
            format!("{number}. ")
        } else {
            "- ".to_owned()
        };
        let text = inline_markdown(&paragraph.inline, true, false, false);
        let width = column + marker.chars().count();
        lines.extend(indented(
            &text,
            &format!("{}{marker}", " ".repeat(column)),
            &" ".repeat(width),
        ));
        let entry = (ordered, width, number + 1);
        if level < stack.len() {
            if let Some(slot) = stack.get_mut(level) {
                *slot = entry;
            }
        } else {
            stack.push(entry);
        }
    }
    lines
}

/// `text`'s lines, the first after `first`, the others after `rest`, each right-trimmed.
fn indented(text: &str, first: &str, rest: &str) -> Vec<String> {
    text.split('\n')
        .enumerate()
        .map(|(k, part)| {
            let lead = if k == 0 { first } else { rest };
            format!("{lead}{part}").trim_end_matches(py_space).to_owned()
        })
        .collect()
}

/// The escapes [`escape`] writes anywhere in a line, after the backslash (0.1's `_ESCAPED`):
/// not `\\`, since a UNC path or a regular expression on a slide is real text more often than
/// an escaped backslash is a mistake.
const ESCAPED: &str = "*_`[]<~|&";

/// The pieces of `text` that look like the outline's Markdown -- what [`escape`] and
/// [`escape_line_start`] write, and `**` around a bold run -- that `old` (the text being
/// replaced) does not already hold: 0.1's `outline_escapes`, its three patterns and its rule
/// kept exactly. Each escape counts by its last two characters (`1\.` by `\.`), bold by
/// itself; each piece once, in the patterns' order.
///
/// This is not a Markdown recogniser and does not use markdown-it (`ooxml_markdown`) on
/// purpose: it asks whether the text holds this module's own escaper's output, narrowly, so
/// real text passes -- markdown-it reads `C:\Users` as escapes, `x**a**y` and `__a__` as
/// bold, and `1\)` anywhere, where 0.1 warns on none of them.
pub(crate) fn outline_escapes(text: &str, old: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = escapes_anywhere(&chars);
    found.extend(escapes_at_line_starts(&chars));
    found.extend(bold_markup(&chars));
    let mut seen: Vec<String> = Vec::new();
    for piece in found {
        let key: String = if piece.starts_with("**") {
            piece.clone()
        } else {
            let tail: Vec<char> = piece.chars().collect();
            tail.get(tail.len().saturating_sub(2)..)
                .unwrap_or_default()
                .iter()
                .collect()
        };
        if !old.contains(key.as_str()) && !seen.contains(&piece) {
            seen.push(piece);
        }
    }
    seen
}

/// `\\[*_`\[\]<~|&]`, left to right without overlaps.
fn escapes_anywhere(chars: &[char]) -> Vec<String> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < chars.len() {
        match (chars.get(k), chars.get(k + 1)) {
            (Some('\\'), Some(&c)) if ESCAPED.contains(c) => {
                out.push(format!("\\{c}"));
                k += 2;
            }
            _ => k += 1,
        }
    }
    out
}

/// `^[ \t]*(\\[#>+=-]|\d{1,9}(\\[.)]))` on each line (`^` after `\n` only, as Python's
/// `re.MULTILINE` has it; `\d` any script's decimal digit): the escape with its number.
fn escapes_at_line_starts(chars: &[char]) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    loop {
        let mut k = start;
        while matches!(chars.get(k), Some(' ' | '\t')) {
            k += 1;
        }
        match (chars.get(k), chars.get(k + 1)) {
            (Some('\\'), Some(&c)) if "#>+=-".contains(c) => out.push(format!("\\{c}")),
            _ => {
                let digits = chars.iter().skip(k).take_while(|c| is_decimal(**c)).count();
                if (1..=9).contains(&digits)
                    && chars.get(k + digits) == Some(&'\\')
                    && matches!(chars.get(k + digits + 1), Some('.' | ')'))
                {
                    out.push(chars.get(k..k + digits + 2).unwrap_or_default().iter().collect());
                }
            }
        }
        match chars.iter().skip(start).position(|c| *c == '\n') {
            Some(at) => start += at + 1,
            None => return out,
        }
    }
}

/// `(?<![\w*])\*\*[^\s*](?:[^*]*[^\s*])?\*\*(?![\w*])`, left to right without overlaps (`\w`
/// and `\s` Python's): what lies between the stars holds no star, so the closing `**` is the
/// first star after the opening one.
fn bold_markup(chars: &[char]) -> Vec<String> {
    let edge = |c: Option<&char>| c.is_some_and(|c| *c == '*' || is_word(*c));
    let mut out = Vec::new();
    let mut k = 0;
    while k + 1 < chars.len() {
        let opens = chars.get(k) == Some(&'*')
            && chars.get(k + 1) == Some(&'*')
            && !edge(k.checked_sub(1).and_then(|b| chars.get(b)));
        if opens {
            let inner = k + 2;
            let close = chars.iter().skip(inner).position(|c| *c == '*').map(|at| inner + at);
            if let Some(close) = close {
                let first = chars.get(inner).copied();
                let last = close.checked_sub(1).and_then(|at| chars.get(at)).copied();
                if close > inner
                    && first.is_some_and(|c| !py_space(c))
                    && last.is_some_and(|c| !py_space(c))
                    && chars.get(close + 1) == Some(&'*')
                    && !edge(chars.get(close + 2))
                {
                    out.push(chars.get(k..close + 2).unwrap_or_default().iter().collect());
                    k = close + 2;
                    continue;
                }
            }
        }
        k += 1;
    }
    out
}

/// 0.1's `MarkdownEscapeWarning` where `text`, written over `old` at `address`, holds the
/// outline's Markdown ([`outline_escapes`]): the first three pieces shown.
pub(crate) fn escape_warning(text: &str, old: &str, address: &str) -> Option<String> {
    let pieces = outline_escapes(text, old);
    if pieces.is_empty() {
        return None;
    }
    let shown = pieces
        .iter()
        .take(3)
        .map(|p| repr_str(p))
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "MarkdownEscapeWarning: {address}: the new text has Markdown from to_outline ({shown}); it is written \
         as given, backslashes and asterisks included.  For raw text to edit from use shape.text, \
         deck.outline_blocks() or deck.find_text()."
    ))
}

#[cfg(test)]
mod tests;
