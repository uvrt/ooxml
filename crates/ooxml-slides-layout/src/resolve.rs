//! Owns: a slide resolved through its layout and master ([`resolve_slide`]), as pptx2svg
//! 0.3.10 resolves one (`resolve/view.py`), without laying out or drawing anything:
//! - which shapes show, in drawing order: the master's (unless the slide or its layout hides
//!   them, `showMasterSp`), the layout's (unless the slide hides them), then the slide's; a
//!   layout's or master's placeholders never show (the slide has its own), a hidden shape
//!   never does, and a slide's empty placeholder shows only its fill and outline, where it
//!   has either;
//! - each shape's placeholder chain ([`crate::placeholder`]), and along it its frame,
//!   geometry, fill and outline (each the nearest stated, read in the part that states it),
//!   its effects, and its text through [`crate::text`];
//! - a table through its style ([`table`]);
//! - a SmartArt diagram through its cached drawing, else the drawing made from its data and
//!   layout definition ([`crate::diagram`]), its shapes resolved as the sheet's own
//!   ([`DiagramLook`]);
//! - its theme references (`fillRef`, `lnRef` merged with the shape's own line attribute by
//!   attribute, `effectRef`) with the reference's colour as `phClr`;
//! - the background: the slide's, else its layout's, else its master's;
//! - the slide's colours: the theme under the master's colour map and the layout's and
//!   slide's overrides.
//!
//! Every colour is concrete; a picture fill or bullet stays a relationship with the part it
//! is read in, for the painter to load.
//!
//! Must not: lay text out, measure (beyond a diagram's drawing made in [`crate::diagram`]), draw, load a picture, or hold a rule another module
//! here owns (placeholders, the text chain).

use crate::naming;
use crate::placeholder::{self, Chain};
use crate::text::{self, Inherited, ResolvedBody, Resolving, StyleChain};
use crate::text_chain::{is_footer, Holder};
use ooxml_colour::{effective_colour_map, ColourContext, SourceColour, UnroundedColour, POWERPOINT};
use ooxml_drawingml::diagram::drawing::{CachedDrawing, DrawingGap};
use ooxml_drawingml::drawable::Transform;
use ooxml_drawingml::read::theme::{FontScheme, Theme};
use ooxml_drawingml::read::tree::{node, Compatibility};
use ooxml_drawingml::resolve::{self, Resolved, ResolvedBlipEffects, ResolvedEffects, ResolvedOutline, ResolvedThreeD};
use ooxml_drawingml::source::{EffectList, Fill, Geometry, Outline, ShapeStyle, StyleRef, ThreeD, Xfrm};
use ooxml_drawingml::text::{ListStyle, TextBody};
use ooxml_drawingml::tree::{Connector, Frame, Node, NodeInfo, Shape, Table, TableRow, TextRect};
use ooxml_fonts::OfficeTables;
use ooxml_slides::model::{Background, LayoutPart, MasterPart, NotesPart, Sheet, SlidePart};
use ooxml_slides::table::format::Side;
use ooxml_slides::{Deck, PartKind, SlideEntry, SlidesError};
use std::collections::HashSet;
use std::sync::Arc;

/// Where a shown shape comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layer {
    /// The slide master's own shapes.
    Master,
    /// The layout's own shapes.
    Layout,
    /// The slide's.
    Slide,
    /// A notes page's (resolved by address only).
    Notes,
}

/// A fill made concrete, with the part a picture fill's relationship is read in.
#[derive(Debug, Clone, PartialEq)]
pub struct Paint {
    /// The fill.
    pub fill: Resolved,
    /// The part its relationships are read in.
    pub part: String,
    /// The theme name of the colour the agent view shows of it, where a theme slot chose it
    /// ([`crate::naming`]).
    pub name: Option<String>,
}

/// Where a shape's fill is chosen along its chain: the nearest `a:spPr` that states a fill,
/// else its style's `a:fillRef` (inherited along the chain where the shape states none,
/// `placeholder-style-inherited-2026-12-02`). The reads report a fill as written from it.
#[derive(Debug, Clone, PartialEq)]
pub enum FillSource {
    /// A fill stated in an `a:spPr` on `layer` (the shape's own, its layout's or master's
    /// placeholder), as stated.
    Stated {
        /// The layer whose `a:spPr` states it.
        layer: Layer,
        /// The fill, unresolved.
        fill: Fill,
    },
    /// The style's `a:fillRef`: its index (0: no fill) and its colour, unresolved.
    Reference {
        /// The layer whose `p:style` it is.
        layer: Layer,
        /// `idx`.
        idx: i64,
        /// The reference's colour.
        colour: Option<SourceColour>,
    },
}

/// A shape's look: its geometry (inherited along its chain; a rectangle where none states
/// one), fill, outline and text.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeLook {
    /// The geometry.
    pub geometry: Geometry,
    /// A custom geometry's text rectangle (`a:rect`), from the shape that states the geometry.
    pub text_rect: Option<TextRect>,
    /// The fill.
    pub fill: Option<Paint>,
    /// Where the fill is chosen, stated or not drawn; `None` where nothing states one.
    pub fill_source: Option<FillSource>,
    /// The outline.
    pub outline: Option<ResolvedOutline>,
    /// The theme name of the outline's colour ([`crate::naming`]).
    pub outline_name: Option<String>,
    /// The text, where the shape has a body (an empty placeholder shows none).
    pub text: Option<ResolvedBody>,
    /// Where its text box sits when it is not the shape's frame (`dsp:txXfrm`, a SmartArt
    /// drawing's shape's own); `None` for every other shape.
    pub text_transform: Option<Transform>,
}

/// What a shown member is.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A shape.
    Shape(Box<ShapeLook>),
    /// A connector: its geometry and outline.
    Connector {
        /// The geometry.
        geometry: Geometry,
        /// The outline.
        outline: Option<ResolvedOutline>,
        /// The theme name of the outline's colour ([`crate::naming`]).
        outline_name: Option<String>,
    },
    /// A picture: its own geometry, outline and picture effects (the picture itself is the
    /// painter's).
    Picture {
        /// The geometry, where stated.
        geometry: Option<Geometry>,
        /// The outline.
        outline: Option<ResolvedOutline>,
        /// `a:blip`'s effects, their colours resolved.
        blip_effects: Option<ResolvedBlipEffects>,
    },
    /// A group: its children's space and its members.
    Group {
        /// `chOff`/`chExt` (the group's own frame where unstated).
        child: Transform,
        /// The members shown.
        children: Vec<Element>,
    },
    /// A table: its grid, its cells' text, fills and edges, and its style's background.
    Table(Box<TableLook>),
    /// A SmartArt diagram drawn from its cached drawing ([`DiagramLook`]).
    Diagram(Box<DiagramLook>),
    /// A graphic frame: a chart, a diagram without a drawing that reads, an object (`what`
    /// as the reader names it).
    Frame(String),
}

