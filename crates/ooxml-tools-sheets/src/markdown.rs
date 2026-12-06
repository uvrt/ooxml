//! Owns: a cell's text as Markdown, as xlsx-agent 0.1 gives it ([`cell_markdown`],
//! `xlsx_agent.markdown`): ooxml-edit's subset (`ooxml_markdown::runs`), read line by line;
//! the lines a cell shows as list items -- a line of U+2022 BULLET and a space (`- `), or of a number, `.`
//! or `)` and a space (a numbered item), [`INDENT`] spaces further in for each level, none
//! of the marker formatted -- given as those items, a line indented as far as an item's text
//! a further line of it; what Markdown cannot hold so written as text lines of the same
//! characters.
//!
//! **A cell as a document's text** ([`field_markdown`], 0.1's round 48): a cell read as one
//! text field of a dataset and written into a document as blocks, as CommonMark (paragraphs,
//! not lines): its bold, italic and struck runs marked; each line that is a list item -- the
//! writer's (`•`, a number and `.` or `)`) or a bullet typed in Excel (`◦`, `▪`, `-`), then a
//! space -- an item, nested by its indentation (tabs to the next multiple of four); a further
//! line indented past an item's marker the same item, after a hard break; other lines a
//! paragraph, kept by hard breaks; an empty line a new paragraph. A numbered item that does
//! not follow on from the one before is text. `None` for a cell with no marked run and no
//! list line: its text is the field.
//!
//! **Writing** ([`cell_runs`], 0.1's `cell_runs`): Markdown as the runs a cell is written
//! with -- its lines joined by line breaks, list markers as plain runs (`•` and a space, or
//! the item's number and delimiter), [`INDENT`] spaces in per level, code spans as text.
//!
//! Must not: read a workbook (the runs come read).

use ooxml_markdown::runs::{inline_markdown, merge, parse_lines, plain, to_markdown, Line, LineKind, Run};
use std::collections::BTreeMap;

/// How a bullet item shows in a cell: U+2022 BULLET and a space.
const BULLET: &str = "\u{2022} ";

/// The runs a cell is written with for `markdown` (0.1's `cell_runs`).
pub(crate) fn cell_runs(markdown: &str) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    // per depth, how far the last item's text is in
    let mut widths: BTreeMap<usize, usize> = BTreeMap::new();
    for (k, line) in parse_lines(markdown).into_iter().enumerate() {
        if k > 0 {
            out.push(Run::plain("\n"));
        }
        match line.kind {
            LineKind::Bullet | LineKind::Number => {
                let marker = match (line.kind, line.number, line.delimiter) {
                    (LineKind::Number, Some(n), Some(d)) => format!("{n}{d} "),
                    _ => BULLET.to_owned(),
                };
                let lead = format!("{}{marker}", " ".repeat(INDENT * line.depth));
                widths.insert(line.depth, lead.chars().count());
                widths.retain(|d, _| *d <= line.depth);
                out.push(Run::plain(&lead));
            }
            LineKind::More => {
                let width = widths.get(&line.depth).copied().unwrap_or(INDENT * line.depth);
                out.push(Run::plain(&" ".repeat(width)));
            }
            LineKind::Text | LineKind::Blank => {}
        }
        out.extend(line.runs.into_iter().map(|run| Run { code: false, ..run }));
    }
    merge(out)
}

/// The spaces a nested item's line is indented by, per level.
pub(crate) const INDENT: usize = 4;

/// Whether `ch` is whitespace to Python's `str.isspace`.
fn py_space(ch: char) -> bool {
    ch.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&ch)
}

/// A list item a line of a cell shows (0.1's `_SHOWN_ITEM`): its depth, where its text
/// starts (in characters), and its number and delimiter for a numbered one.
struct Shown {
    depth: usize,
    end: usize,
    number: Option<(u64, char)>,
}

fn shown_item(text: &str) -> Option<Shown> {
    let chars: Vec<char> = text.chars().collect();
    let spaces = chars.iter().take_while(|c| **c == ' ').count();
    if spaces % INDENT != 0 {
        return None;
    }
    let rest = chars.get(spaces..).unwrap_or_default();
    let depth = spaces / INDENT;
    if rest.starts_with(&['\u{2022}', ' ']) {
        return Some(Shown {
            depth,
            end: spaces + 2,
            number: None,
        });
    }
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    if !(1..=9).contains(&digits) {
        return None;
    }
    let delimiter = *rest.get(digits).filter(|c| matches!(c, '.' | ')'))?;
    if rest.get(digits + 1) != Some(&' ') {
        return None;
    }
    let number: String = rest.get(..digits).unwrap_or_default().iter().collect();
    Some(Shown {
        depth,
        end: spaces + digits + 2,
        number: Some((number.parse().ok()?, delimiter)),
    })
}

