//! Owns: `ppt_comments` as a deck serves it (pptx-agent 0.1's `tools/review.py` over
//! `edit/comments.py`): review comment threads on slides and shapes -- list, add, reply,
//! resolve, reopen, edit, delete, many at once in `items` -- in 0.1's words and replies; the
//! threads themselves through [`ooxml_slides::comments`]. A call's items make one deck step:
//! one refused leaves the deck as it was.
//!
//! The legacy comments PowerPoint shows are listed beside the threads, read only, and a call
//! that would change one is refused with the way to add a thread beside it (decision
//! ppt-legacy-comments-listed-2026-12-09).
//!
//! Must not: change a comment but through ooxml-slides, or the deck but through the editor the
//! call is handed.

use crate::args::{Comments, CommentsAction, CommentsItem};
use crate::call::DeckCall;
use crate::checks::slide_id_of;
use crate::edit::{DeckEdit, Working};
use crate::place::slide_at;
use crate::read::read_slides::slide_numbers;
use crate::shapes::shape_at;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::{py_flat, py_space};
use ooxml_base::Cancel;
use ooxml_opc::name::rels_for;
use ooxml_slides::comments::{
    authors_parts, comments_part, legacy_part, locate, threads, with_reply, with_status, with_text, with_thread,
    without_comment, without_unused_authors, Located, ShapeAnchor, Thread, Writing,
};
use ooxml_slides::new_parts::default_language;
use ooxml_slides::{Deck, ShapeIndex, SlideEntry, SlidesError};
use ooxml_tools::news::News;
use ooxml_tools::paging::page_list;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{json, Map, Value};
use std::sync::{Mutex, PoisonError};

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-slides:review";
/// How many addresses a refusal lists.
const OPTIONS: usize = 50;

fn internal(error: &SlidesError) -> ToolError {
    ToolError::internal(error.to_string(), WHERE)
}

/// `ppt_comments list`: the threads on the deck, or on some slides, a page at a time.
///
/// # Errors
/// A slide that is not there, or a cursor no page gave.
pub fn list(args: &Comments, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    let deck = call.deck;
    let slides: Vec<SlideEntry> = match args.slides.as_deref() {
        Some(items) if !items.is_empty() => slide_numbers(deck, items)?
            .into_iter()
            .filter_map(|n| deck.slides().get(n - 1).cloned())
            .collect(),
        _ => deck.slides().to_vec(),
    };
    let open_only = args.open_only.unwrap_or(false);
    let listed: Vec<Value> = threads(deck.package(), deck.presentation(), &slides)
        .map_err(|e| internal(&e))?
        .iter()
        .filter(|t| !(open_only && t.done))
        .map(thread_json)
        .collect();
    let mut first = call.arguments.clone();
    first.remove("cursor");
    let retry = TryCall {
        tool: call.tool.to_owned(),
        arguments: first,
        fill: Vec::new(),
    };
    let (shown, total, next) = page_list(&listed, args.cursor.as_deref(), call.limits.list_items, retry)?;
    let mut done = Done::new(format!("{total} thread(s)"));
    done.data = Some(Value::Array(shown).into());
    done.next_cursor = next;
    done.total = Some(total as u64);
    Ok(done)
}

/// `text`'s words joined by single spaces, cut to `limit` characters with `…`.
fn short(text: &str, limit: usize) -> String {
    let flat = py_flat(text);
    if flat.chars().count() <= limit {
        return flat;
    }
    let mut out: String = flat.chars().take(limit - 1).collect();
    out.push('…');
    out
}

