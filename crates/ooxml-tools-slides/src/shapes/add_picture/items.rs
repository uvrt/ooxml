//! Owns: `ppt_add_picture`'s `items`: where each goes and how large it is. One in a table's cell, or
//! of a size or with a tile in a box, is an icon ([`crate::shapes::icon`]); in a cell it is bonded to
//! it (`ooxml_slides::cell_bond`), the table's rows and columns given ids first where another
//! program wrote none. Any other is placed as a call of that one picture places it.
//!
//! Must not: lay a table out ([`CellPlaces`]), or make a picture itself.

use super::{anchor_point, one_of, source_of, Image, PictureEdit, Placing};
use crate::args::{AddPicture, AddPictureAnchor, AddPictureItem, AddPictureTile};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::place::{host_at, Host};
use crate::read::sheet::{box_pt, Frame};
use crate::shapes::arrange::ledger;
use crate::shapes::frames::whole;
use crate::shapes::icon::{Colour, Icon, Tile};
use crate::shapes::{change_properties, change_shape, fill_of, shape_at};
use crate::tables::cell_places::{extent, margins, room, standing, CellPlaces};
use crate::tables::with_table;
use crate::targets::ItemOf;
use crate::text::cells::{cell_step, table_of};
use crate::text::{resolve_shape_of, text_address, Found};
use ooxml_base::pyfmt::{fixed6_trimmed, round2};
use ooxml_drawingml::shape_props::{is_preset, preset_names, set_fill};
use ooxml_slides::cell_bond::{with_bond, Bonded, CellBond};
use ooxml_slides::new_parts::default_language;
use ooxml_slides::new_shapes::with_shape_added;
use ooxml_slides::table::{cell_texts, grid_ids, own_cells};
use ooxml_slides::{ShapeIndex, Sheet, EMU_PER_POINT};
use ooxml_slides_layout::items::Rect;
use ooxml_tools::refs::is_ref_name;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, TryCall, WayOut};
use ooxml_xml::{Element, Tree};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Where its internal errors say they came from.
const WHERE: &str = "tools-slides:add_picture items";
/// A tile's side for one of its icon's.
const TILE_FOR_ICON: f64 = 1.5;
/// How many cells a refusal lists, and how many pictures the reply says the place of.
const CELLS: usize = 20;
pub(super) const LISTED: usize = 40;

/// A table an icon goes in: its cells on the slide, and its sheet with its rows and columns numbered,
/// before the icons.
struct Table {
    found: Found,
    places: CellPlaces,
    tree: Tree,
    index: Arc<ShapeIndex>,
}

/// A cell: its table, by its place among those measured, its row and its column.
type CellAt = (usize, (usize, usize));
/// The same, with the table.
type InCell<'t> = (&'t Table, (usize, usize));