/// The runs of each line of the text (split at its line breaks).
fn split(runs: &[Run]) -> Vec<Vec<Run>> {
    let mut lines: Vec<Vec<Run>> = vec![Vec::new()];
    for run in runs {
        let text = run.text.replace("\r\n", "\n").replace('\r', "\n");
        for (k, part) in text.split('\n').enumerate() {
            if k > 0 {
                lines.push(Vec::new());
            }
            if !part.is_empty() {
                if let Some(line) = lines.last_mut() {
                    line.push(Run {
                        text: part.to_owned(),
                        ..run.clone()
                    });
                }
            }
        }
    }
    lines.into_iter().map(merge).collect()
}

/// The runs of the first `count` characters.
fn head(runs: &[Run], count: usize) -> Vec<Run> {
    let mut out = Vec::new();
    let mut left = count;
    for run in runs {
        if left == 0 {
            break;
        }
        let length = run.text.chars().count();
        out.push(Run {
            text: run.text.chars().take(left).collect(),
            ..run.clone()
        });
        left = left.saturating_sub(length);
    }
    out
}

/// The runs after the first `count` characters.
fn tail(runs: &[Run], count: usize) -> Vec<Run> {
    let mut out = Vec::new();
    let mut skip = count;
    for run in runs {
        let length = run.text.chars().count();
        if skip >= length {
            skip -= length;
            continue;
        }
        out.push(Run {
            text: run.text.chars().skip(skip).collect(),
            ..run.clone()
        });
        skip = 0;
    }
    merge(out)
}

/// A cell's text, given as its runs (plain text is one unmarked run), as Markdown that
/// xlsx-agent's `cell_runs` writes back as the same cell (see the module).
pub(crate) fn cell_markdown(runs: &[Run]) -> String {
    let cell_lines = split(&merge(runs.iter().cloned()));
    let mut lines: Vec<Line> = Vec::new();
    // open items: their depth, where their text starts
    let mut items: Vec<(usize, usize)> = Vec::new();
    for line_runs in &cell_lines {
        let text = plain(line_runs);
        if text.chars().all(py_space) {
            lines.push(Line::blank());
            continue;
        }
        if let Some(item) = shown_item(&text).filter(|i| !head(line_runs, i.end).iter().any(Run::formatted)) {
            let body = tail(line_runs, item.end);
            items.truncate(item.depth);
            items.push((item.depth, item.end));
            let mut line = Line::new(body, LineKind::Bullet);
            line.depth = item.depth;
            if let Some((number, delimiter)) = item.number {
                line.kind = LineKind::Number;
                line.number = Some(number);
                line.delimiter = Some(delimiter);
            }
            lines.push(line);
            continue;
        }
        let lead = text.chars().take_while(|c| *c == ' ').count();
        let owner = items
            .iter()
            .rev()
            .find(|(_, column)| *column == lead)
            .map(|(depth, _)| *depth);
        if let Some(owner) = owner.filter(|_| lead > 0) {
            while items.last().is_some_and(|(depth, _)| *depth > owner) {
                items.pop();
            }
            let mut line = Line::new(tail(line_runs, lead), LineKind::More);
            line.depth = owner;
            lines.push(line);
            continue;
        }
        items.clear();
        lines.push(Line::new(line_runs.clone(), LineKind::Text));
    }
    let fallback: Vec<Line> = cell_lines
        .iter()
        .map(|runs| {
            if plain(runs).chars().all(py_space) {
                Line::blank()
            } else {
                Line::new(runs.clone(), LineKind::Text)
            }
        })
        .collect();
    to_markdown(&lines, Some(&fallback))
}

/// A line's start as a document's list item (0.1's `_FIELD_ITEM`,
/// `([ \t]*)(?:([•◦▪\-])|([0-9]{1,9})([.)]))[ \t]+(?=[^ \t])`): its indentation's length,
/// its number and delimiter for a numbered one, and where its text starts (in characters).
struct FieldItem {
    indent: usize,
    number: Option<(u64, char)>,
    end: usize,
}