/// A thread as `list` gives it (0.1's `thread_json`); a legacy comment says so, with its date.
fn thread_json(thread: &Thread) -> Value {
    let mut data = Map::new();
    data.insert("id".into(), Value::from(thread.address.as_str()));
    data.insert("on".into(), Value::from(thread.target()));
    data.insert("author".into(), Value::from(thread.author.as_str()));
    data.insert("done".into(), Value::from(thread.done));
    data.insert("text".into(), Value::from(short(&thread.text, 300)));
    if !thread.replies.is_empty() {
        let replies = thread
            .replies
            .iter()
            .map(|r| {
                json!({"id": format!("c:{}", r.id.trim_matches(['{', '}']).chars().take(8).collect::<String>()),
                       "author": r.author, "text": short(&r.text, 200)})
            })
            .collect();
        data.insert("replies".into(), Value::Array(replies));
    }
    if thread.legacy {
        if !thread.created.is_empty() {
            data.insert("created".into(), Value::from(thread.created.as_str()));
        }
        data.insert("legacy".into(), Value::from(true));
    }
    Value::Object(data)
}

/// What a call's edit keeps of it: its tool, deck and arguments (the ways out repeat them), its
/// date and language.
struct Asked<'a> {
    tool: &'a str,
    doc: &'a str,
    arguments: &'a Map<String, Value>,
    date: &'a str,
    language: &'a str,
}

/// `ppt_comments` add, reply, resolve, reopen, edit or delete.
#[must_use]
pub fn comments(args: &Comments, call: &DeckCall<'_>) -> ToolResult {
    let asked = Asked {
        tool: call.tool,
        doc: call.doc,
        arguments: call.arguments,
        date: call.date,
        language: call.language,
    };
    let call_editor = call.editor();
    let call = &asked;
    let action = args.action.as_str();
    let Some(items) = args.items.as_deref() else {
        let error = ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{action} needs items"),
            WayOut::call(match args.action {
                CommentsAction::Add => retry_with(call, "items[0].target", Value::from("s:256")),
                _ => retry_with(call, "items[0].comment", Value::from("c:3F2A9C1B")),
            }),
        );
        return ToolResult::failed(error.at("items"));
    };
    if items.is_empty() {
        return ToolResult::nothing_given("changed", "items");
    }
    let editor = match call_editor {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    match edited(args, items, call, editor) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

fn edited(
    args: &Comments,
    items: &[CommentsItem],
    call: &Asked<'_>,
    editor: &dyn crate::edit::DeckEditor,
) -> Result<Done, ToolError> {
    let edit = CommentEditing {
        args,
        items,
        call,
        made: Mutex::new(Made::default()),
    };
    editor.run(&edit)?;
    let made = edit.made.into_inner().unwrap_or_else(PoisonError::into_inner);
    let mut done = Done::new(format!("{}: {} comment(s)", args.action.as_str(), items.len()));
    // (a thread named by one of its replies)
    let named = |id: &String| items.iter().any(|item| item.comment.as_ref() == Some(id));
    let changed = made.changed.iter().filter(|id| !named(id)).cloned().collect();
    done.news = Some(
        News {
            changed,
            ..News::made(&made.created)
        }
        .into(),
    );
    done.created = made.created;
    done.changed = made.changed;
    done.removed = made.removed;
    done.refs = made.refs;
    Ok(done)
}

/// What a call's items made, changed and removed, and the refs they named; the slides whose
/// extensions they read (where a thread goes, or whose threads change), and the shapes threads
/// go on (part, local id).
#[derive(Debug, Default)]
struct Made {
    created: Vec<String>,
    changed: Vec<String>,
    removed: Vec<String>,
    refs: Vec<(String, String)>,
    slides: Vec<String>,
    shapes: Vec<(String, String)>,
}

/// One `ppt_comments` call's edit, made on the version it runs on.
struct CommentEditing<'a> {
    args: &'a Comments,
    items: &'a [CommentsItem],
    call: &'a Asked<'a>,
    made: Mutex<Made>,
}

