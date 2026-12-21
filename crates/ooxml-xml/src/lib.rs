//! The lossless immutable XML tree (docs/architecture/README.md, section 4 and ADR-003/004).
//!
//! Owns: the green tree ([`Tree`], [`Element`], [`Node`], [`Children`]); the parser
//! ([`parse`]) with libxml2's reading rules and limits, its pull reader ([`pull`]: a
//! part's root element as events, read with the same rules, its tree never built) and its
//! scanner ([`scan`]: the same, as borrowed tokens, nothing interned or built; [`scan_read`]: the
//! same, from a part read from a stream a window at a time); the writer ([`Tree::write`]) in
//! libxml2's form, the contract for every touched part; cursors that know their parents
//! ([`Cursor`]); patches by path checked by node pointer ([`Patch`]) and in-place head
//! changes checked by value ([`HeadPatch`]); and the structural diff
//! that short-circuits on shared subtrees ([`diff`]); what generated typed views call to
//! read and build elements by local name ([`view`]); and child sequences as ranks, from the
//! tables a caller hands in ([`orders`]); and the escape rules hand-written markup uses
//! ([`escape`]); and whether scanned text is already in the writer's form ([`Verbatim`]), so a
//! reader can keep it as it is in a part written again ([`Tree::write_around`]).
//!
//! Must not: know any OOXML name or namespace, do I/O beyond reading a part from a reader it is
//! handed, or mutate a node once built.
#![forbid(unsafe_code)]

mod cursor;
mod diff;
mod encoding;
mod error;
pub mod escape;
mod head;
mod name;
mod node;
pub mod orders;
pub mod owned;
mod parse;
mod patch;
mod plain;
mod rope;
mod verbatim;
pub mod view;
mod write;

pub use cursor::{ChildCursors, Cursor};
pub use diff::{changed_runs, diff, shared_with, Run};
pub use encoding::{text_start, utf8_start};
pub use error::{PatchError, XmlError};
pub use head::HeadPatch;
pub use name::{name_key, Atom, Name, QName};
pub use node::{Attribute, Doctype, Element, ExternalId, Head, NamespaceDecl, Node, Pi, Tree};
pub use ooxml_base::XmlLimits as Limits;
pub use parse::{
    parse, pull, scan, scan_read, scan_read_with, scan_stream, scan_stream_with, scan_text, BorrowedName, Event,
    PartText, Pull, Scan, Tag, Token,
};
pub use patch::{NodePath, Patch};
pub use plain::{plain_tag, plain_text, plain_text_into, PlainKind, PlainTag};
pub use rope::{Children, Iter, BRANCH_MAX, LEAF_MAX};
pub use verbatim::Verbatim;
