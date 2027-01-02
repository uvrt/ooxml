//! Owns: a `g` with `display: flex` or `grid` places its children itself. The SVG is read twice:
//! first each such group as cells ([`Reader::group`]), whose texts the caller measures
//! ([`Measure`]) and whose sizes and places `solve` finds; then as any SVG is, each cell moved to
//! its place, its text's width, a rectangle's sides and a panel ([`Reader::placed`]) what was
//! found. A child with a place of its own stays there. An SVG without such a group is read once.
//!
//! Must not: measure text, or make anything the second read does not.

mod grid;
mod lone;
mod solve;
mod style;

use super::affine::Affine;
use super::looks::Boxed;
use super::picture::is_image;
use super::style::{Document, Node};
use super::tile::{Tile, ROUND};
use super::used::{Objects, Sizing};
use super::{Around, Item, Made, Reader, Run, SvgError, TextBlock, UNDRAWN};
use crate::freeform::Point;
use ooxml_xml::Element;
use solve::{both, Box4, Cell, Group, Kind, Root, Text, Thing};
use style::places;
pub(super) use style::said_of;
use style::{Child, Look, Placing, Size};

/// A text laid out as it is, in points.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Measured {
    /// Its box before it is turned: left, top, width, height.
    pub frame: [f64; 4],
    /// How wide its widest line is.
    pub width: f64,
    /// How far below its box's top its first baseline is.
    pub first: f64,
}

/// Lays texts out, each where it stands and as wide as it says: one for each, or `None` where that
/// cannot be done. Called twice for a drawing at most, with all its texts.
pub type Measure<'m> = &'m mut dyn FnMut(&[TextBlock]) -> Option<Vec<Measured>>;

/// The characters of a text that name it.
const STARTS: usize = 24;

/// A group with less room than what is in it needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Overflow {
    /// The group ([`Item::label`]).
    pub label: String,
    /// Its id.
    pub id: Option<String>,
    /// The width and height it needs, points.
    pub needs: (f64, f64),
    /// Those it has: what it states, else to the slide's edge.
    pub has: (f64, f64),
    /// Where on the slide that room is: left, top, right, bottom; `None` for a turned group.
    pub room: Option<[f64; 4]>,
    /// The largest thing in it, on the side it is too small, and how large that is, points.
    pub largest: Option<(Part, (f64, f64))>,
}

/// What a group places, as a person finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// A shape of the slide: its address.
    Shape(String),
    /// Its id.
    Id(String),
    /// The start of its text.
    Text(String),
    /// Its tag.
    Tag(String),
}

/// What the groups that place their children did with an item.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Place {
    /// The group too small that places it, or something it is in: which of [`Design::overflow`](super::Design::overflow).
    pub short: Option<usize>,
    /// Whether it is that group's own background.
    pub panel: bool,
    /// The side its group puts it at (-1 left, 0 middle, 1 right), where it is a text and the one thing in
    /// that group's box, which has a background or a border.
    pub alone: Option<i8>,
    /// The outermost group that places it: one of its cells that grows moves the others.
    pub root: Option<usize>,
    /// Whether a cell beside it may grow, across or down, and not move it: it has a place of its own,
    /// is drawn as one with others, or the columns or the rows have stated sizes.
    pub stays: [bool; 2],
}

/// Does `each` to `items` and all that is in them.
fn everything(items: &mut [Item], each: &dyn Fn(&mut Place)) {
    for item in items {
        each(&mut item.place);
        if let Made::Group(members) = &mut item.made {
            everything(members, each);
        }
    }
}

/// What of an element's place its group found.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Spot {
    /// Its size, points.
    size: (f64, f64),
    /// A text's first baseline below its top, and its width where it wraps.
    line: (f64, Option<f64>),
    /// A group's number.
    pub group: Option<usize>,
}

/// A group whose children are placed.
#[derive(Debug, Clone)]
struct Placed {
    /// Each element in it: how far it moves, and what it is there.
    cells: Vec<Option<(Point, Option<Spot>)>>,
    short: Option<[(f64, f64); 2]>,
    largest: Vec<(usize, (f64, f64))>,
    /// Whether the slide's edge gave it its width.
    guessed: bool,
    /// Whether a column, and whether a row, of it has a stated size.
    tracks: [bool; 2],
}

