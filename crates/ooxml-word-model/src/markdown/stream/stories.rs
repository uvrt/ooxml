//! Owns: the stories a streamed reading writes after the body, read whole as side parts:
//! the headers and footers (each part once, under a label line naming where it is first
//! used: [`Sections`]), the footnotes and endnotes (their ids known before the body is read,
//! so a reference is numbered where it stands), and -- asked for -- the comments, with the
//! text each is anchored to, gathered as the body is read ([`Anchors`]).
//!
//! Must not: read the main part.

use super::source::Side;
use super::WordStreamError;
use crate::ids::W;
use crate::markdown::model::{Block, Inline};
use crate::markdown::read::{has_story_content, Placed};
use crate::view::View;
use ooxml_opc::{Relationships, StreamedPackage};
use ooxml_xml::{Element, Node};
use ooxml_zip::ReadAt;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The most characters of a comment's anchor kept; past it, an ellipsis ends it.
pub(crate) const ANCHOR_CHARS: usize = 200;

/// A header or footer part, read whole.
#[derive(Debug)]
pub(crate) struct HeaderFooter {
    pub(crate) part: String,
    pub(crate) footer: bool,
    pub(crate) root: Arc<Element>,
}

/// A footnote or endnote, read whole.
#[derive(Debug)]
pub(crate) struct Note {
    pub(crate) part: String,
    /// `fn` or `en`.
    pub(crate) prefix: &'static str,
    pub(crate) id: String,
    pub(crate) element: Placed,
}

/// A comment: its `w:id`, author and text (its paragraphs' text in the final view, one space
/// between).
#[derive(Debug)]
pub(crate) struct CommentNote {
    pub(crate) id: String,
    pub(crate) author: Option<String>,
    pub(crate) text: String,
}

/// The stories after the body.
#[derive(Debug, Default)]
pub(crate) struct Stories {
    /// The headers, then the footers, with content, in the order of the main part's
    /// relationships.
    pub(crate) headers: Vec<HeaderFooter>,
    /// The notes (separators aside), footnotes first, each part's in its order.
    pub(crate) notes: Vec<Note>,
    /// The comments, in the comments part's order (none unless asked for).
    pub(crate) comments: Vec<CommentNote>,
    known: HashSet<(String, String)>,
    rels: HashMap<String, Relationships>,
}

impl Stories {
    /// The stories of `side`'s main part in `package`; the comments where `comments`.
    pub(crate) fn read<R2: ReadAt>(
        package: &StreamedPackage<R2>,
        side: &Side,
        comments: bool,
    ) -> Result<Stories, WordStreamError> {
        let mut out = Stories::default();
        let mut seen: HashSet<String> = HashSet::new();
        for kind in ["header", "footer", "footnotes", "endnotes", "comments"] {
            if kind == "comments" && !comments {
                continue;
            }
            let wanted = format!("{REL}{kind}");
            let parts: Vec<String> = side
                .rels
                .iter()
                .filter(|r| !r.external && crate::parts::rel_type_is(&r.rel_type, &wanted))
                .filter_map(|r| r.target_part.clone())
                .filter(|p| package.has_part(p))
                .collect();
            for part in parts {
                if !seen.insert(part.clone()) {
                    continue;
                }
                let Some(tree) = package.tree(&part)? else { continue };
                let root = Arc::clone(tree.root());
                match kind {
                    "header" | "footer" if is(&root, &["hdr", "ftr"]) => {
                        out.rels.insert(part.clone(), package.relationships(&part)?);
                        if has_story_content(&root) {
                            out.headers.push(HeaderFooter {
                                part,
                                footer: root.name().is(Some(W), "ftr"),
                                root,
                            });
                        }
                    }
                    "footnotes" | "endnotes" if is(&root, &["footnotes", "endnotes"]) => {
                        out.rels.insert(part.clone(), package.relationships(&part)?);
                        out.notes_of(&part, &root);
                    }
                    "comments" if is(&root, &["comments"]) => out.comments_of(&root),
                    _ => {}
                }
            }
        }
        // headers before footers, as a whole reading lists them
        out.headers.sort_by_key(|h| h.footer);
        Ok(out)
    }

    fn notes_of(&mut self, part: &str, root: &Element) {
        let prefix = if root.name().is(Some(W), "footnotes") {
            "fn"
        } else {
            "en"
        };
        for (k, node) in root.children().iter().enumerate() {
            let Node::Element(note) = node else { continue };
            let is_note = note.name().is(Some(W), "footnote") || note.name().is(Some(W), "endnote");
            if is_note && matches!(note.attribute(Some(W), "type"), None | Some("normal")) {
                let id = note.attribute(Some(W), "id").unwrap_or("None").to_owned();
                self.known.insert((prefix.to_owned(), id.clone()));
                self.notes.push(Note {
                    part: part.to_owned(),
                    prefix,
                    id,
                    element: Placed {
                        element: Arc::clone(note),
                        path: vec![crate::markdown::read::index(k)].into_boxed_slice(),
                    },
                });
            }
        }
    }

    fn comments_of(&mut self, root: &Element) {
        for comment in root.child_elements().filter(|c| c.name().is(Some(W), "comment")) {
            let texts: Vec<String> = crate::parts::live_elements(comment, W, "p")
                .iter()
                .map(|p| {
                    crate::docx::text::paragraph_text(p, View::Final)
                        .replace(crate::docx::text::OBJECT, "")
                        .trim()
                        .to_owned()
                })
                .filter(|t| !t.is_empty())
                .collect();
            self.comments.push(CommentNote {
                id: comment.attribute(Some(W), "id").unwrap_or("").to_owned(),
                author: comment
                    .attribute(Some(W), "author")
                    .filter(|a| !a.is_empty())
                    .map(str::to_owned),
                text: texts.join(" "),
            });
        }
    }

