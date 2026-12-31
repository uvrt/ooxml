//! Owns: one drafted slide's shapes, as pptx-agent 0.1.27's `outline/draft.py` builds them
//! (`_build`): the heading in the title placeholder (a text box in the title's place where
//! the layout has none), each text item in the placeholder its comment names (made where the
//! layout lacks it) or the next free one, else in a text box of a grid over the content area
//! below the title; the placeholders nothing went into removed; the shapes in the outline's
//! order; a hidden slide's `show`; the speaker notes.
//!
//! Must not: choose a layout, write a paragraph (`write`), or make a table or a picture
//! (`objects`).

use super::layouts::{placeholder_of, text_type, title_type};
use super::objects::Images;
use super::outline::{plain, Block, ItemKind, SlideDraft};
use super::values::{few, Kept, Values};
use super::write::{a, fill_body, master_kind, notes_chain, slide_chain, tree_shapes, Writer};
use crate::edit::Working;
use crate::shapes::new_look::begun;
use crate::slides::empty_placeholders::layout_placeholder;
use crate::text::notes_made;
use ooxml_base::pystr::py_int;
use ooxml_drawingml::shape_props::Transform;
use ooxml_slides::default_text::Made;
use ooxml_slides::new_look::NewLook;
use ooxml_slides::new_parts::{notes, p};
use ooxml_slides::new_shapes::{
    default_name, placeholder, text_box, Autofit, NewPlaceholder, NewShape, PlaceholderText, TEXT_BOX_NAME,
};
use ooxml_slides::LedgerKey;
use ooxml_tools::ToolError;
use ooxml_tools_pictures::PictureInputs;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::{Element, Tree};
use std::sync::Arc;

const WHERE: &str = "tools-slides:draft";
/// The smallest height a free text box is given (one line of 18 pt; 0.1's `_LINE`).
const LINE: i64 = 369_332;
/// 0.1 in.
const TENTH_INCH: i64 = 91_440;

/// A frame: left, top, width, height.
pub(super) type Frame = (i64, i64, i64, i64);
/// A placeholder's type and idx.
pub(super) type Ph = (Option<String>, Option<i64>);

pub(super) fn internal(message: &str) -> ToolError {
    ToolError::internal(message, WHERE)
}

/// A shape's placeholder (0.1's `_ph`: its first `p:ph`).
fn ph(shape: &Element) -> Option<Ph> {
    placeholder_of(shape).map(|ph| (attr(ph, "type").map(str::to_owned), attr(ph, "idx").and_then(py_int)))
}

/// The id a shape of the slide has.
fn own_id(shape: &Element) -> &str {
    let own = elements(shape).find_map(|e| child(e, "cNvPr"));
    own.and_then(|own| attr(own, "id")).unwrap_or_default()
}

/// An `a:xfrm`'s frame, where it has an offset and an extent (0.1's `_frame`).
fn frame_of(xfrm: Option<&Element>) -> Option<Frame> {
    let xfrm = xfrm?;
    let (off, ext) = (child(xfrm, "off")?, child(xfrm, "ext")?);
    let get = |e: &Element, name: &str| attr(e, name).and_then(py_int).unwrap_or(0);
    Some((get(off, "x"), get(off, "y"), get(ext, "cx"), get(ext, "cy")))
}

fn own_xfrm(shape: &Element) -> Option<&Element> {
    child(shape, "spPr").and_then(|s| child(s, "xfrm"))
}

/// What the slide's parts give its shapes: its layout's and master's roots and the slide
/// size.
pub(crate) struct Sheets {
    pub layout: Option<Tree>,
    pub master: Option<Tree>,
    pub presentation: Option<Tree>,
    /// Its theme's part.
    pub theme: Option<String>,
    pub size: (i64, i64),
}

