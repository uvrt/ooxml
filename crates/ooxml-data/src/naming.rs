//! A store's tables as a caller names them: the table a JSON export's records are in when
//! they are wrapped in one object, and a table by the last parts of its name.

use crate::format::ROOT;
use crate::{Store, Table};

/// A table name that names no table of a store, or several.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TableName {
    /// No table is named so, or ends so: the store's tables.
    #[error("no table {name:?}: the tables are {}", tables.join(", "))]
    NotFound {
        /// The name given.
        name: String,
        /// Every table's name.
        tables: Vec<String>,
    },
    /// Several tables' names end so: theirs.
    #[error("{name:?} ends the names of several tables: {}", tables.join(", "))]
    Ambiguous {
        /// The name given.
        name: String,
        /// The tables whose names end so.
        tables: Vec<String>,
    },
}

impl Store {
    /// The table a call reads unless it names one: the root, except for a JSON export whose
    /// root is one row (its records wrapped in one object, as `{"value": [...]}`): then the
    /// root's child with the most rows, when one has more than the others.
    #[must_use]
    pub fn default_table(&self) -> &Table {
        let root = self.root();
        let json = self.source().is_some_and(|s| s.starts_with("json") || s == "ndjson");
        if !json || root.rows() != 1 {
            return root;
        }
        let mut children = self.tables().filter(|t| t.parent() == Some(ROOT));
        let Some(mut best) = children.next() else { return root };
        let mut tied = false;
        for t in children {
            if t.rows() > best.rows() {
                (best, tied) = (t, false);
            } else if t.rows() == best.rows() {
                tied = true;
            }
        }
        if tied {
            root
        } else {
            best
        }
    }

    /// The table `name` names: the table so named, else the one whose name ends with it after
    /// a `.` (`lines` or `value.lines` for `root.value.lines`).
    ///
    /// # Errors
    /// No table is named so ([`TableName::NotFound`], every table's name), or several end so
    /// ([`TableName::Ambiguous`], theirs).
    pub fn find_table(&self, name: &str) -> Result<&Table, TableName> {
        if let Some(t) = self.tables().find(|t| t.name() == name) {
            return Ok(t);
        }
        let ends = |t: &&Table| t.name().strip_suffix(name).is_some_and(|head| head.ends_with('.'));
        let mut found = self.tables().filter(ends);
        match (found.next(), found.next()) {
            (Some(one), None) if !name.is_empty() => Ok(one),
            (Some(_), Some(_)) if !name.is_empty() => Err(TableName::Ambiguous {
                name: name.to_owned(),
                tables: self.tables().filter(ends).map(|t| t.name().to_owned()).collect(),
            }),
            _ => Err(TableName::NotFound {
                name: name.to_owned(),
                tables: self.tables().map(|t| t.name().to_owned()).collect(),
            }),
        }
    }
}