/// A SmartArt diagram as its cached drawing shows it (pptx2svg 0.3.10's `_resolve_diagram`):
/// the drawing's shapes resolved as the sheet's own are, their relationships read in the
/// drawing's part, each at its frame's index path followed by its own index.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagramLook {
    /// The drawing's part.
    pub part: String,
    /// Whether the file stores the drawing (`false`: made here, as PowerPoint would lay it out).
    pub stored: bool,
    /// The space the drawing's shapes were laid out in.
    pub child: Transform,
    /// The shapes shown.
    pub children: Vec<Element>,
    /// The drawing's shape tree as read, which the shapes' paths below the frame's index
    /// into (where the painter finds a picture's or a hyperlink's relationship).
    pub shapes: Vec<Node>,
}

/// One shown member, resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// Where it comes from.
    pub layer: Layer,
    /// Its index path in its part's shape tree.
    pub path: Vec<usize>,
    /// Its `cNvPr` name, id, description.
    pub info: NodeInfo,
    /// Its frame (a zero frame where none states one).
    pub transform: Transform,
    /// Its effects.
    pub effects: Option<ResolvedEffects>,
    /// Its 3-D (a shape's and a picture's).
    pub three_d: Option<ResolvedThreeD>,
    /// Its placeholder's type (`obj` where unstated) and index.
    pub placeholder: Option<(String, Option<i64>)>,
    /// Its placeholder chain (a slide placeholder's).
    pub chain: Chain,
    /// What it is.
    pub kind: Kind,
}

/// A slide resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSlide {
    /// Its durable id; 0 for a template view ([`template`]), which is no slide (a slide's id
    /// is 256 at least).
    pub id: u32,
    /// Its background, where any part states one.
    pub background: Option<Paint>,
    /// Whether the master's shapes show.
    pub show_master_shapes: bool,
    /// The shown members, in drawing order.
    pub elements: Vec<Element>,
}

/// The layout's and the master's placeholder bodies a body inherits from, each with its part.
type PlaceholderBodies<'b> = (Option<(&'b TextBody, &'b str)>, Option<(&'b TextBody, &'b str)>);

/// A table resolved through its style ([`table`]).
#[derive(Debug, Clone, PartialEq)]
pub struct TableLook {
    /// Its columns' widths, EMU.
    pub columns: Vec<f64>,
    /// Its rows.
    pub rows: Vec<TableRowLook>,
    /// `a:tblPr@firstRow`: its first row is a header.
    pub first_row: bool,
    /// Its style's background fill (`a:tblBg`), drawn under the cells.
    pub background: Option<Paint>,
    /// Its style's background effects.
    pub effects: Option<ResolvedEffects>,
}

/// A table row.
#[derive(Debug, Clone, PartialEq)]
pub struct TableRowLook {
    /// `a:tr@h`, EMU: a minimum.
    pub height: f64,
    /// Its cells.
    pub cells: Vec<TableCellLook>,
}

/// A part of a merged cell's side with a line of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct PartLine {
    /// The side.
    pub side: Side,
    /// The grid column it lies along (of a left or right side the row).
    pub at: usize,
    /// The line.
    pub line: ResolvedOutline,
}

/// A table cell's edges as they are drawn: an edge two cells share is the same in both.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableBorderLook {
    /// Top.
    pub top: Option<ResolvedOutline>,
    /// Bottom.
    pub bottom: Option<ResolvedOutline>,
    /// Left.
    pub left: Option<ResolvedOutline>,
    /// Right.
    pub right: Option<ResolvedOutline>,
    /// Of a merged cell, the sides whose parts have different lines (none above).
    pub parts: Vec<PartLine>,
}

/// A table cell.
#[derive(Debug, Clone, PartialEq)]
pub struct TableCellLook {
    /// Its text, through the cell's chain (its table style's `a:tcTxStyle` among it), with
    /// the cell's margins and anchor (`a:tcPr`).
    pub text: Option<ResolvedBody>,
    /// Its fill: its own, else its style's.
    pub fill: Option<Paint>,
    /// Its edges.
    pub borders: TableBorderLook,
    /// Columns spanned.
    pub grid_span: i64,
    /// Rows spanned.
    pub row_span: i64,
    /// Covered by a cell to its left.
    pub h_merge: bool,
    /// Covered by a cell above.
    pub v_merge: bool,
}

/// The sheet a [`SheetContext`] resolves the shapes of.
enum Own {
    Slide(Arc<SlidePart>),
    Layout(Arc<LayoutPart>),
    Master(Arc<MasterPart>),
    Notes(Arc<NotesPart>),
}

impl Own {
    fn shapes(&self) -> &[Node] {
        match self {
            Own::Slide(s) => &s.sheet.shapes,
            Own::Layout(l) => &l.sheet.shapes,
            Own::Master(m) => &m.sheet.shapes,
            Own::Notes(n) => &n.sheet.shapes,
        }
    }
}

/// A sheet (slide, layout, master or notes page) with the parts above it and its colours,
/// for resolving its members: [`SheetContext::shape`] resolves any one by its address.
pub struct SheetContext<'d> {
    deck: &'d Deck,
    /// The Office tables a made diagram's text is measured with (the font bundle's).
    office: &'d Arc<OfficeTables>,
    own: Own,
    /// The sheet's part.
    part: String,
    /// What its members are resolved as.
    layer: Layer,
    /// The layout above the sheet.
    layout: Option<(Arc<LayoutPart>, String)>,
    /// The master above the sheet (a notes page's notes master), or the master that is the
    /// sheet: its text styles and colour map; its placeholders are inherited from only where
    /// it is above.
    pub(crate) master: Option<(Arc<MasterPart>, String)>,
    pub(crate) theme: Option<(Arc<Theme>, String)>,
    pub(crate) colours: ColourContext,
    /// Whether a hidden member resolves too (by address) or shows as nothing (on a slide).
    hidden_too: bool,
    /// The only cells of a table that are resolved ([`resolve_table`]).
    only: Option<OnlyCells>,
}

