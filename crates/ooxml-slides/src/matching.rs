//! Owns: which shapes of like slides correspond (pptx-agent 0.1.27's `compare.match`): the
//! one matching `ppt_compare_slides` (a run of slides) and `ppt_follow_sample` (a sample
//! against one copy at a time, `crate::copies_of`) share. A slide's top-level shapes are
//! read as [`SlideShape`]s and [`match_shapes`] puts corresponding ones in
//! [`ShapeGroup`]s, deterministically:
//!
//! 1. *Placeholders* by type and idx ([`PlaceholderKey`]: a centred title as a title, an
//!    untyped one as `obj`); a second placeholder of a key on one slide goes on to 2.
//! 2. *Names*: the shapes left whose name is unique on its slide and found on at least two
//!    slides, of one kind. Name groups that are each on some of the slides only (a slide
//!    rebuilt with other names) are then joined by kind and position as in 3, the closest
//!    pair first, when no slide has a shape in both.
//! 3. *Kind and position*: the rest, slide by slide in the order given, each joining the
//!    nearest group of its kind (by the box of the group's first shape) with no shape on the
//!    slide yet -- a name group too -- nearest by the sum of the differences of x, y, w and
//!    h, the closest pair first, when the boxes overlap or are at most [`POSITION_REACH`]
//!    points apart; else it starts a group of its own.
//!
//! The groups come in the order of the first slide each is on, then back to front there; a
//! group's shapes in the order of the slides.
//!
//! A slide is named by the caller's key (`K`: a slide id, or a sample in another deck), so a
//! run may span decks; the shapes' frames are the caller's (a placeholder's along its
//! chain, which this crate does not resolve).
//!
//! Must not: resolve inheritance, compare properties or change a part.

use ooxml_base::pystr::py_int;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::Element;
use std::collections::{HashMap, HashSet};

/// A frame, EMU: left, top, width, height.
pub type Frame = (i64, i64, i64, i64);

/// How far apart, in points (the sum of the differences of x, y, w and h), two boxes that
/// do not overlap may be and still match by position.
pub const POSITION_REACH: f64 = 36.0;

/// EMU in a point.
const EMU_PER_POINT: f64 = 12_700.0;

/// A placeholder as matching reads it: its type (`obj` for none, a centred title a
/// `title`) and its idx.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlaceholderKey {
    /// The type.
    pub kind: String,
    /// `p:ph@idx`, where it states a number.
    pub idx: Option<i64>,
}

impl PlaceholderKey {
    /// The key of the placeholder `ph` (a `p:ph`).
    #[must_use]
    pub fn of(ph: &Element) -> PlaceholderKey {
        let kind = match attr(ph, "type").filter(|t| !t.is_empty()) {
            None => "obj",
            Some("ctrTitle") => "title",
            Some(other) => other,
        };
        PlaceholderKey {
            kind: kind.to_owned(),
            idx: attr(ph, "idx").and_then(py_int),
        }
    }
}

/// A top-level shape of a slide as matching (and telling copies) reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideShape {
    /// Its kind as `ppt_read_slides` "compact" gives it ([`kind_of`]).
    pub kind: &'static str,
    /// Its placeholder, where it is one.
    pub placeholder: Option<PlaceholderKey>,
    /// `cNvPr@name`.
    pub name: Option<String>,
    /// `cNvPr@id`, as written.
    pub cnv_id: Option<String>,
    /// Its local id (`4`, `c1A2B...`), where the deck's index has one.
    pub local: Option<String>,
    /// Its first preset geometry's name, a group's first member's.
    pub preset: Option<String>,
    /// Its frame, EMU, where known.
    pub bounds: Option<Frame>,
}

impl SlideShape {
    /// The shape `element` with its local id and its frame (the caller's: a placeholder's
    /// along its chain).
    #[must_use]
    pub fn read(element: &Element, local_id: Option<String>, bounds: Option<Frame>) -> SlideShape {
        let non_visual = elements(element).find(|e| local(e).starts_with("nv"));
        let properties = non_visual.and_then(|n| child(n, "cNvPr"));
        SlideShape {
            kind: kind_of(element),
            placeholder: non_visual
                .and_then(|n| child(n, "nvPr"))
                .and_then(|n| child(n, "ph"))
                .map(PlaceholderKey::of),
            name: properties.and_then(|p| attr(p, "name")).map(str::to_owned),
            cnv_id: properties.and_then(|p| attr(p, "id")).map(str::to_owned),
            local: local_id,
            preset: first_preset(element).map(str::to_owned),
            bounds,
        }
    }

