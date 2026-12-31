//! Owns: the sizes and places of the children of groups that place them, as CSS has them:
//! widths from the outside in, the texts measured at those, heights from the inside out, then
//! places. Every size and place is a whole number of EMU, so that equal gaps are equal in the
//! file.
//!
//! Must not: read an SVG, or measure text (its caller does, all texts at once: twice in all).

use super::super::affine::Affine;
use super::super::geometry::turned_box;
use super::super::{Object, Objects, TextBlock};
use super::style::{Align, Child, Placing, Size, Track, Way};
use super::{Measure, Measured};
use crate::freeform::MAX_COORDINATE;

/// How much larger than its room a group may be before it is told, points: what an eye sees.
const SEEN: f64 = 0.5;

/// A box left, top, right, bottom.
pub(super) type Box4 = [f64; 4];

/// A text, as it is on one line and as it wraps.
#[derive(Debug, Clone)]
pub(super) struct Text {
    pub block: TextBlock,
    /// Its words, a line each, where it may wrap.
    pub words: Option<TextBlock>,
    natural: Measured,
    longest: f64,
    /// At the width it has.
    laid: Measured,
    wraps: bool,
}

impl Text {
    pub(super) fn new(block: TextBlock, words: Option<TextBlock>) -> Text {
        Text {
            block,
            words,
            natural: Measured::default(),
            longest: 0.0,
            laid: Measured::default(),
            wraps: false,
        }
    }
}

/// What a cell holds.
#[derive(Debug, Clone)]
pub(super) enum Kind {
    Text(Box<Text>),
    /// What has a size of its own: the box of its shapes, its texts, and the groups in it that
    /// place their own children (in the list of all, each with where it stands).
    Drawn {
        shapes: Option<Box4>,
        texts: Vec<Text>,
        groups: Vec<usize>,
        /// The box of all of it.
        whole: Box4,
    },
    /// A rectangle or a straight line, whose sides may be the room's.
    Bar,
    /// A rectangle (or a picture) behind the others, as large as the group.
    Back,
    /// A picture, with its own size: a side it does not state is by its proportions.
    Picture((f64, f64)),
    /// A shape of the slide that takes any size, or a table.
    Object(Box<Thing>),
    Group(Box<Group>),
}

/// A shape the slide has already.
#[derive(Debug, Clone)]
pub(super) struct Thing {
    pub object: Object,
    /// Whether it is a table, no lower than its text.
    pub table: bool,
    /// How tall it is by itself: a table's text at the width it has.
    pub tall: f64,
}

/// A group that places its children.
#[derive(Debug, Clone)]
pub(super) struct Group {
    /// Its number among all.
    pub id: usize,
    pub placing: Placing,
    /// Each of its elements' cells; `None` for one that is not placed.
    pub cells: Vec<Option<Cell>>,
    /// What it needs and has, where that is less.
    pub short: Option<[(f64, f64); 2]>,
    /// Where it is too small, the largest cell in it on that side, and the largest in that one, each by its
    /// number among its group's elements.
    pub largest: Vec<(usize, (f64, f64))>,
}

/// A child with its place in the group that holds it, points.
#[derive(Debug, Clone)]
pub(super) struct Cell {
    pub child: Child,
    pub kind: Kind,
    pub at: (f64, f64),
    pub size: (f64, f64),
}

/// A group that no other places.
pub(super) struct Root {
    pub cell: Cell,
    /// Where its own units lie in what holds it.
    pub matrix: Affine,
    /// The room to the slide's edge, where that bounds it.
    pub edge: Option<(f64, f64)>,
    /// Whether that edge gave it its width.
    pub guessed: bool,
}

impl Root {
    /// The box it takes in what holds it.
    fn frame(&self) -> Box4 {
        let scale = self.matrix.scale().max(1e-9);
        let (w, h) = (self.cell.size.0 / scale, self.cell.size.1 / scale);
        let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].map(|p| self.matrix.at(p));
        corners.iter().fold(NOWHERE, |all, p| both(all, [p.0, p.1, p.0, p.1]))
    }
}

/// `v` as whole EMU, `less` rounded down.
fn whole(v: f64, less: bool) -> f64 {
    let emu = v * 12_700.0;
    (if less { (emu + 1e-3).floor() } else { emu.round() }) / 12_700.0
}