/// The groups that place their children, as far as they are read.
#[derive(Default)]
pub(super) struct Groups {
    /// While they are first read: those that no other places.
    roots: Vec<Root>,
    /// Those in what is read now and has a size of its own.
    inside: Vec<usize>,
    /// How many there are.
    count: usize,
    /// Once they are placed: each, by its number, and which are roots, the next one last.
    placed: Option<Vec<Option<Placed>>>,
    order: Vec<usize>,
    /// How large each of those is.
    sizes: Vec<(f64, f64)>,
    pub overflow: Vec<Overflow>,
}

/// Whether the element `at` is a group that places its children: it says so, or it is a box in one.
pub(super) fn holds(document: &Document<'_>, at: usize) -> bool {
    let Some(node) = document.node(at) else { return false };
    places(node) || style::boxed(node) && node.parent.is_some_and(|parent| holds(document, parent))
}

/// Whether a group places its children anywhere in `document`.
pub(super) fn any(document: &Document<'_>) -> bool {
    (0..document.len()).any(|at| document.node(at).is_some_and(places))
}

impl Groups {
    /// Whether they have no places yet.
    pub(super) fn first(&self) -> bool {
        self.placed.is_none()
    }

    /// They in their places, for the second read; `None` where a text cannot be measured.
    pub(super) fn solved(mut self, measure: Measure<'_>, objects: Objects<'_>) -> Option<Groups> {
        fn placed(group: Group, guessed: bool, out: &mut Vec<Option<Placed>>) {
            let mut cells = Vec::new();
            for cell in group.cells {
                cells.push(cell.map(|cell| {
                    let spot = |line, group| Spot {
                        size: cell.size,
                        line,
                        group,
                    };
                    match cell.kind {
                        Kind::Drawn { whole, .. } => ((cell.at.0 - whole[0], cell.at.1 - whole[1]), None),
                        Kind::Text(text) => (cell.at, Some(spot(solve::line(&text), None))),
                        Kind::Bar | Kind::Back | Kind::Picture(_) | Kind::Object(_) => {
                            (cell.at, Some(spot((0.0, None), None)))
                        }
                        Kind::Group(inner) => {
                            let own = spot((0.0, None), Some(inner.id));
                            placed(*inner, false, out);
                            (cell.at, Some(own))
                        }
                    }
                }));
            }
            if let Some(place) = out.get_mut(group.id) {
                *place = Some(Placed {
                    cells,
                    short: group.short,
                    largest: group.largest,
                    guessed,
                    tracks: group.placing.way.sized(),
                });
            }
        }
        solve::solve(&mut self.roots, measure, objects)?;
        let mut out = vec![None; self.count];
        let mut order = Vec::new();
        let mut sizes = Vec::new();
        for root in self.roots {
            if let Kind::Group(group) = root.cell.kind {
                order.push(group.id);
                sizes.push(root.cell.size);
                placed(*group, root.guessed, &mut out);
            }
        }
        order.reverse();
        sizes.reverse();
        Some(Groups {
            placed: Some(out),
            order,
            sizes,
            ..Groups::default()
        })
    }
}

/// Whether the text of `block` may wrap, and its words with a line each: what no width breaks.
fn words(block: &TextBlock) -> TextBlock {
    let mut lines: Vec<Vec<Run>> = Vec::new();
    for run in block.lines.iter().flatten() {
        let mut word = String::new();
        let mut push = |word: &mut String| {
            if !word.trim().is_empty() {
                let text = std::mem::take(word);
                lines.push(vec![Run { text, ..run.clone() }]);
            }
            word.clear();
        };
        for c in run.text.chars() {
            // (a line may end after a hyphen, and before and after each Chinese or Japanese letter)
            let alone = ('\u{2E80}'..='\u{FFEF}').contains(&c);
            if c == ' ' || alone {
                push(&mut word);
            }
            word.push(c);
            if c == '-' || alone {
                push(&mut word);
            }
        }
        push(&mut word);
    }
    for run in lines.iter_mut().flatten() {
        run.text = run.text.trim().to_owned();
    }
    TextBlock {
        lines,
        width: None,
        ..block.clone()
    }
}