impl DeckEdit for CommentEditing<'_> {
    /// A slide is read by its extensions (its creation id, its comments' extension) and the
    /// shape a thread goes on (phase 4 CF-D3): another writer's or editor's change of its
    /// other shapes is not in the way.
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let deck = working.deck().clone();
        let presentation = deck.presentation().to_owned();
        let slides = deck.slides().to_vec();
        // the comments read: the authors, and each slide's comments, found by its
        // relationships (the slides themselves as each item reads them, below)
        let package = deck.package();
        working.depends_on(&rels_for(&presentation));
        for part in authors_parts(package, &presentation).map_err(|e| internal(&e))? {
            working.depends_on(&part);
        }
        for slide in &slides {
            working.depends_on(&rels_for(&slide.part));
            let parts = [comments_part(package, &slide.part), legacy_part(package, &slide.part)];
            for part in parts {
                if let Some(part) = part.map_err(|e| internal(&e))? {
                    working.depends_on(&part);
                }
            }
        }
        let mut package = working.package_now()?;
        let language = default_language(&package, &presentation, Some(self.call.language));
        let mut made = Made::default();
        let on = Doing {
            deck: &deck,
            presentation: &presentation,
            slides: &slides,
            language: &language,
            call: self.call,
        };
        for (index, item) in self.items.iter().enumerate() {
            package = on.item(&package, self.args, item, index, &mut made)?;
        }
        for slide in &made.slides {
            working.reads_members(slide);
        }
        for (part, local) in &made.shapes {
            working.reads_shape(part, local);
        }
        if made.removed.is_empty() {
            working.adopt(&package)?;
        } else {
            // the authors no comment names any more go with the last of theirs (round 61)
            let tidied = without_unused_authors(&package, &presentation, &slides).map_err(|e| internal(&e))?;
            working.adopt_released(&tidied)?;
        }
        *self.made.lock().unwrap_or_else(PoisonError::into_inner) = made;
        Ok(Value::Null)
    }
}

/// What every item of a call works with.
struct Doing<'a> {
    deck: &'a Deck,
    presentation: &'a str,
    slides: &'a [SlideEntry],
    language: &'a str,
    call: &'a Asked<'a>,
}

