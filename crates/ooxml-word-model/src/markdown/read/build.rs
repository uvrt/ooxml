//! Owns: records grouped into the Markdown model (docx-agent's `read.build` and
//! `markdown.project`): lists nested by level, quotes, code blocks, tables (GFM where GFM
//! can say them, HTML where it cannot), id comments, section breaks, text boxes, footnote
//! definitions; and which stories a read covers.
//!
//! Must not: read elements beyond the records, or render text.

use super::inline::one_line;
use super::{
    comment, comment_text, note_elements, Kind, ParagraphRecord, Reader, Reading, Record, Source, TableRecord,
};
use crate::address::Address;
use crate::docx::Docx;
use crate::ids::W;
use crate::markdown::model::{has_content, Block, Inline, ListBlock, Table};
use crate::markdown::select::{select, RangeError, Selected};
use crate::markdown::Stories;
use crate::view::View;

/// The model blocks `to_markdown` writes for `range` (`None`: the body) of `docx`, with
/// the id comments or (`ids` off) as plain Markdown.
///
/// # Errors
/// A [`RangeError`] when `range` names nothing.
pub fn project(
    docx: &Docx,
    range: Option<&Address>,
    view: View,
    stories: Stories,
    ids: bool,
) -> Result<Vec<Block>, RangeError> {
    let mut reader = Reader::new(docx, view);
    reader.ids = ids;
    let mut blocks = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    let notes = note_elements(docx);
    for selected in select(&mut reader, range)? {
        match selected {
            Selected::Notes(part) => labels.extend(notes.iter().filter(|n| n.0 == part).map(|n| n.1.clone())),
            Selected::Records { story, records, .. } => {
                if let Some(story) = story.filter(|_| ids) {
                    blocks.push(Block::Comment(format!("story: {story}")));
                }
                blocks.extend(build(&mut reader, &records, false));
                labels.extend(referenced(&records));
            }
        }
    }
    if stories == Stories::All {
        let mut every = Vec::new();
        for part in &docx.parts {
            if !has_story_content(part.root()) {
                continue;
            }
            let root = part.root();
            if root.name().is(Some(W), "hdr") || root.name().is(Some(W), "ftr") {
                let kind = if root.name().is(Some(W), "hdr") {
                    "header"
                } else {
                    "footer"
                };
                let records = reader.story(part);
                if ids {
                    blocks.push(Block::Comment(format!("story: {} ({kind})", part.story)));
                }
                blocks.extend(build(&mut reader, &records, false));
                labels.extend(referenced(&records));
            } else if root.name().is(Some(W), "footnotes") || root.name().is(Some(W), "endnotes") {
                every.push(part.part.clone());
            }
        }
        labels.extend(notes.iter().filter(|n| every.contains(&n.0)).map(|n| n.1.clone()));
    }
    let mut seen = std::collections::HashSet::new();
    labels.retain(|l| seen.insert(l.clone()));
    blocks.extend(note_definitions(&mut reader, labels));
    Ok(blocks)
}

/// Whether a story holds anything a reader sees.
pub(crate) fn has_story_content(root: &ooxml_xml::Element) -> bool {
    if root.name().is(Some(W), "footnotes") || root.name().is(Some(W), "endnotes") {
        return root
            .child_elements()
            .any(|n| matches!(n.attribute(Some(W), "type"), None | Some("normal")));
    }
    let mut stack: Vec<&ooxml_xml::Element> = vec![root];
    while let Some(e) = stack.pop() {
        for c in e.child_elements() {
            let n = c.name();
            if n.is(Some(W), "t") && !crate::docx::text::leading_text(c).trim().is_empty() {
                return true;
            }
            if ["drawing", "pict", "fldChar", "fldSimple", "commentReference"]
                .iter()
                .any(|l| n.is(Some(W), l))
            {
                return true;
            }
            stack.push(c);
        }
    }
    false
}

pub(crate) fn referenced(records: &[Record]) -> Vec<String> {
    let mut out = Vec::new();
    for record in records {
        match record {
            Record::Paragraph(p) => out.extend(p.notes.iter().cloned()),
            Record::Table(t) => {
                for cell in t.rows.iter().flatten() {
                    out.extend(referenced(&cell.records));
                }
            }
            Record::Marker(_) => {}
        }
    }
    out
}