impl<'d> SheetContext<'d> {
    /// The font scheme of the sheet's theme (`None`: no theme).
    #[must_use]
    pub fn fonts(&self) -> Option<&FontScheme> {
        self.theme.as_ref().map(|(t, _)| &t.fonts)
    }

    /// The context of `part` of `deck`, a slide, layout, master or notes page; `None` where
    /// it is none of those or reads as nothing. A made diagram's text is measured with
    /// `office`.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn new(
        deck: &'d Deck,
        office: &'d Arc<OfficeTables>,
        part: &str,
    ) -> Result<Option<SheetContext<'d>>, SlidesError> {
        let model = |found: Option<Arc<MasterPart>>, part: &str| found.map(|m| (m, part.to_owned()));
        let (own, layer, layout, master) = match deck.kind_of(part) {
            Some(PartKind::Slide) => {
                let Some(slide) = deck.slide_part(part)? else {
                    return Ok(None);
                };
                let layout = match deck
                    .slides()
                    .iter()
                    .find(|e| e.part == part)
                    .and_then(|e| e.layout.as_deref())
                {
                    Some(layout) => deck.layout(layout)?.map(|l| (l, layout.to_owned())),
                    None => None,
                };
                let master = match layout.as_ref().and_then(|(_, p)| deck.master_of(p)) {
                    Some(master) => model(deck.master(master)?, master),
                    None => None,
                };
                (Own::Slide(slide), Layer::Slide, layout, master)
            }
            Some(PartKind::Layout) => {
                let Some(layout) = deck.layout(part)? else {
                    return Ok(None);
                };
                let master = match deck.master_of(part) {
                    Some(master) => model(deck.master(master)?, master),
                    None => None,
                };
                (Own::Layout(layout), Layer::Layout, None, master)
            }
            Some(PartKind::Master) => {
                let Some(master) = deck.master(part)? else {
                    return Ok(None);
                };
                let styles = model(Some(Arc::clone(&master)), part);
                (Own::Master(master), Layer::Master, None, styles)
            }
            Some(PartKind::Notes) => {
                let Some(notes) = deck.notes(part)? else {
                    return Ok(None);
                };
                let master = match deck.notes_master_of(part) {
                    Some(master) => model(deck.notes_master(master)?, master),
                    None => None,
                };
                (Own::Notes(notes), Layer::Notes, None, master)
            }
            _ => return Ok(None),
        };
        let mut context = SheetContext::build((deck, office), own, part, layer, layout, master)?;
        context.hidden_too = true;
        Ok(Some(context))
    }

    /// `own` under `layout` and `master`, coloured by the master's theme under the master's
    /// colour map and the overrides of the layout and the sheet.
    fn build(
        (deck, office): (&'d Deck, &'d Arc<OfficeTables>),
        own: Own,
        part: &str,
        layer: Layer,
        layout: Option<(Arc<LayoutPart>, String)>,
        master: Option<(Arc<MasterPart>, String)>,
    ) -> Result<SheetContext<'d>, SlidesError> {
        let theme_part = master.as_ref().and_then(|(_, part)| deck.theme_of(part));
        let theme = match theme_part {
            Some(part) => deck.theme(part)?.map(|t| (t, part.to_owned())),
            None => None,
        };
        let own_override = match &own {
            Own::Slide(s) => s.colour_override.as_ref(),
            Own::Layout(l) => l.colour_override.as_ref(),
            Own::Master(_) | Own::Notes(_) => None,
        };
        let map = effective_colour_map(&[
            master.as_ref().and_then(|(m, _)| m.colour_map.as_ref()),
            layout.as_ref().and_then(|(l, _)| l.colour_override.as_ref()),
            own_override,
        ]);
        let colours = resolve::colour_context(theme.as_ref().map(|(t, _)| t.as_ref()), map, POWERPOINT);
        Ok(SheetContext {
            deck,
            office,
            own,
            part: part.to_owned(),
            layer,
            layout,
            master,
            theme,
            colours,
            hidden_too: false,
            only: None,
        })
    }

    /// The sheet's colours.
    #[must_use]
    pub fn colours(&self) -> &ColourContext {
        &self.colours
    }

    /// The sheet's own shape tree.
    pub(crate) fn own_shapes(&self) -> &[Node] {
        self.own.shapes()
    }

    /// The member at index `path` of the sheet's shape tree as read; `None` where the path leads
    /// to nothing.
    #[must_use]
    pub fn node(&self, path: &[usize]) -> Option<&Node> {
        let (&first, rest) = path.split_first()?;
        rest.iter().try_fold(self.own.shapes().get(first)?, |node, &index| {
            let Node::Group(group) = node else {
                return None;
            };
            group.children.get(index)
        })
    }

    /// What gives the member at `path` its effects while it states no `a:effectLst` of its own:
    /// its style's `a:effectRef` (a placeholder's along its chain) and the theme's part;
    /// `None` where it has none, or the reference is to no effects.
    #[must_use]
    pub fn effect_reference_of(&self, path: &[usize]) -> Option<(&StyleRef, &str)> {
        let style = match self.node(path)? {
            Node::Shape(shape) => {
                let (_, layout, master) = self.chain(shape.placeholder.as_ref());
                [Some(shape.as_ref()), as_shape(layout), as_shape(master)]
                    .into_iter()
                    .flatten()
                    .find_map(|s| s.style.as_ref())
            }
            Node::Connector(connector) => connector.style.as_ref(),
            _ => None,
        };
        let reference = style?.effect.as_ref().filter(|r| r.idx > 0)?;
        Some((reference, self.theme.as_ref()?.1.as_str()))
    }

    /// The member at index `path` of the sheet's shape tree resolved, hidden or not, as it
    /// is resolved where it shows; `None` where the path leads to nothing.
    #[must_use]
    pub fn shape(&self, path: &[usize]) -> Option<Element> {
        let (&first, rest) = path.split_first()?;
        let mut node = self.own.shapes().get(first)?;
        let mut groups = Vec::new();
        for &index in rest {
            let Node::Group(group) = node else {
                return None;
            };
            groups.extend(
                group
                    .fill
                    .as_ref()
                    .and_then(|f| self.fill(f, None, groups.last(), &self.part)),
            );
            node = group.children.get(index)?;
        }
        self.element(node, path, (&self.part, Holder::Shape), self.layer, &mut groups)
    }

    /// `shape`, a new member not in the sheet's part yet, resolved as it would be last on it.
    #[must_use]
    pub fn new_shape(&self, shape: &ooxml_xml::Element) -> Option<Element> {
        let member = node(shape, &Compatibility::powerpoint())?;
        let path = [self.own.shapes().len()];
        self.element(&member, &path, (&self.part, Holder::Shape), self.layer, &mut Vec::new())
    }

    /// The background of the first of `owners` (each a sheet and its part) that states one;
    /// where none states one, the colour map's `bg1` solid, as PowerPoint shows it (a dark
    /// map's black, not white: decision slide-implicit-background-bg1-2026-12-09, observation
    /// slide-base-powerpoint-2026-12-09).
    fn first_background<'s>(&self, owners: impl IntoIterator<Item = Option<(&'s Sheet, &'s str)>>) -> Option<Paint> {
        for (owner, part) in owners.into_iter().flatten() {
            match &owner.background {
                Some(Background::Fill(fill)) => return self.fill(fill, None, None, part),
                Some(Background::Reference(reference)) => return self.fill_reference(reference),
                None => {}
            }
        }
        let implicit = Fill::Solid(SourceColour::Scheme {
            slot: "bg1".to_owned(),
            transforms: Vec::new(),
        });
        self.fill(&implicit, None, None, &self.part)
    }

    /// A layout's or master's own shapes: its placeholders left out.
    fn template(&self, shapes: &[Node], part: &str, layer: Layer, out: &mut Vec<Element>) {
        for (index, node) in shapes.iter().enumerate() {
            if placeholder::of(node).is_none() {
                out.extend(self.element(node, &[index], (part, Holder::Shape), layer, &mut Vec::new()));
            }
        }
    }

    /// One member resolved, `None` where it does not show (hidden on a slide); in `part`, its
    /// text held as `holder` says where it is not a placeholder (a diagram's drawing's own).
    fn element(
        &self,
        node: &Node,
        path: &[usize],
        (part, holder): (&str, Holder),
        layer: Layer,
        groups: &mut Vec<Paint>,
    ) -> Option<Element> {
        let info = info_of(node);
        if !self.hidden_too && info.is_some_and(|i| i.hidden) {
            return None;
        }
        let plain = |transform: Option<&Xfrm>, kind: Kind| Element {
            layer,
            path: path.to_vec(),
            info: info.cloned().unwrap_or_default(),
            transform: transform_of(transform),
            effects: None,
            three_d: None,
            placeholder: None,
            chain: Chain::default(),
            kind,
        };
        Some(match node {
            Node::Shape(shape) => self.element_of_shape(shape, path, (part, holder), layer, groups),
            Node::Connector(c) => Element {
                effects: self.shape_effects(c.effects.as_ref(), c.style.as_ref()),
                ..plain(c.xfrm.as_ref(), self.connector(c))
            },
            Node::Picture(p) => {
                let (chain, layout, master) = self.chain(p.placeholder.as_ref());
                let transform = p
                    .xfrm
                    .as_ref()
                    .or_else(|| layout.and_then(xfrm_of))
                    .or_else(|| master.and_then(xfrm_of));
                Element {
                    effects: self.effects(p.effects.as_ref(), None),
                    three_d: resolve::three_d(&self.colours, p.three_d.as_ref(), None, None),
                    placeholder: p
                        .placeholder
                        .as_ref()
                        .map(|ph| (placeholder::kind(ph).to_owned(), ph.idx)),
                    chain,
                    ..plain(
                        transform,
                        Kind::Picture {
                            geometry: p.geometry.clone(),
                            outline: p.outline.as_ref().and_then(|o| self.outline(o, None)),
                            blip_effects: p.blip_effects.as_ref().map(|b| resolve::blip_effects(&self.colours, b)),
                        },
                    )
                }
            }
            Node::Group(g) => {
                let transform = transform_of(g.xfrm.as_ref());
                let child = g.child_xfrm.as_ref().map_or(transform, |x| transform_of(Some(x)));
                let fill = g.fill.as_ref().and_then(|f| self.fill(f, None, groups.last(), part));
                let pushed = fill.is_some();
                groups.extend(fill);
                let mut children = Vec::new();
                for (index, member) in g.children.iter().enumerate() {
                    let mut at = path.to_vec();
                    at.push(index);
                    children.extend(self.element(member, &at, (part, holder), layer, groups));
                }
                if pushed {
                    groups.pop();
                }
                Element {
                    effects: self.effects(g.effects.as_ref(), None),
                    ..plain(g.xfrm.as_ref(), Kind::Group { child, children })
                }
            }
            Node::Table(t) => plain(t.xfrm.as_ref(), Kind::Table(Box::new(self.table(t, part)))),
            Node::Frame(f) => plain(f.xfrm.as_ref(), self.frame(f, path, part, layer)),
        })
    }

    /// A connector's kind: its geometry (a rectangle where it states none) and its line.
    fn connector(&self, c: &Connector) -> Kind {
        let (outline, outline_name) = self.shape_outline(c.outline.as_ref(), c.style.as_ref());
        Kind::Connector {
            geometry: c.geometry.clone().unwrap_or_else(rect),
            outline,
            outline_name,
        }
    }

    /// What a graphic frame is: a diagram drawn from its cached drawing, else the frame.
    fn frame(&self, frame: &Frame, path: &[usize], part: &str, layer: Layer) -> Kind {
        match self.diagram(frame, path, part, layer) {
            Some(look) => Kind::Diagram(Box::new(look)),
            None => Kind::Frame(frame.what.clone()),
        }
    }

    /// A diagram frame's cached drawing resolved; `None` for another frame, or where the
    /// drawing does not read or shows nothing (0.3.10 draws the empty frame then).
    fn diagram(&self, frame: &Frame, path: &[usize], part: &str, layer: Layer) -> Option<DiagramLook> {
        if frame.what != "diagram" {
            return None;
        }
        let package = self.deck.package();
        let mut stored = true;
        let drawing = match CachedDrawing::read(package, part, frame.fallback.as_deref(), &Compatibility::powerpoint())
        {
            Ok(drawing) => drawing,
            Err(DrawingGap::NoCachedDrawing | DrawingGap::NoShapeTree) => {
                stored = false;
                let size = transform_of(frame.xfrm.as_ref());
                let minor = self.theme.as_ref().map(|(t, _)| &t.fonts.minor);
                let theme = self.theme.as_ref().map(|(_, part)| part.as_str());
                let at = (size.extent_width, size.extent_height);
                crate::diagram::made_drawing(package, part, frame, at, (minor, theme), &self.colours, self.office)?
            }
            Err(DrawingGap::NoDataModel) => return None,
        };
        let mut children = Vec::new();
        for (index, node) in drawing.shapes.iter().enumerate() {
            let mut at = path.to_vec();
            at.push(index);
            children.extend(self.element(node, &at, (&drawing.part, Holder::Diagram), layer, &mut Vec::new()));
        }
        if children.is_empty() {
            return None;
        }
        Some(DiagramLook {
            child: drawing.child_transform(&transform_of(frame.xfrm.as_ref())),
            part: drawing.part,
            stored,
            children,
            shapes: drawing.shapes,
        })
    }

    /// The layout and master members a placeholder inherits from: matched against the
    /// slide's layout and master wherever the placeholder is (pptx2svg 0.3.10 matches a
    /// placeholder grouped in a layout or master as it matches a slide's).
    fn chain(&self, ph: Option<&ooxml_drawingml::tree::Placeholder>) -> (Chain, Option<&Node>, Option<&Node>) {
        let Some(ph) = ph else {
            return (Chain::default(), None, None);
        };
        let layout = self.layout.as_ref().map_or(&[][..], |(l, _)| &l.sheet.shapes[..]);
        let master = match (&self.own, &self.master) {
            (Own::Master(_), _) | (_, None) => &[][..],
            (_, Some((m, _))) => &m.sheet.shapes[..],
        };
        let chain = match self.own {
            // right below the master: the sheet's placeholder is the chain's layout member
            Own::Layout(_) | Own::Notes(_) => Chain {
                layout: None,
                master: placeholder::master_of(ph, master),
            },
            Own::Slide(_) | Own::Master(_) => placeholder::chain(ph, layout, master),
        };
        (
            chain,
            chain.layout.and_then(|i| layout.get(i)),
            chain.master.and_then(|i| master.get(i)),
        )
    }

    fn element_of_shape(
        &self,
        shape: &Shape,
        path: &[usize],
        (part, holder): (&str, Holder),
        layer: Layer,
        groups: &[Paint],
    ) -> Element {
        let (chain, layout_node, master_node) = self.chain(shape.placeholder.as_ref());
        let (layout_shape, master_shape) = (as_shape(layout_node), as_shape(master_node));
        let layers = [
            (Some(shape), layer),
            (layout_shape, Layer::Layout),
            (master_shape, Layer::Master),
        ];
        // a placeholder takes its p:style from along its chain where it states none
        // (measured: `placeholder-style-inherited-2026-12-02`)
        let styled = layers
            .iter()
            .find_map(|(s, l)| s.and_then(|s| s.style.as_ref()).map(|style| (style, *l)));
        let style = styled.map(|(s, _)| s);
        let transform = shape
            .xfrm
            .as_ref()
            .or_else(|| layout_node.and_then(xfrm_of))
            .or_else(|| master_node.and_then(xfrm_of));
        let stating = [Some(shape), layout_shape, master_shape]
            .into_iter()
            .flatten()
            .find(|s| s.geometry.is_some());
        let geometry = stating.and_then(|s| s.geometry.clone()).unwrap_or_else(rect);
        // A custom geometry's text rectangle travels with the geometry it belongs to.
        let text_rect = stating
            .filter(|_| matches!(geometry, Geometry::Custom(_)))
            .and_then(|s| s.text_rect.clone());
        let layout_part = self.layout.as_ref().map(|(_, p)| p.as_str());
        let master_part = self.master.as_ref().map(|(_, p)| p.as_str());
        let along = [
            (Some(shape), part),
            (layout_shape, layout_part.unwrap_or(part)),
            (master_shape, master_part.unwrap_or(part)),
        ];
        let (fill, fill_source) = self.shape_fill(&along, layers.map(|(_, l)| l), styled, groups);
        let outline = along
            .iter()
            .find_map(|(s, p)| s.and_then(|s| s.outline.as_ref()).map(|o| (o, *p)));
        let (outline, outline_name) = self.shape_outline(outline.map(|(o, _)| o), style);
        let kind = shape.placeholder.as_ref().map(|ph| placeholder::kind(ph).to_owned());
        let text = shape.text.as_ref().map(|body| {
            self.text(
                body,
                kind.as_deref(),
                layout_shape.and_then(|s| s.text.as_ref()).zip(layout_part),
                self.text_master(shape, &chain, master_shape)
                    .and_then(|s| s.text.as_ref())
                    .zip(master_part),
                style,
                (part, holder),
            )
        });
        Element {
            layer,
            path: path.to_vec(),
            info: shape.info.clone(),
            transform: transform_of(transform),
            effects: self.shape_effects(shape.effects.as_ref(), style),
            three_d: self.shape_three_d(shape.three_d.as_ref(), style),
            placeholder: shape
                .placeholder
                .as_ref()
                .map(|ph| (placeholder::kind(ph).to_owned(), ph.idx)),
            chain,
            kind: Kind::Shape(Box::new(ShapeLook {
                geometry,
                text_rect,
                fill,
                fill_source,
                outline,
                outline_name,
                text,
                text_transform: shape.text_xfrm.as_ref().map(|x| transform_of(Some(x))),
            })),
        }
    }

    /// A shape's fill and where it is chosen: the nearest `a:spPr` `along` its chain (on
    /// `layers`) that states one, else the `a:fillRef` of the style `styled` (on its layer).
    fn shape_fill(
        &self,
        along: &[(Option<&Shape>, &str); 3],
        layers: [Layer; 3],
        styled: Option<(&ShapeStyle, Layer)>,
        groups: &[Paint],
    ) -> (Option<Paint>, Option<FillSource>) {
        let stated = along
            .iter()
            .zip(layers)
            .find_map(|((s, p), l)| s.and_then(|s| s.fill.as_ref()).map(|f| (f, *p, l)));
        if let Some((fill, part, layer)) = stated {
            return (
                self.fill(fill, None, groups.last(), part),
                Some(FillSource::Stated {
                    layer,
                    fill: fill.clone(),
                }),
            );
        }
        let Some((reference, layer)) = styled.and_then(|(s, l)| s.fill.as_ref().map(|r| (r, l))) else {
            return (None, None);
        };
        (
            self.fill_reference(reference),
            Some(FillSource::Reference {
                layer,
                idx: reference.idx,
                colour: reference.colour.clone(),
            }),
        )
    }

    /// The master placeholder whose text a slide placeholder inherits: its chain's, else --
    /// where it matches no layout placeholder -- the master's of its type, whose frame it does
    /// not take (measured: `orphan-placeholder-text-2026-12-02`; `placeholder-missing-idx`).
    fn text_master<'a>(&'a self, shape: &Shape, chain: &Chain, master_shape: Option<&'a Shape>) -> Option<&'a Shape> {
        if master_shape.is_some() || chain.layout.is_some() || !matches!(self.own, Own::Slide(_)) {
            return master_shape;
        }
        let master = self.master.as_ref().map(|(m, _)| &m.sheet.shapes[..])?;
        let ph = shape.placeholder.as_ref()?;
        as_shape(placeholder::master_of(ph, master).and_then(|i| master.get(i)))
    }

    /// A body's text through its chain: held by `shape` where it is not a placeholder's.
    fn text(
        &self,
        body: &TextBody,
        kind: Option<&str>,
        layout: Option<(&TextBody, &str)>,
        master: Option<(&TextBody, &str)>,
        style: Option<&ShapeStyle>,
        (part, shape): (&str, Holder),
    ) -> ResolvedBody {
        let holder = if kind.is_some() {
            if matches!(self.own, Own::Notes(_)) {
                Holder::Notes
            } else {
                Holder::Placeholder
            }
        } else {
            shape
        };
        let font_ref = matches!(holder, Holder::Shape | Holder::Diagram)
            .then(|| text::font_ref_style(style.and_then(|s| s.font.as_ref())))
            .flatten();
        self.held_text(
            &self.colours,
            body,
            (holder, kind),
            (layout, master),
            font_ref.as_ref(),
            part,
        )
    }

    /// A body held by `holder` (a placeholder of type `kind`) through its chain, in `colours`
    /// (the sheet's, or a chart's): `inherited` the layout's and master's placeholder bodies,
    /// `extra` a shape's `fontRef` or a table style's `a:tcTxStyle` as a list style.
    pub(crate) fn held_text(
        &self,
        colours: &ColourContext,
        body: &TextBody,
        (holder, kind): (Holder, Option<&str>),
        inherited: PlaceholderBodies<'_>,
        extra: Option<&ListStyle>,
        part: &str,
    ) -> ResolvedBody {
        let (layout, master) = inherited;
        let inherited = Inherited {
            layout,
            master,
            master_styles: self.master.as_ref().map(|(m, p)| (&m.text_styles, p.as_str())),
            default_style: self
                .deck
                .properties()
                .default_text_style
                .as_ref()
                .map(|s| (s, self.deck.presentation())),
            extra,
        };
        let chain = StyleChain::new(body.list_style.as_ref(), holder, kind, &inherited);
        let package = self.deck.package();
        let link = |rel: &str| {
            package
                .relationships(part)
                .ok()
                .and_then(|r| r.get(rel).map(|r| r.target.clone()))
        };
        let at = Resolving {
            colours,
            fonts: self.theme.as_ref().map(|(t, _)| &t.fonts),
            plain: (kind.is_none() || (holder == Holder::Placeholder && is_footer(kind)))
                && extra.is_none()
                && holder != Holder::TableCell,
            link: &link,
        };
        let inherited_bodies = [
            layout.and_then(|(b, _)| b.properties.as_ref()),
            master.and_then(|(b, _)| b.properties.as_ref()),
        ];
        text::body(body, &inherited_bodies, &chain, &at)
    }

    fn reference_colour(&self, reference: &StyleRef) -> Option<UnroundedColour> {
        self.colours
            .resolve_unrounded(reference.colour.as_ref()?)
            .ok()
            .flatten()
    }

    /// The theme name of a style reference's colour ([`naming`]).
    fn reference_name(reference: &StyleRef) -> Option<String> {
        naming::colour_name(reference.colour.as_ref()?, None)
    }

    /// A stated fill, `phClr` as `reference`'s colour, inside a group filled as `group`, read
    /// in `part`: as PowerPoint takes it (a pattern missing a colour black on white,
    /// [`ooxml_render::POWERPOINT`]); named as [`naming`] names it.
    fn fill(&self, stated: &Fill, reference: Option<&StyleRef>, group: Option<&Paint>, part: &str) -> Option<Paint> {
        let fill = stated.as_stated(ooxml_render::POWERPOINT.unstated_pattern_colours)?;
        let colour = reference.and_then(|r| self.reference_colour(r));
        let reference_name = reference.and_then(Self::reference_name);
        resolve::fill(&self.colours, &fill, colour, group.map(|g| &g.fill))
            .ok()
            .flatten()
            .map(|fill| Paint {
                fill,
                part: part.to_owned(),
                name: naming::fill_name(stated, reference_name.as_deref(), group.and_then(|g| g.name.as_deref())),
            })
    }

    /// `a:fillRef` or `p:bgRef`: 1-3 the theme's fills, 1001-1003 its background fills; 0
    /// and 1000 none. Read in the theme's part.
    fn fill_reference(&self, reference: &StyleRef) -> Option<Paint> {
        let stated = self.style_fill(reference.idx)?;
        let (_, part) = self.theme.as_ref()?;
        self.fill(stated, Some(reference), None, part)
    }

    /// The theme fill an `a:fillRef` or `p:bgRef` of index `idx` names, as stated (`phClr`
    /// standing for the reference's colour): 1-3 the theme's fills, 1001-1003 its background
    /// fills; 0 and 1000 none.
    #[must_use]
    pub fn style_fill(&self, idx: i64) -> Option<&Fill> {
        if idx == 0 {
            return None;
        }
        let (theme, _) = self.theme.as_ref()?;
        let formats = &theme.formats;
        let (list, index) = if idx >= 1000 {
            (&formats.background_fill_styles, idx - 1001)
        } else {
            (&formats.fill_styles, idx - 1)
        };
        list.get(usize::try_from(index).ok()?)
    }

    /// A stated line in concrete colours; a line that states no width is 0.75 pt, the shared
    /// DrawingML default (measured in PowerPoint: `line-default-width-2026-12-02`; pptx2svg
    /// 0.3.10 drew 1 pt).
    fn outline(&self, outline: &Outline, reference: Option<UnroundedColour>) -> Option<ResolvedOutline> {
        let mut resolved = resolve::outline(&self.colours, outline, reference).ok().flatten()?;
        resolved.width = stroke::drawn(resolved.width);
        Some(resolved)
    }

    /// A shape's own line over the theme line its `lnRef` names, attribute by attribute; an
    /// own `a:noFill` turns it off.
    /// With it, the theme name of its colour ([`naming`]): the own line's where it draws a
    /// colour, else the theme line's, its `phClr` named by the reference's colour.
    fn shape_outline(
        &self,
        own: Option<&Outline>,
        style: Option<&ShapeStyle>,
    ) -> (Option<ResolvedOutline>, Option<String>) {
        let line_ref = style.and_then(|s| s.line.as_ref());
        let reference = line_ref.and_then(|r| self.line_reference(r));
        let reference_name = || {
            let r = line_ref?;
            let index = usize::try_from(r.idx.checked_sub(1)?).ok()?;
            let stated = self.theme.as_ref()?.0.formats.line_styles.get(index)?;
            naming::fill_name(stated.fill.as_ref()?, Self::reference_name(r).as_deref(), None)
        };
        let own_name = |own: &Outline| naming::fill_name(own.fill.as_ref()?, None, None);
        let Some(own) = own else {
            let name = reference.as_ref().and_then(|_| reference_name());
            return (reference, name);
        };
        let resolved = self.outline(own, None);
        let Some(mut merged) = reference else {
            let name = resolved.as_ref().and_then(|_| own_name(own));
            return (resolved, name);
        };
        if own.fill == Some(Fill::None) {
            return (None, None);
        }
        let mut name = reference_name();
        if let Some(fill) = resolved.as_ref().and_then(|r| r.fill.clone()) {
            merged.fill = Some(fill);
            name = own_name(own);
        }
        if let Some(width) = own.width {
            merged.width = stroke::drawn(width);
        }
        if let Some(dash) = &own.dash {
            merged.dash.clone_from(dash);
        }
        if let Some(custom) = &own.custom_dash {
            merged.custom_dash = Some(custom.clone());
        }
        if own.cap.is_some() {
            merged.cap.clone_from(&own.cap);
        }
        if own.join.is_some() {
            merged.join.clone_from(&own.join);
            merged.miter_limit = own.miter_limit;
        }
        if own.head.is_some() {
            merged.head.clone_from(&own.head);
        }
        if own.tail.is_some() {
            merged.tail.clone_from(&own.tail);
        }
        (Some(merged), name)
    }

    /// `a:lnRef`: the theme's line style `idx` (1-based; 0 none).
    fn line_reference(&self, reference: &StyleRef) -> Option<ResolvedOutline> {
        let (theme, _) = self.theme.as_ref()?;
        let index = usize::try_from(reference.idx.checked_sub(1)?).ok()?;
        let stated = theme.formats.line_styles.get(index)?;
        self.outline(stated, self.reference_colour(reference))
    }

    fn effects(&self, effects: Option<&EffectList>, reference: Option<UnroundedColour>) -> Option<ResolvedEffects> {
        resolve::effects(&self.colours, effects?, reference).ok().flatten()
    }

    /// A shape's own effects, else those its `effectRef` names.
    fn shape_effects(&self, own: Option<&EffectList>, style: Option<&ShapeStyle>) -> Option<ResolvedEffects> {
        if own.is_some() {
            return self.effects(own, None);
        }
        self.effect_reference(style?.effect.as_ref()?)
    }

    /// A shape's own 3-D over that of the effect style its `effectRef` names.
    fn shape_three_d(&self, own: Option<&ThreeD>, style: Option<&ShapeStyle>) -> Option<ResolvedThreeD> {
        let reference = style.and_then(|s| s.effect.as_ref());
        let styled = reference.and_then(|r| {
            let (theme, _) = self.theme.as_ref()?;
            let index = usize::try_from(r.idx.checked_sub(1)?).ok()?;
            theme.formats.effect_3d.get(index)?.as_ref()
        });
        resolve::three_d(
            &self.colours,
            own,
            styled,
            reference.and_then(|r| self.reference_colour(r)),
        )
    }

    /// `a:effectRef`: the theme's effect style `idx` (1-based; 0 none).
    fn effect_reference(&self, reference: &StyleRef) -> Option<ResolvedEffects> {
        let (theme, _) = self.theme.as_ref()?;
        let index = usize::try_from(reference.idx.checked_sub(1)?).ok()?;
        let stated = theme.formats.effect_styles.get(index)?.as_ref();
        self.effects(stated, self.reference_colour(reference))
    }
}