/// The box `item` takes, a text's aside, which goes to `texts`.
fn extent(items: Vec<Item>, all: &mut Option<Box4>, texts: &mut Vec<Text>) {
    for item in items {
        let own = match item.made {
            Made::Group(members) => {
                extent(members, all, texts);
                continue;
            }
            Made::Text(block) => {
                texts.push(Text::new(block, None));
                continue;
            }
            Made::Shape(shape) => shape.form.extent(),
            Made::Picture(picture) => picture.extent(),
        };
        *all = Some(all.map_or(own, |a| both(a, own)));
    }
}

impl Reader<'_, '_> {
    /// Whether the element `at` has a place of its own: where its box begins, or where it is moved
    /// to, unless that is where the group begins, which models write for no place at all.
    fn stays(&self, at: usize, own: &Around) -> bool {
        let number = |name: &str| self.said(at, name).and_then(|v| own.length(v, 1.0)).unwrap_or(0.0);
        let moved = |a: f64| a.abs() > 1e-6;
        let turn = self.said(at, "transform").and_then(Affine::read);
        if turn.is_some_and(|Affine([.., x, y])| moved(x) || moved(y)) {
            return true;
        }
        let tag = self.document.node(at).map_or("", Node::tag);
        let radius = |name: &str| if tag == "circle" { number("r") } else { number(name) };
        match tag {
            "text" | "rect" | "use" | "svg" | "image" | "img" => moved(number("x")) || moved(number("y")),
            "circle" | "ellipse" => {
                let begins = |middle: f64, radius: f64| !moved(middle) || !moved(middle - radius);
                !(begins(number("cx"), radius("rx")) && begins(number("cy"), radius("ry")))
            }
            _ => false,
        }
    }

    /// The straight line `at`, across or down, as what it says of its place: its length one of the
    /// room's where that is a share of it.
    fn rule(&self, at: usize, own: &Around, child: &Child) -> Option<Child> {
        let said = |name: &str| self.said(at, name).unwrap_or("0");
        let length = |name: &str| own.length(said(name), 0.0);
        let shares = |name: &str| said(name).trim().ends_with('%');
        let scale = own.matrix.scale();
        let across = (length("x2")? - length("x1")?).abs() * scale;
        let down = (length("y2")? - length("y1")?).abs() * scale;
        let flexes = child.grow > 0.0;
        let side = |shares: bool, long: f64| if shares { Size::Share(1.0) } else { Size::Points(long) };
        let (width, height) = match (shares("x2") || across > 0.0, shares("y2") || down > 0.0) {
            (true, false) if flexes || shares("x2") => (side(shares("x2"), across), Size::Points(0.0)),
            (false, true) if flexes || shares("y2") => (Size::Points(0.0), side(shares("y2"), down)),
            _ => return None,
        };
        Some(Child {
            width,
            height,
            ..child.clone()
        })
    }

    /// The text `at` as what a cell holds; `None` where it shows none.
    fn text_cell(&mut self, at: usize, own: &Around) -> Option<Kind> {
        self.seen += 1;
        let mut own = own.clone();
        own.spot = Some(Spot::default());
        let block = self.text(at, &own, "").into_iter().find_map(|item| match item.made {
            Made::Text(block) => Some(TextBlock { width: None, ..block }),
            _ => None,
        })?;
        let runs_on = own.get("white-space").is_some_and(|w| matches!(w, "nowrap" | "pre"));
        let words = (!runs_on).then(|| words(&block));
        Some(Kind::Text(Box::new(Text::new(block, words))))
    }

    /// The rectangle or picture `at` as what a cell holds, in a group whose own size is `stated`: behind
    /// the others where it is as large as the group. `None` for a picture that is not made.
    fn box_cell(&mut self, at: usize, own: &Around, child: &Child, stated: (Size, Size)) -> Option<Kind> {
        let whole = |s: Size| matches!(s, Size::Share(share) if share >= 1.0);
        let same = (child.width, child.height) == stated && child.width.points().is_some();
        let back = whole(child.width) && whole(child.height) || same && child.height.points().is_some();
        let kind = if self.document.node(at).is_some_and(|n| is_image(n.tag())) {
            self.seen += 1;
            let scale = own.matrix.scale();
            let (w, h) = self.own_size(at, own)?;
            Kind::Picture((w * scale, h * scale))
        } else {
            Kind::Bar
        };
        Some(if back { Kind::Back } else { kind })
    }