impl Sheets {
    /// The master placeholder of `kind` (its type, `obj` where it states none) and its
    /// frame (0.1's `_master_frame`): the first such shape's, which may have none.
    fn master_frame(&self, kind: &str) -> Option<Frame> {
        let master = self.master.as_ref()?;
        let shape = tree_shapes(master.root())
            .find(|s| placeholder_of(s).is_some_and(|ph| attr(ph, "type").unwrap_or("obj") == kind))?;
        frame_of(own_xfrm(shape))
    }

    /// The master's frame of `kind` where it has a size; else `fallback`'s fractions of the
    /// slide (0.1's `_content_area`, `_title_area`).
    fn area(&self, kind: &str, fallback: [f64; 4]) -> Frame {
        if let Some(found) = self.master_frame(kind).filter(|f| f.2 > 0 && f.3 > 0) {
            return found;
        }
        let (width, height) = self.size;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            reason = "a slide's size in EMU"
        )]
        let part = |of: i64, k: f64| (of as f64 * k).round_ties_even() as i64;
        let [x, y, w, h] = fallback;
        (part(width, x), part(height, y), part(width, w), part(height, h))
    }

    /// The frame a placeholder without its own is drawn with (0.1's `_inherited_xfrm`): its
    /// layout placeholder's where that has an offset, else the master's of its kind.
    fn inherited(&self, placeholder: &Ph) -> Option<Frame> {
        let layout = self.layout.as_ref()?;
        let shape = layout_placeholder(layout.root(), placeholder.0.as_deref(), placeholder.1)?;
        if let Some(xfrm) = own_xfrm(shape).filter(|x| child(x, "off").is_some()) {
            return frame_of(Some(xfrm));
        }
        let ph = child(shape, "nvSpPr")
            .and_then(|n| child(n, "nvPr"))
            .and_then(|n| child(n, "ph"));
        let kind = master_kind(ph.and_then(|p| attr(p, "type")));
        let master = self.master.as_ref()?;
        let found = tree_shapes(master.root()).filter(|s| local(s) == "sp").find(|s| {
            child(s, "nvSpPr")
                .and_then(|n| child(n, "nvPr"))
                .and_then(|n| child(n, "ph"))
                .is_some_and(|ph| master_kind(attr(ph, "type")) == kind)
        })?;
        frame_of(own_xfrm(found))
    }

    /// `area` starting below the heading's bounds, never over it (0.1's `_below`).
    fn below(&self, area: Frame, heading: Option<(&Element, Option<Ph>)>) -> Frame {
        let Some((shape, placeholder)) = heading else {
            return area;
        };
        let bounds = frame_of(own_xfrm(shape)).or_else(|| placeholder.and_then(|p| self.inherited(&p)));
        let Some((_, top, _, height)) = bounds else {
            return area;
        };
        let title_bottom = top + height;
        let (x, y, width, height) = area;
        if title_bottom <= y {
            return area;
        }
        let mut gap = TENTH_INCH;
        if let Some(master_title) = self.master_frame("title") {
            gap = gap.max(y - (master_title.1 + master_title.3));
        }
        let top = title_bottom + gap;
        let mut bottom = y + height;
        if bottom - top < 2 * LINE {
            bottom = (self.size.1 - TENTH_INCH).min(top + 2 * LINE);
        }
        (x, top, width, (bottom - top).max(1))
    }
}

/// `count` cells filling `area`: as many rows as a line of text allows, then columns (0.1's
/// `_grid`).
fn grid(area: Frame, count: usize) -> Vec<Frame> {
    let (x, y, width, height) = area;
    let count = i64::try_from(count).unwrap_or(i64::MAX);
    let rows_max = (height.div_euclid(LINE)).max(1);
    let columns = (count + rows_max - 1) / rows_max.max(1);
    let rows = (count + columns.max(1) - 1) / columns.max(1);
    let (cell_w, cell_h) = (width.div_euclid(columns.max(1)), height.div_euclid(rows.max(1)));
    (0..count)
        .map(|k| (x + (k / rows) * cell_w, y + (k % rows) * cell_h, cell_w, cell_h))
        .collect()
}

