//! Owns: the shared-string table as a writer keeps it (ooxml-edit's `Workbook._string_table`,
//! `add_shared_string`, and `finish`'s counts): each item's text, the first index of each
//! plain (run-less) text, a new text appended as `<si><t>` before the table's `extLst`,
//! `count` / `uniqueCount` brought up to date where the table states them, and, when a
//! workbook written is saved, the items no cell uses any more dropped as Excel drops them
//! ([`Strings::compact`]: the others kept as they are, rich text and phonetic runs with them,
//! in their order; excel/observations/shared-strings-excel.json).
//!
//! Rich text (lane ph4-e2, E5-1b): an item of runs found among the table's rich items by its
//! runs, or appended (ooxml-edit's `add_rich_string`).
//!
//! Must not: drop an item a cell uses.

use super::nodes::{element, places, text_element, with_attr};
use crate::items::{child, item_text};
use foldhash::fast::RandomState;
use ooxml_xml::{Element, Node};
use std::collections::HashMap;
use std::sync::Arc;

/// The shared strings of a workbook being written.
#[derive(Debug, Clone)]
pub(crate) struct Strings {
    /// The part.
    pub(crate) part: String,
    /// The table's root as written so far, without the items in `appended`.
    root: Arc<Element>,
    /// Items added since the root was last brought up to date, in order: they go in before
    /// the table's `extLst` at once ([`Strings::root`]), not one copy of the table each.
    appended: Vec<Node>,
    /// Each item's text, in table order.
    texts: Vec<String>,
    /// Whether each item is rich text (has runs).
    rich: Vec<bool>,
    /// The first index of each plain text (looked up for every text cell written: a fast
    /// hash, seeded per process; never iterated in an order that shows).
    plain: HashMap<String, usize, RandomState>,
    /// Each rich item's first index by its runs, built at the first rich text added.
    rich_index: Option<HashMap<Vec<u8>, usize>>,
    /// Whether an item was added.
    pub(crate) changed: bool,
}

/// A string item's runs as bytes: what tells two rich items apart.
fn runs_key(item: &Element) -> Vec<u8> {
    item.child_elements().flat_map(|c| c.write()).collect()
}

impl Strings {
    /// The table whose root is `root`, indexed.
    pub(crate) fn new(part: String, root: Arc<Element>) -> Strings {
        let mut texts = Vec::new();
        let mut rich = Vec::new();
        let mut plain = HashMap::default();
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
            rich_index: None,
            appended: Vec::new(),
            changed: false,
        }
    }

    /// Whether this index is of the table `part` whose root is `root`, by identity: the
    /// table it was built or carried for, so equal to a fresh [`Strings::new`] of it.
    pub(crate) fn is_for(&self, part: &str, root: &Arc<Element>) -> bool {
        self.appended.is_empty() && self.part == part && Arc::ptr_eq(&self.root, root)
    }

    /// This index as the next writer starts with it, once its root is the one the package
    /// holds: every item in the root, nothing marked added.
    pub(crate) fn carried(mut self) -> Strings {
        self.root();
        self.changed = false;
        self
    }

    /// What a fresh index of the same table holds: each item's text, whether it is rich, and
    /// each plain text's first index (tests compare a carried index with a fresh one).
    #[cfg(test)]
    pub(crate) fn view(&self) -> (Vec<String>, Vec<bool>, Vec<(String, usize)>) {
        let mut plain: Vec<(String, usize)> = self.plain.iter().map(|(t, i)| (t.clone(), *i)).collect();
        plain.sort();
        (self.texts.clone(), self.rich.clone(), plain)
    }

    /// The table's root, every item added in it: the one point the added items go into the
    /// tree, in a single splice before the first `extLst` (else last).
    pub(crate) fn root(&mut self) -> &Arc<Element> {
        if !self.appended.is_empty() {
            let at = self.extensions_at();
            let children = self.root.children();
            // spliced, so the table shares all but its last chunk with the version before
            if let Some(spliced) = children.splice(at..at, std::mem::take(&mut self.appended)) {
                self.root = Arc::new(self.root.with_children(spliced));
            }
        }
        &self.root
    }

    /// The place of the table's first `extLst` (else its end). The schema puts it last: where
    /// the last element is an item, the end, found from the end without passing over the
    /// items; else the first `extLst`, scanned for.
    fn extensions_at(&self) -> usize {
        let children = self.root.children();
        let last = (0..children.len())
            .rev()
            .find_map(|i| children.get(i).and_then(Node::as_element).map(|e| (i, e)));
        match last {
            Some((_, e)) if e.name().is(Some(crate::SML_NS), "si") => children.len(),
            _ => places(&self.root, "extLst").next().map_or(children.len(), |(i, _)| i),
        }
    }

    /// The element new items and runs take their namespaces from (the root, its items aside).
    pub(crate) fn parent(&self) -> &Element {
        &self.root
    }

    /// Item `index` itself.
    pub(crate) fn item(&self, index: i64) -> Option<&Arc<Element>> {
        let index = usize::try_from(index).ok()?;
        let held = self.texts.len() - self.appended.len();
        match index.checked_sub(held) {
            Some(new) => self.appended.get(new).and_then(Node::as_element),
            None => places(&self.root, "si").nth(index).map(|(_, e)| e),
        }
    }

    /// The index of the rich item `item` (an `si` of runs): an identical one's, or `item`
    /// appended.
    pub(crate) fn add_rich(&mut self, item: Element) -> usize {
        let key = runs_key(&item);
        if self.rich_index.is_none() {
            let mut index = HashMap::new();
            for (i, (_, found)) in places(self.root(), "si").enumerate() {
                if child(found, "r").is_some() {
                    index.entry(runs_key(found)).or_insert(i);
                }
            }
            self.rich_index = Some(index);
        }
        if let Some(&found) = self.rich_index.as_ref().and_then(|i| i.get(&key)) {
            return found;
        }
        let text = item_text(&item);
        let index = self.append(item, text, true);
        if let Some(rich) = self.rich_index.as_mut() {
            rich.insert(key, index);
        }
        index
    }

    /// `item` appended (before the table's `extLst`, [`Strings::root`]); its index.
    fn append(&mut self, item: Element, text: String, rich: bool) -> usize {
        self.appended.push(Node::Element(Arc::new(item)));
        let index = self.texts.len();
        if !rich {
            self.plain.insert(text.clone(), index);
        }
        self.texts.push(text);
        self.rich.push(rich);
        self.changed = true;
        index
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
        self.append(item, text.to_owned(), false)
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
        self.root();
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
        self.plain = HashMap::default();
        self.rich_index = None;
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
        self.root.attribute(None, "count").and_then(ooxml_base::pystr::py_int)
    }

    /// `count` (the cells using a shared string, `uses`) and `uniqueCount` (the items) where
    /// the table states them; whether either changed.
    pub(crate) fn recount(&mut self, uses: usize) -> bool {
        self.root();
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
