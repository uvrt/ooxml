//! Owns: the shared-string table as a writer keeps it (ooxml-edit's `Workbook._string_table`,
//! `add_shared_string`, and `finish`'s counts): each item's text, the first index of each
//! plain (run-less) text, a new text appended as `<si><t>` before the table's `extLst`,
//! `count` / `uniqueCount` brought up to date where the table states them, and, when a
//! workbook written is saved, the items no cell uses any more dropped as Excel drops them
//! ([`Strings::compact`]: the others kept as they are, rich text and phonetic runs with them,
//! in their order; excel/observations/shared-strings-excel.json).
//!
//! Must not: write rich text, or drop an item a cell uses.

use super::nodes::{element, insert_child, places, text_element, with_attr};
use crate::items::{child, item_text};
use ooxml_xml::{Element, Node};
use std::collections::HashMap;
use std::sync::Arc;

/// The shared strings of a workbook being written.
#[derive(Debug, Clone)]
pub(crate) struct Strings {
    /// The part.
    pub(crate) part: String,
    /// The table's root as written so far.
    pub(crate) root: Arc<Element>,
    /// Each item's text, in table order.
    texts: Vec<String>,
    /// Whether each item is rich text (has runs).
    rich: Vec<bool>,
    /// The first index of each plain text.
    plain: HashMap<String, usize>,
    /// Whether an item was added.
    pub(crate) changed: bool,
}

impl Strings {
    /// The table whose root is `root`, indexed.
    pub(crate) fn new(part: String, root: Arc<Element>) -> Strings {
        let mut texts = Vec::new();
        let mut rich = Vec::new();
        let mut plain = HashMap::new();
        for (_, item) in places(&root, "si") {
            let text = item_text(item);
            let runs = child(item, "r").is_some();
            if !runs {
                plain.entry(text.clone()).or_insert(texts.len());
            }
            texts.push(text);
            rich.push(runs);
        }
        Strings {
            part,
            root,
            texts,
            rich,
            plain,
            changed: false,
        }
    }

    /// Item `index`'s text.
    pub(crate) fn text(&self, index: i64) -> Option<&str> {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.texts.get(i))
            .map(String::as_str)
    }

    /// Whether item `index` is rich text.
    pub(crate) fn is_rich(&self, index: i64) -> bool {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.rich.get(i))
            .copied()
            .unwrap_or(false)
    }

    /// The index of `text`, appended as a new item when no plain item holds it.
    pub(crate) fn add(&mut self, text: &str) -> usize {
        if let Some(&index) = self.plain.get(text) {
            return index;
        }
        let t = Node::Element(Arc::new(text_element(&self.root, text)));
        let item = element(&self.root, "si", &[], vec![t]);
        // before the table's extLst (the first one, as the table was indexed), else last
        let at = places(&self.root, "extLst")
            .next()
            .map_or(self.root.children().len(), |(i, _)| i);
        self.root = Arc::new(insert_child(&self.root, at, Node::Element(Arc::new(item))));
        let index = self.texts.len();
        self.texts.push(text.to_owned());
        self.rich.push(false);
        self.plain.insert(text.to_owned(), index);
        self.changed = true;
        index
    }

    /// How many items the table holds.
    pub(crate) fn len(&self) -> usize {
        self.texts.len()
    }

    /// The table without the items `used` says no cell uses (`used[i]` for item `i`; an item
    /// past its end counts as unused), the others kept in their order with their content, and
    /// the table's other children (`extLst`) where they were; each old index's new one (`None`
    /// for an item dropped). `None` when every item is used: nothing changes.
    pub(crate) fn compact(&mut self, used: &[bool]) -> Option<Vec<Option<usize>>> {
        let kept = |i: usize| used.get(i).copied().unwrap_or(false);
        if (0..self.texts.len()).all(kept) {
            return None;
        }
        let mut map = Vec::with_capacity(self.texts.len());
        let mut children = Vec::with_capacity(self.root.children().len());
        let (mut index, mut next) = (0usize, 0usize);
        for node in self.root.children() {
            let item = node
                .as_element()
                .is_some_and(|e| e.name().is(Some(crate::SML_NS), "si"));
            if item {
                let keep = kept(index);
                index += 1;
                if !keep {
                    map.push(None);
                    continue;
                }
                map.push(Some(next));
                next += 1;
            }
            children.push(node.clone());
        }
        let (texts, rich) = std::mem::take(&mut self.texts)
            .into_iter()
            .zip(std::mem::take(&mut self.rich))
            .zip(&map)
            .filter(|(_, new)| new.is_some())
            .map(|(pair, _)| pair)
            .unzip();
        self.texts = texts;
        self.rich = rich;
        self.plain = HashMap::new();
        for (i, (text, rich)) in self.texts.iter().zip(&self.rich).enumerate() {
            if !rich {
                self.plain.entry(text.clone()).or_insert(i);
            }
        }
        self.root = Arc::new(self.root.with_children(children.into_iter().collect()));
        self.changed = true;
        Some(map)
    }

    /// The `count` the table states (the cells using a shared string), where it does.
    pub(crate) fn stated_count(&self) -> Option<i64> {
        self.root.attribute(None, "count").and_then(ooxml_xml::view::py_int)
    }

    /// `count` (the cells using a shared string, `uses`) and `uniqueCount` (the items) where
    /// the table states them; whether either changed.
    pub(crate) fn recount(&mut self, uses: usize) -> bool {
        let mut root = (*self.root).clone();
        let mut changed = false;
        for (name, wanted) in [("count", uses), ("uniqueCount", self.texts.len())] {
            let wanted = wanted.to_string();
            if root.attribute(None, name).is_some_and(|v| v != wanted) {
                root = with_attr(&root, name, &wanted);
                changed = true;
            }
        }
        if changed {
            self.root = Arc::new(root);
            self.changed = true;
        }
        changed
    }
}