/// A shape of the slide as the build leaves it: as it was, written, or new.
pub(super) struct Slot {
    pub element: Element,
    pub placeholder: Option<Ph>,
    /// Text went into it, or the outline names it.
    pub used: bool,
}

/// One drafted slide's build.
pub(crate) struct Build<'w> {
    pub working: &'w mut Working,
    pub slide: u32,
    pub part: String,
    pub sheets: Sheets,
    pub language: String,
    /// The values the outline's texts name, and those its shapes have.
    pub values: &'w Values<'w>,
    pub kept: Kept,
    /// The outline's images, by the source its pictures name.
    pub images: &'w Images,
    /// What a picture is placed with (an SVG's fallback drawn).
    pub pictures: PictureInputs<'w>,
    /// The look of its text boxes, once it has one.
    pub look: Option<NewLook>,
}

impl Build<'_> {
    /// `draft` built on the new slide (0.1's `_build`).
    ///
    /// # Errors
    /// As [`Working::tree`], an internal error for a slide with no shape tree.
    pub(crate) fn build(&mut self, draft: &SlideDraft) -> Result<(), ToolError> {
        let tree = self.working.tree(&self.part)?;
        let sp_tree = child(tree.root(), "cSld")
            .and_then(|c| child(c, "spTree"))
            .ok_or_else(|| internal("a new slide has no shape tree"))?;
        let originals: Vec<Arc<Element>> = sp_tree.child_elements().cloned().collect();
        let mut slots: Vec<Slot> = Vec::new();
        let mut kept: Vec<Option<usize>> = Vec::new();
        for original in &originals {
            let is_placeholder = local(original) == "sp"
                && child(original, "nvSpPr")
                    .and_then(|n| child(n, "nvPr"))
                    .and_then(|n| child(n, "ph"))
                    .is_some();
            kept.push(is_placeholder.then_some(slots.len()));
            if is_placeholder {
                slots.push(Slot {
                    element: (**original).clone(),
                    placeholder: ph(original),
                    used: false,
                });
            }
        }
        let mut available: Vec<usize> = (0..slots.len()).collect();
        let front = self.title(&mut slots, &mut available, draft)?;
        let order = self.items(&mut slots, &mut available, draft, &front)?;
        let root = self.arranged(&tree, &originals, &kept, &slots, &front, &order, draft.hidden)?;
        self.working.put(&self.part, tree.with_root(Arc::new(root)));
        std::mem::take(&mut self.kept).keep(self.working, &self.part, self.slide)?;
        if !draft.notes.is_empty() {
            self.notes(&draft.notes)?;
        }
        Ok(())
    }

    /// The heading in the title placeholder, else in a text box in the title's place (0.1's
    /// `_build`, its title): the slot it went into, if any.
    fn title(
        &mut self,
        slots: &mut Vec<Slot>,
        available: &mut Vec<usize>,
        draft: &SlideDraft,
    ) -> Result<Vec<usize>, ToolError> {
        let title = available
            .iter()
            .position(|k| {
                slots
                    .get(*k)
                    .is_some_and(|s| title_type(s.placeholder.as_ref().and_then(|p| p.0.as_deref())))
            })
            .map(|at| available.remove(at));
        let heading_text = !plain(&draft.heading)
            .trim_matches(ooxml_base::pystr::py_space)
            .is_empty();
        if let Some(title) = title {
            if heading_text || draft.title_named {
                let blocks = if draft.heading.is_empty() {
                    Vec::new()
                } else {
                    vec![Block::P(draft.heading.clone(), String::new())]
                };
                self.write_into(slots, title, &blocks)?;
            }
            return Ok(slots.get(title).filter(|s| s.used).map(|_| title).into_iter().collect());
        }
        if !heading_text {
            return Ok(Vec::new());
        }
        let frame = self.sheets.area("title", [0.07, 0.05, 0.86, 0.19]);
        let at = self.new_text_box(slots, frame)?;
        self.write_into(slots, at, &[Block::P(draft.heading.clone(), String::new())])?;
        Ok(vec![at])
    }

    /// The items written (0.1's `_build`, its items): one naming a placeholder takes it (a
    /// text item's made where the layout lacks it), the rest fill free ones in layout order,
    /// else text boxes in a grid below the heading `front`; the slots in the outline's order.
    fn items(
        &mut self,
        slots: &mut Vec<Slot>,
        available: &mut Vec<usize>,
        draft: &SlideDraft,
        front: &[usize],
    ) -> Result<Vec<usize>, ToolError> {
        let mut placed: Vec<Option<usize>> = Vec::new();
        for item in &draft.items {
            let mut target = None;
            if let Some(wanted) = item.hint.as_ref().and_then(|h| h.placeholder.as_ref()) {
                target = take(slots, available, wanted);
                if target.is_none() && item.kind == ItemKind::Text {
                    target = Some(self.new_placeholder(slots, wanted)?);
                }
            }
            placed.push(target);
        }
        for (item, target) in draft.items.iter().zip(placed.iter_mut()) {
            if target.is_none() && item.hint.is_none() {
                *target = free_placeholder(slots, available, item.kind);
            }
        }
        let free = draft
            .items
            .iter()
            .zip(&placed)
            .filter(|(item, target)| target.is_none() && (!item.blocks.is_empty() || item.kind != ItemKind::Text))
            .count();
        let heading = front
            .first()
            .and_then(|k| slots.get(*k))
            .map(|s| (&s.element, s.placeholder.clone()));
        let content = self.sheets.area("body", [0.07, 0.27, 0.86, 0.63]);
        let mut cells = grid(self.sheets.below(content, heading), free).into_iter();
        let mut order = Vec::new();
        for (item, target) in draft.items.iter().zip(placed) {
            let mut cell = || cells.next().ok_or_else(|| internal("a grid cell short"));
            if item.kind != ItemKind::Text {
                // a table or a picture takes its placeholder's frame, else the next cell
                let adopted = target.and_then(|t| slots.get(t)).and_then(|s| s.placeholder.clone());
                let frame = match &adopted {
                    Some(ph) => self
                        .sheets
                        .inherited(ph)
                        .ok_or_else(|| internal("a placeholder without a frame"))?,
                    None => cell()?,
                };
                order.push(match item.kind {
                    ItemKind::Table => self.new_table(slots, &item.blocks, frame, adopted)?,
                    _ => self.new_picture(slots, &item.blocks, frame, adopted)?,
                });
            } else if let Some(target) = target {
                self.write_into(slots, target, &item.blocks)?;
                order.push(target);
            } else if !item.blocks.is_empty() {
                let at = self.new_text_box(slots, cell()?)?;
                self.write_into(slots, at, &item.blocks)?;
                order.push(at);
            }
        }
        Ok(order)
    }

    /// The slide's root with its shape tree as the build leaves it (0.1's reordering): the
    /// shapes it did not move, without the placeholders nothing went into; then the title
    /// and the items' shapes in the outline's order; then the tree's `p:extLst`.
    #[allow(clippy::too_many_arguments, reason = "the build's state, read once")]
    fn arranged(
        &self,
        tree: &Tree,
        originals: &[Arc<Element>],
        kept: &[Option<usize>],
        slots: &[Slot],
        front: &[usize],
        order: &[usize],
        hidden: bool,
    ) -> Result<Element, ToolError> {
        let moved: Vec<usize> = front.iter().chain(order).copied().collect();
        let mut children: Vec<Owned> = Vec::new();
        let mut tail: Vec<Owned> = Vec::new();
        for (original, slot) in originals.iter().zip(kept) {
            match slot {
                Some(k) if moved.contains(k) || !slots.get(*k).is_some_and(|s| s.used) => {}
                Some(k) => children.extend(slots.get(*k).map(|s| Owned::open(&s.element))),
                None if local(original) == "extLst" => tail.push(Owned::open(original)),
                None => children.push(Owned::open(original)),
            }
        }
        children.extend(
            moved
                .iter()
                .filter_map(|k| slots.get(*k))
                .map(|s| Owned::open(&s.element)),
        );
        children.extend(tail);
        let mut root = Owned::open(tree.root());
        if hidden {
            root.set_attr("show", "0");
        }
        let sp_tree = root
            .child("cSld")
            .and_then(|c| c.child("spTree"))
            .ok_or_else(|| internal("a new slide has no shape tree"))?;
        for (place, _) in sp_tree.elements().into_iter().rev() {
            sp_tree.remove(place);
        }
        for shape in children {
            sp_tree.push(shape);
        }
        Ok(root.close())
    }

    /// A new text box in `frame` (0.1's `slide.add_textbox`), as a slot.
    fn new_text_box(&mut self, slots: &mut Vec<Slot>, frame: Frame) -> Result<usize, ToolError> {
        let id = self.new_id()?;
        let name = default_name(TEXT_BOX_NAME, id);
        let (x, y, cx, cy) = frame;
        let shape = NewShape {
            id,
            name: &name,
            frame: Transform {
                x,
                y,
                cx,
                cy,
                ..Transform::default()
            },
            language: &self.language,
        };
        let theme = self.sheets.theme.as_deref();
        let element = text_box(&shape, Autofit::Shape);
        let (element, look) = begun(self.working, &self.part, theme, Made::TextBox, &element)?;
        self.look = Some(look);
        slots.push(Slot {
            element,
            placeholder: None,
            used: true,
        });
        Ok(slots.len() - 1)
    }

    /// A placeholder the layout does not have, inheriting from the master by type (0.1's
    /// `_new_placeholder`), as a slot.
    fn new_placeholder(&mut self, slots: &mut Vec<Slot>, wanted: &Ph) -> Result<usize, ToolError> {
        let id = self.new_id()?;
        let element = placeholder(&NewPlaceholder {
            id,
            name: &format!("Placeholder {}", id.saturating_sub(1)),
            kind: wanted.0.as_deref(),
            idx: wanted.1,
            frame: None,
            text: PlaceholderText::Empty(&self.language),
        });
        slots.push(Slot {
            element,
            placeholder: Some(wanted.clone()),
            used: false,
        });
        Ok(slots.len() - 1)
    }

    pub(super) fn new_id(&mut self) -> Result<u64, ToolError> {
        self.working
            .new_shape_ids(&LedgerKey::Slide(self.slide), &self.part, 1)?
            .first()
            .copied()
            .ok_or_else(|| internal("the ledger drew no id"))
    }

    /// `blocks` written into the slot `at`'s text body (0.1's `_write_text`); it is used.
    fn write_into(&mut self, slots: &mut [Slot], at: usize, blocks: &[Block]) -> Result<(), ToolError> {
        let Some(slot) = slots.get_mut(at) else {
            return Err(internal("no such slot"));
        };
        let placeholder = slot.placeholder.as_ref().map(|(k, i)| (k.as_deref(), *i));
        let chain = slide_chain(
            &slot.element,
            placeholder,
            self.sheets.layout.as_ref().map(|t| &**t.root()),
            self.sheets.master.as_ref().map(|t| &**t.root()),
            self.sheets.presentation.as_ref().map(|t| &**t.root()),
        );
        let mut writer = Writer::new(&mut *self.working, &self.part, chain, &self.language, self.values);
        let paragraphs = writer.paragraphs(blocks)?;
        self.kept.add(own_id(&slot.element), None, writer.placed())?;
        let mut shape = Owned::open(&slot.element);
        let body = shape.child_or_insert("txBody", None, || p("txBody").with(a("bodyPr")).with(a("lstStyle")));
        fill_body(body, paragraphs, &self.language);
        slot.element = shape.close();
        if let (None, Some(look)) = (&slot.placeholder, &self.look) {
            slot.element = look.under_text(&slot.element);
        }
        slot.used = true;
        Ok(())
    }

    /// The slide's speaker notes, its notes page made (0.1's `_build`, its notes).
    fn notes(&mut self, blocks: &[Block]) -> Result<(), ToolError> {
        let part = notes_made(self.working, self.slide, &self.language)?;
        let tree = self.working.tree(&part)?;
        let body = notes::body_place(tree.root())
            .and_then(|place| {
                let mut root = Owned::open(tree.root());
                root.child("cSld")?.child("spTree")?.read(place)
            })
            .ok_or_else(|| internal("a notes page has no body"))?;
        let package = self.working.package_now()?;
        let master = package
            .relationships(self.working.deck().presentation())
            .ok()
            .and_then(|rels| {
                rels.iter()
                    .find(|r| r.rel_type.ends_with("/notesMaster") && !r.external)
                    .and_then(|r| r.target_part.clone())
            });
        let chain = notes_chain(&package, &body, master.as_deref());
        let mut writer = Writer::new(&mut *self.working, &part, chain, &self.language, self.values);
        let paragraphs = writer.paragraphs(blocks)?;
        // (speaker notes take values and keep no record of them)
        few(&writer.placed())?;
        let tree = self.working.tree(&part)?;
        let mut paragraphs = Some(paragraphs);
        let root = notes::with_body(tree.root(), |shape| {
            let mut owned = Owned::open(shape);
            let body = owned.child("txBody")?;
            fill_body(body, paragraphs.take().unwrap_or_default(), &self.language);
            Some(owned.close())
        });
        if let Some(root) = root {
            self.working.put(&part, tree.with_root(Arc::new(root)));
        }
        Ok(())
    }
}