pub(crate) fn note_definitions(reader: &mut Reader<'_>, labels: Vec<String>) -> Vec<Block> {
    let notes = note_elements(reader.docx());
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut queue: std::collections::VecDeque<String> = labels.into();
    while let Some(label) = queue.pop_front() {
        let Some((part, _, element)) = notes.iter().find(|n| n.1 == label) else {
            continue;
        };
        if !seen.insert(label.clone()) {
            continue;
        }
        let (blocks, records) = note_blocks(reader, part, element);
        out.push(Block::Footnote(label, blocks));
        queue.extend(referenced(&records));
    }
    out
}

/// A note's blocks (its reference mark's space dropped from its first paragraph), with its
/// records.
pub(crate) fn note_blocks<S: Source>(
    reader: &mut Reading<S>,
    part: &str,
    note: &super::Placed,
) -> (Vec<Block>, Vec<Record>) {
    let mut records = reader.container(part, note);
    for record in &mut records {
        if let Record::Paragraph(p) = record {
            drop_note_mark(p);
        }
    }
    (build(reader, &records, true), records)
}

fn drop_note_mark(record: &mut ParagraphRecord) {
    if let Some(Inline::Text { text, .. }) = record.inline.first_mut() {
        *text = text.trim_start_matches(' ').to_owned();
        if text.is_empty() {
            record.inline.remove(0);
        }
    }
}

/// The model blocks for one container's records.
pub fn build<S: Source>(reader: &mut Reading<S>, records: &[Record], trailing: bool) -> Vec<Block> {
    build_after(reader, records, trailing, &mut None)
}