/// The pictures of `items` placed.
///
/// # Errors
/// An item without an image or a place, or with one that is none; as [`PictureEdit`].
pub(super) fn placed(args: &AddPicture, items: &[AddPictureItem], call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let (mut arguments, tool) = (call.arguments.clone(), call.tool.to_owned());
    if let Some(first) = in_items(&mut arguments) {
        let (message, fill) = (format!("{first} is each item's: give it in items"), Vec::new());
        let way_out = WayOut::call(TryCall { tool, arguments, fill });
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(first));
    }
    let mut images = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let retry = TryCall {
            tool: call.tool.to_owned(),
            arguments: call.arguments.clone(),
            fill: vec![format!("items[{index}].image")],
        };
        let read = one_of([("image", item.image.is_some()), ("asset", item.asset.is_some())])
            .and_then(|()| source_of((item.asset.as_deref(), item.image.as_deref()), call, &retry));
        let named = |e: ToolError| if e.field().is_some() { e } else { e.at("image") };
        images.push(read.map_err(|e| within(named(e), index))?);
    }
    let edit = Pictures {
        slide: args.slide.as_deref(),
        items,
        images: &images,
        tool: (call.tool, call.arguments),
        pictures: call.pictures,
        language: &default_language(call.deck.package(), call.deck.presentation(), Some(call.language)),
        measuring: call.measuring(),
    };
    let out = call.editor()?.run(&edit)?.out;
    let texts = |key: &str| -> Vec<String> {
        let texts = out.get(key).and_then(Value::as_array).into_iter().flatten();
        texts.filter_map(Value::as_str).map(str::to_owned).collect()
    };
    let mut done = Done::new(format!("Placed {} picture(s)", items.len()));
    (done.created, done.changed, done.warnings) = (texts("created"), texts("changed"), texts("warnings"));
    let said = out.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    for (item, said) in items.iter().zip(&said) {
        let Some(name) = item.ref_.clone().filter(|name| !name.is_empty()) else {
            continue;
        };
        let address = |key: &str| said.get(key).and_then(Value::as_str).map(str::to_owned);
        let members = ["icon", "tile"].map(|member| (format!("{name}_{member}"), address(member)));
        let members = members.into_iter().filter(|(name, _)| is_ref_name(name));
        done.offered
            .extend(members.filter_map(|(name, address)| Some((name, address?))));
        done.refs.extend(address("address").map(|address| (name, address)));
    }
    done.news = Some(super::news::each(items, &done, &said).into());
    let mut data = Map::new();
    data.insert("items".into(), said.iter().take(LISTED).cloned().collect());
    if said.len() > LISTED {
        data.insert("items_left_out".into(), Value::from(said.len() - LISTED));
    }
    done.data = Some(Value::Object(data).into());
    Ok(done)
}

/// `arguments` with what they say of one picture beside `items` said in each item without it; the
/// first so moved.
pub(super) fn in_items(arguments: &mut Map<String, Value>) -> Option<&'static str> {
    let single = ["image", "asset", "target", "box", "keep", "anchor", "alt_text", "ref"];
    let beside = single
        .into_iter()
        .filter_map(|name| Some((name, arguments.remove(name)?)));
    let beside: Vec<(&'static str, Value)> = beside.collect();
    let items = arguments.get_mut("items").and_then(Value::as_array_mut);
    for item in items.into_iter().flatten().filter_map(Value::as_object_mut) {
        for (name, value) in &beside {
            item.entry(*name).or_insert_with(|| value.clone());
        }
    }
    beside.first().map(|(name, _)| *name)
}

/// `error` about an argument of one picture (`image`, `fill`...) at that of item `index`; the slide is
/// the call's.
fn within(error: ToolError, index: usize) -> ToolError {
    match error.field().map(str::to_owned) {
        Some(name) if name == "slide" || name.starts_with("items[") => error,
        Some(name) => error.at(format!("items[{index}].{name}")),
        None => error.at(format!("items[{index}]")),
    }
}

fn refused(message: impl Into<String>, options: &[&str]) -> ToolError {
    let way_out = WayOut::names(options.iter().copied()).unwrap_or_else(|| WayOut::one(Value::from("box")));
    ToolError::refusal(Refusal::InvalidArguments, message, way_out)
}

/// Where an item stands: its `anchor`, or what `align` says across and it down.
///
/// # Errors
/// An `align` its `anchor` says otherwise.
fn anchored(item: &AddPictureItem) -> Result<Option<AddPictureAnchor>, ToolError> {
    let Some(align) = item.align else {
        return Ok(item.anchor);
    };
    let word = item.anchor.map_or("center", ArgEnum::as_str);
    let part = |sides: [&str; 2]| word.split('_').find(|part| sides.contains(part));
    let (down, across) = (part(["top", "bottom"]), part(["left", "right"]));
    let wanted = Some(align.as_str()).filter(|side| *side != "center");
    if across.is_some() && across != wanted {
        let message = format!(
            "align {} and anchor {word} say two places: give anchor alone",
            align.as_str()
        );
        return Err(refused(message, &["center", word]).at("anchor"));
    }
    let said: Vec<&str> = [down, wanted].into_iter().flatten().collect();
    let said = if said.is_empty() {
        "center".to_owned()
    } else {
        said.join("_")
    };
    Ok(AddPictureAnchor::from_str_value(&said))
}

