//! Owns: a cell's text as Markdown, as xlsx-agent 0.1 gives it ([`cell_markdown`],
//! `xlsx_agent.markdown`): ooxml-edit's subset (`ooxml_markdown::runs`), read line by line;
//! the lines a cell shows as list items -- a line of U+2022 BULLET and a space (`- `), or of a number, `.`
//! or `)` and a space (a numbered item), [`INDENT`] spaces further in for each level, none
//! of the marker formatted -- given as those items, a line indented as far as an item's text
//! a further line of it; what Markdown cannot hold so written as text lines of the same
//! characters.
//!
//! Must not: read a workbook (the runs come read).

use ooxml_markdown::runs::{merge, plain, to_markdown, Line, LineKind, Run};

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
}