fn field_item(text: &str) -> Option<FieldItem> {
    let chars: Vec<char> = text.chars().collect();
    let indent = chars.iter().take_while(|c| matches!(c, ' ' | '\t')).count();
    let mut at = indent;
    let number = match chars.get(at) {
        Some('•' | '◦' | '▪' | '-') => {
            at += 1;
            None
        }
        _ => {
            let digits = chars.get(at..)?.iter().take_while(|c| c.is_ascii_digit()).count();
            if !(1..=9).contains(&digits) {
                return None;
            }
            let delimiter = *chars.get(at + digits).filter(|c| matches!(c, '.' | ')'))?;
            let number: String = chars.get(at..at + digits)?.iter().collect();
            at += digits + 1;
            Some((number.parse().ok()?, delimiter))
        }
    };
    let spaces = chars.get(at..)?.iter().take_while(|c| matches!(c, ' ' | '\t')).count();
    if spaces == 0 || chars.get(at + spaces).is_none() {
        return None;
    }
    Some(FieldItem {
        indent,
        number,
        end: at + spaces,
    })
}

/// Whether plain `text` may hold a list line ([`field_markdown`] gives `None` for it
/// otherwise, 0.1's `could_list`): a line break, or a start like a list item's.
pub(crate) fn could_list(text: &str) -> bool {
    text.contains(['\n', '\r']) || field_item(text).is_some()
}

/// The columns `spaces` (spaces and tabs) take, tabs to the next multiple of four.
fn width(spaces: &str) -> usize {
    spaces.chars().fold(
        0,
        |column, c| if c == '\t' { column + 4 - column % 4 } else { column + 1 },
    )
}

/// A cell's text, given as its runs, as the CommonMark a document's text is written from (see
/// the module; 0.1's `field_markdown`), or `None` when nothing in it is bold, italic, struck
/// through or a list item.
pub(crate) fn field_markdown(runs: &[Run]) -> Option<String> {
    let merged = merge(runs.iter().cloned());
    let (lines, items) = field_lines(&split(&merged));
    if !items && !merged.iter().any(Run::formatted) {
        return None;
    }
    Some(commonmark(&lines))
}

/// The cell's lines as items, their further lines, text and blank lines, and whether any is
/// an item (0.1's `_field_lines`).
fn field_lines(cell_lines: &[Vec<Run>]) -> (Vec<Line>, bool) {
    let mut out: Vec<Line> = Vec::new();
    // open items, by depth: where their marker is
    let mut items: Vec<usize> = Vec::new();
    // by depth: the last item's delimiter (none: a bullet) and number
    let mut lists: Vec<(usize, (Option<char>, u64))> = Vec::new();
    let mut found = false;
    for line_runs in cell_lines {
        let text = plain(line_runs);
        if text.chars().all(py_space) {
            out.push(Line::blank());
            continue;
        }
        if let Some(item) = field_item(&text) {
            let indent = width(&text.chars().take(item.indent).collect::<String>());
            while items.last().is_some_and(|i| *i > indent) {
                items.pop();
            }
            if items.last() == Some(&indent) {
                items.pop();
            }
            let depth = items.len();
            lists.retain(|(d, _)| *d <= depth);
            let last = lists.iter().find(|(d, _)| *d == depth).map(|(_, l)| *l);
            let follows = match (item.number, last) {
                (None, _) | (_, None) => true,
                (Some((number, delimiter)), Some((kind, previous))) => {
                    kind != Some(delimiter) || number == previous + 1
                }
            };
            if follows {
                items.push(indent);
                lists.retain(|(d, _)| *d != depth);
                lists.push((depth, item.number.map_or((None, 0), |(n, d)| (Some(d), n))));
                let mut line = Line::new(tail(line_runs, item.end), LineKind::Bullet);
                line.depth = depth;
                if let Some((number, delimiter)) = item.number {
                    line.kind = LineKind::Number;
                    line.number = Some(number);
                    line.delimiter = Some(delimiter);
                }
                out.push(line);
                found = true;
                continue;
            }
        }
        let lead = text.chars().take_while(|c| matches!(c, ' ' | '\t')).count();
        let column = width(&text.chars().take(lead).collect::<String>());
        while items.last().is_some_and(|i| *i >= column) {
            items.pop();
        }
        if lead > 0 && !items.is_empty() {
            lists.retain(|(d, _)| *d < items.len());
            let mut line = Line::new(tail(line_runs, lead), LineKind::More);
            line.depth = items.len() - 1;
            out.push(line);
            continue;
        }
        items.clear();
        lists.clear();
        out.push(Line::new(tail(line_runs, lead), LineKind::Text));
    }
    (out, found)
}