    /// Its name where it has a non-empty one.
    fn named(&self) -> Option<&str> {
        self.name.as_deref().filter(|n| !n.is_empty())
    }
}

/// A shape element's kind as `ppt_read_slides` "compact" gives it: `shape`, `picture`,
/// `connector`, `group`, and for a graphic frame `table`, `chart`, `smartart` or
/// `graphic_frame`.
#[must_use]
pub fn kind_of(element: &Element) -> &'static str {
    match local(element) {
        "sp" => "shape",
        "pic" => "picture",
        "cxnSp" => "connector",
        "grpSp" => "group",
        _ => {
            let data = child(element, "graphic").and_then(|g| child(g, "graphicData"));
            if data.and_then(|d| child(d, "tbl")).is_some() {
                "table"
            } else if data.and_then(|d| child(d, "chart")).is_some() {
                "chart"
            } else if data.and_then(|d| child(d, "relIds")).is_some() {
                "smartart"
            } else {
                "graphic_frame"
            }
        }
    }
}

/// The first `a:prstGeom`'s name within `element`, in document order.
fn first_preset(element: &Element) -> Option<&str> {
    elements(element).find_map(|e| {
        if local(e) == "prstGeom" {
            attr(e, "prst")
        } else {
            first_preset(e)
        }
    })
}

/// How a group's shapes were matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// By placeholder type and idx.
    Placeholder,
    /// By name.
    Name,
    /// By kind and position.
    Position,
}

impl By {
    /// 0.1's word: `placeholder`, `name`, `position`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            By::Placeholder => "placeholder",
            By::Name => "name",
            By::Position => "position",
        }
    }
}

/// Corresponding shapes of the slides matched: each slide's (by its key) index in the list
/// of shapes it was given, in the order of the slides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeGroup<K> {
    /// How they were matched.
    pub by: By,
    /// The kind of the group's first shape.
    pub kind: &'static str,
    /// Each slide's shape, by the slide's key.
    pub shapes: Vec<(K, usize)>,
}

impl<K: PartialEq> ShapeGroup<K> {
    /// The shape the slide `key` has in the group.
    #[must_use]
    pub fn on(&self, key: &K) -> Option<usize> {
        self.shapes.iter().find(|(k, _)| k == key).map(|(_, index)| *index)
    }
}

/// A group while matching: its shapes as (slide position, shape index).
struct Building {
    by: By,
    kind: &'static str,
    shapes: Vec<(usize, usize)>,
    /// The slide and shape it was first seen at.
    order: (usize, usize),
    alive: bool,
}

impl Building {
    fn on(&self, slide: usize) -> bool {
        self.shapes.iter().any(|(s, _)| *s == slide)
    }
}

/// The groups of corresponding shapes of `slides` (each its key and its top-level shapes,
/// back to front), as the module's rules match them.
#[must_use]
pub fn match_shapes<K: Clone>(slides: &[(K, &[SlideShape])]) -> Vec<ShapeGroup<K>> {
    let shapes: Vec<&[SlideShape]> = slides.iter().map(|(_, s)| *s).collect();
    let mut matching = Matching {
        left: shapes.iter().map(|s| (0..s.len()).collect()).collect(),
        shapes,
        groups: Vec::new(),
    };
    matching.by_placeholder();
    let named = matching.by_name();
    matching.join_renamed(&named);
    matching.by_position();
    let mut out: Vec<&Building> = matching.groups.iter().filter(|g| g.alive).collect();
    out.sort_by_key(|g| g.order);
    out.into_iter()
        .map(|g| ShapeGroup {
            by: g.by,
            kind: g.kind,
            shapes: g
                .shapes
                .iter()
                .filter_map(|&(s, z)| slides.get(s).map(|(key, _)| (key.clone(), z)))
                .collect(),
        })
        .collect()
}