    /// The shape of the slide that the `use` `at` names, as what a cell holds.
    fn object_cell(&mut self, at: usize) -> Option<Kind> {
        let object = self.object(at)?;
        self.seen += 1;
        Some(match object.sizing {
            Sizing::Kept => Kind::Picture(object.size),
            sizing => Kind::Object(Box::new(Thing {
                tall: object.size.1,
                table: sizing == Sizing::Rows,
                object,
            })),
        })
    }

    /// The cell of the element `at` in a group drawn with `around`, whose own size is `stated`;
    /// `None` where it is not placed. Read in points of the slide, as if its corner lay at nothing.
    fn cell(&mut self, at: usize, around: &Around, stated: (Size, Size)) -> Result<Option<Cell>, SvgError> {
        let tag = self.document.node(at).map_or("", Node::tag).to_owned();
        let undrawn = tag.is_empty() || UNDRAWN.split(' ').any(|t| t == tag);
        if undrawn || self.said(at, "display") == Some("none") {
            return Ok(None);
        }
        let absolute = matches!(self.said(at, "position"), Some("absolute" | "fixed"));
        let mut plain = around.clone();
        plain.matrix = Affine::scaled((around.matrix.scale(), around.matrix.scale()), (0.0, 0.0));
        let own = self.within(at, &plain);
        if own.matrix.flat() {
            return Ok(None);
        }
        if absolute || self.stays(at, &plain) {
            // (what is in it may place its own)
            plain.loose = true;
            self.element(at, &plain)?;
            return Ok(None);
        }
        let Some(node) = self.document.node(at) else {
            return Ok(None);
        };
        let look = Look { node, own: &own };
        let (mut child, placing) = (look.child(), look.placing());
        let level = own.matrix.turned().is_some_and(|t| t.degrees == 0.0) && own.matrix.0[0] > 0.0;
        let group = places(node) || style::boxed(node);
        let kind = match tag.as_str() {
            "g" if level && group => {
                self.seen += 1;
                self.limited(around.depth)?;
                Kind::Group(Box::new(self.group(at, &own, placing, &mut child)?))
            }
            "rect" | "image" | "img" if level => match self.box_cell(at, &own, &child, stated) {
                Some(kind) => kind,
                None => return Ok(None),
            },
            "use" if level && self.object(at).is_some() => match self.object_cell(at) {
                Some(kind) => kind,
                None => return Ok(None),
            },
            "text" if level => match self.text_cell(at, &own) {
                Some(kind) => kind,
                None => return Ok(None),
            },
            _ => {
                if let Some(child) = self.rule(at, &own, &child).filter(|_| tag == "line" && level) {
                    return Ok(Some(Cell::new(child, Kind::Bar)));
                }
                let before = std::mem::take(&mut self.groups.inside);
                plain.loose = true;
                let from = self.moved.len();
                let items = self.element(at, &plain)?;
                let groups = std::mem::replace(&mut self.groups.inside, before);
                let (mut shapes, mut texts) = (None, Vec::new());
                extent(items, &mut shapes, &mut texts);
                for [x, y, w, h] in self.moved.drain(from..).map(|m| m.frame) {
                    let own = [x, y, x + w, y + h];
                    shapes = Some(shapes.map_or(own, |a| both(a, own)));
                }
                if shapes.is_none() && texts.is_empty() && groups.is_empty() {
                    return Ok(None);
                }
                // (it has the size it is drawn at)
                let child = Child {
                    width: Size::Auto,
                    height: Size::Auto,
                    basis: Size::Auto,
                    grow: 0.0,
                    ..child
                };
                let whole = [0.0; 4];
                return Ok(Some(Cell::new(
                    child,
                    Kind::Drawn {
                        shapes,
                        texts,
                        groups,
                        whole,
                    },
                )));
            }
        };
        Ok(Some(Cell::new(child, kind)))
    }