pub(super) fn both(a: Box4, b: Box4) -> Box4 {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

const NOWHERE: Box4 = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];

/// One of several that share a length.
#[derive(Debug, Clone, Copy)]
pub(super) struct Sharing {
    pub base: f64,
    pub floor: f64,
    pub grow: f64,
    pub shrink: f64,
}

/// How long each of `all` is in `room` (CSS Flexible Box Layout 9.7): from its base it takes its
/// part of what is left, or gives of what is missing, never under its floor.
pub(super) fn shared(all: &[Sharing], room: f64) -> Vec<f64> {
    let growing = all.iter().map(|s| s.base.max(s.floor)).sum::<f64>() < room;
    let part = |s: &Sharing| if growing { s.grow } else { s.shrink * s.base };
    let mut fixed: Vec<Option<f64>> = all
        .iter()
        .map(|s| (part(s) <= 0.0).then_some(s.base.max(s.floor)))
        .collect();
    loop {
        let open = || all.iter().zip(&fixed).filter(|(_, f)| f.is_none()).map(|(s, _)| s);
        let taken: f64 = fixed.iter().flatten().sum::<f64>() + open().map(|s| s.base).sum::<f64>();
        let parts: f64 = open().map(part).sum();
        if parts <= 0.0 {
            return fixed.into_iter().map(|f| whole(f.unwrap_or(0.0), false)).collect();
        }
        // (shares under one in all leave the rest)
        let left = (room - taken) * if growing { parts.min(1.0) } else { 1.0 };
        let sizes: Vec<f64> = all.iter().map(|s| s.base + left * part(s) / parts).collect();
        let under = |s: &Sharing, size: f64| size < s.floor - 1e-9;
        let any = all
            .iter()
            .zip(&sizes)
            .zip(&fixed)
            .any(|((s, v), f)| f.is_none() && under(s, *v));
        for ((s, v), f) in all.iter().zip(&sizes).zip(&mut fixed) {
            if f.is_none() && (!any || under(s, *v)) {
                *f = Some(if any { s.floor } else { whole(*v, true) });
            }
        }
    }
}

/// Where the first of `count` begins in a room with `free` left, and how much more is between two.
fn spread(justify: Align, free: f64, count: usize) -> (f64, f64) {
    #[allow(clippy::cast_precision_loss, reason = "a few hundred children")]
    let n = count.max(1) as f64;
    let free = free.max(0.0);
    let (first, more) = match justify {
        Align::Center => (free / 2.0, 0.0),
        Align::End => (free, 0.0),
        Align::Between if count > 1 => (0.0, free / (n - 1.0)),
        Align::Around => (free / n / 2.0, free / n),
        Align::Evenly => (free / (n + 1.0), free / (n + 1.0)),
        _ => (0.0, 0.0),
    };
    (whole(first, true), whole(more, true))
}

impl Cell {
    pub(super) fn new(child: Child, kind: Kind) -> Cell {
        Cell {
            child,
            kind,
            at: (0.0, 0.0),
            size: (0.0, 0.0),
        }
    }

    /// Its two margins across, or down, together.
    pub(super) fn margins(&self, down: bool) -> f64 {
        let [top, right, bottom, left] = self.child.margins.map(|m| m.unwrap_or(0.0));
        if down {
            top + bottom
        } else {
            left + right
        }
    }

    /// How wide it is where nothing bounds it (`most`), or at its narrowest.
    pub(super) fn wide(&self, most: bool) -> f64 {
        if !most && self.yields(self.child.width) {
            return 0.0;
        }
        if let Some(stated) = self.child.width.points() {
            return stated;
        }
        match &self.kind {
            Kind::Picture((w, h)) => match self.child.height.points() {
                Some(tall) if *h > 0.0 => tall * w / h,
                _ => *w,
            },
            Kind::Object(thing) => thing.object.size.0,
            Kind::Text(text) if most || text.words.is_none() => text.natural.frame[2],
            Kind::Text(text) => text.longest,
            Kind::Drawn { whole, .. } => whole[2] - whole[0],
            Kind::Bar | Kind::Back => 0.0,
            Kind::Group(group) => group.wide(most),
        }
    }