/// [`build`] of records that go on from blocks built before them: `last_top` is the last
/// block before them (comments passed over) where it is a list, numbered and alternate,
/// which a list starting them follows; it becomes the last of these blocks' where they
/// hold one but comments.
pub(crate) fn build_after<S: Source>(
    reader: &mut Reading<S>,
    records: &[Record],
    trailing: bool,
    last_top: &mut Option<(bool, bool)>,
) -> Vec<Block> {
    let mut out = Vec::new();
    let mut k = 0;
    while let Some(record) = records.get(k) {
        let run = |kinds: &[Kind]| {
            records
                .get(k..)
                .unwrap_or(&[])
                .iter()
                .take_while(|r| matches!(r, Record::Paragraph(p) if kinds.contains(&p.kind)))
                .filter_map(|r| {
                    if let Record::Paragraph(p) = r {
                        Some(p.as_ref().clone())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        match record {
            Record::Paragraph(p) if matches!(p.kind, Kind::Bullet | Kind::Ordered) => {
                let group = run(&[Kind::Bullet, Kind::Ordered]);
                k += group.len();
                let lists = lists(reader, &group, &out, *last_top);
                out.extend(lists);
                continue;
            }
            Record::Paragraph(p) if p.kind == Kind::Quote => {
                let mut group = run(&[Kind::Quote]);
                k += group.len();
                let inner: Vec<Block> = group
                    .iter_mut()
                    .flat_map(|r| paragraph_blocks(reader, r, false))
                    .collect();
                out.push(Block::Quote(inner));
                out.extend(after(&group, reader.ids));
                continue;
            }
            Record::Paragraph(p) if p.kind == Kind::Code => {
                let group = run(&[Kind::Code]);
                k += group.len();
                if reader.ids {
                    out.push(Block::Comment(group.iter().map(label).collect::<Vec<_>>().join(" ")));
                }
                out.push(Block::Code(group.iter().map(|r| code_text(r) + "\n").collect()));
                out.extend(after(&group, reader.ids));
                continue;
            }
            Record::Paragraph(p) => {
                let mut p = p.as_ref().clone();
                out.extend(paragraph_blocks(reader, &mut p, trailing));
                out.extend(after(std::slice::from_ref(&p), reader.ids));
            }
            Record::Table(t) => out.extend(table(reader, t)),
            Record::Marker(m) if !reader.ids => {}
            Record::Marker(m) => {
                if m.begin {
                    let mut words = vec![m.id.clone(), m.kind.to_owned()];
                    words.extend(m.tag.as_deref().map(|t| format!("tag: {}", one_line(t, 120))));
                    words.extend(m.alias.as_deref().map(|a| format!("title: {}", one_line(a, 120))));
                    words.retain(|w| !w.is_empty());
                    out.push(Block::Comment(comment_text(&words.join(" "))));
                } else {
                    out.push(Block::Comment(format!("/{}", m.id)));
                }
            }
        }
        k += 1;
    }
    if let Some(last) = out.iter().rev().find(|b| !matches!(b, Block::Comment(_))) {
        *last_top = match last {
            Block::List(list) => Some((list.ordered, list.alternate)),
            _ => None,
        };
    }
    out
}

/// A heading whose text starts with a typed number.
fn typed_number(text: &str) -> bool {
    let rest = text.trim_start();
    let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let after = if digits > 0 {
        let mut r = rest.get(digits..).unwrap_or("");
        while let Some(more) = r.strip_prefix('.') {
            let n = more.find(|c: char| !c.is_ascii_digit()).unwrap_or(more.len());
            if n == 0 {
                break;
            }
            r = more.get(n..).unwrap_or("");
        }
        Some(r.strip_prefix('.').unwrap_or(r))
    } else {
        let roman = rest.find(|c: char| !"IVXLC".contains(c)).unwrap_or(rest.len());
        let letter = rest.chars().next().is_some_and(|c| c.is_ascii_uppercase());
        if roman > 0 && rest.get(roman..).is_some_and(|r| r.starts_with('.')) {
            rest.get(roman + 1..)
        } else if letter && rest.get(1..).is_some_and(|r| r.starts_with('.')) {
            rest.get(2..)
        } else {
            None
        }
    };
    after.and_then(|r| r.chars().next()).is_some_and(char::is_whitespace)
}

/// What a paragraph's id comment says.
fn label(record: &ParagraphRecord) -> String {
    let mut words = vec![record.id.clone()];
    if !record.joins.is_empty() {
        words.push(format!("joins {}", record.joins.join(" ")));
    }
    if record.unknown_style {
        if let Some(name) = record.style_name.as_deref().filter(|n| !n.is_empty()) {
            words.push(format!("style: {}", comment_text(name)));
        }
    }
    if record.kind == Kind::Heading && record.level > 6 {
        words.push(format!("level {}", record.level));
    }
    if record.kind == Kind::Heading {
        if record.label.as_deref().is_some_and(|l| !l.is_empty()) {
            words.push("numbered: list".to_owned());
        } else if typed_number(&record.text) {
            words.push("numbered: text".to_owned());
        }
    }
    words.extend(record.changes.iter().cloned());
    words.extend(record.hoisted.iter().cloned());
    words.join(" ")
}

/// Comments at the start of the line moved into the paragraph's own comment.
fn hoist(record: &mut ParagraphRecord, inline: Vec<Inline>) -> Vec<Inline> {
    let k = inline
        .iter()
        .take_while(|i| match i {
            Inline::Html(_) => true,
            Inline::Text { text, .. } => text.trim().is_empty(),
            _ => false,
        })
        .count();
    let hoisted: Vec<String> = inline
        .iter()
        .take(k)
        .filter_map(|i| match i {
            Inline::Html(h) => Some(h.get(5..h.len().saturating_sub(4)).unwrap_or("").trim().to_owned()),
            _ => None,
        })
        .collect();
    if hoisted.is_empty() {
        return inline;
    }
    record.hoisted = hoisted;
    inline.into_iter().skip(k).collect()
}

pub(crate) fn paragraph_blocks<S: Source>(
    reader: &mut Reading<S>,
    record: &mut ParagraphRecord,
    trailing: bool,
) -> Vec<Block> {
    let mut inline = if reader.ids {
        hoist(record, record.inline.clone())
    } else {
        strip_comments(&record.inline)
    };
    if record.kind == Kind::Heading {
        inline = inline
            .into_iter()
            .map(|i| if i == Inline::Break { Inline::text(" ") } else { i })
            .collect();
        if let Some(l) = record.label.as_deref().filter(|l| !l.is_empty()) {
            inline.insert(0, Inline::text(format!("{l} ")));
        }
    }
    let mut out = Vec::new();
    if record.kind == Kind::Rule {
        if reader.ids {
            out.push(Block::Comment(label(record)));
        }
        out.push(Block::Rule);
        return out;
    }
    let empty = !has_content(&inline);
    if reader.ids {
        if trailing && !(empty && inline.is_empty() && record.kind != Kind::Heading) {
            if !inline.is_empty() {
                inline.push(Inline::text(" "));
            }
            inline.push(Inline::Html(comment(&label(record))));
        } else if empty && record.kind != Kind::Heading {
            out.push(Block::Comment(format!("{} empty", label(record))));
        } else {
            out.push(Block::Comment(label(record)));
        }
    }
    if record.kind == Kind::Heading {
        out.push(Block::Heading(record.level.min(6), inline));
    } else if !(reader.ids && empty && (!trailing || inline.is_empty())) {
        out.push(Block::Paragraph(inline));
    }
    for (identifier, b) in record.text_boxes.clone() {
        let records = reader.container(&record.part, &b);
        let name = identifier.unwrap_or_else(|| "drawing".to_owned());
        if reader.ids {
            out.push(Block::Comment(format!("{name} text-box")));
        }
        out.extend(build(reader, &records, false));
        if reader.ids {
            out.push(Block::Comment(format!("/{name}")));
        }
    }
    out
}

/// A section break a group of paragraphs ends, said where the Markdown carries `ids`.
fn after(records: &[ParagraphRecord], ids: bool) -> Vec<Block> {
    records
        .iter()
        .filter(|_| ids)
        .filter_map(|r| {
            r.section
                .as_ref()
                .map(|(id, kind)| Block::Comment(format!("{id} section break: {kind}")))
        })
        .collect()
}

/// `inline` without its HTML comments (docx-agent's `_strip_comments`).
fn strip_comments(inline: &[Inline]) -> Vec<Inline> {
    inline
        .iter()
        .filter(|i| !matches!(i, Inline::Html(_)))
        .cloned()
        .collect()
}

pub(crate) fn code_text(record: &ParagraphRecord) -> String {
    record
        .inline
        .iter()
        .map(|i| match i {
            Inline::Text { text, .. } | Inline::Critic(text) => text.clone(),
            Inline::Break => "\n".to_owned(),
            _ => String::new(),
        })
        .collect()
}

/// Consecutive list paragraphs as nested Markdown lists (`before`, the blocks before them in
/// this build; `earlier`, the last top-level list before those where none of them is a block
/// but a comment).
fn lists<S: Source>(
    reader: &mut Reading<S>,
    records: &[ParagraphRecord],
    before: &[Block],
    earlier: Option<(bool, bool)>,
) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    // The lists open, each addressed by its path in `out`.
    let mut stack: Vec<Vec<usize>> = Vec::new();
    let previous = before.iter().rev().find(|b| !matches!(b, Block::Comment(_)));
    let mut plan = match previous {
        Some(previous) => ListPlan::after(Some(previous)),
        None => ListPlan {
            open: Vec::new(),
            last_top: earlier,
        },
    };
    for record in records {
        for step in plan.place(reader, record) {
            match step {
                ListStep::Close => {
                    stack.pop();
                }
                ListStep::Open {
                    ordered,
                    start,
                    alternate,
                } => {
                    let new = ListBlock {
                        ordered,
                        start,
                        items: Vec::new(),
                        alternate,
                    };
                    let path = place(&mut out, stack.last().map(Vec::as_slice), new);
                    stack.push(path);
                }
                ListStep::Item => {
                    let mut record = record.clone();
                    let mut item = paragraph_blocks(reader, &mut record, true);
                    item.extend(after(std::slice::from_ref(&record), reader.ids));
                    if let Some(list) = stack.last().and_then(|p| list_at(&mut out, p)) {
                        list.items.push(item);
                    }
                }
            }
        }
    }
    out
}

/// What placing a list paragraph does to the lists open ([`ListPlan::place`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListStep {
    /// The innermost list ends.
    Close,
    /// A list opens: at the top, or as a block of the current item of the innermost list.
    Open {
        /// Numbered.
        ordered: bool,
        /// Its first number.
        start: i64,
        /// Written with the other marker.
        alternate: bool,
    },
    /// The paragraph is the innermost list's next item.
    Item,
}

/// A list open in a [`ListPlan`].
#[derive(Debug, Clone, Copy)]
struct Open {
    level: i64,
    num_id: Option<i64>,
    ordered: bool,
    alternate: bool,
}

/// Which lists consecutive list paragraphs make, a paragraph at a time: the one rule the
/// whole-document reading and the streamed one nest lists by.
#[derive(Debug, Clone, Default)]
pub(crate) struct ListPlan {
    open: Vec<Open>,
    /// The last top-level list made (or the block before the run, where it is a list):
    /// numbered and alternate.
    last_top: Option<(bool, bool)>,
}

impl ListPlan {
    /// The plan of a run of list paragraphs after `previous`, the block before it (comments
    /// passed over).
    pub(crate) fn after(previous: Option<&Block>) -> ListPlan {
        let last_top = match previous {
            Some(Block::List(list)) => Some((list.ordered, list.alternate)),
            _ => None,
        };
        ListPlan {
            open: Vec::new(),
            last_top,
        }
    }

    /// The last top-level list made, numbered and alternate.
    pub(crate) fn last_top(&self) -> Option<(bool, bool)> {
        self.last_top
    }

    /// The steps that place `record`, the run's next paragraph.
    pub(crate) fn place<S: Source>(&mut self, reader: &Reading<S>, record: &ParagraphRecord) -> Vec<ListStep> {
        let mut steps = Vec::new();
        let ordered = record.kind == Kind::Ordered;
        let num_id = record.membership.as_ref().map(|m| m.num_id);
        let level = record.level;
        while self.open.last().is_some_and(|s| s.level > level) {
            self.open.pop();
            steps.push(ListStep::Close);
        }
        if let Some(top) = self.open.last_mut() {
            if top.level == level
                && top.ordered == ordered
                && top.num_id != num_id
                && counts_on(reader, top.num_id, record)
            {
                top.num_id = num_id;
            }
        }
        let top = self.open.last().copied();
        let alternate = match top {
            Some(top) if top.level == level && (top.ordered != ordered || top.num_id != num_id) => {
                self.open.pop();
                steps.push(ListStep::Close);
                Some(top.ordered == ordered && !top.alternate)
            }
            Some(top) if top.level >= level => None,
            _ => Some(self.open.is_empty() && matches!(self.last_top, Some((o, a)) if o == ordered && !a)),
        };
        if let Some(alternate) = alternate {
            steps.push(ListStep::Open {
                ordered,
                start: start(record),
                alternate,
            });
            if self.open.is_empty() {
                self.last_top = Some((ordered, alternate));
            }
            self.open.push(Open {
                level,
                num_id,
                ordered,
                alternate,
            });
        }
        steps.push(ListStep::Item);
        steps
    }
}

/// The list at `path`: an index into `out`, then per nesting the item index and block index.
fn list_at<'b>(out: &'b mut [Block], path: &[usize]) -> Option<&'b mut ListBlock> {
    let (first, rest) = path.split_first()?;
    let Some(Block::List(list)) = out.get_mut(*first) else {
        return None;
    };
    let mut list = list;
    for pair in rest.chunks(2) {
        let [item, block] = pair else { return None };
        let Some(Block::List(inner)) = list.items.get_mut(*item).and_then(|i| i.get_mut(*block)) else {
            return None;
        };
        list = inner;
    }
    Some(list)
}

