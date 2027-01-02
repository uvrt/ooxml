//! Owns: what a group does with the one thing in it: a text that says where it stands (`text-align`,
//! `text-anchor`) stands there in a row that does not say it, which CSS leaves at the start, and where texts
//! that say so are not moved that is told; an icon stands in the middle of a group that is its tile, and the
//! group is as large as that tile where it states no size.
//!
//! Must not: place anything else than as CSS does (`solve`).

use super::solve::{Group, Kind};
use super::style::{Align, Child, Look, Size, Way};
use super::{Around, Placed, Reader, Tile};

/// What is said where a text cannot stand where it says.
const UNMOVED: &str = "in a row a text is as wide as its words, so text-align and text-anchor do not move it: use \
                       justify-content on the g, or flex:1 on the text";
/// How much room a row has left where an eye sees it, points.
const SEEN: f64 = 1.0;

impl Reader<'_, '_> {
    /// Whether the group `at` says where in its row its children stand.
    fn justifies(&self, at: usize) -> bool {
        self.said(at, "justify-content").is_some_and(|j| j != "normal")
    }

    /// Puts the one text of `group`, a row, where it says it stands.
    pub(super) fn aligned_by_its_text(&self, at: usize, group: &mut Group) {
        if group.placing.way != Way::Row || self.justifies(at) {
            return;
        }
        let side = match group.placed().map(|cell| &cell.kind).collect::<Vec<_>>().as_slice() {
            [Kind::Text(text)] => text.block.side,
            _ => return,
        };
        group.placing.justify = match side {
            0 => Align::Center,
            1 => Align::End,
            _ => Align::Start,
        };
    }

    /// The side the group `at` puts its one text at, whose own side is `side`.
    pub(super) fn side_of_one(&self, at: usize, own: &Around, side: i8) -> i8 {
        let Some(node) = self.document.node(at) else {
            return side;
        };
        let placing = Look { node, own }.placing();
        let text = node.children.iter().filter_map(|child| self.document.node(*child));
        let mut text = text
            .filter(|child| child.tag() == "text")
            .map(|node| Look { node, own }.child());
        // (one deeper, in an `a`, says nothing of its place here)
        let Some(child) = text.next() else { return side };
        // (a margin that takes the room that is left)
        match (child.margins[3], child.margins[1]) {
            (None, None) => return 0,
            (None, Some(_)) => return 1,
            (Some(_), None) => return -1,
            _ => {}
        }
        let put = match placing.way {
            Way::Row if !self.justifies(at) => return side,
            Way::Row => placing.justify,
            Way::Column => child.align.unwrap_or(placing.align),
            Way::Grid { .. } => placing.items,
        };
        match put {
            Align::Start | Align::Baseline | Align::Between => -1,
            Align::Center | Align::Around | Align::Evenly => 0,
            Align::End => 1,
            Align::Stretch => side,
        }
    }

    /// Tells of the texts in the group `at`, a row `size` large with room left, that say another side than
    /// they stand at.
    pub(super) fn unmoved_texts(
        &mut self,
        at: usize,
        own: &Around,
        (placed, size): (&Placed, (f64, f64)),
        label: &str,
    ) {
        let Some(node) = self.document.node(at) else { return };
        let placing = Look { node, own }.placing();
        let cells = || placed.cells.iter().flatten();
        let several = cells().count() > 1 || self.justifies(at);
        if placing.way != Way::Row || placing.justify != Align::Start || !several {
            return;
        }
        // (how far what is only drawn reaches is not known here)
        let ends = cells().map(|((x, _), spot)| Some(x + spot.as_ref()?.size.0));
        let Some(ends) = ends.collect::<Option<Vec<f64>>>() else {
            return;
        };
        let end = ends.into_iter().fold(0.0, f64::max);
        if size.0 - placing.padding[1] - end < SEEN {
            return;
        }
        let elsewhere = |(child, cell): (&usize, &Option<_>)| {
            let Some((_, Some(spot))) = cell else { return false };
            let text = self.document.node(*child).is_some_and(|n| n.tag() == "text");
            let spot: &super::Spot = spot;
            text && spot.line.1.is_none() && {
                let around = self.within(*child, own);
                let anchored = matches!(around.get("text-anchor"), Some("middle" | "end"));
                around.text_side().map_or(anchored, |side| side >= 0)
            }
        };
        if node.children.iter().zip(&placed.cells).any(elsewhere) {
            self.note(label, UNMOVED, false);
        }
    }

    /// Makes `group`, which is the `g` `at` and where it is an icon's tile, as large as that and puts the icon
    /// in its middle, where `at` says nothing else.
    pub(super) fn as_a_tile(&self, at: usize, child: &mut Child, group: &mut Group) {
        let Some((image, tile)) = self.dressings.tile_of(at) else {
            return;
        };
        let says = |names: &[&str]| names.iter().any(|name| self.said(at, name).is_some());
        if matches!(group.placing.way, Way::Grid { .. }) {
            group.placing.way = Way::Row;
        }
        if !says(&["align-items", "place-items"]) {
            group.placing.align = Align::Center;
        }
        if !says(&["justify-content"]) {
            group.placing.justify = Align::Center;
        }
        let sized = self.says_side(image, "width") || self.says_side(image, "height");
        let cell = group.cells.iter_mut().flatten().next();
        let longer = match cell.as_ref().map(|cell| (cell, &cell.kind)) {
            Some((cell, Kind::Picture((w, h)))) => {
                let (wide, tall) = (cell.child.width.points(), cell.child.height.points());
                match (wide, tall) {
                    (Some(wide), Some(tall)) => wide.max(tall),
                    (Some(wide), None) if *w > 0.0 => wide.max(wide * h / w),
                    (None, Some(tall)) if *h > 0.0 => tall.max(tall * w / h),
                    _ => w.max(*h),
                }
            }
            // (one with a place of its own)
            _ => tile.icon().unwrap_or_default(),
        };
        let side = Size::Points(tile.for_icon(longer));
        (child.width, child.height) = match (child.width, child.height) {
            (Size::Auto, Size::Auto) => (side, side),
            (Size::Auto, tall @ Size::Points(_)) => (tall, tall),
            (wide @ Size::Points(_), Size::Auto) => (wide, wide),
            (Size::Auto, tall) => (side, tall),
            (wide, Size::Auto) => (wide, side),
            stated => stated,
        };
        let (Some(wide), Some(tall), Some(cell)) = (child.width.points(), child.height.points(), cell) else {
            return;
        };
        if let Kind::Picture((w, h)) = &mut cell.kind {
            let times = Tile::within(longer, wide.min(tall)) / longer.max(1e-9);
            if !sized && times < 1.0 {
                (*w, *h) = (*w * times, *h * times);
            }
        }
    }
}