/// The placeholder `wanted` names among those still free (0.1's `_take`): by idx (and type
/// where it gives no idx), else by type.
fn take(slots: &[Slot], available: &mut Vec<usize>, wanted: &Ph) -> Option<usize> {
    let (kind, idx) = wanted;
    let of = |k: &usize| slots.get(*k).and_then(|s| s.placeholder.clone()).unwrap_or_default();
    let at = available
        .iter()
        .position(|k| {
            let (its_kind, its_idx) = of(k);
            its_idx == *idx && (idx.is_some() || its_kind == *kind)
        })
        .or_else(|| available.iter().position(|k| idx.is_none() && of(k).0 == *kind))?;
    Some(available.remove(at))
}

/// Which placeholder types an item may go into.
type Wanted = fn(Option<&str>) -> bool;

/// The first free placeholder an unnamed item of `kind` goes into (0.1's
/// `_free_placeholder`).
fn free_placeholder(slots: &[Slot], available: &mut Vec<usize>, kind: ItemKind) -> Option<usize> {
    let kind_of = |k: &usize| {
        slots
            .get(*k)
            .and_then(|s| s.placeholder.as_ref())
            .and_then(|p| p.0.clone())
    };
    let (preferred, wanted): (Option<&str>, Wanted) = match kind {
        ItemKind::Text => (None, text_type),
        ItemKind::Table => (Some("tbl"), |t| matches!(t, None | Some("obj" | "tbl"))),
        ItemKind::Picture => (Some("pic"), |t| matches!(t, None | Some("obj" | "pic"))),
    };
    let at = preferred
        .and_then(|p| available.iter().position(|k| kind_of(k).as_deref() == Some(p)))
        .or_else(|| available.iter().position(|k| wanted(kind_of(k).as_deref())))?;
    Some(available.remove(at))
}
