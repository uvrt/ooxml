//! Owns: a small Markdown subset as runs of text with their marks, line by line, read and
//! written (ooxml-edit 0.1's Python `markdown.py`, frozen reference, which xlsx-agent wrote and
//! read a cell's rich text with): `**bold**`, `*italic*` and `_italic_`, `~~strike~~`, escapes and code spans in a
//! line ([`parse_runs`], markdown-it's rules in [`Dialect::Runs`]); each line its own, list
//! items recognised and numbered ([`parse_lines`]); and lines of runs written as Markdown
//! that reads back as them ([`inline_markdown`], [`to_markdown`]).
//!
//! **Lines** -- deliberately not CommonMark's paragraphs: each line given is a line of its
//! own; spaces at either end go; empty lines between lines are kept as one, none at either
//! end. List items are CommonMark's for this subset: `-`, `*`, `+`, or up to nine digits and
//! `.` or `)`, then a space or the line's end, up to three spaces in from the content of the
//! item it is in; a line indented to an item's content is a nested item or a line more of
//! it; a line indented less ends the lists. An ordered item interrupts text only as `1`, an
//! empty item never; a thematic break is text; tabs before a line's text count to the next
//! multiple of four.
//!
//! **Writing**: text escaped (`\`, `` ` ``, `*`, `_`, `[`, `]`, `<`, `~`, an `&` that starts
//! an entity, and a line's start where it would read as a list item, a heading or a quote),
//! whitespace moved out of marked text, marks opened together nested by how long they last;
//! the line read back, and where the flanking rules would read it otherwise, italic written
//! with underscores, then strikethrough and then emphasis dropped -- the text never changes.
//!
//! Must not: know any document model.

use crate::env::Env;
use crate::{Dialect, Kind};
use ooxml_base::pystr::py_space;

/// Text with its marks; `code`: from a code span.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Run {
    /// Its characters.
    pub text: String,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Struck through.
    pub strike: bool,
    /// From a code span.
    pub code: bool,
}

impl Run {
    /// Plain text.
    #[must_use]
    pub fn plain(text: &str) -> Run {
        Run {
            text: text.to_owned(),
            ..Run::default()
        }
    }

    /// Bold, italic or struck through.
    #[must_use]
    pub fn formatted(&self) -> bool {
        self.bold || self.italic || self.strike
    }

    fn marks(&self) -> (bool, bool, bool, bool) {
        (self.bold, self.italic, self.strike, self.code)
    }

    fn with_text(&self, text: &str) -> Run {
        Run {
            text: text.to_owned(),
            ..self.clone()
        }
    }
}

/// What a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// Text.
    Text,
    /// A bullet item.
    Bullet,
    /// A numbered item.
    Number,
    /// A further line of the item at its depth.
    More,
    /// An empty line.
    Blank,
}

/// One line: its runs and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Its runs.
    pub runs: Vec<Run>,
    /// What it is.
    pub kind: LineKind,
    /// An item's nesting, from 0; 0 for text.
    pub depth: usize,
    /// A numbered item's number, renumbered.
    pub number: Option<u64>,
    /// A numbered item's delimiter, `.` or `)`.
    pub delimiter: Option<char>,
}

impl Line {
    /// A line of `kind` holding `runs`.
    #[must_use]
    pub fn new(runs: Vec<Run>, kind: LineKind) -> Line {
        Line {
            runs,
            kind,
            depth: 0,
            number: None,
            delimiter: None,
        }
    }

    /// An empty line.
    #[must_use]
    pub fn blank() -> Line {
        Line::new(Vec::new(), LineKind::Blank)
    }
}

/// The characters of `runs`, marks dropped.
#[must_use]
pub fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// `runs` with neighbours alike in marks joined and empty ones dropped.
#[must_use]
pub fn merge(runs: impl IntoIterator<Item = Run>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.marks() == run.marks() => last.text.push_str(&run.text),
            _ => out.push(run),
        }
    }
    out
}

// -- reading -----------------------------------------------------------------------------