fn place(out: &mut Vec<Block>, parent: Option<&[usize]>, new: ListBlock) -> Vec<usize> {
    match parent {
        Some(path) => {
            let Some(parent) = list_at(out, path) else {
                return Vec::new();
            };
            if parent.items.is_empty() {
                parent.items.push(Vec::new());
            }
            let item = parent.items.len() - 1;
            let Some(blocks) = parent.items.last_mut() else {
                return Vec::new();
            };
            blocks.push(Block::List(new));
            let mut p = path.to_vec();
            p.extend([item, blocks.len() - 1]);
            p
        }
        None => {
            out.push(Block::List(new));
            vec![out.len() - 1]
        }
    }
}

fn counts_on<S: Source>(reader: &Reading<S>, previous: Option<i64>, record: &ParagraphRecord) -> bool {
    let (Some(previous), Some(found)) = (previous, record.membership.as_ref()) else {
        return false;
    };
    if !found.from_style {
        return false;
    }
    let lists = reader.source().lists();
    lists.canonical(lists.abstract_of(previous)) == lists.canonical(found.abstract_id)
}

fn start(record: &ParagraphRecord) -> i64 {
    match (record.kind, record.number) {
        (Kind::Ordered, Some(n)) => n,
        _ => 1,
    }
}

fn table<S: Source>(reader: &mut Reading<S>, t: &TableRecord) -> Vec<Block> {
    let mut words = vec![t.id.clone()];
    if let Some(name) = t.style_name.as_deref().filter(|n| !n.is_empty()) {
        words.push(format!("table style: {}", comment_text(name)));
    }
    for (label, local) in [("alt", "tblCaption"), ("description", "tblDescription")] {
        let value = crate::docx::find_path(&t.element, &["tblPr", local]).and_then(|n| n.attribute(Some(W), "val"));
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            words.push(format!("{label}: {}", comment_text(&one_line(v, 120))));
        }
    }
    let mut out = if reader.ids {
        vec![Block::Comment(words.join(" "))]
    } else {
        Vec::new()
    };
    out.push(match table_piece(reader, t, false) {
        TablePiece::Gfm(table) => Block::Table(table),
        TablePiece::Html(html) => Block::Html(html),
    });
    out
}