    /// Whether it takes the room it is given where it states no size.
    fn stretches(&self) -> bool {
        match &self.kind {
            // (a chart with a share of the room fills it both ways)
            Kind::Object(thing) => thing.table || self.child.grow > 0.0,
            kind => !matches!(kind, Kind::Drawn { .. } | Kind::Picture(_)),
        }
    }

    /// Whether it is a picture or a shape of the slide with a share of the room, `stated` its size there:
    /// it gets as small as that makes it, under its own size too. A table that states no width gets as
    /// narrow as there is room.
    fn yields(&self, stated: Size) -> bool {
        let shares = self.child.grow > 0.0 || matches!(stated, Size::Share(_));
        match &self.kind {
            Kind::Picture(_) => shares,
            Kind::Object(thing) => shares || thing.table && stated == Size::Auto,
            _ => false,
        }
    }

    /// How tall its text makes a table: no row gets lower.
    pub(super) fn rows(&self) -> Option<f64> {
        match &self.kind {
            Kind::Object(thing) if thing.table => Some(thing.tall),
            _ => None,
        }
    }

    /// Whether what it holds shares a width that nothing states.
    fn fills(&self) -> bool {
        let Kind::Group(group) = &self.kind else {
            return false;
        };
        if self.child.width.points().is_some() {
            return false;
        }
        let mut cells = group.placed();
        match &group.placing.way {
            Way::Row => cells.any(|c| c.child.grow > 0.0 || matches!(c.child.width, Size::Share(_))),
            Way::Column => cells.any(Cell::fills),
            Way::Grid { columns, .. } => {
                columns
                    .iter()
                    .any(|t| matches!(t, Track::Parts(_) | Track::Size(Size::Share(_))))
                    || cells.any(Cell::fills)
            }
        }
    }

    /// Its part in a row (or, `down`, a column) with `room` for all.
    fn sharing(&self, down: bool, room: f64) -> Sharing {
        let stated = if down { self.child.height } else { self.child.width };
        let yields = self.yields(stated);
        let (own, least) = if down {
            (self.tall(), if yields { 0.0 } else { self.least_tall() })
        } else {
            (self.wide(true), self.wide(false))
        };
        let stated = stated.of(room);
        let rows = self.rows().filter(|_| down);
        let bends = yields || matches!(self.kind, Kind::Text(_) | Kind::Group(_));
        Sharing {
            base: self.child.basis.of(room).or(stated).unwrap_or(own),
            floor: if let Some(rows) = rows {
                rows
            } else if bends {
                stated.map_or(least, |s| s.min(least))
            } else {
                stated.unwrap_or(least)
            },
            grow: self.child.grow,
            shrink: self.child.shrink,
        }
    }

    /// Gives it the width `w`, and what is in it theirs.
    pub(super) fn set_width(&mut self, w: f64) {
        self.size.0 = whole(w, false);
        match &mut self.kind {
            Kind::Text(text) => {
                // (one as wide as it is runs on: rounded, it would wrap)
                let own = (self.size.0 - text.natural.frame[2]).abs() < 3.0 / 12_700.0;
                text.wraps = text.words.is_some() && !own && self.size.0 > 0.0;
                // (its cell may be wider than a slide can have anything: its longest word is)
                text.block.width = text.wraps.then_some(self.size.0.min(MAX_COORDINATE));
            }
            Kind::Group(group) => group.set_widths(self.size.0),
            _ => {}
        }
    }

    /// The width it takes in a column `room` wide, aligned by `align`.
    pub(super) fn width_in(&self, room: f64, align: Align) -> f64 {
        let room = room - self.margins(false);
        if let Some(stated) = self.child.width.of(room) {
            return stated;
        }
        // (a bar has no width but the room's)
        if self.stretches() && (align == Align::Stretch || matches!(self.kind, Kind::Bar)) {
            return room.max(0.0);
        }
        self.wide(true).min(room.max(self.wide(false)))
    }

    /// How tall it is, at its width.
    pub(super) fn tall(&self) -> f64 {
        let stated = self.child.height.points();
        match self.rows() {
            Some(rows) => stated.map_or(rows, |s| s.max(rows)),
            None => stated.unwrap_or_else(|| self.least_tall()),
        }
    }