/// A slide's parts and colours, for resolving the slide as it shows.
pub struct SlideContext<'d> {
    pub(crate) sheet: SheetContext<'d>,
    entry: &'d SlideEntry,
    slide: Arc<SlidePart>,
}

impl<'d> SlideContext<'d> {
    /// The context of slide `entry` of `deck`; `None` where its part reads as nothing. A made
    /// diagram's text is measured with `office`.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn new(
        deck: &'d Deck,
        office: &'d Arc<OfficeTables>,
        entry: &'d SlideEntry,
    ) -> Result<Option<SlideContext<'d>>, SlidesError> {
        let Some(slide) = deck.slide_part(&entry.part)? else {
            return Ok(None);
        };
        let layout = match &entry.layout {
            Some(part) => deck.layout(part)?.map(|l| (l, part.clone())),
            None => None,
        };
        let master_part = layout.as_ref().and_then(|(_, part)| deck.master_of(part));
        let master = match master_part {
            Some(part) => deck.master(part)?.map(|m| (m, part.to_owned())),
            None => None,
        };
        let own = Own::Slide(Arc::clone(&slide));
        let sheet = SheetContext::build((deck, office), own, &entry.part, Layer::Slide, layout, master)?;
        Ok(Some(SlideContext { sheet, entry, slide }))
    }

    /// The slide's colours.
    #[must_use]
    pub fn colours(&self) -> &ColourContext {
        &self.sheet.colours
    }

    /// The slide resolved.
    #[must_use]
    pub fn resolve(&self) -> ResolvedSlide {
        let sheet = &self.sheet;
        let layout = sheet.layout.as_ref();
        let show_master = self.slide.show_master_shapes && layout.is_none_or(|(l, _)| l.show_master_shapes);
        let mut elements = Vec::new();
        if show_master {
            if let Some((master, part)) = &sheet.master {
                sheet.template(&master.sheet.shapes, part, Layer::Master, &mut elements);
            }
        }
        if self.slide.show_master_shapes {
            if let Some((layout, part)) = layout {
                sheet.template(&layout.sheet.shapes, part, Layer::Layout, &mut elements);
            }
        }
        let part = &self.entry.part;
        for (index, node) in self.slide.sheet.shapes.iter().enumerate() {
            let found = match node {
                Node::Shape(shape) if !shape.info.hidden && shape.placeholder.is_some() && is_empty(shape) => {
                    self.empty_placeholder(shape, &[index], part)
                }
                _ => sheet.element(node, &[index], (part, Holder::Shape), Layer::Slide, &mut Vec::new()),
            };
            elements.extend(found);
        }
        ResolvedSlide {
            id: self.entry.id,
            background: self.background(),
            show_master_shapes: show_master,
            elements,
        }
    }

    /// An empty slide placeholder as PowerPoint shows it outside editing: its fill and
    /// outline (its own or inherited), no prompt text; nothing where it has neither.
    fn empty_placeholder(&self, shape: &Shape, path: &[usize], part: &str) -> Option<Element> {
        let mut element = self
            .sheet
            .element_of_shape(shape, path, (part, Holder::Shape), Layer::Slide, &[]);
        let Kind::Shape(look) = &mut element.kind else {
            return None;
        };
        let filled = look.fill.as_ref().is_some_and(|p| p.fill != Resolved::None);
        let outlined = look.outline.as_ref().is_some_and(|o| o.fill.is_some() && o.width > 0.0);
        look.text = None;
        (filled || outlined).then_some(element)
    }

    /// The background: the slide's, the layout's, the master's.
    fn background(&self) -> Option<Paint> {
        let sheet = &self.sheet;
        sheet.first_background([
            Some((&self.slide.sheet, self.entry.part.as_str())),
            sheet.layout.as_ref().map(|(l, p)| (&l.sheet, p.as_str())),
            sheet.master.as_ref().map(|(m, p)| (&m.sheet, p.as_str())),
        ])
    }
}

