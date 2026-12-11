//! Owns: a sheet's own AutoFilter as written: its `autoFilter` (read, replaced or taken out,
//! in its schema place) and `sheetPr filterMode`, which Excel writes while the filter has
//! criteria (measured: excel/observations/filter-excel.json).
//!
//! Must not: hide or show a row (the caller does, [`SheetEdit::set_row_hidden`]), or read a
//! cell.

use super::super::nodes::{element, with_attr, without_attr};
use super::SheetEdit;
use crate::items::is;
use ooxml_xml::Element;
use std::sync::Arc;

impl SheetEdit {
    /// The sheet's `autoFilter`, if any.
    pub(crate) fn auto_filter(&self) -> Option<Arc<Element>> {
        self.root.child_elements().find(|c| is(c, "autoFilter")).map(Arc::clone)
    }

    /// The sheet's `autoFilter` replaced by `node` (taken out for `None`); whether anything
    /// changed.
    pub(crate) fn put_auto_filter(&mut self, node: Option<Element>) -> bool {
        let same = match (&node, self.auto_filter()) {
            (None, None) => true,
            (Some(new), Some(old)) => *new == *old,
            _ => false,
        };
        if same {
            return false;
        }
        self.put_child("autoFilter", node);
        true
    }

    /// `sheetPr filterMode="1"` set (`on`) or taken away, a `sheetPr` left with nothing taken
    /// out; whether anything changed.
    pub(crate) fn set_filter_mode(&mut self, on: bool) -> bool {
        let current = self.root.child_elements().find(|c| is(c, "sheetPr")).map(Arc::clone);
        let flagged = current
            .as_ref()
            .and_then(|p| p.attribute(None, "filterMode"))
            .is_some_and(|v| matches!(v.trim(), "1" | "true"));
        if flagged == on
            && (on
                || current
                    .as_ref()
                    .is_none_or(|p| p.attribute(None, "filterMode").is_none()))
        {
            return false;
        }
        let node = match (current, on) {
            (Some(p), true) => Some(with_attr(&p, "filterMode", "1")),
            (None, true) => Some(element(&self.root, "sheetPr", &[("filterMode", "1")], Vec::new())),
            (Some(p), false) => {
                let left = without_attr(&p, "filterMode");
                (!left.attributes().is_empty() || left.children().iter().any(|n| n.as_element().is_some()))
                    .then_some(left)
            }
            (None, false) => return false,
        };
        self.put_child("sheetPr", node);
        true
    }
}
