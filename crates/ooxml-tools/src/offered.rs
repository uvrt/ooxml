//! Owns: the tools a session offers its model ([`Offered`]): the host's tools of the call's
//! roles, of those the application sends where it says which. A refusal names another tool,
//! in its words or its way out, only where it is offered (tool rule 2: the way out is one the
//! model can take).
//!
//! Must not: know a tool, or decide what is offered (the host does).

use std::collections::BTreeSet;
use std::sync::Arc;

/// The tools a call's model may call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offered(Arc<BTreeSet<String>>);

impl Offered {
    /// The tools `names`.
    pub fn new<S: Into<String>>(names: impl IntoIterator<Item = S>) -> Offered {
        Offered(Arc::new(names.into_iter().map(Into::into).collect()))
    }

    /// Whether `tool` is offered.
    #[must_use]
    pub fn offers(&self, tool: &str) -> bool {
        self.0.contains(tool)
    }

    /// Whether every one of `tools` is offered.
    #[must_use]
    pub fn offers_all(&self, tools: &[&str]) -> bool {
        tools.iter().all(|t| self.offers(t))
    }

    /// The tools, in name order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_only_its_tools() {
        let offered = Offered::new(["data_query", "data_group"]);
        assert!(offered.offers("data_query"));
        assert!(!offered.offers("xlsx_read"));
        assert!(offered.offers_all(&["data_group", "data_query"]));
        assert!(!offered.offers_all(&["data_group", "xlsx_derive"]));
        assert_eq!(offered.names().collect::<Vec<_>>(), ["data_group", "data_query"]);
    }
}