    /// The group `at` as cells.
    fn group(&mut self, at: usize, own: &Around, placing: Placing, child: &mut Child) -> Result<Group, SvgError> {
        let id = self.groups.count;
        self.groups.count += 1;
        let children = self.document.node(at).map(|n| n.children.clone()).unwrap_or_default();
        let mut cells = Vec::new();
        for element in children {
            cells.push(self.cell(element, own, (child.width, child.height))?);
        }
        let mut group = Group {
            id,
            placing,
            cells,
            short: None,
            largest: Vec::new(),
        };
        self.aligned_by_its_text(at, &mut group);
        self.as_a_tile(at, child, &mut group);
        Ok(group)
    }

    /// The group `at` no other places, first read: its cells kept, nothing made.
    fn root(&mut self, at: usize, own: &Around) -> Result<Vec<Item>, SvgError> {
        let Some(node) = self.document.node(at) else {
            return Ok(Vec::new());
        };
        let look = Look { node, own };
        let (mut child, placing) = (look.child(), look.placing());
        if node.tag() == "svg" {
            // (as large as its view)
            let scale = own.matrix.scale();
            child.width = Size::Points(own.view.0 * scale);
            child.height = Size::Points(own.view.1 * scale);
        }
        // (its place in the list is taken before those in it take theirs)
        let place = self.groups.roots.len();
        let Affine([.., x, y]) = own.matrix;
        let level = own.matrix.turned().is_some_and(|t| t.degrees == 0.0) && own.matrix.0[0] > 0.0;
        let edge = (level && !own.loose).then_some((self.edge.0 - x, self.edge.1 - y));
        let hold = Group {
            id: 0,
            placing: placing.clone(),
            cells: Vec::new(),
            short: None,
            largest: Vec::new(),
        };
        self.groups.roots.push(Root {
            cell: Cell::new(child.clone(), Kind::Group(Box::new(hold))),
            matrix: own.matrix,
            edge: edge.filter(|(w, h)| *w > 0.0 && *h > 0.0),
            guessed: false,
        });
        let before = std::mem::take(&mut self.groups.inside);
        let group = self.group(at, own, placing, &mut child)?;
        self.groups.inside = before;
        self.groups.inside.push(place);
        if let Some(root) = self.groups.roots.get_mut(place) {
            root.cell.child = child;
            root.cell.kind = Kind::Group(Box::new(group));
        }
        Ok(Vec::new())
    }

    /// What the elements in `at`, a group or an `svg`, make: each where it says, or where `at`
    /// places it.
    pub(super) fn held(&mut self, at: usize, own: &Around, label: &str) -> Result<Vec<Item>, SvgError> {
        if !holds(&self.document, at) {
            return self.children(at, own);
        }
        let mut own = own.clone();
        if self.document.node(at).is_some_and(|n| n.tag() == "svg") {
            // (it begins where its view does)
            own.matrix = own.matrix.after(&Affine::moved(own.corner.0, own.corner.1));
        }
        self.placed(at, &own, label)
    }