/// `lines` as CommonMark (0.1's `_commonmark`): items nested under their parent's content, a
/// further line after a hard break, text lines of one paragraph joined by hard breaks, an
/// empty line between a list and a paragraph.
fn commonmark(lines: &[Line]) -> String {
    let mut out: Vec<String> = Vec::new();
    // per depth, where the open item's content starts
    let mut columns: Vec<usize> = Vec::new();
    let mut previous = LineKind::Blank;
    let item = |k: LineKind| matches!(k, LineKind::Bullet | LineKind::Number);
    for line in lines {
        let mut kind = line.kind;
        if kind == LineKind::More && columns.is_empty() {
            kind = LineKind::Text;
        }
        match kind {
            LineKind::Blank => {
                if previous != LineKind::Blank && !out.is_empty() {
                    out.push(String::new());
                }
                previous = LineKind::Blank;
                continue;
            }
            LineKind::Bullet | LineKind::Number => {
                if previous == LineKind::Text {
                    out.push(String::new());
                }
                columns.truncate(line.depth.min(columns.len()));
                let indent = columns.last().copied().unwrap_or(0);
                let marker = match (kind, line.number, line.delimiter) {
                    (LineKind::Number, Some(n), Some(d)) => format!("{n}{d}"),
                    _ => "-".to_owned(),
                };
                columns.push(indent + marker.chars().count() + 1);
                out.push(format!("{}{marker} {}", " ".repeat(indent), field_line(&line.runs)));
            }
            LineKind::More => {
                let depth = line.depth.min(columns.len() - 1);
                columns.truncate(depth + 1);
                if previous != LineKind::Blank {
                    if let Some(last) = out.last_mut() {
                        last.push('\\');
                    }
                }
                let at = columns.get(depth).copied().unwrap_or(0);
                out.push(format!("{}{}", " ".repeat(at), field_line(&line.runs)));
            }
            LineKind::Text => {
                if previous == LineKind::More || item(previous) {
                    out.push(String::new());
                } else if previous == LineKind::Text {
                    if let Some(last) = out.last_mut() {
                        last.push('\\');
                    }
                }
                columns.clear();
                out.push(field_line(&line.runs));
            }
        }
        previous = kind;
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out.join("\n")
}

/// One line's runs as CommonMark inline text (0.1's `_field_line`): spaces at its ends
/// dropped, a marker at its start escaped, `|` escaped, a line that would underline a heading
/// escaped.
fn field_line(runs: &[Run]) -> String {
    let mut runs = merge(runs.iter().cloned());
    if let Some(first) = runs.first_mut() {
        first.text = first.text.trim_start_matches([' ', '\t']).to_owned();
    }
    let mut runs = merge(runs);
    if let Some(last) = runs.last_mut() {
        last.text = last.text.trim_end_matches([' ', '\t']).to_owned();
    }
    let runs = merge(runs);
    let text = inline_markdown(&runs, true).replace('|', "\\|");
    if underlines(&text) {
        format!("\\{text}")
    } else {
        text
    }
}

/// Whether `text` is a heading's underline or a thematic break to CommonMark (0.1's
/// `_UNDERLINE`, `(?:=+|-+)[ \t]*`, the whole text).
fn underlines(text: &str) -> bool {
    let body = text.trim_end_matches([' ', '\t']);
    !body.is_empty() && (body.chars().all(|c| c == '=') || body.chars().all(|c| c == '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_shown_in_a_cell() {
        let bold = Run {
            text: "b".into(),
            bold: true,
            ..Run::default()
        };
        assert_eq!(
            cell_markdown(&[Run::plain("\u{2022} a\n    1. x\n       y\n"), bold]),
            "- a\n  1. x\n     y\n**b**"
        );
        assert_eq!(cell_markdown(&[Run::plain("**")]), "\\*\\*");
        assert_eq!(cell_markdown(&[Run::plain("3. x")]), "3. x");
    }

    #[test]
    fn a_cell_as_a_document_field() {
        let bold = Run {
            text: "b".into(),
            bold: true,
            ..Run::default()
        };
        assert_eq!(field_markdown(&[Run::plain("plain text")]), None);
        assert_eq!(
            field_markdown(&[Run::plain("a "), bold.clone()]).as_deref(),
            Some("a **b**")
        );
        assert_eq!(
            field_markdown(&[Run::plain(
                "Intro\n\u{2022} one\n\t\u{25e6} two\n  more\n1. x\n3. y\n---"
            )])
            .as_deref(),
            Some("Intro\n\n- one\n  - two\\\n  more\n1. x\n\n3\\. y\\\n\\---")
        );
        assert!(could_list("- a") && could_list("x\ny") && !could_list("-a") && !could_list("- "));
    }
}
