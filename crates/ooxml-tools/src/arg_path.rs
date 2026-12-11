//! Where a value is in a call's arguments (`box.x`, `cells[2].text`), made as a walk goes
//! down and written out only when a message or a note names it.
//!
//! Owns: [`ArgPath`], the dotted path with indexes as the validator, the intent rules and
//! the typed reading write it: a name joined with a dot, none before the first; an index
//! in brackets, always.
//!
//! Must not: allocate while a walk goes down. A path is a chain of borrowed steps; only
//! [`std::fmt::Display`] (on a refusal, an error or a note) writes it.

use std::fmt;

/// A place in the arguments: a written path, or a step below another place.
#[derive(Debug, Clone, Copy)]
pub enum ArgPath<'a> {
    /// A path as written (`""`: the whole arguments).
    Text(&'a str),
    /// The property `name` of the object at the place.
    Name(&'a ArgPath<'a>, &'a str),
    /// The item `index` of the array at the place.
    Index(&'a ArgPath<'a>, usize),
}

impl<'a> ArgPath<'a> {
    /// The whole arguments.
    pub const ROOT: ArgPath<'static> = ArgPath::Text("");

    /// The property `name` here.
    #[must_use]
    pub fn name<'b>(&'b self, name: &'b str) -> ArgPath<'b>
    where
        'a: 'b,
    {
        ArgPath::Name(self, name)
    }

    /// The item `index` here.
    #[must_use]
    pub fn index<'b>(&'b self, index: usize) -> ArgPath<'b>
    where
        'a: 'b,
    {
        ArgPath::Index(self, index)
    }

    /// Whether it writes nothing: the whole arguments.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Text(text) => text.is_empty(),
            Self::Name(up, name) => up.is_empty() && name.is_empty(),
            Self::Index(..) => false,
        }
    }
}

impl fmt::Display for ArgPath<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => f.write_str(text),
            Self::Name(up, name) => {
                if !up.is_empty() {
                    write!(f, "{up}.")?;
                }
                f.write_str(name)
            }
            Self::Index(up, index) => write!(f, "{up}[{index}]"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ArgPath;
    use crate::validate::join;

    #[test]
    fn a_path_writes_what_join_and_an_index_wrote() {
        let root = ArgPath::ROOT;
        assert_eq!(root.to_string(), "");
        assert!(root.is_empty());
        let cells = root.name("cells");
        assert_eq!(cells.to_string(), join("", "cells"));
        let item = cells.index(2);
        assert_eq!(item.to_string(), "cells[2]");
        let text = item.name("text");
        assert_eq!(text.to_string(), join("cells[2]", "text"));
        // an index at the top, and a name after a written path
        assert_eq!(root.index(0).to_string(), "[0]");
        let written = ArgPath::Text("rows[1]");
        assert_eq!(written.name("x").to_string(), "rows[1].x");
        // an empty name writes nothing, as join does
        let empty = root.name("");
        assert!(empty.is_empty());
        assert_eq!(empty.name("a").to_string(), join(&join("", ""), "a"));
    }
}