/// The icon's longer side as the call says it, points: by its tile's where it gives only that one.
fn stated(item: &AddPictureItem) -> Option<f64> {
    let tile = item.tile.as_ref().and_then(|tile| tile.size);
    item.size.or(tile.map(|side| side / TILE_FOR_ICON))
}

/// The edit: each picture placed, in order.
struct Pictures<'a> {
    slide: Option<&'a str>,
    items: &'a [AddPictureItem],
    /// Each item's image.
    images: &'a [Image],
    /// The call, for a refusal's way out.
    tool: (&'a str, &'a Map<String, Value>),
    pictures: ooxml_tools_pictures::PictureInputs<'a>,
    /// The language of text typed in a tile.
    language: &'a str,
    measuring: crate::checks::Measuring<'a>,
}

/// What the edit made, the reply's lists; and the colours it worked out, by their sheet, whether for
/// an SVG, and their `fill`.
#[derive(Default)]
struct Placed {
    created: Vec<String>,
    changed: Vec<String>,
    warnings: Vec<String>,
    items: Vec<Value>,
    colours: BTreeMap<(String, bool, String), Arc<Colour>>,
}

impl Placed {
    /// The `fill` of `item` on the sheet `part`.
    fn colour(
        &mut self,
        working: &mut Working,
        (item, image): (&AddPictureItem, &Image),
        part: &str,
    ) -> Result<Option<Arc<Colour>>, ToolError> {
        let Some(fill) = &item.fill else { return Ok(None) };
        let key = (part.to_owned(), image.is_svg(), fill.clone());
        if !self.colours.contains_key(&key) {
            let colour = Colour::of(fill, image.is_svg(), working, part).map_err(|e| e.at("fill"))?;
            self.colours.insert(key.clone(), Arc::new(colour));
        }
        Ok(self.colours.get(&key).cloned())
    }
}

impl DeckEdit for Pictures<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let (mut tables, mut cells) = (Vec::new(), Vec::new());
        for (index, item) in self.items.iter().enumerate() {
            let cell = self.cell(working, (index, item), &mut tables);
            cells.push(cell.map_err(|e| within(e, index))?);
        }
        let cell = |at: &Option<CellAt>| at.and_then(|(table, at)| Some((tables.get(table)?, at)));
        let cells: Vec<Option<InCell<'_>>> = cells.iter().map(cell).collect();
        let common = common_size(self.items, &cells);
        let mut out = Placed::default();
        for (index, (item, cell)) in self.items.iter().zip(cells).enumerate() {
            self.put(working, (index, item), (cell, common), &mut out)
                .map_err(|e| within(e, index))?;
        }
        Ok(json!({
            "created": out.created,
            "changed": out.changed,
            "warnings": out.warnings,
            "items": out.items,
        }))
    }
}

