//! Owns: the shared `replace_text`'s deck handler ([`replace_text`]), as pptx-agent 0.1.27's:
//! the matches of a text as written (or of a Python regular expression, `ooxml_tools::pyre`,
//! each replacement its template expanded) in the deck's text blocks -- the slides'
//! (`stories` body, the default, narrowed by `slides`), the layouts', the masters' or all;
//! refused when there are none (naming the layouts or masters that have it, where the call
//! leaves them out) or, expecting one, several (each block listed with its context); each
//! block's matches replaced in its shape, table cell or speaker notes ([`super::rewrite`]:
//! each in the format of its first character, every other character as it was), as one step; values written by reference into `replace` kept on each shape where they land,
//! a shape's kept values followed (`super::facts`), and a table's source record dropping the
//! columns written; the reply as 0.1's (`count`, the blocks changed, a
//! warning when nothing matched here but a layout or master has it).
//!
//! A match in a SmartArt node is replaced there (round 61), as `edit_smartart` sets a node's
//! text: the data model written, the cached drawing patched (PowerPoint draws it again).
//!
//! Must not: write the deck but through the editor it is handed, or search a version but the
//! one its edit runs on.

use super::cells::cell_step;
use super::facts::{forget_cells, replaced_at, Spot};
use super::holder::Place;
use super::{notes_made, notes_text, resolve, rewrite, text_address, told, Found};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::read::find_text::{context, literal_matches};
use crate::read::markdown::escape_warning;
use crate::read::outline::{text_blocks, Scope, TextBlock};
use crate::read::read_slides::slide_numbers;
use crate::smartart::set_node_text;
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::text_edit::{NewText, Replacement};
use ooxml_slides::new_parts::default_language;
use ooxml_slides::Deck;
use ooxml_tools::pyre::PyRegex;
use ooxml_tools::written::Written;
use ooxml_tools::{Done, IntOrStr, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_tools_shared::{Expect, ReplaceStories, ReplaceText};
use serde_json::{Map, Value};

/// The tool, as its refusals name it.
const TOOL: &str = "replace_text";
/// Blocks an ambiguous refusal lists.
const LISTED: usize = 50;
/// Layouts and masters a refusal or warning names.
const ELSEWHERE: usize = 5;

/// `replace_text` on a deck.
#[must_use]
pub fn replace_text(args: &ReplaceText, call: &DeckCall<'_>) -> ToolResult {
    run(args, call).unwrap_or_else(ToolResult::failed)
}

fn run(args: &ReplaceText, call: &DeckCall<'_>) -> Result<ToolResult, ToolError> {
    if args.range.is_some() {
        let way_out = WayOut::names(["slides"]).unwrap_or_else(|| WayOut::one(Value::from("slides")));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "range is for documents; a deck takes slides",
            way_out,
        )
        .at("range"));
    }
    if args.find.is_empty() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "find is empty: give the text to replace",
            WayOut::call(find_call(args)),
        )
        .at("find"));
    }
    let pattern = Pattern::of(args)?;
    let (scope, named) = match args.stories {
        None | Some(ReplaceStories::Body) => (Scope::Slides, "body"),
        Some(ReplaceStories::Layouts) => (Scope::Layouts, "layouts"),
        Some(ReplaceStories::Masters) => (Scope::Masters, "masters"),
        Some(ReplaceStories::All) => (Scope::All, "all"),
    };
    if matches!(scope, Scope::Layouts | Scope::Masters) && args.slides.is_some() {
        let mut without = args.clone();
        without.slides = None;
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("slides narrows the slides; stories={named} searches no slides"),
            WayOut::call(replace_call(&without)),
        )
        .at("slides"));
    }
    let written: Vec<&Written> = call.written.iter().filter(|w| w.field == "replace").collect();
    let edit = ReplaceEdit {
        args,
        pattern: &pattern,
        scope,
        language: call.language,
        written: &written,
    };
    let edited = call.editor()?.run(&edit)?;
    let replaced = Replaced::from_out(&edited.out);
    let mut done = Done::new(format!(
        "Replaced {} occurrence(s) in {} place(s)",
        replaced.count,
        replaced.changed.len()
    ));
    let mut data = Map::new();
    data.insert("count".into(), Value::from(replaced.count));
    done.data = Some(Value::Object(data).into());
    done.changed = replaced.changed;
    done.warnings = replaced.warnings;
    Ok(ToolResult::done(done))
}

/// What is looked for: the text as written, or a Python regular expression.
enum Pattern {
    Literal(Vec<char>),
    Regex(PyRegex),
}