impl Doing<'_> {
    /// `package` with item `at`'s thread added (`add`).
    fn add(
        &self,
        package: &ooxml_opc::Package,
        args: &Comments,
        item: &CommentsItem,
        at: &str,
        made: &mut Made,
    ) -> Result<ooxml_opc::Package, ToolError> {
        let target = need(self.call, item.target.as_deref(), &format!("{at}.target"), "s:256")?;
        let text = need(
            self.call,
            item.text.as_deref(),
            &format!("{at}.text"),
            "Is this the Q3 figure?",
        )?;
        let (slide, shape) = self.target(target, &format!("{at}.target"))?;
        let author = need(self.call, args.author.as_deref(), "author", "Dana Reviewer")?;
        checked(self.call, text, "a comment needs text", &format!("{at}.text"))?;
        checked(self.call, author, "a comment needs an author", "author")?;
        let (after, id) = with_thread(
            package,
            self.presentation,
            self.slides,
            &slide,
            shape.as_ref(),
            text,
            self.writing(author),
        )
        .map_err(|e| internal(&e))?;
        let address = address_of(&id);
        made.created.push(address.clone());
        if let Some(name) = item.ref_.as_deref().filter(|r| !r.is_empty()) {
            made.refs.push((name.to_owned(), address));
        }
        made.slides.push(slide.part.clone());
        if let Some((_, local)) = shape.as_ref().and_then(|s| s.address.split_once('.')) {
            made.shapes.push((slide.part.clone(), local.to_owned()));
        }
        Ok(after)
    }

    /// `package` with one item done.
    fn item(
        &self,
        package: &ooxml_opc::Package,
        args: &Comments,
        item: &CommentsItem,
        index: usize,
        made: &mut Made,
    ) -> Result<ooxml_opc::Package, ToolError> {
        let at = format!("items[{index}]");
        if args.action == CommentsAction::Add {
            return self.add(package, args, item, &at, made);
        }
        let identifier = need(
            self.call,
            item.comment.as_deref(),
            &format!("{at}.comment"),
            "c:3F2A9C1B",
        )?;
        let located = self.comment(package, identifier, &format!("{at}.comment"))?;
        made.slides.push(located.slide.part.clone());
        Ok(match args.action {
            CommentsAction::Reply => {
                let text = need(self.call, item.text.as_deref(), &format!("{at}.text"), "Done.")?;
                let author = need(self.call, args.author.as_deref(), "author", "Sam Author")?;
                checked(self.call, text, "a reply needs text", &format!("{at}.text"))?;
                checked(self.call, author, "a reply needs an author", "author")?;
                let (mut after, id) = with_reply(
                    package,
                    self.presentation,
                    self.slides,
                    &located,
                    text,
                    self.writing(author),
                )
                .map_err(|e| internal(&e))?;
                let address = address_of(&id);
                made.created.push(address.clone());
                if let Some(name) = item.ref_.as_deref().filter(|r| !r.is_empty()) {
                    made.refs.push((name.to_owned(), address));
                }
                if item.resolve == Some(true) {
                    after = with_status(&after, &located, true).map_err(|e| internal(&e))?;
                    made.changed.push(identifier.to_owned());
                }
                after
            }
            CommentsAction::Resolve | CommentsAction::Reopen => {
                let resolved = args.action == CommentsAction::Resolve;
                made.changed.push(address_of(&located.thread));
                with_status(package, &located, resolved).map_err(|e| internal(&e))?
            }
            CommentsAction::Edit => {
                let text = need(
                    self.call,
                    item.text.as_deref(),
                    &format!("{at}.text"),
                    "Is this the audited figure?",
                )?;
                checked(self.call, text, "a comment needs text", &format!("{at}.text"))?;
                made.changed.push(identifier.to_owned());
                with_text(package, &located, text, self.language).map_err(|e| internal(&e))?
            }
            _ => {
                made.removed.push(identifier.to_owned());
                without_comment(package, &located).map_err(|e| internal(&e))?
            }
        })
    }

    fn writing<'w>(&'w self, author: &'w str) -> Writing<'w> {
        Writing {
            author,
            created: self.call.date,
            language: self.language,
        }
    }

    /// The slide, and the shape, a new thread goes on (0.1's `_target`).
    fn target(&self, target: &str, field: &str) -> Result<(SlideEntry, Option<ShapeAnchor>), ToolError> {
        let text = target;
        if text.starts_with("s:") || (!text.is_empty() && text.chars().all(|c| c.is_ascii_digit())) {
            return Ok((slide_at(self.deck, text, field)?.clone(), None));
        }
        if slide_id_of(text).is_none() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{} is not a slide or shape address", repr_str(target)),
                WayOut::call(retry_with(self.call, field, Value::from("s:256"))),
            )
            .at(field));
        }
        let found = shape_at(self.deck, text, field)?;
        let address = format!("{}.{}", found.sheet, found.local);
        let slide = self
            .deck
            .slides()
            .iter()
            .find(|s| s.part == found.part)
            .cloned()
            .ok_or_else(|| ToolError::internal(format!("{address} is on no slide"), WHERE))?;
        let element = found
            .element(self.deck)
            .ok_or_else(|| ToolError::internal(format!("{address} is not there"), WHERE))?;
        let cnv_id = self.deck.package().tree(&found.part).ok().flatten().and_then(|tree| {
            ShapeIndex::of_part(tree.root())
                .find(&found.local)
                .and_then(|s| s.cnv_id.clone())
        });
        let anchor = ShapeAnchor::of(&element, &address, cnv_id.as_deref()).ok_or_else(|| {
            ToolError::refusal(
                Refusal::InvalidArguments,
                format!(
                    "cannot anchor a comment to {address} ({}): it has no drawing-element id; comment on its slide instead",
                    ooxml_xml::view::local(&element)
                ),
                WayOut::call(retry_with(self.call, field, Value::from(format!("s:{}", slide.id)))),
            )
        })?;
        Ok((slide, Some(anchor)))
    }

    /// The modern comment `identifier` names (0.1's `_comment`): refused where there is
    /// none, or where it names a legacy comment.
    fn comment(&self, package: &ooxml_opc::Package, identifier: &str, field: &str) -> Result<Located, ToolError> {
        if let Some(found) = locate(package, self.slides, identifier).map_err(|e| internal(&e))? {
            return Ok(found);
        }
        let listed = threads(package, self.presentation, self.slides).map_err(|e| internal(&e))?;
        let wanted = identifier.trim();
        let wanted = wanted.strip_prefix("c:").unwrap_or(wanted);
        if let Some(legacy) = listed
            .iter()
            .find(|t| t.legacy && t.address.get(2..).is_some_and(|a| a.eq_ignore_ascii_case(wanted)))
        {
            let mut arguments = Map::new();
            arguments.insert("doc".into(), Value::from(self.call.doc));
            arguments.insert("action".into(), Value::from("add"));
            arguments.insert("author".into(), Value::from("Dana Reviewer"));
            arguments.insert(
                "items".into(),
                json!([{"target": format!("s:{}", legacy.slide_id), "text": "…"}]),
            );
            let add = TryCall {
                tool: self.call.tool.to_owned(),
                arguments,
                fill: vec!["author".into(), "items[0].text".into()],
            };
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!(
                    "{} is a legacy comment: PowerPoint shows it but ppt_comments changes modern comments only; add a thread beside it",
                    legacy.address
                ),
                WayOut::call(add),
            )
            .at(field));
        }
        let options: Vec<Value> = listed
            .iter()
            .filter(|t| !t.legacy)
            .take(OPTIONS)
            .map(|t| Value::from(t.address.as_str()))
            .collect();
        let way_out = WayOut::options(options)
            .unwrap_or_else(|| WayOut::call(retry_with(self.call, "action", Value::from("list"))));
        Err(ToolError::refusal(
            Refusal::NotFound,
            format!("no comment {}", repr_str(identifier)),
            way_out,
        )
        .at(field))
    }
}