    /// How tall what is in it is.
    fn least_tall(&self) -> f64 {
        match &self.kind {
            Kind::Text(text) => text.laid.frame[3],
            Kind::Drawn { whole, .. } => whole[3] - whole[1],
            Kind::Bar => self.child.height.points().unwrap_or(0.0),
            Kind::Back => 0.0,
            Kind::Picture((w, h)) if *w > 0.0 => self.size.0 * h / w,
            Kind::Picture(_) => 0.0,
            Kind::Object(thing) => thing.tall,
            Kind::Group(group) => group.tall(),
        }
    }

    /// Gives it the height `h`, and what is in it theirs, and their places.
    fn set_height(&mut self, h: f64) {
        self.size.1 = whole(h, false);
        let rows = self.rows().is_some();
        match &mut self.kind {
            Kind::Group(group) => group.set_heights(self.size),
            // (it needs no more than it has got, which is what its group is told by)
            Kind::Picture(_) | Kind::Object(_) if !rows => {
                let [width, height] = [self.size.0, self.size.1].map(Size::Points);
                self.child = Child {
                    width,
                    height,
                    grow: 0.0,
                    ..self.child.clone()
                };
            }
            _ => {}
        }
    }

    /// How far below its top its first line stands.
    fn baseline(&self) -> Option<f64> {
        match &self.kind {
            Kind::Text(text) => Some(text.laid.first),
            // (it stands on the line)
            Kind::Picture(_) => Some(self.tall()),
            Kind::Group(group) => {
                let first = group.cells.iter().flatten().find(|c| !matches!(c.kind, Kind::Back))?;
                Some(group.placing.padding[0] + first.child.margins[0].unwrap_or(0.0) + first.baseline()?)
            }
            _ => None,
        }
    }

    /// Where it stands across (or down) in `room` that begins at `from`.
    pub(super) fn stand(&self, down: bool, (from, room): (f64, f64), align: Align) -> f64 {
        let [top, right, bottom, left] = self.child.margins;
        let (before, after, size) = if down {
            (top, bottom, self.size.1)
        } else {
            (left, right, self.size.0)
        };
        let free = (room - size - before.unwrap_or(0.0) - after.unwrap_or(0.0)).max(0.0);
        let more = match (before, after) {
            (None, None) => free / 2.0,
            (None, _) => free,
            (_, None) => 0.0,
            _ => spread(align, free, 1).0,
        };
        from + before.unwrap_or(0.0) + whole(more, true)
    }

    /// Does `each` to every text in it.
    fn texts(&mut self, each: &mut dyn FnMut(&mut Text, bool)) {
        match &mut self.kind {
            Kind::Text(text) => each(text, true),
            Kind::Drawn { texts, .. } => texts.iter_mut().for_each(|t| each(t, false)),
            Kind::Group(group) => group.cells.iter_mut().flatten().for_each(|c| c.texts(each)),
            Kind::Bar | Kind::Back | Kind::Picture(_) | Kind::Object(_) => {}
        }
    }

    /// Lays every table in it out at the width it has; `None` where one cannot be.
    fn tables(&mut self, tall: &dyn Fn(&str, f64) -> Option<f64>) -> Option<()> {
        match &mut self.kind {
            Kind::Object(thing) if thing.table => thing.tall = tall(&thing.object.id, self.size.0)?,
            Kind::Group(group) => {
                for cell in group.cells.iter_mut().flatten() {
                    cell.tables(tall)?;
                }
            }
            _ => {}
        }
        Some(())
    }

    /// The box of what is drawn in it, the groups among `later` (the first of them number `from`)
    /// as they are by now.
    fn drawn(&mut self, later: &[Root], from: usize) {
        match &mut self.kind {
            Kind::Drawn {
                shapes,
                texts,
                groups,
                whole,
            } => {
                let texts = texts.iter().map(|t| turned_box(t.natural.frame, t.block.degrees));
                let groups = groups.iter().filter_map(|g| later.get(g.checked_sub(from)?));
                let groups = groups.map(Root::frame);
                let all = shapes.iter().copied().chain(texts).chain(groups).fold(NOWHERE, both);
                *whole = if all.iter().all(|v| v.is_finite()) {
                    all
                } else {
                    [0.0; 4]
                };
            }
            Kind::Group(group) => group.cells.iter_mut().flatten().for_each(|c| c.drawn(later, from)),
            _ => {}
        }
    }