/// Slide `entry` of `deck` resolved; `None` where its part reads as nothing. A made
/// diagram's text is measured with `office`.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn resolve_slide(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    entry: &SlideEntry,
) -> Result<Option<ResolvedSlide>, SlidesError> {
    Ok(SlideContext::new(deck, office, entry)?.map(|c| c.resolve()))
}

/// The member at index `path` of `part`'s shape tree (a slide, layout, master or notes
/// page of `deck`) resolved, hidden or not; `None` where there is no such member.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn resolve_shape(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    part: &str,
    path: &[usize],
) -> Result<Option<Element>, SlidesError> {
    Ok(SheetContext::new(deck, office, part)?.and_then(|c| c.shape(path)))
}

/// The cells of a table to resolve, by row and place in it.
#[derive(Debug, Clone, Default)]
pub struct OnlyCells {
    /// Which.
    pub cells: HashSet<(usize, usize)>,
    /// The table's rows after an edit of its text that the deck does not hold yet
    /// ([`ooxml_drawingml::read::tree::table_rows`]): their heights, and the cells of the rows
    /// that have any, stand for the deck's. Empty: the table as the deck holds it.
    pub rows: Vec<TableRow>,
}

/// Slide `entry` with nothing on it but the table at index `path` of its shape tree (its group's
/// members beside it), of whose cells only those `only` names are resolved: what one table's
/// rows are measured from without the cost of the others. A cell is resolved by the slide's own
/// code; its edges only are not settled with its neighbours'. A row with none of them has no
/// cells. `None` where there is no such table.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn resolve_table(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    entry: &SlideEntry,
    path: &[usize],
    only: impl FnOnce(&Table) -> OnlyCells,
) -> Result<Option<ResolvedSlide>, SlidesError> {
    let Some(mut context) = SheetContext::new(deck, office, &entry.part)? else {
        return Ok(None);
    };
    let Some(Node::Table(table)) = node_at(context.own_shapes(), path) else {
        return Ok(None);
    };
    context.only = Some(only(table));
    context.hidden_too = false;
    let top = path.get(..1).unwrap_or_default();
    Ok(Some(ResolvedSlide {
        id: entry.id,
        background: None,
        show_master_shapes: false,
        elements: context.shape(top).into_iter().collect(),
    }))
}