    /// What the group `at`, which places its children, makes: its panel, and each child in its
    /// place.
    fn placed(&mut self, at: usize, own: &Around, label: &str) -> Result<Vec<Item>, SvgError> {
        let Some(all) = &self.groups.placed else {
            return self.root(at, own);
        };
        let found = match own.spot {
            Some(spot) => spot.group.map(|group| (group, spot.size)),
            None => self.groups.order.pop().zip(self.groups.sizes.pop()),
        };
        let Some((placed, size)) = found.and_then(|(id, size)| Some((all.get(id)?.clone()?, size))) else {
            return self.children(at, own);
        };
        let short = placed.short.map(|_| self.groups.overflow.len());
        if let Some([needs, has]) = placed.short {
            let id = self.said(at, "id").map(str::to_owned);
            let k = own.matrix.scale().max(1e-9);
            let corner = |x: f64, y: f64| own.matrix.at((x / k, y / k));
            let ((left, top), (right, bottom)) = (corner(0.0, 0.0), corner(has.0, has.1));
            // (unturned, its top edge is level and runs right)
            let level = (corner(has.0, 0.0).1 - top).abs() < 0.01 && right > left && bottom > top;
            self.groups.overflow.push(Overflow {
                label: label.to_owned(),
                id,
                needs,
                has,
                room: level.then_some([left, top, right, bottom]),
                largest: self.largest(at, &placed.largest),
            });
        }
        if placed.guessed {
            self.note(
                label,
                "it states no width: it goes to the slide's edge; give it a width",
                false,
            );
        }
        let mut items = self.panel(at, own, size, label);
        everything(&mut items, &|place| {
            place.short = short;
            place.panel = short.is_some();
        });
        self.unmoved_texts(at, own, (&placed, size), label);
        let children = self.document.node(at).map(|n| n.children.clone()).unwrap_or_default();
        let scale = own.matrix.scale().max(1e-9);
        for (child, cell) in children.into_iter().zip(placed.cells) {
            let mut around = own.clone();
            around.spot = None;
            let placed_here = cell.is_some();
            let alone = own.copied || !matches!(cell, Some((_, Some(_))));
            let stays = placed.tracks.map(|stated| stated || alone);
            match cell {
                Some(((x, y), spot)) => {
                    around.matrix = own.matrix.after(&Affine::moved(x / scale, y / scale));
                    around.spot = spot;
                }
                None if self.said(child, "position").is_none() && self.stays(child, own) => {
                    self.note(
                        label,
                        "children with a place of their own (x, y, cx, cy, a moving transform) stay there: leave it out \
                         and they are placed",
                        false,
                    );
                }
                None => {}
            }
            let from = self.moved.len();
            let mut made = self.element(child, &around)?;
            for moved in self.moved.iter_mut().skip(from) {
                moved.short = moved.short.or(short.filter(|_| placed_here));
            }
            everything(&mut made, &|place| {
                place.root = Some(at);
                place.short = place.short.or(short.filter(|_| placed_here));
                place.stays = [place.stays[0] || stays[0], place.stays[1] || stays[1]];
            });
            items.append(&mut made);
        }
        if let [panel, text] = items.as_mut_slice() {
            if let (Made::Shape(_), Made::Text(block)) = (&panel.made, &text.made) {
                text.place.alone = Some(self.side_of_one(at, own, block.side));
            }
        }
        Ok(self.with_tile(at, size, label, items))
    }

    /// The thing `path` leads to from the group `at`: the first on it with an id, else the last.
    fn largest(&self, mut at: usize, path: &[(usize, (f64, f64))]) -> Option<(Part, (f64, f64))> {
        let mut found = None;
        for (n, size) in path {
            at = *self.document.node(at)?.children.get(*n)?;
            let tag = self.document.node(at).map_or("", Node::tag);
            let id = self.said(at, "id").map(|id| Part::Id(id.to_owned()));
            let part = match self.object(at) {
                Some(object) => Part::Shape(object.id),
                None if id.is_some() => return id.map(|id| (id, *size)),
                None => Part::Tag(tag.to_owned()),
            };
            found = Some((part, *size));
        }
        let (part, size) = found?;
        let words = if matches!(part, Part::Shape(_)) {
            String::new()
        } else {
            self.start(at)
        };
        Some((if words.is_empty() { part } else { Part::Text(words) }, size))
    }

    /// The start of the text in the element `at`, in one line.
    fn start(&self, at: usize) -> String {
        fn all(element: &Element, out: &mut String) {
            for child in element.children() {
                if let Some(text) = child.as_text() {
                    out.push_str(text);
                } else if let Some(element) = child.as_element() {
                    all(element, out);
                }
            }
        }
        let mut text = String::new();
        if let Some(node) = self.document.node(at) {
            all(node.element, &mut text);
        }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut out: String = text.chars().take(STARTS).collect();
        if out.len() < text.len() {
            out.push('\u{2026}');
        }
        out
    }