impl Pattern {
    /// The call's pattern (0.1's `_pattern`).
    fn of(args: &ReplaceText) -> Result<Pattern, ToolError> {
        match args.regex {
            Some(true) => PyRegex::new(&args.find, false)
                .map(Pattern::Regex)
                .map_err(|why| regex_refusal(args, &why.why, "regex")),
            _ => Ok(Pattern::Literal(args.find.chars().collect())),
        }
    }

    /// Where it matches in `text`, in characters, left to right and not overlapping, the
    /// empty matches left out.
    fn spans(&self, args: &ReplaceText, text: &str) -> Result<Vec<(usize, usize)>, ToolError> {
        let found = self.matches(args, text)?;
        Ok(found.into_iter().filter(|(start, end)| end > start).collect())
    }

    /// Every match in `text` (`finditer`), in characters, the empty ones too.
    fn matches(&self, args: &ReplaceText, text: &str) -> Result<Vec<(usize, usize)>, ToolError> {
        Ok(match self {
            Pattern::Literal(needle) => literal_matches(&text.chars().collect::<Vec<_>>(), needle),
            Pattern::Regex(regex) => regex.find(text).map_err(|why| regex_refusal(args, &why.why, "regex"))?,
        })
    }

    /// Every match in `text`, in characters, and what `replace` puts there (a regular expression's
    /// template expanded per match, as `re.sub`; a text's own, as `str.replace`).
    fn edits(&self, args: &ReplaceText, text: &str) -> Result<Vec<Replacement>, ToolError> {
        let found: Vec<(usize, usize, String)> = match self {
            Pattern::Literal(_) => {
                let matches = self.matches(args, text)?.into_iter();
                matches.map(|(start, end)| (start, end, args.replace.clone())).collect()
            }
            Pattern::Regex(regex) => regex
                .find_expanded(text, &args.replace)
                .map_err(|why| regex_refusal(args, &why.why, "replace"))?,
        };
        let edit = |(start, end, with)| Replacement { at: start..end, with };
        Ok(found.into_iter().map(edit).collect())
    }
}

/// `text` with `edits` made.
fn edited(text: &str, edits: &[Replacement]) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    for edit in edits {
        out.extend(chars.get(at..edit.at.start).unwrap_or_default());
        out.push_str(&edit.with);
        at = edit.at.end;
    }
    out.extend(chars.get(at..).unwrap_or_default());
    out
}

/// The edit: the matches found on the version it runs on, each block holding one rewritten.
struct ReplaceEdit<'a> {
    args: &'a ReplaceText,
    pattern: &'a Pattern,
    scope: Scope,
    /// The language new text takes where the deck states none.
    language: &'a str,
    /// The values written into `replace` by reference.
    written: &'a [&'a Written],
}

/// A block rewritten: where, its matches replaced, its text then, and the values written by reference
/// in it (each with its offset there).
struct Rewrite<'w> {
    target: Target,
    edits: Vec<Replacement>,
    text: String,
    placed: Vec<(usize, &'w Written)>,
}

/// Where a match's block is written.
enum Target {
    /// A shape's text, or one of its table's cells.
    Shape(Found, Option<(usize, usize)>),
    /// A slide's speaker notes.
    Notes(u32),
    /// A SmartArt frame's node, numbered depth first from 0.
    Node(Found, usize),
}

impl DeckEdit for ReplaceEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let args = self.args;
        let deck = working.deck().clone();
        let chosen: Vec<usize> = match (&args.slides, self.scope) {
            (_, Scope::Layouts | Scope::Masters) => Vec::new(),
            (None, _) => (1..=deck.slides().len()).collect(),
            (Some(items), _) => slide_numbers(&deck, items)?,
        };
        let blocks = text_blocks(&deck, &chosen, self.scope).map_err(|e| ToolError::internal(e.to_string(), TOOL))?;
        let mut hits: Vec<(&TextBlock, Vec<(usize, usize)>)> = Vec::new();
        for block in &blocks {
            let spans = self.pattern.spans(args, &block.text)?;
            if !spans.is_empty() {
                hits.push((block, spans));
            }
        }
        let count: usize = hits.iter().map(|(_, spans)| spans.len()).sum();
        let elsewhere = || -> Result<Vec<String>, ToolError> {
            if self.scope == Scope::All {
                return Ok(Vec::new());
            }
            let templates =
                text_blocks(&deck, &[], Scope::All).map_err(|e| ToolError::internal(e.to_string(), TOOL))?;
            let mut out = Vec::new();
            for block in templates {
                if !self.pattern.spans(args, &block.text)?.is_empty() {
                    out.push(block.address);
                }
            }
            Ok(out)
        };
        if args.expect == Expect::One && count != 1 {
            return Err(if count == 0 {
                not_found(args, &elsewhere()?)
            } else {
                ambiguous(args, count, &hits)
            });
        }
        let mut targets = Vec::new();
        for (block, _) in &hits {
            let placed = if self.written.is_empty() {
                Vec::new()
            } else {
                let matches = self.pattern.matches(args, &block.text)?;
                let regex = matches!(self.pattern, Pattern::Regex(_));
                replaced_at(&matches, &args.replace, regex)
                    .into_iter()
                    .flat_map(|start| self.written.iter().map(move |w| (start + w.start, *w)))
                    .collect()
            };
            let edits = self.pattern.edits(args, &block.text)?;
            targets.push(Rewrite {
                target: target_of(&deck, block)?,
                text: edited(&block.text, &edits),
                edits,
                placed,
            });
        }
        let mut warnings = write_targets(working, &targets, self.language)?;
        if count == 0 {
            let others = elsewhere()?;
            if !others.is_empty() {
                warnings.push(format!(
                    "{} is on a layout or master too ({}): stories=all reaches it",
                    repr_str(&args.find),
                    first(&others)
                ));
            }
        }
        let replaced = Replaced {
            count,
            changed: hits.iter().map(|(block, _)| block.address.clone()).collect(),
            warnings,
        };
        Ok(replaced.to_out())
    }
}