/// The node at index `path` of `nodes`.
fn node_at<'n>(nodes: &'n [Node], path: &[usize]) -> Option<&'n Node> {
    let (&first, rest) = path.split_first()?;
    match (nodes.get(first)?, rest) {
        (node, []) => Some(node),
        (Node::Group(group), rest) => node_at(&group.children, rest),
        _ => None,
    }
}

/// A placeholder's body with no run of text ("Click to add title").
fn is_empty(shape: &Shape) -> bool {
    shape
        .text
        .as_ref()
        .is_none_or(|b| b.paragraphs.iter().all(|p| p.runs.iter().all(|r| r.text.is_empty())))
}

/// A chain's member as a shape (a picture placeholder gives a shape nothing but its frame).
fn as_shape(node: Option<&Node>) -> Option<&Shape> {
    match node {
        Some(Node::Shape(s)) => Some(s),
        _ => None,
    }
}

fn rect() -> Geometry {
    Geometry::Preset {
        name: "rect".into(),
        adjust: Vec::new(),
    }
}

/// A member's name, id and the like.
pub(crate) fn info_of(node: &Node) -> Option<&NodeInfo> {
    Some(match node {
        Node::Shape(s) => &s.info,
        Node::Connector(c) => &c.info,
        Node::Picture(p) => &p.info,
        Node::Table(t) => &t.info,
        Node::Group(g) => &g.info,
        Node::Frame(f) => &f.info,
    })
}

fn xfrm_of(node: &Node) -> Option<&Xfrm> {
    match node {
        Node::Shape(s) => s.xfrm.as_ref(),
        Node::Picture(p) => p.xfrm.as_ref(),
        Node::Connector(c) => c.xfrm.as_ref(),
        Node::Group(g) => g.xfrm.as_ref(),
        Node::Table(t) => t.xfrm.as_ref(),
        Node::Frame(f) => f.xfrm.as_ref(),
    }
}

/// A frame in degrees (a zero frame where none is stated).
fn transform_of(xfrm: Option<&Xfrm>) -> Transform {
    xfrm.map_or_else(Transform::default, |x| Transform {
        offset_x: x.x,
        offset_y: x.y,
        extent_width: x.width,
        extent_height: x.height,
        rotation: x.rotation / 60_000.0,
        flip_h: x.flip_h,
        flip_v: x.flip_v,
    })
}

pub mod geometry;
mod stroke;
mod table;
pub use table::{each_styled_cell, own_line, StyleGives};
pub mod template;

#[cfg(test)]
mod tests;