    /// The rectangle behind a group `size` large that has a background or a border.
    pub(super) fn panel(&mut self, at: usize, own: &Around, size: (f64, f64), label: &str) -> Vec<Item> {
        let Some(node) = self.document.node(at) else {
            return Vec::new();
        };
        let border = Look { node, own }.border();
        let tile = self
            .dressings
            .tile(at)
            .or(self.dressings.tile_of(at).map(|(_, tile)| tile));
        let fill = node
            .get("background-color")
            .or(node.get("background"))
            .map(str::to_owned)
            .or_else(|| own.boxed.as_ref().and_then(Boxed::filling))
            .or_else(|| tile.and_then(Tile::fill))
            .unwrap_or_else(|| "none".to_owned());
        if border.is_none() && matches!(fill.as_str(), "none" | "transparent") {
            return Vec::new();
        }
        let scale = own.matrix.scale().max(1e-9);
        let (w, h) = (size.0 / scale, size.1 / scale);
        let round = node
            .get("border-radius")
            .and_then(|r| own.length(r.split(' ').next()?, w.min(h)))
            .or(tile.map(|_| w.min(h) * ROUND));
        // (a tile's frame is its side, as PowerPoint has it)
        let inset = tile.is_none();
        let mut drawn = own.clone();
        // (what a group says of its shapes' paint is not of its panel)
        for name in super::INHERITED
            .split(' ')
            .filter(|n| n.starts_with("fill") || n.starts_with("stroke"))
        {
            drawn.said.remove(name);
        }
        drawn.said.insert("fill", fill);
        // (CSS has a border inside its box, a slide half outside)
        let wide = border.as_ref().map_or(0.0, |b| b.width);
        if let Some(border) = border {
            let dash = match border.style.as_str() {
                "dashed" => format!("{} {}", 3.0 * wide, 2.0 * wide),
                "dotted" => format!("{wide} {wide}"),
                _ => "none".to_owned(),
            };
            drawn.said.insert("stroke", border.colour);
            drawn.said.insert("stroke-width", wide.to_string());
            drawn.said.insert("stroke-dasharray", dash);
        }
        let wide = if inset { wide } else { 0.0 };
        let frame = [wide / 2.0, wide / 2.0, w - wide, h - wide];
        self.back(at, frame, (round.unwrap_or(0.0) - wide / 2.0).max(0.0), &drawn, label)
    }
}

/// `text`'s lines, put down one after the other in one block: a placed text is one.
pub(super) fn one_block<T>(blocks: Vec<Vec<T>>) -> Vec<Vec<T>> {
    let all: Vec<T> = blocks.into_iter().flatten().collect();
    if all.is_empty() {
        Vec::new()
    } else {
        vec![all]
    }
}

impl Around {
    /// It for what has no place of its group's.
    pub(super) fn free(&self) -> Around {
        Around {
            spot: None,
            ..self.clone()
        }
    }

    /// `block`, a text's, in the place its group gives it.
    pub(super) fn held(&self, block: TextBlock) -> TextBlock {
        let Some(spot) = self.spot else { return block };
        let side = self.text_side().unwrap_or(block.side);
        spot.holding(self, TextBlock { side, ..block })
    }

    /// Which side of its cell a text stands at, where its group says so.
    fn text_side(&self) -> Option<i8> {
        match self.get("text-align")? {
            "center" => Some(0),
            "right" | "end" => Some(1),
            "left" | "start" | "justify" => Some(-1),
            _ => None,
        }
    }
}

impl Spot {
    /// `block` in this place of what is drawn with `own`.
    fn holding(&self, own: &Around, mut block: TextBlock) -> TextBlock {
        let scale = own.matrix.scale().max(1e-9);
        let across = self.size.0 * f64::from(block.side + 1) / 2.0;
        block.at = own.matrix.at((across / scale, self.line.0 / scale));
        block.width = self.line.1;
        block
    }

    /// Its box on the slide, of what is drawn with `own`.
    pub(super) fn on_slide(&self, own: &Around) -> [f64; 4] {
        let (x, y) = own.matrix.at((0.0, 0.0));
        [x, y, self.size.0, self.size.1]
    }

    /// Its box in the units of what is drawn with `own`.
    pub(super) fn frame(&self, own: &Around) -> [f64; 4] {
        let scale = own.matrix.scale().max(1e-9);
        [0.0, 0.0, self.size.0 / scale, self.size.1 / scale]
    }
}

#[cfg(test)]
pub(super) mod tests;