/// One line's runs: emphasis, strikethrough, code spans and escapes read, everything else
/// text.
#[must_use]
pub fn parse_runs(text: &str) -> Vec<Run> {
    let (mut bold, mut italic, mut strike) = (0usize, 0usize, 0usize);
    let mut out = Vec::new();
    // the line as given: ooxml-edit 0.1's Python read it with no line endings or NUL normalised (frozen reference)
    let source: Vec<char> = text.chars().collect();
    let tokens = crate::core::text_join(crate::inline::parse(&source, Dialect::Runs, &mut Env::default()));
    for token in tokens {
        let at = |code: bool, text: &str| Run {
            text: text.to_owned(),
            bold: bold > 0,
            italic: italic > 0,
            strike: strike > 0,
            code,
        };
        match token.kind {
            Kind::StrongOpen => bold += 1,
            Kind::StrongClose => bold = bold.saturating_sub(1),
            Kind::EmOpen => italic += 1,
            Kind::EmClose => italic = italic.saturating_sub(1),
            Kind::SOpen => strike += 1,
            Kind::SClose => strike = strike.saturating_sub(1),
            Kind::CodeInline => out.push(at(true, &token.content)),
            _ => out.push(at(false, &token.content)),
        }
    }
    merge(out)
}

/// An open list item: where its content starts, its depth.
#[derive(Debug, Clone, Copy)]
struct Open {
    content: usize,
    depth: usize,
}

/// The lists open while lines are read: the items open, and per depth the list the last
/// item there was in (its kind, its marker, its next number).
#[derive(Default)]
struct Lists {
    open: Vec<Open>,
    last: Vec<(usize, LineKind, String, u64)>,
}

impl Lists {
    /// Close the items whose content is further in than `indent`.
    fn close_past(&mut self, indent: usize) {
        while self.open.last().is_some_and(|o| o.content > indent) {
            self.open.pop();
        }
    }

    /// The item `stripped` starts with `marker`, at `indent`.
    fn item(&mut self, marker: &str, stripped: &str, indent: usize) -> Line {
        self.close_past(indent);
        let depth = self.open.len();
        self.last.retain(|(d, ..)| *d <= depth);
        let numbered = marker.ends_with(['.', ')']);
        let kind = if numbered { LineKind::Number } else { LineKind::Bullet };
        let symbol: String = if numbered {
            marker.chars().last().map(String::from).unwrap_or_default()
        } else {
            marker.to_owned()
        };
        let mut number = numbered
            .then(|| marker.get(..marker.len() - 1).and_then(|n| n.parse::<u64>().ok()))
            .flatten();
        if let Some(at) = self.last.iter().position(|(d, ..)| *d == depth) {
            if let Some((_, k, s, next)) = self.last.get(at) {
                if *k == kind && *s == symbol && numbered {
                    number = Some(*next);
                }
            }
            self.last.remove(at);
        }
        self.last
            .push((depth, kind, symbol.clone(), number.map_or(0, |n| n + 1)));
        let content = stripped.get(marker.len()..).unwrap_or_default();
        let spaces = count(content) - count(content.trim_start_matches(' '));
        let width = if spaces > 4 || blank(content) { 1 } else { spaces };
        self.open.push(Open {
            content: indent + count(marker) + width,
            depth,
        });
        Line {
            runs: parse_runs(content.trim_matches([' ', '\t'])),
            kind,
            depth,
            number,
            delimiter: if numbered { symbol.chars().next() } else { None },
        }
    }

    /// A line that is not an item, at `indent`: a further line of the item it is indented
    /// to, or text (which ends the lists).
    fn other(&mut self, stripped: &str, indent: usize) -> Line {
        let runs = parse_runs(stripped.trim_end_matches([' ', '\t']));
        if self.open.iter().any(|o| o.content <= indent) {
            self.close_past(indent);
            let depth = self.open.last().map_or(0, |o| o.depth);
            self.last.retain(|(d, ..)| *d <= depth);
            let mut line = Line::new(runs, LineKind::More);
            line.depth = depth;
            line
        } else {
            self.open.clear();
            self.last.clear();
            Line::new(runs, LineKind::Text)
        }
    }
}