/// How large the icons in cells are that the call gives no size, all alike, points: as the text of
/// their rows, the smallest, or as goes into the least of the cells, with its tile.
fn common_size(items: &[AddPictureItem], cells: &[Option<InCell<'_>>]) -> f64 {
    let sizes = items.iter().zip(cells).filter_map(|(item, cell)| {
        let (Table { places, .. }, at) = cell.filter(|_| stated(item).is_none())?;
        let (region, tiled) = (places.region(at), item.tile.is_some());
        let room = room(places.rect(&region), tiled) / if tiled { TILE_FOR_ICON } else { 1.0 };
        Some(places.text_size(&region).min(room))
    });
    ((sizes.fold(f64::INFINITY, f64::min) * 10.0).floor() / 10.0).max(1.0)
}

impl Pictures<'_> {
    /// The cell `item` names, its table measured into `tables`; `None` where its target is no table's.
    ///
    /// # Errors
    /// A shape that is not there; of a table no cell, or more than one ([`Self::no_cell`]).
    fn cell(
        &self,
        working: &mut Working,
        (index, item): (usize, &AddPictureItem),
        tables: &mut Vec<Table>,
    ) -> Result<Option<CellAt>, ToolError> {
        let Some(target) = item.target.as_deref() else {
            return Ok(None);
        };
        let (head, step) = target.split_once('/').unwrap_or((target, ""));
        let found = resolve_shape_of(working.deck(), head, target, &format!("items[{index}]"))?;
        let frame = found.element(working.deck());
        let Some(table) = frame.as_deref().and_then(table_of) else {
            return Ok(None);
        };
        let Some(at) = cell_step(step).filter(|(r, c)| ooxml_slides::table::cell(table, *r, *c).is_some()) else {
            return Err(self.no_cell(index, target, (&found, table)));
        };
        if let Some(known) = tables.iter().position(|known| known.found == found) {
            return Ok(Some((known, at)));
        }
        // (a layout's table is not laid out)
        let on_slide = matches!(found.sheet, Sheet::Slide(_));
        let places = CellPlaces::of(working, &found, self.measuring)?.filter(|_| on_slide);
        let message = format!("{target} is in no table of a slide");
        let places = places.ok_or_else(|| refused(message, &["box"]).at("target"))?;
        change_shape(working, &found.part, &found.local, |frame, _| {
            with_table(frame, grid_ids::give);
            Some(())
        })?;
        let tree = working.tree(&found.part)?;
        let index = working.index(&tree);
        tables.push(Table {
            found,
            places,
            tree,
            index,
        });
        Ok(Some((tables.len() - 1, at)))
    }

    /// The refusal of `target`, a table's, that is no cell or more than one: its cells there, the empty
    /// ones first, and the call with the first.
    fn no_cell(&self, index: usize, target: &str, (found, table): (&Found, &Element)) -> ToolError {
        let step = target.split_once('/').map_or("", |(_, step)| step);
        let of = |what: &str| step.strip_prefix(what).and_then(|at| at.parse::<usize>().ok());
        let (row, column) = (cell_step(step).map(|(row, _)| row).or(of("row")), of("col"));
        let cells: Vec<(usize, usize)> = own_cells(table).map(|(at, _)| at).collect();
        let mut there = cells.clone();
        there.retain(|(r, c)| row.is_none_or(|row| row == *r) && column.is_none_or(|column| column == *c));
        let there = if there.is_empty() { cells } else { there };
        let mut listed: Vec<_> = cell_texts(table, &there).into_iter().zip(there).collect();
        listed.sort_by_key(|(text, _)| !text.trim().is_empty());
        let listed = listed.iter().take(CELLS).map(|(_, at)| text_address(found, Some(*at)));
        let listed: Vec<String> = listed.collect();
        let of = ItemOf {
            tool: self.tool.0,
            arguments: self.tool.1,
            index,
        };
        let call = of.again(|item| {
            item.insert("target".into(), Value::from(listed.first().cloned()));
        });
        let way_out = match (WayOut::names(listed), call.try_call()) {
            (Some(cells), Some(call)) => cells.and_call(call.clone()),
            _ => call,
        };
        let message = format!("{target} is no cell: name the one the picture stands in");
        ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("target")
    }

    /// `item` placed: in its `cell`, in its box, or as a call of it alone places it.
    ///
    /// # Errors
    /// No place, or two; a size or a tile for a picture replaced; as [`Icon::element`].
    fn put(
        &self,
        working: &mut Working,
        (index, item): (usize, &AddPictureItem),
        (cell, common): (Option<InCell<'_>>, f64),
        out: &mut Placed,
    ) -> Result<(), ToolError> {
        let Some(image) = self.images.get(index) else {
            return Ok(());
        };
        let icon = item.size.is_some() || item.tile.is_some();
        let (host, rect) = match (cell, &item.target, &item.box_, self.slide) {
            (Some((Table { found, places, .. }, at)), _, None, _) => {
                let (part, sheet) = (found.part.clone(), found.sheet.clone());
                let key = ledger(found);
                (Host { part, sheet, key }, places.rect(&places.region(at)))
            }
            (None, None, Some(b), Some(slide)) if icon => {
                let rect = [b.x, b.y, b.x + b.w, b.y + b.h].map(|side| side * EMU_PER_POINT);
                (host_at(working.deck(), slide, "slide")?, rect.into())
            }
            (None, Some(_), None, _) | (None, None, _, Some(_)) if !icon => {
                return self.alone(working, (item, image), out);
            }
            _ => {
                let message = "give target, a table's cell (256.7/cell2,0) or a picture to replace, or box and slide; \
                               size and tile are for a cell or a box";
                return Err(refused(message, &["target", "box"]));
            }
        };
        let anchor = anchored(item)?.unwrap_or(AddPictureAnchor::Center);
        let size = stated(item).or(cell.map(|_| common));
        let (frame, behind) = frames((item, image), (rect, cell.is_some()), size, anchor_point(anchor))?;
        let colour = out.colour(working, (item, image), &host.part)?;
        let icon = Icon {
            image,
            colour: colour.as_deref(),
            frame,
            tile: item
                .tile
                .as_ref()
                .zip(behind)
                .map(|(t, at)| tile(t, at, self.language))
                .transpose()?,
            alt: item.alt_text.as_deref(),
            pictures: self.pictures,
        };
        let ids = working.new_shape_ids(&host.key, &host.part, icon.shapes())?;
        let mut made = icon.element(working, &host.part, &ids)?;
        if let Some((table, at)) = cell {
            made = with_bond(&made, bond(table, at, (anchor, icon.around())).as_ref()).unwrap_or(made);
            let ((w, h), (_, _, cx, cy)) = (extent(rect), icon.around());
            #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
            let over = |emu: i64, points: f64| emu as f64 / EMU_PER_POINT > points + 0.05;
            if over(cx, w) || over(cy, h) {
                let (cell, w, h) = (text_address(&table.found, Some(at)), points(w), points(h));
                out.warnings.push(format!(
                    "items[{index}] is larger than {cell} ({w} x {h} pt) and stands over what is beside it"
                ));
            }
        }
        let tree = working.tree(&host.part)?;
        let root = with_shape_added(tree.root(), made)
            .ok_or_else(|| ToolError::internal(format!("{} has no shape tree", host.part), WHERE))?;
        working.put(&host.part, tree.with_root(Arc::new(root)));
        let ids: Vec<String> = ids.iter().map(|id| host.address(&id.to_string())).collect();
        let named = ["address", "tile", "icon"].into_iter().zip(&ids);
        let mut said: Map<String, Value> = named.map(|(k, id)| (k.to_owned(), Value::from(id.as_str()))).collect();
        said.insert("box".into(), box_pt(Some(icon.around())));
        out.items.push(Value::Object(said));
        out.created.extend(ids.into_iter().next());
        Ok(())
    }

    /// `item` placed as a call of it alone places it, in its colour.
    fn alone(
        &self,
        working: &mut Working,
        (item, image): (&AddPictureItem, &Image),
        out: &mut Placed,
    ) -> Result<(), ToolError> {
        let single = AddPicture {
            doc: String::new(),
            slide: self.slide.filter(|_| item.target.is_none()).map(str::to_owned),
            items: None,
            image: None,
            asset: None,
            target: item.target.clone(),
            box_: item.box_.clone(),
            keep: item.keep,
            anchor: anchored(item)?,
            alt_text: item.alt_text.clone(),
            ref_: None,
            key: None,
        };
        let part = match &single.target {
            Some(target) => shape_at(working.deck(), target, "target")?.part,
            None => host_at(working.deck(), self.slide.unwrap_or_default(), "slide")?.part,
        };
        let colour = out.colour(working, (item, image), &part)?;
        let coloured = colour.as_ref().map(|colour| colour.on(image)).transpose()?.flatten();
        let placing = Placing {
            image: coloured.as_ref().unwrap_or(image),
            pictures: self.pictures,
        };
        let edit = PictureEdit { args: &single, placing };
        let mut said = edit.prepare(working)?;
        let address = said
            .get("address")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if let Some(behind) = colour.as_ref().and_then(|colour| colour.behind()) {
            let found = shape_at(&working.deck_now()?, &address, "target")?;
            change_properties(working, &found.part, &found.local, |properties, a| {
                set_fill(properties, a, behind);
            })?;
        }
        let warnings = said.get("warnings").and_then(Value::as_array).into_iter().flatten();
        out.warnings
            .extend(warnings.filter_map(Value::as_str).map(str::to_owned));
        let data = said.get_mut("data").map(Value::take);
        out.items.push(data.unwrap_or_else(|| json!({ "address": address })));
        let list = if single.target.is_some() {
            &mut out.changed
        } else {
            &mut out.created
        };
        list.push(address);
        Ok(())
    }
}

/// The icon's frame in `rect` at `anchor` of it, its longer side `size` points, and its tile's. Without a
/// size it is as large as the box has room for. The tile fills a box; in a cell it is half as large
/// again as the icon, less where it would touch the edge.
///
/// # Errors
/// An SVG that is none (its proportions are read).
fn frames(
    (item, image): (&AddPictureItem, &Image),
    (rect, in_cell): (Rect, bool),
    size: Option<f64>,
    anchor: (f64, f64),
) -> Result<(Frame, Option<Frame>), ToolError> {
    let (own, tiled) = (extent(rect), item.tile.is_some());
    let longer = size.unwrap_or(own.0.min(own.1) / if tiled { TILE_FOR_ICON } else { 1.0 });
    let ratio = image.own_size()?.map_or(1.0, |(w, h)| w / h);
    let size = (longer * ratio.min(1.0), longer / ratio.max(1.0));
    let margins = if in_cell { margins(rect, tiled) } else { (0.0, 0.0) };
    let Some(tile) = &item.tile else {
        return Ok((standing(size, rect, anchor, margins), None));
    };
    let side = (longer * TILE_FOR_ICON).min(room(rect, true)).max(longer);
    let side = tile.size.or(in_cell.then_some(side));
    let (x, y, w, h) = standing(side.map_or(own, |side| (side, side)), rect, anchor, margins);
    let (cx, cy) = (whole(size.0 * EMU_PER_POINT), whole(size.1 * EMU_PER_POINT));
    Ok(((x + (w - cx) / 2, y + (h - cy) / 2, cx, cy), Some((x, y, w, h))))
}

/// The tile `given` in `frame`.
///
/// # Errors
/// A preset or a colour that is none.
fn tile<'t>(given: &'t AddPictureTile, frame: Frame, language: &'t str) -> Result<Tile<'t>, ToolError> {
    let preset = given.preset.as_deref().unwrap_or("roundRect");
    if !is_preset(preset) {
        let message = format!("{} is not a preset geometry", ooxml_base::pyfmt::repr_str(preset));
        return Err(refused(message, &preset_names()).at("tile.preset"));
    }
    let fill = fill_of(given.fill.as_deref().unwrap_or("accent1")).map_err(|e| e.at("tile.fill"))?;
    Ok(Tile {
        preset,
        fill,
        frame,
        language,
    })
}

/// What ties an icon in the frame `icon`, at `anchor` of the cell `at` of `table`, to it.
fn bond(table: &Table, at: (usize, usize), (anchor, icon): (AddPictureAnchor, Frame)) -> Option<CellBond> {
    let region = table.places.region(at);
    let cell = Bonded {
        table: table.found.local.clone(),
        row: region.top,
        column: region.left,
    };
    let (x, y, _, _) = table.places.rect(&table.places.region((0, 0)));
    let stand = ((icon.0, icon.1), (whole(x), whole(y)));
    CellBond::to(&cell, (table.tree.root(), &table.index), anchor.as_str(), stand)
}

fn points(value: f64) -> String {
    fixed6_trimmed(round2(value))
}