    /// Finds the outermost groups in it whose content needs more than they have.
    fn told(&mut self, has: (f64, f64)) {
        let Kind::Group(group) = &mut self.kind else { return };
        let needs = (group.wide(false), group.tall());
        if needs.0 > has.0 + SEEN || needs.1 > has.1 + SEEN {
            group.short = Some([(needs.0.max(self.size.0), needs.1.max(self.size.1)), has]);
            let down = needs.1 > has.1 + SEEN;
            let mut inside: &Group = group;
            let mut largest = Vec::new();
            loop {
                let long = |c: &Cell| if down { c.size.1 } else { c.size.0 };
                let cells = inside.cells.iter().enumerate();
                let cells = cells.filter_map(|(n, c)| Some((n, c.as_ref()?)));
                let cells = cells.filter(|(_, c)| !matches!(c.kind, Kind::Back));
                // (the first of those that are as large)
                let most = cells.rev().max_by(|a, b| long(a.1).total_cmp(&long(b.1)));
                let Some((n, cell)) = most else { break };
                largest.push((n, cell.size));
                match &cell.kind {
                    Kind::Group(own) => inside = own,
                    _ => break,
                }
            }
            group.largest = largest;
            return;
        }
        for cell in group.cells.iter_mut().flatten() {
            cell.told(cell.size);
        }
    }
}

impl Group {
    /// What its padding takes across and down.
    fn ends(&self) -> (f64, f64) {
        let [top, right, bottom, left] = self.placing.padding;
        (left + right, top + bottom)
    }

    /// The cells it places after each other.
    pub(super) fn placed(&self) -> impl Iterator<Item = &Cell> {
        self.cells.iter().flatten().filter(|c| !matches!(c.kind, Kind::Back))
    }

    pub(super) fn placed_mut(&mut self) -> impl Iterator<Item = &mut Cell> {
        self.cells
            .iter_mut()
            .flatten()
            .filter(|c| !matches!(c.kind, Kind::Back))
    }

    /// What the gaps between `count` take.
    pub(super) fn gaps(gap: f64, count: usize) -> f64 {
        #[allow(clippy::cast_precision_loss, reason = "a few hundred children")]
        let gaps = count.saturating_sub(1) as f64;
        gap * gaps
    }

    fn wide(&self, most: bool) -> f64 {
        let wide = |c: &Cell| c.wide(most) + c.margins(false);
        self.ends().0
            + match &self.placing.way {
                Way::Row => {
                    let base = |c: &Cell| match c.child.basis.points().filter(|b| most && *b > 0.0) {
                        Some(basis) => basis + c.margins(false),
                        None => wide(c),
                    };
                    self.placed().map(base).sum::<f64>() + Self::gaps(self.placing.gaps.0, self.placed().count())
                }
                Way::Column => self.placed().map(wide).fold(0.0, f64::max),
                Way::Grid { columns, .. } => self.columns_wide(columns, most),
            }
    }

    fn set_widths(&mut self, w: f64) {
        let room = (w - self.ends().0).max(0.0);
        let gap = self.placing.gaps.0;
        let align = self.placing.align;
        match self.placing.way.clone() {
            Way::Row => {
                let count = self.placed().count();
                let margins: f64 = self.placed().map(|c| c.margins(false)).sum();
                let all: Vec<Sharing> = self.placed().map(|c| c.sharing(false, room)).collect();
                let sizes = shared(&all, room - margins - Self::gaps(gap, count));
                self.placed_mut().zip(sizes).for_each(|(c, w)| c.set_width(w));
            }
            Way::Column => {
                for cell in self.placed_mut() {
                    cell.set_width(cell.width_in(room, cell.child.align.unwrap_or(align)));
                }
            }
            Way::Grid { columns, .. } => self.set_columns(&columns, room),
        }
        for cell in self.cells.iter_mut().flatten().filter(|c| matches!(c.kind, Kind::Back)) {
            cell.set_width(w);
        }
    }