/// The matching under way: each slide's shapes, those not matched yet, the groups so far.
struct Matching<'a> {
    shapes: Vec<&'a [SlideShape]>,
    left: Vec<Vec<usize>>,
    groups: Vec<Building>,
}

impl<'a> Matching<'a> {
    fn shape(&self, (s, z): (usize, usize)) -> Option<&'a SlideShape> {
        self.shapes.get(s).and_then(|shapes| shapes.get(z))
    }

    /// The frame of group `g`'s first shape.
    fn first_bounds(&self, g: usize) -> Option<Frame> {
        let first = self.groups.get(g)?.shapes.first().copied()?;
        self.shape(first)?.bounds
    }

    /// A new group of `by`, first seen at `at`; its index.
    fn start(&mut self, by: By, at: (usize, usize)) -> usize {
        let kind = self.shape(at).map_or("shape", |s| s.kind);
        self.groups.push(Building {
            by,
            kind,
            shapes: vec![at],
            order: at,
            alive: true,
        });
        self.groups.len() - 1
    }

    fn join(&mut self, g: usize, at: (usize, usize)) {
        if let Some(group) = self.groups.get_mut(g) {
            group.shapes.push(at);
        }
    }

    /// Each slide's shapes not matched yet, the slide's position first.
    fn unmatched(&self) -> Vec<(usize, Vec<usize>)> {
        self.left.iter().cloned().enumerate().collect()
    }

    /// Step 1: placeholders by type and idx, the first of a key on a slide.
    fn by_placeholder(&mut self) {
        let mut by_key: HashMap<PlaceholderKey, usize> = HashMap::new();
        for (s, left) in self.unmatched() {
            let mut taken = HashSet::new();
            let mut rest = Vec::new();
            for z in left {
                let key = self.shape((s, z)).and_then(|f| f.placeholder.as_ref());
                let Some(key) = key.filter(|k| !taken.contains(*k)) else {
                    rest.push(z);
                    continue;
                };
                taken.insert(key);
                match by_key.get(key) {
                    Some(&g) => self.join(g, (s, z)),
                    None => {
                        let g = self.start(By::Placeholder, (s, z));
                        by_key.insert(key.clone(), g);
                    }
                }
            }
            if let Some(slot) = self.left.get_mut(s) {
                *slot = rest;
            }
        }
    }

    /// Step 2: names unique on their slide, on two slides or more, of one kind; the name groups.
    fn by_name(&mut self) -> Vec<usize> {
        let mut named: HashMap<(&'a str, &'static str), Vec<usize>> = HashMap::new();
        for (s, left) in self.unmatched() {
            let on_slide: Vec<&SlideShape> = left.iter().filter_map(|&z| self.shape((s, z))).collect();
            let mut counts: HashMap<&str, usize> = HashMap::new();
            for name in on_slide.iter().filter_map(|f| f.named()) {
                *counts.entry(name).or_default() += 1;
            }
            for found in on_slide {
                if let Some(name) = found.named().filter(|n| counts.get(n) == Some(&1)) {
                    named.entry((name, found.kind)).or_default().push(s);
                }
            }
        }
        let mut by_name: Vec<((&str, &str), usize)> = Vec::new();
        for (s, left) in self.unmatched() {
            let mut rest = Vec::new();
            for z in left {
                let key = self.shape((s, z)).and_then(|f| Some((f.named()?, f.kind)));
                let key = key.filter(|k| named.get(k).is_some_and(|on| on.len() >= 2 && on.contains(&s)));
                let Some(key) = key else {
                    rest.push(z);
                    continue;
                };
                match by_name.iter().find(|(k, _)| *k == key) {
                    Some(&(_, g)) => self.join(g, (s, z)),
                    None => {
                        let g = self.start(By::Name, (s, z));
                        by_name.push((key, g));
                    }
                }
            }
            if let Some(slot) = self.left.get_mut(s) {
                *slot = rest;
            }
        }
        by_name.into_iter().map(|(_, g)| g).collect()
    }

    /// Step 2b: name groups on some slides each, joined by kind and position (renamed shapes),
    /// the closest pair first, when no slide has a shape in both.
    fn join_renamed(&mut self, named: &[usize]) {
        let total = self.shapes.len();
        let partial: Vec<usize> = named
            .iter()
            .copied()
            .filter(|g| self.groups.get(*g).is_some_and(|group| group.shapes.len() < total))
            .collect();
        let mut joins: Vec<(f64, usize, usize)> = Vec::new();
        for (a_number, &a) in partial.iter().enumerate() {
            for (b_number, &b) in partial.iter().enumerate().skip(a_number + 1) {
                let same_kind = self.groups.get(a).map(|g| g.kind) == self.groups.get(b).map(|g| g.kind);
                let (Some(one), Some(other)) = (self.first_bounds(a), self.first_bounds(b)) else {
                    continue;
                };
                let distance = distance(one, other);
                if same_kind && (overlap(one, other) || distance <= POSITION_REACH) {
                    joins.push((distance, a_number, b_number));
                }
            }
        }
        joins.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
        let mut gone: HashSet<usize> = HashSet::new();
        for (_, a_number, b_number) in joins {
            let (Some(&a), Some(&b)) = (partial.get(a_number), partial.get(b_number)) else {
                continue;
            };
            let (Some(first), Some(second)) = (self.groups.get(a), self.groups.get(b)) else {
                continue;
            };
            if gone.contains(&a_number) || gone.contains(&b_number) || first.shapes.iter().any(|(s, _)| second.on(*s)) {
                continue;
            }
            // the group first met keeps its place (its shapes go back in slide order later)
            let (keep, drop, dropped) = if first.order <= second.order {
                (a, b, b_number)
            } else {
                (b, a, a_number)
            };
            let moved = self.groups.get_mut(drop).map(|g| {
                g.alive = false;
                std::mem::take(&mut g.shapes)
            });
            if let Some(group) = self.groups.get_mut(keep) {
                group.shapes.extend(moved.unwrap_or_default());
            }
            gone.insert(dropped);
        }
    }

    /// Step 3: kind and nearest box, slide by slide; a name group without a shape on the slide
    /// takes one too; a shape left starts a group. A name group's shapes then go back in
    /// slide order.
    fn by_position(&mut self) {
        let named: Vec<usize> = (0..self.groups.len())
            .filter(|g| {
                self.groups
                    .get(*g)
                    .is_some_and(|group| group.alive && group.by == By::Name)
            })
            .collect();
        let mut placed: Vec<usize> = Vec::new();
        for (s, left) in self.unmatched() {
            let pool: Vec<usize> = named.iter().chain(&placed).copied().collect();
            let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
            for &z in &left {
                let Some(found) = self.shape((s, z)) else { continue };
                let Some(one) = found.bounds else { continue };
                for (number, &g) in pool.iter().enumerate() {
                    let fits = self
                        .groups
                        .get(g)
                        .is_some_and(|group| group.kind == found.kind && !group.on(s));
                    let Some(other) = self.first_bounds(g).filter(|_| fits) else {
                        continue;
                    };
                    let distance = distance(one, other);
                    if overlap(one, other) || distance <= POSITION_REACH {
                        pairs.push((distance, z, number));
                    }
                }
            }
            pairs.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
            let (mut used_shapes, mut used_groups) = (HashSet::new(), HashSet::new());
            for (_, z, number) in pairs {
                if used_shapes.contains(&z) || used_groups.contains(&number) {
                    continue;
                }
                used_shapes.insert(z);
                used_groups.insert(number);
                if let Some(&g) = pool.get(number) {
                    self.join(g, (s, z));
                }
            }
            for z in left {
                if !used_shapes.contains(&z) {
                    let g = self.start(By::Position, (s, z));
                    placed.push(g);
                }
            }
        }
        for g in named {
            if let Some(group) = self.groups.get_mut(g) {
                group.shapes.sort_by_key(|(s, _)| *s);
            }
        }
    }
}

/// The sum of the differences of two frames' x, y, w and h, in points.
fn distance(a: Frame, b: Frame) -> f64 {
    #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
    let differences = [a.0 - b.0, a.1 - b.1, a.2 - b.2, a.3 - b.3].map(|d| d.abs() as f64);
    differences.iter().fold(0.0, |sum, d| sum + d) / EMU_PER_POINT
}

/// Whether two frames overlap (touching edges do not).
fn overlap(a: Frame, b: Frame) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}