/// A table written: as a GFM table, or as an HTML block where GFM cannot say it.
#[derive(Debug, Clone)]
pub(crate) enum TablePiece {
    /// A GFM table.
    Gfm(Table),
    /// An HTML table.
    Html(String),
}

/// How `t` is written. `continued`: its rows go on a table written before them (a streamed
/// table's later rows), so none of them is a header and each column's alignment is read
/// from all of them.
pub(crate) fn table_piece<S: Source>(reader: &mut Reading<S>, t: &TableRecord, continued: bool) -> TablePiece {
    match gfm(reader, t, continued) {
        Some(table) => TablePiece::Gfm(table),
        None => TablePiece::Html(crate::markdown::html::table_html(reader, t)),
    }
}

fn gfm<S: Source>(reader: &Reading<S>, t: &TableRecord, continued: bool) -> Option<Table> {
    let mut rows = Vec::new();
    for line in &t.rows {
        if line.len() != t.columns || line.iter().any(|c| c.row_span != 1 || c.view_span != 1) {
            return None;
        }
        let mut cells = Vec::new();
        for cell in line {
            match cell.records.as_slice() {
                [] => cells.push(Vec::new()),
                [Record::Paragraph(p)] => {
                    if !matches!(p.kind, Kind::Paragraph | Kind::Quote | Kind::Code)
                        || !p.text_boxes.is_empty()
                        || p.section.is_some()
                    {
                        return None;
                    }
                    let inline = if reader.ids {
                        p.inline.clone()
                    } else {
                        strip_comments(&p.inline)
                    };
                    if inline.contains(&Inline::Break) {
                        return None;
                    }
                    cells.push(inline);
                }
                _ => return None,
            }
        }
        rows.push(cells);
    }
    let body = if t.rows.len() > 1 && !continued {
        t.rows.get(1..).unwrap_or(&[])
    } else {
        &t.rows[..]
    };
    let aligns = (0..t.columns)
        .map(|column| {
            let mut found: Vec<Option<String>> = Vec::new();
            for line in body {
                for record in line.get(column).map_or(&[][..], |c| &c.records[..]) {
                    if let Record::Paragraph(p) = record {
                        if let Some(last) = p.elements.last() {
                            let cell = reader.cell_of(&p.part, last, &t.table_style);
                            let a = reader.source().formatting().alignment(&last.element, cell.as_ref());
                            if !found.contains(&a) {
                                found.push(a);
                            }
                        }
                    }
                }
            }
            match found.as_slice() {
                [Some(a)] if a == "center" || a == "right" => Some(a.clone()),
                _ => None,
            }
        })
        .collect();
    let look = crate::docx::find_path(&t.element, &["tblPr", "tblLook"]);
    if continued || (t.header_rows == 0 && !first_row_look(look)) {
        return Some(Table {
            header: Vec::new(),
            rows,
            aligns,
            headed: false,
        });
    }
    let mut rows = rows.into_iter();
    let header = rows.next().unwrap_or_default();
    Some(Table {
        header,
        rows: rows.collect(),
        aligns,
        headed: true,
    })
}

/// Whether a `w:tblLook` turns the first row's look on (its attribute, else its hex mask;
/// Word's default where there is none).
fn first_row_look(look: Option<&ooxml_xml::Element>) -> bool {
    let Some(look) = look else { return true };
    if let Some(v) = look.attribute(Some(W), "firstRow") {
        return matches!(v, "1" | "true" | "on");
    }
    look.attribute(Some(W), "val")
        .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|v| u32::from_str_radix(v, 16).ok())
        .is_some_and(|mask| mask & 0x0020 != 0)
}