/// `c:` and a GUID's first eight hex digits.
fn address_of(id: &str) -> String {
    format!("c:{}", id.trim_matches(['{', '}']).chars().take(8).collect::<String>())
}

/// `value`, refused at `field` where it is missing or empty (0.1's `_need`).
fn need<'v>(call: &Asked<'_>, value: Option<&'v str>, field: &str, example: &str) -> Result<&'v str, ToolError> {
    match value {
        Some(value) if !value.is_empty() => Ok(value),
        _ => Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{field} is required for this action"),
            WayOut::call(retry_with(call, field, Value::from(example))),
        )
        .at(field)),
    }
}

/// `value`, refused (in the library's words, at no field) where it is only white space.
fn checked(call: &Asked<'_>, value: &str, message: &str, fill: &str) -> Result<(), ToolError> {
    if value.trim_matches(py_space).is_empty() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            message,
            WayOut::call(retry_with(call, fill, Value::from("…"))),
        ));
    }
    Ok(())
}

/// The call again with `path` (`author`, `items[0].text`) set to `example`, to fill in.
fn retry_with(call: &Asked<'_>, path: &str, example: Value) -> TryCall {
    let mut arguments = call.arguments.clone();
    match path.split_once('.') {
        Some((list, key)) => {
            let index: usize = list
                .trim_start_matches("items[")
                .trim_end_matches(']')
                .parse()
                .unwrap_or_default();
            let items = arguments.entry("items").or_insert_with(|| Value::Array(Vec::new()));
            if let Value::Array(items) = items {
                while items.len() <= index {
                    items.push(Value::Object(Map::new()));
                }
                if let Some(Value::Object(item)) = items.get_mut(index) {
                    item.insert(key.to_owned(), example);
                }
            }
        }
        None => {
            arguments.insert(path.to_owned(), example);
        }
    }
    TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill: vec![path.to_owned()],
    }
}

#[cfg(test)]
mod tests;