    fn tall(&self) -> f64 {
        let tall = |c: &Cell| c.tall() + c.margins(true);
        self.ends().1
            + match &self.placing.way {
                Way::Row => {
                    let (above, below) = self.lines();
                    self.placed().map(tall).fold(above + below, f64::max)
                }
                Way::Column => {
                    let base = |c: &Cell| {
                        c.child
                            .basis
                            .points()
                            .map_or(tall(c), |b| tall(c).max(b + c.margins(true)))
                    };
                    self.placed().map(base).sum::<f64>() + Self::gaps(self.placing.gaps.1, self.placed().count())
                }
                Way::Grid { columns, rows } => self.rows_tall(columns.len(), rows),
            }
    }

    /// How far the cells of a row that stand on one line reach above it, and below.
    fn lines(&self) -> (f64, f64) {
        let align = self.placing.align;
        let on = self
            .placed()
            .filter(|c| c.child.align.unwrap_or(align) == Align::Baseline);
        on.fold((0.0, 0.0), |(above, below): (f64, f64), c| {
            let first = c.child.margins[0].unwrap_or(0.0) + c.baseline().unwrap_or(c.tall());
            (above.max(first), below.max(c.tall() + c.margins(true) - first))
        })
    }

    /// Gives its cells their heights and places; its own size is `size`.
    fn set_heights(&mut self, size: (f64, f64)) {
        let (across, down) = self.ends();
        let room = ((size.0 - across).max(0.0), (size.1 - down).max(0.0));
        let from = (self.placing.padding[3], self.placing.padding[0]);
        let (align, justify) = (self.placing.align, self.placing.justify);
        let count = self.placed().count();
        match self.placing.way.clone() {
            Way::Row => {
                let above = self.lines().0;
                for cell in self.placed_mut() {
                    let align = cell.child.align.unwrap_or(align);
                    cell.fill_height(room.1, align);
                    cell.at.1 = match (align, cell.baseline()) {
                        (Align::Baseline, Some(first)) => from.1 + whole(above - first, false),
                        _ => cell.stand(true, (from.1, room.1), align),
                    };
                }
                self.along(false, (from.0, room.0), justify);
            }
            Way::Column => {
                let margins: f64 = self.placed().map(|c| c.margins(true)).sum();
                let all: Vec<Sharing> = self.placed().map(|c| c.sharing(true, room.1)).collect();
                let sizes = shared(&all, room.1 - margins - Self::gaps(self.placing.gaps.1, count));
                for (cell, h) in self.placed_mut().zip(sizes) {
                    cell.set_height(h);
                    cell.at.0 = cell.stand(false, (from.0, room.0), cell.child.align.unwrap_or(align));
                }
                self.along(true, (from.1, room.1), justify);
            }
            Way::Grid { columns, rows } => self.set_rows((&columns, &rows), from, room),
        }
        for cell in self.cells.iter_mut().flatten().filter(|c| matches!(c.kind, Kind::Back)) {
            cell.set_height(size.1);
        }
    }

    /// Places its cells one after the other across (or down) `room` that begins at `from`.
    fn along(&mut self, down: bool, (from, room): (f64, f64), justify: Align) {
        let gap = if down { self.placing.gaps.1 } else { self.placing.gaps.0 };
        let size = |c: &Cell| if down { c.size.1 } else { c.size.0 };
        let ends = |c: &Cell| {
            let [top, right, bottom, left] = c.child.margins;
            if down {
                [top, bottom]
            } else {
                [left, right]
            }
        };
        let count = self.placed().count();
        let taken: f64 = self.placed().map(|c| size(c) + c.margins(down)).sum();
        let free = (room - taken - Self::gaps(gap, count)).max(0.0);
        #[allow(clippy::cast_precision_loss, reason = "a few hundred children")]
        let open = self.placed().flat_map(ends).filter(Option::is_none).count() as f64;
        // (margins that take what is left leave nothing to spread)
        let own = whole(free / open.max(1.0), true);
        let (first, more) = if open > 0.0 {
            (0.0, 0.0)
        } else {
            spread(justify, free, count)
        };
        let mut at = from + first;
        for cell in self.placed_mut() {
            let [before, after] = ends(cell).map(|m| m.unwrap_or(own));
            at += before;
            if down {
                cell.at.1 = at;
            } else {
                cell.at.0 = at;
            }
            at += size(cell) + after + gap + more;
        }
    }
}