/// `text`'s lines (see the module's notes): each line its own, list items recognised and
/// numbered, each line's runs read by [`parse_runs`].
#[must_use]
pub fn parse_lines(text: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut lists = Lists::default();
    let mut previous = LineKind::Blank;
    let normal = text.replace("\r\n", "\n").replace('\r', "\n");
    for raw in normal.split('\n') {
        let expanded = expand(raw);
        let stripped = expanded.trim_start_matches(' ');
        if blank(stripped) {
            if lines.last().is_some_and(|l| l.kind != LineKind::Blank) {
                lines.push(Line::blank());
            }
            previous = LineKind::Blank;
            continue;
        }
        let indent = count(&expanded) - count(stripped);
        let line = match item(stripped, indent, &lists.open, previous) {
            Some(marker) => lists.item(&marker, stripped, indent),
            None => lists.other(stripped, indent),
        };
        // a further line counts as an item's for what may interrupt it
        previous = if line.kind == LineKind::More {
            LineKind::Bullet
        } else {
            line.kind
        };
        lines.push(line);
    }
    while lines.last().is_some_and(|l| l.kind == LineKind::Blank) {
        lines.pop();
    }
    lines
}

/// Whether `text` is empty or whitespace only, as Python's `str.strip` sees it.
fn blank(text: &str) -> bool {
    text.chars().all(py_space)
}

fn count(text: &str) -> usize {
    text.chars().count()
}

/// The line with the tabs before its text counted to the next multiple of four.
fn expand(line: &str) -> String {
    let mut out = String::new();
    let mut column = 0;
    for (at, ch) in line.char_indices() {
        match ch {
            ' ' => {
                out.push(' ');
                column += 1;
            }
            '\t' => {
                let stop = 4 - column % 4;
                out.extend(std::iter::repeat_n(' ', stop));
                column += stop;
            }
            _ => {
                out.push_str(line.get(at..).unwrap_or_default());
                return out;
            }
        }
    }
    out
}

/// Whether `text` is a thematic break: three or more `*`, `-` or `_`, spaces and tabs
/// between.
fn is_break(text: &str) -> bool {
    ['*', '-', '_'].iter().any(|mark| {
        let mut marks = 0;
        let mut chars = text.chars().peekable();
        while let Some(&ch) = chars.peek() {
            if ch != *mark {
                return false;
            }
            chars.next();
            marks += 1;
            while chars.peek().is_some_and(|c| *c == ' ' || *c == '\t') {
                chars.next();
            }
        }
        marks >= 3
    })
}

/// A list marker at the start of `text` (`[-+*]|[0-9]{1,9}[.)]`), followed by a space, a
/// tab or the end.
fn marker(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let first = chars.next()?;
    let found = if "-+*".contains(first) {
        first.to_string()
    } else {
        let digits: String = text.chars().take_while(char::is_ascii_digit).take(10).collect();
        if digits.is_empty() || digits.len() > 9 {
            return None;
        }
        let delimiter = text.chars().nth(digits.len()).filter(|c| *c == '.' || *c == ')')?;
        format!("{digits}{delimiter}")
    };
    match text.chars().nth(found.chars().count()) {
        None | Some(' ' | '\t') => Some(found),
        Some(_) => None,
    }
}

/// The list marker a line starts with, when it starts an item (see the module's notes).
fn item(stripped: &str, indent: usize, open: &[Open], previous: LineKind) -> Option<String> {
    if is_break(stripped.trim_end_matches(py_space)) {
        return None;
    }
    let marker = marker(stripped)?;
    let base = open
        .iter()
        .map(|o| o.content)
        .filter(|c| *c <= indent)
        .max()
        .unwrap_or(0);
    if indent.saturating_sub(base) > 3 {
        return None;
    }
    if previous == LineKind::Text {
        let rest = stripped.get(marker.len()..).unwrap_or_default();
        if blank(rest) {
            return None;
        }
        if marker.ends_with(['.', ')']) && marker.get(..marker.len() - 1).and_then(|n| n.parse::<u64>().ok()) != Some(1)
        {
            return None;
        }
    }
    Some(marker)
}

// -- writing ---------------------------------------------------------------------------

/// The characters a backslash is put before.
const ESCAPED: &str = "\\`*_[]<~";

