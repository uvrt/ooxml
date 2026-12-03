//! Owns: which layout and master shapes a slide's placeholder inherits from (its chain), as
//! PowerPoint matches them (measured, crates/ooxml-oracle/powerpoint/observations/):
//! - the first layout placeholder, in tree order, of the same `idx` (absent: 0), whatever its
//!   type (`placeholder-first-idx-2026-12-02`; pptx2svg 0.3.10 matched nothing where two
//!   shared the idx); where none has the idx, nothing, not even a placeholder of the same type
//!   (pptx-agent 0.1 fell back to the type: PowerPoint does not);
//! - then the master's placeholder of the layout placeholder's kind, where exactly one has
//!   it (pptx2svg 0.3.10's rule, which PowerPoint agrees with on every type a slide may have): `title` for a title or centred title, `body` for every body-like type (body,
//!   subtitle, content and the content kinds: chart, clip art, diagram, media, picture,
//!   table), and otherwise the same type.
//!
//! A shape's placeholder type is `obj` where `p:ph` states none. A graphic frame's `p:ph` is
//! read (the checks treat the frame as a placeholder, as pptx-agent 0.1 does), but it
//! inherits nothing through a chain here: it matches nothing (as in 0.3.10 and 0.1).
//!
//! Must not: resolve a property along the chain (the resolver's), or be duplicated: render
//! and edit both ask here.

use ooxml_drawingml::tree::{Node, Placeholder};

/// Placeholder types that inherit from the master's `body` placeholder.
pub const BODY_TYPES: [&str; 9] = [
    "body", "subTitle", "obj", "chart", "clipArt", "dgm", "media", "pic", "tbl",
];

/// A node's `p:ph`, for the node kinds that carry one (shapes and pictures).
#[must_use]
pub fn of(node: &Node) -> Option<&Placeholder> {
    match node {
        Node::Shape(shape) => shape.placeholder.as_ref(),
        Node::Picture(picture) => picture.placeholder.as_ref(),
        _ => None,
    }
}

/// A placeholder's type: `obj` where unstated.
#[must_use]
pub fn kind(placeholder: &Placeholder) -> &str {
    placeholder.kind.as_deref().unwrap_or("obj")
}

/// Where a placeholder's chain leads: a top-level member of a layout's or master's tree, by
/// its index there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Chain {
    /// The layout's placeholder.
    pub layout: Option<usize>,
    /// The master's placeholder.
    pub master: Option<usize>,
}

/// The chain of `placeholder` (a slide's) over `layout`'s and `master`'s shape trees.
#[must_use]
pub fn chain(placeholder: &Placeholder, layout: &[Node], master: &[Node]) -> Chain {
    let wanted = placeholder.idx.unwrap_or(0);
    let Some(found) = layout
        .iter()
        .position(|n| of(n).is_some_and(|ph| ph.idx.unwrap_or(0) == wanted))
    else {
        return Chain::default();
    };
    let layout_type = layout.get(found).and_then(of).map_or("obj", kind);
    Chain {
        layout: Some(found),
        master: unique(master, |ph| master_type_matches(kind(ph), layout_type)),
    }
}

/// The index of the one member of `tree` whose placeholder satisfies `test`.
/// The master placeholder a placeholder on a sheet right below the master inherits from (a
/// layout's, a notes page's): the master's one placeholder of the type it maps to, as
/// [`chain`] matches a layout's.
#[must_use]
pub fn master_of(placeholder: &Placeholder, master: &[Node]) -> Option<usize> {
    unique(master, |ph| master_type_matches(kind(ph), kind(placeholder)))
}

fn unique(tree: &[Node], test: impl Fn(&Placeholder) -> bool) -> Option<usize> {
    let mut found = tree
        .iter()
        .enumerate()
        .filter(|(_, n)| of(n).is_some_and(&test))
        .map(|(i, _)| i);
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// Whether a master placeholder of `master_type` is the one a layout placeholder of
/// `layout_type` inherits from.
#[must_use]
pub fn master_type_matches(master_type: &str, layout_type: &str) -> bool {
    match layout_type {
        "title" | "ctrTitle" => master_type == "title",
        t if BODY_TYPES.contains(&t) => master_type == "body",
        t => master_type == t,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use ooxml_drawingml::tree::{Picture, Shape};

    fn ph(kind: Option<&str>, idx: Option<i64>) -> Node {
        Node::Shape(Box::new(Shape {
            placeholder: Some(Placeholder {
                kind: kind.map(str::to_owned),
                idx,
            }),
            ..Shape::default()
        }))
    }

    fn pic(kind: &str, idx: i64) -> Node {
        Node::Picture(Box::new(Picture {
            placeholder: Some(Placeholder {
                kind: Some(kind.into()),
                idx: Some(idx),
            }),
            ..Picture::default()
        }))
    }

    #[test]
    fn matches_the_layout_by_a_unique_idx_then_the_master_by_kind() {
        let layout = [
            ph(Some("title"), None),
            ph(None, Some(1)),
            ph(Some("dt"), Some(10)),
            pic("pic", 13),
        ];
        let master = [
            ph(Some("title"), None),
            ph(Some("body"), Some(1)),
            ph(Some("dt"), Some(2)),
        ];
        let title = Placeholder {
            kind: Some("title".into()),
            idx: None,
        };
        assert_eq!(
            chain(&title, &layout, &master),
            Chain {
                layout: Some(0),
                master: Some(0)
            }
        );
        // a content placeholder (no type) inherits from the master's body
        let body = Placeholder {
            kind: None,
            idx: Some(1),
        };
        assert_eq!(chain(&body, &layout, &master).master, Some(1));
        // the date by its own kind, a picture placeholder from the body
        let date = Placeholder {
            kind: Some("dt".into()),
            idx: Some(10),
        };
        assert_eq!(chain(&date, &layout, &master).master, Some(2));
        let picture = Placeholder {
            kind: Some("pic".into()),
            idx: Some(13),
        };
        assert_eq!(chain(&picture, &layout, &master).master, Some(1));
    }

    #[test]
    fn an_ambiguous_idx_takes_the_first_and_a_missing_one_inherits_nothing() {
        let layout = [ph(None, Some(1)), ph(Some("body"), Some(1)), ph(Some("title"), None)];
        let master = [ph(Some("body"), None)];
        // two layout placeholders of idx 1: the first, whatever the types (measured)
        let body = Placeholder {
            kind: Some("body".into()),
            idx: Some(1),
        };
        assert_eq!(chain(&body, &layout, &master).layout, Some(0));
        // idx 7 is on no layout placeholder: no match by type either
        let other = Placeholder {
            kind: Some("title".into()),
            idx: Some(7),
        };
        assert_eq!(chain(&other, &layout, &master), Chain::default());
        // two master bodies: the layout's match stands, the master's does not
        let layout = [ph(None, Some(1))];
        let master = [ph(Some("body"), None), ph(Some("body"), Some(3))];
        assert_eq!(
            chain(
                &Placeholder {
                    kind: None,
                    idx: Some(1)
                },
                &layout,
                &master
            ),
            Chain {
                layout: Some(0),
                master: None
            }
        );
    }
}
