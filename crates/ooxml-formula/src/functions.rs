//! Owns: the functions, one row each ([`TABLE`]): the name and how many arguments.

/// A function's row.
#[derive(Debug)]
pub(crate) struct Function {
    pub(crate) name: &'static str,
    /// The least and most arguments.
    pub(crate) least: u8,
    pub(crate) most: u8,
    pub(crate) kind: Kind,
}

/// What a function is given.
#[derive(Debug)]
pub(crate) enum Kind {
    /// One argument at a time, the function picking the next: the others are never read.
    Choose(()),
}

/// The functions, by name.
static TABLE: [Function; 0] = [];

/// The function `name` names, case aside.
pub(crate) fn find(name: &str) -> Option<&'static Function> {
    TABLE.iter().find(|f| f.name.eq_ignore_ascii_case(name))
}
