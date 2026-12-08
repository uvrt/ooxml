//! Owns: the alignment engine over boxes ([`alignment`]): which boxes share an edge or a
//! centre (alignment lines), and which sit just off one (near misses), in whatever one unit
//! the caller's boxes are in (a deck's EMU, a document's pt) -- the one engine a deck's design
//! facts and `misaligned` check, and a document's, are judged by (pptx-agent 0.1's
//! `design._alignment`).
//!
//! Must not: choose which boxes are siblings, or read a document: the caller hands the boxes
//! it compares.

use std::cmp::Ordering;

/// A box: left, top, right, bottom.
pub type Rect = (f64, f64, f64, f64);

/// A box to align, by its id.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Boxed<'a> {
    /// What the box is (a shape's address, a paragraph's id).
    pub id: &'a str,
    /// Where it is.
    pub rect: Rect,
}

/// Boxes sharing an edge.
#[derive(Debug, Clone, PartialEq)]
pub struct AlignLine {
    /// `left`, `center`, `right`, `top`, `middle` or `bottom`.
    pub edge: &'static str,
    /// Where, in the boxes' unit.
    pub at: f64,
    /// The boxes, by id.
    pub ids: Vec<String>,
}

/// A box whose edge is close to a line, but not on it.
#[derive(Debug, Clone, PartialEq)]
pub struct NearMiss {
    /// The edge.
    pub edge: &'static str,
    /// The box off the line.
    pub id: String,
    /// The line's first box.
    pub other: String,
    /// The box's edge less the line's, in the boxes' unit.
    pub offset: f64,
}

/// Where a box has an edge.
type Edge = fn(Rect) -> f64;

/// Each edge's name and where a box has it.
const EDGES: [(&str, Edge); 6] = [
    ("left", |b| b.0),
    ("center", |b| (b.0 + b.2) / 2.0),
    ("right", |b| b.2),
    ("top", |b| b.1),
    ("middle", |b| (b.1 + b.3) / 2.0),
    ("bottom", |b| b.3),
];

/// The alignment lines of `boxes` (edges and centres at most `same` apart, two boxes or
/// more), most boxes first, and their near misses (neighbouring lines more than `same` and at
/// most `within` apart, the smaller off the larger).
#[must_use]
pub fn alignment(boxes: &[Boxed<'_>], same: f64, within: f64) -> (Vec<AlignLine>, Vec<NearMiss>) {
    let mut lines = Vec::new();
    let mut misses = Vec::new();
    for (edge, value) in EDGES {
        let mut points: Vec<(f64, &str)> = boxes.iter().map(|b| (value(b.rect), b.id)).collect();
        points.sort_by(|a, b| numeric(a.0, b.0).then_with(|| a.1.cmp(b.1)));
        let mut clusters: Vec<Vec<(f64, &str)>> = Vec::new();
        for point in points {
            match clusters.last_mut() {
                Some(last) if last.last().is_some_and(|p| point.0 - p.0 <= same) => last.push(point),
                _ => clusters.push(vec![point]),
            }
        }
        for cluster in clusters.iter().filter(|c| c.len() >= 2) {
            lines.push(AlignLine {
                edge,
                at: cluster.first().map_or(0.0, |p| p.0),
                ids: cluster.iter().map(|(_, s)| (*s).to_owned()).collect(),
            });
        }
        for pair in clusters.windows(2) {
            let [first, second] = pair else {
                continue;
            };
            let (Some(last), Some(next)) = (first.last(), second.first()) else {
                continue;
            };
            let gap = next.0 - last.0;
            if same < gap && gap <= within {
                // the smaller cluster is the one off the line
                let (off, line) = if second.len() <= first.len() {
                    (second, first)
                } else {
                    (first, second)
                };
                let Some(&(at, other)) = line.first() else {
                    continue;
                };
                for (point, id) in off {
                    misses.push(NearMiss {
                        edge,
                        id: (*id).to_owned(),
                        other: other.to_owned(),
                        offset: point - at,
                    });
                }
            }
        }
    }
    lines.sort_by(|a, b| {
        b.ids
            .len()
            .cmp(&a.ids.len())
            .then_with(|| a.edge.cmp(b.edge))
            .then_with(|| numeric(a.at, b.at))
    });
    (lines, misses)
}

fn numeric(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

#[cfg(test)]
mod tests {
    use super::{alignment, Boxed};

    #[test]
    fn a_box_just_off_a_shared_edge_is_a_near_miss_in_any_unit() {
        let boxes = [
            Boxed {
                id: "a",
                rect: (72.0, 0.0, 172.0, 10.0),
            },
            Boxed {
                id: "b",
                rect: (72.0, 20.0, 172.0, 30.0),
            },
            Boxed {
                id: "c",
                rect: (72.5, 40.0, 172.5, 50.0),
            },
        ];
        let (lines, misses) = alignment(&boxes, 0.24, 8.0);
        assert!(lines.iter().any(|l| l.edge == "left" && l.ids == ["a", "b"]));
        let left: Vec<_> = misses.iter().filter(|m| m.edge == "left").collect();
        assert_eq!(left.len(), 1);
        assert_eq!((left[0].id.as_str(), left[0].other.as_str()), ("c", "a"));
        assert!((left[0].offset - 0.5).abs() < 1e-9);
        // within the floor, the three share the edge
        let (lines, misses) = alignment(&boxes, 0.5, 8.0);
        assert!(lines.iter().any(|l| l.edge == "left" && l.ids.len() == 3));
        assert!(misses.iter().all(|m| m.edge != "left"));
    }
}