/// Each block's new text written into its target, the values written by reference `placed`
/// in each kept on its shape, and the tables written dropping those columns from their
/// source records. The warnings for text written that holds the outline's Markdown, as 0.1
/// gives them (`escape_warning`).
///
/// # Errors
/// As the writers.
fn write_targets(working: &mut Working, targets: &[Rewrite<'_>], language: &str) -> Result<Vec<String>, ToolError> {
    let mut cells = Vec::new();
    let mut warnings = Vec::new();
    let mut told = Vec::new();
    for rewritten in targets {
        let text = &rewritten.text;
        let new = NewText::Replaced(text, &rewritten.edits);
        match &rewritten.target {
            Target::Shape(found, cell) => {
                let spot = Spot::of(found, *cell);
                let before = spot.text(working)?;
                let address = text_address(found, *cell);
                warnings.extend(escape_warning(text, before.as_deref().unwrap_or_default(), &address));
                let cell = cell.as_slice();
                let made = rewrite(working, Place::Shape { found, cells: cell }, &new)?;
                told.extend(made.told.into_iter().map(|t| (address.clone(), t)));
                spot.written(working, before.as_deref(), &rewritten.placed)?;
                cells.extend(cell.iter().map(|cell| (found, *cell)));
            }
            Target::Notes(slide) => {
                let old = notes_text(working, *slide)?;
                warnings.extend(escape_warning(text, &old, &format!("{slide}/notes")));
                // the notes take the values but keep no facts
                let part = notes_made(working, *slide, language)?;
                rewrite(working, Place::Notes(&part), &new)?;
            }
            Target::Node(found, node) => {
                // new text marked as edit_smartart marks it: the deck's language, else the call's
                let presentation = working.deck().presentation().to_owned();
                let marked = default_language(&working.package_now()?, &presentation, Some(language));
                set_node_text(working, found, *node, &new, &marked)?;
            }
        }
    }
    forget_cells(working, &cells)?;
    warnings.extend(told::said(&told));
    Ok(warnings)
}

/// Where `block` is written: its shape (checked as served) or cell, or its slide's notes.
///
/// # Errors
/// As [`resolve`].
fn target_of(deck: &Deck, block: &TextBlock) -> Result<Target, ToolError> {
    let (shape, cell) = match block.kind {
        "smartart" => {
            let (shape, node) = block
                .address
                .split_once("/node")
                .and_then(|(shape, n)| Some((shape, n.parse().ok()?)))
                .ok_or_else(|| ToolError::internal(format!("SmartArt node at {}", block.address), TOOL))?;
            return Ok(Target::Node(resolve(deck, shape, "find")?, node));
        }
        "notes" => {
            let slide = block
                .address
                .split_once('/')
                .and_then(|(id, _)| id.parse().ok())
                .ok_or_else(|| ToolError::internal(format!("notes at {}", block.address), TOOL))?;
            return Ok(Target::Notes(slide));
        }
        "cell" => match block.address.split_once('/') {
            Some((shape, step)) => (shape, cell_step(step)),
            None => (block.address.as_str(), None),
        },
        _ => (block.address.as_str(), None),
    };
    Ok(Target::Shape(resolve(deck, shape, "find")?, cell))
}

/// What the edit replaced, as it hands it to the handler.
struct Replaced {
    count: usize,
    changed: Vec<String>,
    warnings: Vec<String>,
}

impl Replaced {
    fn to_out(&self) -> Value {
        let mut out = Map::new();
        out.insert("count".into(), Value::from(self.count));
        out.insert("changed".into(), Value::from(self.changed.clone()));
        out.insert("warnings".into(), Value::from(self.warnings.clone()));
        Value::Object(out)
    }

    fn from_out(out: &Value) -> Replaced {
        let strings = |key: &str| -> Vec<String> {
            out.get(key)
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                .unwrap_or_default()
        };
        Replaced {
            count: out
                .get("count")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0),
            changed: strings("changed"),
            warnings: strings("warnings"),
        }
    }
}