impl Cell {
    /// Gives it its height in a row (of a group or a grid) `room` tall.
    pub(super) fn fill_height(&mut self, room: f64, align: Align) {
        let room = room - self.margins(true);
        let fills = align == Align::Stretch && self.stretches() || matches!(self.kind, Kind::Bar);
        let rows = self.rows();
        let own = match self.child.height.of(room) {
            Some(stated) => stated.max(rows.unwrap_or(0.0)),
            // (a text is as tall as its lines, a table as its rows: it stands at the top)
            None if fills && rows.is_none() && !matches!(self.kind, Kind::Text(_)) => room.max(0.0),
            None => self.least_tall(),
        };
        self.set_height(own);
    }
}

/// Measures what `asks` gives of every text of `roots` and lets `takes` take it, in one call.
fn measured(
    roots: &mut [Root],
    measure: Measure<'_>,
    asks: &dyn Fn(&Text, bool) -> Vec<TextBlock>,
    takes: &dyn Fn(&mut Text, &mut dyn Iterator<Item = Measured>),
) -> Option<()> {
    let mut blocks = Vec::new();
    let mut each = |visit: &mut dyn FnMut(&mut Text, bool)| {
        roots.iter_mut().for_each(|r| r.cell.texts(visit));
    };
    each(&mut |text, placed| blocks.extend(asks(text, placed)));
    if blocks.is_empty() {
        return Some(());
    }
    let mut found = measure(&blocks).filter(|f| f.len() == blocks.len())?.into_iter();
    each(&mut |text, placed| {
        let count = asks(text, placed).len();
        takes(text, &mut found.by_ref().take(count));
    });
    Some(())
}

/// Gives every group of `roots` its size and its children theirs, and their places; `None` where
/// a text or a table cannot be measured.
pub(super) fn solve(roots: &mut [Root], measure: Measure<'_>, objects: Objects<'_>) -> Option<()> {
    let natural = |text: &Text, _: bool| std::iter::once(&text.block).chain(&text.words).cloned().collect();
    measured(roots, &mut *measure, &natural, &|text, found| {
        text.natural = found.next().unwrap_or_default();
        text.laid = text.natural;
        text.longest = found.next().map_or(0.0, |m| m.width);
    })?;
    // (one that lies in another comes after it, and is that one's to have the size of)
    for at in (0..roots.len()).rev() {
        let (before, later) = roots.split_at_mut(at + 1);
        let Some(root) = before.last_mut() else { continue };
        root.cell.drawn(later, at + 1);
        let stated = root.cell.child.width.points();
        let own = match (stated, root.edge) {
            (Some(stated), _) => stated,
            (None, Some((edge, _))) => {
                let most = root.cell.wide(true);
                root.guessed = root.cell.fills() || most > edge;
                if root.guessed {
                    edge
                } else {
                    most
                }
            }
            (None, None) => root.cell.wide(true),
        };
        root.cell.set_width(own);
    }
    let wrapped = |text: &Text, _: bool| text.wraps.then(|| text.block.clone()).into_iter().collect();
    measured(roots, measure, &wrapped, &|text, found| {
        if let Some(laid) = found.next() {
            text.laid = laid;
        }
    })?;
    roots.iter_mut().try_for_each(|root| root.cell.tables(objects.tall))?;
    for at in (0..roots.len()).rev() {
        let (before, later) = roots.split_at_mut(at + 1);
        let Some(root) = before.last_mut() else { continue };
        root.cell.drawn(later, at + 1);
        root.cell.set_height(root.cell.tall());
        let (own, child) = (root.cell.size, &root.cell.child);
        let edge = root.edge.unwrap_or((f64::INFINITY, f64::INFINITY));
        let has = |stated: Size, own: f64, edge: f64| if stated.points().is_some() { own } else { own.min(edge) };
        let has = (has(child.width, own.0, edge.0), has(child.height, own.1, edge.1));
        root.cell.told(has);
    }
    Some(())
}

/// A text's place in its cell: how far below its top its first line stands, and its width where
/// it wraps.
pub(super) fn line(text: &Text) -> (f64, Option<f64>) {
    (text.laid.first, text.block.width)
}