/// Whether an entity (`&amp;`, `&#38;`, `&#x26;`) starts at `chars[k]`.
fn entity_at(chars: &[char], k: usize) -> bool {
    let rest = chars.get(k + 1..).unwrap_or_default();
    let ends = |n: usize| rest.get(n) == Some(&';');
    match rest.first() {
        Some('#') => {
            let hex = matches!(rest.get(1), Some('x' | 'X'));
            let from = if hex { 2 } else { 1 };
            let most = if hex { 6 } else { 7 };
            let digits = rest
                .get(from..)
                .unwrap_or_default()
                .iter()
                .take_while(|c| if hex { c.is_ascii_hexdigit() } else { c.is_ascii_digit() })
                .count();
            (1..=most).contains(&digits) && ends(from + digits)
        }
        Some(c) if c.is_ascii_alphabetic() => {
            let n = rest.iter().skip(1).take_while(|c| c.is_ascii_alphanumeric()).count();
            (1..=31).contains(&n) && ends(1 + n)
        }
        _ => false,
    }
}

/// `url` as a link's or image's destination: between `<` and `>` where it holds white space,
/// a parenthesis or an angle bracket (an angle bracket percent-encoded), else as it is.
#[must_use]
pub fn destination(url: &str) -> String {
    if url.chars().any(|c| py_space(c) || matches!(c, '(' | ')' | '<' | '>')) {
        format!("<{}>", url.replace('<', "%3C").replace('>', "%3E"))
    } else {
        url.to_owned()
    }
}

/// `text` as Markdown that reads back as itself, inline: a backslash before each escaped
/// character, and before an `&` that starts an entity.
#[must_use]
pub fn escape(text: &str) -> String {
    if !text.contains(|c: char| c == '&' || ESCAPED.contains(c)) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (k, ch) in chars.iter().enumerate() {
        if ESCAPED.contains(*ch) || (*ch == '&' && entity_at(&chars, k)) {
            out.push('\\');
        }
        out.push(*ch);
    }
    out
}

/// A line's Markdown with a marker at its start escaped, so that it is text.
fn escape_line_start(text: &str) -> String {
    let first = text.chars().next();
    let next = |n: usize| text.chars().nth(n);
    // a space or tab next, or the end (Python's `$`: before a last line feed too)
    let ends = |n: usize| match next(n) {
        None | Some(' ' | '\t') => true,
        Some('\n') => next(n + 1).is_none(),
        Some(_) => false,
    };
    match first {
        Some('+' | '*' | '-') if ends(1) => return format!("\\{text}"),
        Some('>') => return format!("\\{text}"),
        Some('#') => {
            let hashes = text.chars().take_while(|c| *c == '#').count();
            if hashes <= 6 && ends(hashes) {
                return format!("\\{text}");
            }
        }
        _ => {}
    }
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    if (1..=9).contains(&digits) && matches!(next(digits), Some('.' | ')')) && ends(digits + 1) {
        let (number, rest) = text.split_at(digits);
        return format!("{number}\\{rest}");
    }
    text.to_owned()
}

/// Whitespace moved out of marked text, so that no delimiter touches it.
fn spaced(runs: &[Run]) -> Vec<Run> {
    let mut out = Vec::new();
    for run in runs {
        if !run.formatted() {
            out.push(run.clone());
            continue;
        }
        let core = run.text.trim_matches(' ');
        let unmarked = |text: &str| Run {
            text: text.to_owned(),
            code: run.code,
            ..Run::default()
        };
        if core.is_empty() {
            out.push(unmarked(&run.text));
            continue;
        }
        let lead = &run.text[..run.text.len() - run.text.trim_start_matches(' ').len()];
        let trail = &run.text[run.text.trim_end_matches(' ').len()..];
        if !lead.is_empty() {
            out.push(unmarked(lead));
        }
        out.push(run.with_text(core));
        if !trail.is_empty() {
            out.push(unmarked(trail));
        }
    }
    out
}

/// A mark: strike, bold, italic, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Strike,
    Bold,
    Italic,
}

const MARKS: [Mark; 3] = [Mark::Strike, Mark::Bold, Mark::Italic];