/// The first few of `addresses`, comma-separated.
fn first(addresses: &[String]) -> String {
    addresses.iter().take(ELSEWHERE).cloned().collect::<Vec<_>>().join(", ")
}

/// Nothing matched where the call looked: the layouts or masters that have it named (with
/// `stories` as the way out), else the text is nowhere in the deck.
fn not_found(args: &ReplaceText, elsewhere: &[String]) -> ToolError {
    let find = repr_str(&args.find);
    if elsewhere.is_empty() {
        return ToolError::refusal(
            Refusal::NotFound,
            format!("{find} is not in the deck"),
            WayOut::call(find_call(args)),
        )
        .at("find");
    }
    ToolError::refusal(
        Refusal::NotFound,
        format!(
            "{find} is not on the slides but on a layout or master ({}): stories=all reaches it",
            first(elsewhere)
        ),
        WayOut::names(["all", "layouts", "masters"]).unwrap_or_else(|| WayOut::one(Value::from("all"))),
    )
    .at("stories")
}

/// More than one match where one was expected: each block that has one, with the context of
/// its first.
fn ambiguous(args: &ReplaceText, count: usize, hits: &[(&TextBlock, Vec<(usize, usize)>)]) -> ToolError {
    let options: Vec<String> = hits
        .iter()
        .take(LISTED)
        .map(|(block, spans)| {
            let text: Vec<char> = block.text.chars().collect();
            let (start, end) = spans.first().copied().unwrap_or((0, 0));
            format!("{}: {}", block.address, context(&text, start, end))
        })
        .collect();
    let message = format!(
        "{} occurs {count} times; expect=one needs exactly one: narrow it, or use expect=all",
        repr_str(&args.find)
    );
    let way_out = WayOut::names(options).unwrap_or_else(|| WayOut::call(find_call(args)));
    ToolError::refusal(Refusal::Ambiguous, message, way_out).at("find")
}

/// `regex` (or the template in `replace`, `field`) refused for `why`, with the call that
/// replaces the text as written.
fn regex_refusal(args: &ReplaceText, why: &str, field: &str) -> ToolError {
    let mut literal = args.clone();
    literal.regex = None;
    ToolError::refusal(
        Refusal::Refused,
        format!(
            "regex: this pattern is not matched here as Python matches it ({why}); replace the text as it is written"
        ),
        WayOut::call(replace_call(&literal)),
    )
    .at(field)
}

/// `replace_text` called with `args`.
fn replace_call(args: &ReplaceText) -> TryCall {
    let mut arguments = Map::new();
    arguments.insert("doc".into(), Value::from(args.doc.as_str()));
    arguments.insert("find".into(), Value::from(args.find.as_str()));
    arguments.insert("replace".into(), Value::from(args.replace.as_str()));
    arguments.insert(
        "expect".into(),
        Value::from(match args.expect {
            Expect::One => "one",
            Expect::All => "all",
        }),
    );
    if let Some(slides) = &args.slides {
        let items = slides
            .iter()
            .map(|item| match item {
                IntOrStr::Int(n) => Value::from(*n),
                IntOrStr::Str(s) => Value::from(s.as_str()),
            })
            .collect();
        arguments.insert("slides".into(), Value::Array(items));
    }
    if let Some(stories) = args.stories {
        let named = match stories {
            ReplaceStories::Body => "body",
            ReplaceStories::All => "all",
            ReplaceStories::Layouts => "layouts",
            ReplaceStories::Masters => "masters",
        };
        arguments.insert("stories".into(), Value::from(named));
    }
    if let Some(regex) = args.regex {
        arguments.insert("regex".into(), Value::from(regex));
    }
    TryCall {
        tool: TOOL.to_owned(),
        arguments,
        fill: Vec::new(),
    }
}

/// `find_text` for what the call looks for, in every story.
fn find_call(args: &ReplaceText) -> TryCall {
    let mut arguments = Map::new();
    arguments.insert("doc".into(), Value::from(args.doc.as_str()));
    arguments.insert("text".into(), Value::from(args.find.as_str()));
    arguments.insert("stories".into(), Value::from("all"));
    if let Some(regex) = args.regex {
        arguments.insert("regex".into(), Value::from(regex));
    }
    TryCall {
        tool: "find_text".to_owned(),
        arguments,
        fill: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
