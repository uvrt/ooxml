//! Owns: Word's [`Orders`] ([`word_orders`]), the child sequences validation checks elements
//! against and edits insert children by, and the prefixes they are named with: the parents
//! `ooxml_schema::orders::checked::WORD` names of the generated tables (from the published XML
//! schemas, with its overlay; `cargo xtask codegen`), ranked by `ooxml_xml::orders`.
//!
//! Must not: hold an order of its own, or know what a sequence means.

use ooxml_schema::orders::{checked, NAMESPACES, ORDERS};
pub(crate) use ooxml_xml::orders::Orders;

/// Word's orders: the generated tables' parents Word's edits and validation read.
pub(crate) fn word_orders() -> Orders {
    Orders::new(NAMESPACES, ORDERS, checked::WORD)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A parent's children rank as its generated steps say; the first prefix listed for a
    /// namespace names it.
    #[test]
    fn ranks_and_prefixes_come_from_the_generated_orders() {
        let orders = word_orders();
        let p_pr = orders.ranks("w:pPr").unwrap();
        assert!(p_pr["w:pStyle"] < p_pr["w:keepNext"]);
        let body = orders.ranks("w:body").unwrap();
        assert_eq!(body["w:p"], body["w:tbl"]);
        assert_eq!(
            orders.prefixed_name(
                Some("http://schemas.openxmlformats.org/wordprocessingml/2006/main"),
                "p"
            ),
            "w:p"
        );
        assert!(orders.ranks("w:unlisted").is_none());
    }
}