fn has(run: &Run, mark: Mark) -> bool {
    match mark {
        Mark::Strike => run.strike,
        Mark::Bold => run.bold,
        Mark::Italic => run.italic,
    }
}

/// A code span holding `text`: a backtick string longer than any in it, padded with a
/// space inside each end where `text` starts or ends with a backtick or has spaces at both ends.
#[must_use]
pub fn code(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for ch in text.chars() {
        run = if ch == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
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

fn write(runs: &[Run], underscore: bool) -> String {
    let delimiter = |mark: Mark| match mark {
        Mark::Strike => "~~",
        Mark::Bold => "**",
        Mark::Italic if underscore => "_",
        Mark::Italic => "*",
    };
    let items = spaced(runs);
    let mut out = String::new();
    let mut opened: Vec<Mark> = Vec::new();
    for (k, run) in items.iter().enumerate() {
        while let Some(last) = opened.last().copied() {
            if opened.iter().all(|m| has(run, *m)) {
                break;
            }
            out.push_str(delimiter(last));
            opened.pop();
        }
        let mut new: Vec<Mark> = MARKS
            .iter()
            .copied()
            .filter(|m| has(run, *m) && !opened.contains(m))
            .collect();
        // marks opened together nest by how long they last: the longest outermost
        let lasting = |mark: Mark| {
            items
                .get(k..)
                .unwrap_or_default()
                .iter()
                .take_while(|r| has(r, mark))
                .count()
        };
        new.sort_by_key(|m| (std::cmp::Reverse(lasting(*m)), MARKS.iter().position(|x| x == m)));
        for mark in new {
            out.push_str(delimiter(mark));
            opened.push(mark);
        }
        if run.code {
            out.push_str(&code(&run.text));
        } else {
            out.push_str(&escape(&run.text));
        }
    }
    while let Some(mark) = opened.pop() {
        out.push_str(delimiter(mark));
    }
    out
}

/// `runs` as one line of Markdown that [`parse_runs`] reads back as them (see the module's
/// notes), marks dropped where the dialect cannot place them; `line_start`: escape a list
/// marker at its start.
#[must_use]
pub fn inline_markdown(runs: &[Run], line_start: bool) -> String {
    let runs = merge(runs.iter().cloned());
    // (underscore, drop strike, drop bold and italic)
    let attempts = [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, true, true),
    ];
    let mut text = String::new();
    for (underscore, no_strike, no_emphasis) in attempts {
        let shown: Vec<Run> = runs
            .iter()
            .map(|r| Run {
                strike: r.strike && !no_strike,
                bold: r.bold && !no_emphasis,
                italic: r.italic && !no_emphasis,
                ..r.clone()
            })
            .collect();
        text = write(&shown, underscore);
        if line_start {
            text = escape_line_start(&text);
        }
        if !shown.iter().any(Run::formatted) || parse_runs(&text) == merge(spaced(&shown)) {
            return text;
        }
    }
    text
}

fn marker_of(line: &Line) -> String {
    match line.kind {
        LineKind::Bullet => "-".to_owned(),
        _ => format!("{}{}", line.number.unwrap_or(1), line.delimiter.unwrap_or('.')),
    }
}

fn structured(lines: &[Line]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut columns: Vec<usize> = Vec::new();
    for line in lines {
        match line.kind {
            LineKind::Blank => out.push(String::new()),
            LineKind::Bullet | LineKind::Number => {
                let depth = line.depth.min(columns.len());
                columns.truncate(depth);
                let indent = columns.last().copied().unwrap_or(0);
                let marker = marker_of(line);
                columns.push(indent + marker.chars().count() + 1);
                let body = inline_markdown(&line.runs, false);
                let body = if body.is_empty() {
                    String::new()
                } else {
                    format!(" {body}")
                };
                out.push(format!("{}{marker}{body}", " ".repeat(indent)));
            }
            LineKind::More if !columns.is_empty() => {
                let depth = line.depth.min(columns.len() - 1);
                columns.truncate(depth + 1);
                let at = columns.get(depth).copied().unwrap_or(0);
                out.push(format!("{}{}", " ".repeat(at), inline_markdown(&line.runs, true)));
            }
            _ => {
                columns.clear();
                out.push(inline_markdown(&line.runs, true));
            }
        }
    }
    out.join("\n")
}

/// `lines` as [`parse_lines`] would give them back: runs merged, spaces at a line's ends
/// dropped, a text line of nothing an empty one, empty lines in a row one and none at
/// either end.
fn normalised(lines: &[Line]) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for line in lines {
        let mut runs = merge(spaced(&merge(line.runs.iter().cloned())));
        if let Some(first) = runs.first_mut() {
            first.text = first.text.trim_start_matches([' ', '\t']).to_owned();
        }
        if let Some(last) = runs.last_mut() {
            last.text = last.text.trim_end_matches([' ', '\t']).to_owned();
        }
        let merged = merge(runs);
        if line.kind == LineKind::Blank || (merged.is_empty() && matches!(line.kind, LineKind::Text | LineKind::More)) {
            if out.last().is_some_and(|l| l.kind != LineKind::Blank) {
                out.push(Line::blank());
            }
            continue;
        }
        out.push(Line {
            runs: merged,
            ..line.clone()
        });
    }
    while out.last().is_some_and(|l| l.kind == LineKind::Blank) {
        out.pop();
    }
    out
}