    /// The comments as written last: each a quote, `Comment (author): text`, then, where it
    /// is anchored to text, a hard line break and `On: "anchored text"`.
    pub(crate) fn comment_blocks(&self, anchors: &Anchors) -> Vec<Block> {
        self.comments
            .iter()
            .map(|comment| {
                let who = comment
                    .author
                    .as_deref()
                    .map_or_else(|| "Comment".to_owned(), |a| format!("Comment ({a})"));
                let mut inline = vec![Inline::text(format!("{who}: {}", comment.text))];
                if let Some(anchor) = anchors.of(&comment.id).filter(|a| !a.is_empty()) {
                    inline.push(Inline::Break);
                    inline.push(Inline::text(format!("On: \"{anchor}\"")));
                }
                Block::Quote(vec![Block::Paragraph(inline)])
            })
            .collect()
    }

    /// Whether the note `(prefix, id)` is one to read.
    pub(crate) fn has_note(&self, prefix: &str, id: &str) -> bool {
        self.known.contains(&(prefix.to_owned(), id.to_owned()))
    }

    /// The relationships of a header, footer or notes part.
    pub(crate) fn rels(&self, part: &str) -> Option<&Relationships> {
        self.rels.get(part)
    }
}

fn is(root: &Element, names: &[&str]) -> bool {
    names.iter().any(|n| root.name().is(Some(W), n))
}

/// The sections met in the body and the headers and footers each names, for the label lines.
#[derive(Debug, Default)]
pub(crate) struct Sections {
    count: usize,
    /// `(relationship id, type, section)`, in the order met.
    named: Vec<(String, String, usize)>,
}

impl Sections {
    /// A section's properties (`w:sectPr`): the section ends.
    pub(crate) fn section(&mut self, properties: &Element) {
        self.count += 1;
        for reference in properties.child_elements() {
            let header = reference.name().is(Some(W), "headerReference");
            if !header && !reference.name().is(Some(W), "footerReference") {
                continue;
            }
            let Some(rid) = reference.attribute(Some(R), "id") else {
                continue;
            };
            let kind = reference.attribute(Some(W), "type").unwrap_or("default");
            self.named.push((rid.to_owned(), kind.to_owned(), self.count));
        }
    }

    /// The label line of the header or footer `part` (`rels`: the main part's): where it is
    /// first used, e.g. `Header (first page, section 2)`; `Header` where no section names it.
    pub(crate) fn label(&self, part: &HeaderFooter, rels: &Relationships) -> String {
        let what = if part.footer { "Footer" } else { "Header" };
        let first = self.named.iter().find(|(rid, _, _)| {
            rels.get(rid)
                .and_then(|r| r.target_part.as_deref())
                .is_some_and(|p| p == part.part)
        });
        match first {
            None => what.to_owned(),
            Some((_, kind, section)) => match kind.as_str() {
                "first" => format!("{what} (first page, section {section})"),
                "even" => format!("{what} (even pages, section {section})"),
                _ => format!("{what} (section {section})"),
            },
        }
    }
}

/// The text each comment is anchored to, gathered in document order: from its
/// `w:commentRangeStart` to its `w:commentRangeEnd`, as the final view shows it, up to
/// [`ANCHOR_CHARS`].
#[derive(Debug, Default)]
pub(crate) struct Anchors {
    open: Vec<String>,
    text: HashMap<String, String>,
}

impl Anchors {
    /// The anchored text of `element` (a block, a story's root), added to the comments open.
    pub(crate) fn read(&mut self, element: &Element) {
        for child in element.child_elements() {
            let name = child.name();
            if name.namespace() != Some(W) {
                self.read(child);
                continue;
            }
            match name.local() {
                "commentRangeStart" => {
                    if let Some(id) = child.attribute(Some(W), "id") {
                        self.open.push(id.to_owned());
                        self.text.entry(id.to_owned()).or_default();
                    }
                }
                "commentRangeEnd" => {
                    if let Some(id) = child.attribute(Some(W), "id") {
                        self.open.retain(|o| o != id);
                    }
                }
                "del" | "moveFrom" | "delText" | "rPr" | "pPr" | "tblPr" | "trPr" | "tcPr" => {}
                "t" => self.add(&crate::docx::text::leading_text(child)),
                "tab" | "br" | "cr" => self.add(" "),
                "p" => {
                    self.read(child);
                    self.add(" ");
                }
                _ => self.read(child),
            }
        }
    }

    fn add(&mut self, text: &str) {
        for id in &self.open {
            let Some(held) = self.text.get_mut(id) else { continue };
            let have = held.chars().count();
            if have > ANCHOR_CHARS {
                continue;
            }
            held.extend(text.chars().take(ANCHOR_CHARS + 1 - have));
        }
    }

    /// The anchored text of a body block: [`Anchors::read`], a paragraph's end a space.
    pub(crate) fn block(&mut self, element: &Element) {
        self.read(element);
        if element.name().is(Some(W), "p") {
            self.add(" ");
        }
    }

    /// The text anchoring the comment `id` (spaces collapsed; an ellipsis where it was cut).
    pub(crate) fn of(&self, id: &str) -> Option<String> {
        let held = self.text.get(id)?;
        let words: Vec<&str> = held.split_whitespace().collect();
        let mut text = words.join(" ");
        if held.chars().count() > ANCHOR_CHARS {
            text = text.chars().take(ANCHOR_CHARS).collect::<String>() + "\u{2026}";
        }
        Some(text)
    }
}