/// `lines` as Markdown that [`parse_lines`] reads back as them, as far as Markdown holds
/// them; when it would not read back so, the lines are written as text: `fallback` (the
/// same characters as text lines), or each item's marker written before it.
#[must_use]
pub fn to_markdown(lines: &[Line], fallback: Option<&[Line]>) -> String {
    let written = structured(lines);
    if parse_lines(&written) == normalised(lines) {
        return written;
    }
    let made: Vec<Line>;
    let fallback = if let Some(given) = fallback {
        given
    } else {
        made = lines
            .iter()
            .map(|line| match line.kind {
                LineKind::Bullet | LineKind::Number => {
                    let mut runs = vec![Run::plain(&format!("{} ", marker_of(line)))];
                    runs.extend(line.runs.iter().cloned());
                    Line::new(runs, LineKind::Text)
                }
                _ => line.clone(),
            })
            .collect();
        &made
    };
    let as_text: Vec<Line> = fallback
        .iter()
        .map(|l| {
            let kind = if l.kind == LineKind::Blank {
                LineKind::Blank
            } else {
                LineKind::Text
            };
            Line::new(l.runs.clone(), kind)
        })
        .collect();
    normalised(&as_text)
        .iter()
        .map(|line| {
            if line.kind == LineKind::Blank {
                String::new()
            } else {
                inline_markdown(&line.runs, true)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold(text: &str) -> Run {
        Run {
            text: text.to_owned(),
            bold: true,
            ..Run::default()
        }
    }

    #[test]
    fn runs_read_and_written_back() {
        assert_eq!(
            parse_runs("a **b** c"),
            vec![Run::plain("a "), bold("b"), Run::plain(" c")]
        );
        assert_eq!(parse_runs("snake_case_name"), vec![Run::plain("snake_case_name")]);
        assert_eq!(parse_runs("\\*x\\*"), vec![Run::plain("*x*")]);
        assert_eq!(inline_markdown(&[Run::plain("a "), bold("b ")], true), "a **b** ");
        assert_eq!(inline_markdown(&[Run::plain("- x")], true), "\\- x");
        assert_eq!(escape("a&amp;b*"), "a\\&amp;b\\*");
    }

    #[test]
    fn lines_with_items() {
        let lines = parse_lines("1. one\n2. two\n   - deep\n\n\ntext");
        let kinds: Vec<(LineKind, usize, Option<u64>)> = lines.iter().map(|l| (l.kind, l.depth, l.number)).collect();
        assert_eq!(
            kinds,
            vec![
                (LineKind::Number, 0, Some(1)),
                (LineKind::Number, 0, Some(2)),
                (LineKind::Bullet, 1, None),
                (LineKind::Blank, 0, None),
                (LineKind::Text, 0, None),
            ]
        );
        assert_eq!(to_markdown(&lines, None), "1. one\n2. two\n   - deep\n\ntext");
    }
}
