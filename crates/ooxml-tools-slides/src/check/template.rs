//! Owns: `check`'s `template` facts on a deck: what departs from its template ([`template_json`]) --
//! tables in another style than its default, cells with a fill or borders of their own that their
//! style does not give them, and shapes that have none of its looks ([`crate::looks::held`]) -- each
//! grouped by what departs, the most frequent first, with the slides and the first addresses.
//!
//! - A shape is told by the look it is like and what it has instead, else by the first of its pieces
//!   that is in no look. Shapes told alone come last, and as one number where there are more than
//!   [`ALONE`]; freeforms, a drawing's pieces, are one number.
//! - A deck without looks has none to depart from: its commonest shape formats are told, in the words
//!   `ppt_set_theme` takes.
//! - `fix` is there where one call does it.
//!
//! - A cell's or a shape's fill that a scale it keeps gives its value ([`scaled`]) departs from nothing:
//!   how many follow each scale is told apart (`scales`) and counted nowhere else. One of another
//!   step than its value's is told as any fill, with the scale's name.
//!
//! One pass over the slides' parts: nothing is resolved, laid out or measured.
//!
//! Must not: change the deck.

use crate::looks::follow::scale;
use crate::looks::held::{Defaults, Has, Looks, Stands};
use crate::looks::words::Piece;
use crate::slides::table_style::slot_of;
use crate::text::Found as Place;
use mend::{Own, Piece as OfCell};
use ooxml_drawingml::look_words::{edge, fill, line};
use ooxml_drawingml::read::tree::{node, Compatibility};
use ooxml_drawingml::source::{Fill, Outline};
use ooxml_drawingml::tree::Node;
use ooxml_slides::looks::{default_look, home, kept};
use ooxml_slides::new_shapes::DEFAULT_TABLE_STYLE;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::stamp::properties_of;
use ooxml_slides::table::format::Side;
use ooxml_slides::table::{own_format_cells, style_id, table_of};
use ooxml_slides::table_styles::TableStyleEntry;
use ooxml_slides::{Deck, ShapeIndex, Sheet, SlidesError};
use ooxml_slides_layout::{each_styled_cell, own_line, StyleGives};
use ooxml_xml::view::{attr, local};
use ooxml_xml::Element;
use scaled::{Followed, Kept, OfScale};
use serde_json::{json, Map, Value};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

mod mend;
mod scaled;

pub(super) use scaled::Scales;

/// The member of a check's data.
pub(super) const NAME: &str = "template";
/// The most entries of a kind, addresses of an entry and slides of one.
const ENTRIES: usize = 12;
const ADDRESSES: usize = 5;
const SLIDES: usize = 12;
/// The most shapes that depart each in its own way, told one by one.
const ALONE: usize = 3;
/// The most formats told of a deck without looks, and the fewest shapes that have one.
const COMMONEST: usize = 3;
const COMMON: usize = 3;
const SIDES: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];

/// What departs in one way.
#[derive(Default)]
struct Group {
    /// How it is told, before the numbers.
    says: Map<String, Value>,
    /// How many shapes, tables or cells.
    count: usize,
    /// How many tables, for cells.
    tables: Option<usize>,
    slides: BTreeSet<usize>,
    at: Vec<String>,
    /// The call that mends it, its targets left out.
    mend: Option<(&'static str, Value)>,
    /// For cells: what takes it off.
    back: Option<Value>,
    /// The scale that has its fill, for another value.
    scale: Option<String>,
}

impl Group {
    fn add(&mut self, slide: usize, count: usize, at: String) {
        self.count += count;
        self.slides.insert(slide);
        if self.at.len() < ADDRESSES {
            self.at.push(at);
        }
    }

    /// The entry, its count named `counted`.
    fn told(self, counted: &str, fix: Option<Value>) -> Value {
        let mut out = self.says;
        out.insert(counted.to_owned(), json!(self.count));
        let addresses = match self.tables {
            Some(tables) => {
                out.insert("tables".into(), json!(tables));
                tables
            }
            None => self.count,
        };
        put_slides(&mut out, self.slides.into_iter().collect());
        let more = addresses - self.at.len();
        out.insert("at".into(), json!(self.at));
        if more > 0 {
            out.insert("more".into(), json!(more));
        }
        if let Some(fix) = fix {
            out.insert("fix".into(), fix);
        }
        Value::Object(out)
    }
}

/// Groups by what they say, in the order met.
#[derive(Default)]
struct Groups {
    at: HashMap<String, usize>,
    all: Vec<Group>,
}

impl Groups {
    fn of(&mut self, key: String, says: impl FnOnce() -> Map<String, Value>) -> &mut Group {
        let next = self.all.len();
        let at = *self.at.entry(key).or_insert(next);
        if at == next {
            self.all.push(Group {
                says: says(),
                ..Group::default()
            });
        }
        // (every place in `at` is one of `all`)
        #[allow(clippy::indexing_slicing, reason = "just pushed, or there before")]
        &mut self.all[at]
    }

    /// The most frequent first.
    fn sorted(mut self) -> Vec<Group> {
        self.all.sort_by_key(|group| std::cmp::Reverse(group.count));
        self.all
    }
}

fn put_slides(out: &mut Map<String, Value>, slides: Vec<usize>) {
    let more = slides.len().saturating_sub(SLIDES);
    out.insert("slides".into(), slides.into_iter().take(SLIDES).collect());
    if more > 0 {
        out.insert("more_slides".into(), json!(more));
    }
}

fn one(name: &str, value: impl Into<Value>) -> Map<String, Value> {
    Map::from_iter([(name.to_owned(), value.into())])
}

/// What of slides `ids` departs from `deck`'s template, the scales it keeps read by `scales`.
///
/// # Errors
/// A part that cannot be read.
pub(super) fn template_json(deck: &Deck, ids: &[u32], scales: Scales<'_>) -> Result<Value, SlidesError> {
    let mut found = Found::new(deck)?;
    let home = home(deck)?
        .map(|home| deck.package().tree(&home))
        .transpose()?
        .flatten();
    let default = home.and_then(|home| default_look(home.root()));
    let mut defaults: HashMap<Option<&str>, Defaults> = HashMap::new();
    for (at, entry) in deck
        .slides()
        .iter()
        .enumerate()
        .filter(|(_, slide)| ids.contains(&slide.id))
    {
        let Some(tree) = deck.package().tree(&entry.part)? else {
            continue;
        };
        let theme = entry.master.as_deref().and_then(|master| deck.theme_of(master));
        if let Entry::Vacant(place) = defaults.entry(theme) {
            let tree = theme.map(|theme| deck.package().tree(theme)).transpose()?.flatten();
            place.insert(Defaults::of(tree.as_ref().map(|tree| &**tree.root()), default.as_ref()));
        }
        let Some(defaults) = defaults.get(&theme) else { continue };
        let root = tree.root();
        for one in ShapeIndex::of_part(root).shapes() {
            let Some(shape) = shape_at(root, &one.path) else {
                continue;
            };
            let hidden = properties_of(shape).and_then(|properties| attr(properties, "hidden"));
            if matches!(hidden, Some("1" | "true")) {
                continue;
            }
            let address = || format!("{}.{}", entry.id, one.local);
            let place = Place {
                part: entry.part.clone(),
                sheet: Sheet::Slide(entry.id),
                local: one.local.clone(),
            };
            let kept = Kept::of(shape, scales);
            match local(shape) {
                "sp" | "cxnSp" => {
                    if let Some(has) = Has::of(shape, defaults, scale(root, &one.path)) {
                        found.shape(has, (&kept, &place), at + 1, address);
                    }
                }
                "graphicFrame" => {
                    if let Some(table) = table_of(shape) {
                        found.table((shape, table), (&kept, &place), at + 1, &address());
                    }
                }
                _ => {}
            }
        }
    }
    Ok(found.told())
}

struct Found<'d> {
    deck: &'d Deck,
    styles: Vec<TableStyleEntry>,
    /// The id of the style a new table has.
    default: String,
    looks: Looks,
    /// The theme's colours.
    colours: Vec<(&'static str, String)>,
    tables: Groups,
    cells: Groups,
    shapes: Groups,
    freeforms: Group,
    followed: Followed,
    /// How much departs on each slide.
    slides: BTreeMap<usize, usize>,
}

impl<'d> Found<'d> {
    fn new(deck: &'d Deck) -> Result<Found<'d>, SlidesError> {
        let styles = deck.table_style_entries()?;
        let default = styles.iter().find(|style| style.default);
        Ok(Found {
            deck,
            default: default.map_or(DEFAULT_TABLE_STYLE, |style| &style.id).to_owned(),
            styles,
            looks: Looks::of(kept(deck)?),
            colours: deck.design()?.colours,
            tables: Groups::default(),
            cells: Groups::default(),
            shapes: Groups::default(),
            freeforms: Group::default(),
            followed: Followed::default(),
            slides: BTreeMap::new(),
        })
    }

    /// A style's name, its id where it has none.
    fn style_named(&self, id: &str) -> String {
        let style = self.styles.iter().find(|style| style.id.eq_ignore_ascii_case(id));
        match style.filter(|style| !style.name.is_empty()) {
            Some(style) => style.name.clone(),
            None => id.to_owned(),
        }
    }

    fn departs(&mut self, slide: usize) {
        *self.slides.entry(slide).or_default() += 1;
    }

    fn shape(
        &mut self,
        mut has: Has<'_>,
        (kept, place): (&Kept<'_>, &Place),
        slide: usize,
        address: impl FnOnce() -> String,
    ) {
        let mut other = None;
        match kept.stands(&has.words(Piece::Fill), None, (self.deck, place)) {
            OfScale::None => {}
            OfScale::Step(scale) => {
                self.followed.add(scale, slide, false);
                has = has.coloured_by_scale();
            }
            OfScale::Other(scale) => other = Some(scale),
        }
        let has = &has;
        if self.looks.is_empty() {
            if let Some(look) = Some(has)
                .filter(|has| !has.is_line() && !has.is_freeform() && !has.is_scaled())
                .and_then(Has::as_look)
            {
                let group = self.shapes.of(look.clone(), || one("look", look));
                group.add(slide, 1, address());
            }
            return;
        }
        let stands = self.looks.stands(has, |hex| slot_of(&self.colours, hex));
        if stands == Stands::In {
            return;
        }
        self.departs(slide);
        if has.is_freeform() {
            self.freeforms.add(slide, 1, String::new());
            return;
        }
        let (look, pieces) = match stands {
            Stands::But(look, pieces) => (Some(look), pieces),
            Stands::Out(pieces) => (None, pieces),
            Stands::In => return,
        };
        let words = pieces.iter().map(|piece| has.words(*piece)).collect::<Vec<_>>();
        let words = ooxml_drawingml::look_words::joined(&words);
        // (a fill a look would give it says nothing of its value)
        let other = other.filter(|_| pieces.contains(&Piece::Fill));
        let key = format!("{look:?} {} {} {other:?} {words}", has.is_line(), has.is_scaled());
        let looks = &self.looks;
        let fixed = match pieces.as_slice() {
            [piece] => has.fixed(*piece).and_then(|hex| slot_of(&self.colours, hex)),
            _ => None,
        };
        let group = self.shapes.of(key, || {
            let mut says = Map::new();
            if let Some(look) = look {
                says.insert("like".into(), json!(looks.name(look)));
                says.insert("but".into(), json!(words));
                says.insert("not".into(), json!(looks.says(look, &pieces)));
            } else {
                says.insert("has".into(), json!(words));
            }
            if let Some(slot) = fixed {
                says.insert("fixed".into(), json!(slot));
            }
            if let Some(scale) = &other {
                says.insert("scale".into(), json!(scale));
            }
            says
        });
        group.scale.clone_from(&other);
        if let Some(look) = look.filter(|_| other.is_none()) {
            let piece = match pieces.as_slice() {
                [piece] => looks.mend(look, *piece),
                _ => None,
            };
            // (one piece of a shape that has the look; else the look, which one without a record gets by it)
            let whole = || looks.gives(look, &pieces).then(|| ("look", json!(looks.name(look))));
            let mend = match has.has_record() {
                // (the whole look would paint over the scale's colour)
                _ if has.is_scaled() => piece,
                true => piece.or_else(whole),
                false => whole().or(piece),
            };
            if group.count == 0 || mend.as_ref().is_some_and(|(name, _)| *name == "look") {
                group.mend = mend;
            }
        }
        group.add(slide, 1, address());
    }

    fn table(
        &mut self,
        (frame, table): (&Element, &Element),
        (kept, place): (&Kept<'_>, &Place),
        slide: usize,
        address: &str,
    ) {
        let id = style_id(table);
        if !id.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(&self.default)) {
            let name = id
                .as_deref()
                .map_or_else(|| "none".to_owned(), |id| self.style_named(id));
            self.tables
                .of(name.clone(), || one("style", name))
                .add(slide, 1, address.to_owned());
            self.departs(slide);
        }
        if own_format_cells(table) == 0 {
            return;
        }
        let Some(Node::Table(read)) = node(frame, &Compatibility::powerpoint()) else {
            return;
        };
        let style = self.deck.table_style_drawn(read.style_id.as_deref());
        let mut own: Vec<(Stated, Vec<(usize, usize)>)> = Vec::new();
        let mut pieces: Vec<Own> = Vec::new();
        let (deck, followed) = (self.deck, &mut self.followed);
        each_styled_cell(&read, &style, |at, cell, gives| {
            let stated = cell.fill.as_ref().and_then(|own| own_fill(own, gives));
            let stated = stated.and_then(|words| match kept.stands(&words, Some(at), (deck, place)) {
                OfScale::None => Some((words, None)),
                OfScale::Other(scale) => Some((words, Some(scale))),
                OfScale::Step(scale) => {
                    followed.add(scale, slide, true);
                    pieces.push(Own {
                        at,
                        piece: OfCell::Fill,
                        group: None,
                    });
                    None
                }
            });
            let lines = SIDES.iter().filter_map(|side| {
                let words = own_border(own_line(cell, *side)?, *side, gives)?;
                Some((OfCell::Line(*side), (words, None)))
            });
            for (piece, words) in stated.map(|stated| (OfCell::Fill, stated)).into_iter().chain(lines) {
                let group = own.iter().position(|(known, _)| *known == words).unwrap_or_else(|| {
                    own.push((words, Vec::new()));
                    own.len() - 1
                });
                // (a cell with such a line on several sides is one)
                if let Some((_, cells)) = own.get_mut(group).filter(|(_, cells)| cells.last() != Some(&at)) {
                    cells.push(at);
                }
                pieces.push(Own {
                    at,
                    piece,
                    group: Some(group),
                });
            }
        });
        let size = (read.rows.len(), read.columns.len());
        if !own.is_empty() {
            self.departs(slide);
        }
        for (n, ((words, scale), cells)) in own.into_iter().enumerate() {
            let line = (pieces.iter()).any(|one| one.group == Some(n) && one.piece != OfCell::Fill);
            let call = || mend::call(address, n, &pieces, size);
            let group = self.cells.of(format!("{words} {scale:?}"), || {
                let mut says = one("own", words);
                says.extend(scale.as_ref().map(|scale| ("scale".to_owned(), json!(scale))));
                says
            });
            group.scale = scale;
            let first = group.tables.is_none();
            let back = first.then(call).flatten();
            group.back = Some(back.unwrap_or_else(|| mend::words(line)));
            *group.tables.get_or_insert(0) += 1;
            group.add(slide, cells.len(), format!("{address}{}", where_of(&cells, size)));
        }
    }

    fn told(self) -> Value {
        let mut out = Map::new();
        let mut most: Vec<(usize, usize)> = self.slides.into_iter().collect();
        most.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        // (the slides that depart most first)
        put_slides(&mut out, most.into_iter().map(|(slide, _)| slide).collect());

        let style = self
            .styles
            .iter()
            .find(|style| style.id.eq_ignore_ascii_case(&self.default));
        let style = style.map(|style| style.name.clone()).filter(|name| !name.is_empty());
        let default = style.unwrap_or(self.default);
        let tables = self.tables.sorted().into_iter().map(|group| {
            // (one call changes one table)
            let fix = match group.at.as_slice() {
                [table] => json!({"tool": "ppt_edit_table", "target": table, "action": "set_style", "style": default}),
                _ => json!(format!("ppt_edit_table set_style {default}, on each")),
            };
            group.told("count", Some(fix))
        });
        put_entries(&mut out, "tables", tables.collect(), &[]);
        let cells = self.cells.sorted().into_iter().map(|mut group| {
            let fix = group.scale.as_deref().map(of_its_value);
            let fix = fix.or_else(|| group.back.take());
            group.told("cells", fix)
        });
        put_entries(&mut out, "cells", cells.collect(), &[]);
        let followed = self.followed.told();
        if !followed.is_empty() {
            put_entries(&mut out, "scales", followed, &[]);
        }

        let groups = self.shapes.sorted();
        if self.looks.is_empty() {
            let common = groups.into_iter().filter(|group| group.count >= COMMON).take(COMMONEST);
            let common: Vec<Value> = common
                .map(|group| {
                    let mut told = group.says;
                    told.insert("count".into(), json!(group.count));
                    put_slides(&mut told, group.slides.into_iter().collect());
                    Value::Object(told)
                })
                .collect();
            let mut shapes = one("looks", "none");
            if !common.is_empty() {
                shapes.insert("commonest".into(), Value::from(common));
            }
            out.insert("shapes".into(), Value::Object(shapes));
            return Value::Object(out);
        }
        let (alone, mut many): (Vec<Group>, Vec<Group>) =
            (groups.into_iter()).partition(|group| group.count == 1 && group.scale.is_none());
        let mut last = Vec::new();
        if alone.len() > ALONE {
            let mut single = one("single", alone.len());
            let slides: BTreeSet<usize> = alone.into_iter().flat_map(|group| group.slides).collect();
            put_slides(&mut single, slides.into_iter().collect());
            last.push(Value::Object(single));
        } else {
            many.extend(alone);
        }
        if self.freeforms.count > 0 {
            let mut freeforms = one("freeforms", self.freeforms.count);
            put_slides(&mut freeforms, self.freeforms.slides.into_iter().collect());
            last.push(Value::Object(freeforms));
        }
        let shapes = many.into_iter().map(|mut group| {
            // (every shape it means is named)
            let mend = group.mend.take().filter(|_| group.count == group.at.len());
            let other = group.scale.as_deref().map(of_its_value);
            let fix = mend.map(|(piece, value)| {
                let mut item = one("targets", group.at.clone());
                item.insert(piece.to_owned(), value);
                json!({"tool": "ppt_set_shape", "items": [item]})
            });
            group.told("count", other.or(fix))
        });
        put_entries(&mut out, "shapes", shapes.collect(), &last);
        Value::Object(out)
    }
}

/// `entries` into `out` by `name`, [`ENTRIES`] at most and how many are left out, `last` after them.
fn put_entries(out: &mut Map<String, Value>, name: &str, mut entries: Vec<Value>, last: &[Value]) {
    let more = entries.len().saturating_sub(ENTRIES);
    entries.truncate(ENTRIES);
    entries.extend_from_slice(last);
    out.insert(name.to_owned(), Value::from(entries));
    if more > 0 {
        out.insert(format!("{name}_left_out"), json!(more));
    }
}

/// What a cell states, in words, and the scale that has its fill for another value.
type Stated = (String, Option<String>);

/// What mends a fill that `scale` has for another value than the one there.
fn of_its_value(scale: &str) -> Value {
    json!(format!(
        "not its value's colour: style_by_value with {scale} again, or mend the value"
    ))
}

/// A cell's own fill in words, where its style gives it another.
fn own_fill(own: &Fill, gives: &StyleGives<'_>) -> Option<String> {
    let words = fill(own);
    let given = gives.fill().map_or_else(|| "fill none".to_owned(), fill);
    (words != given).then_some(words)
}

/// A cell's own line in words (`borders #C9D6CD 0.75`), where its style gives that side another.
fn own_border(own: &Outline, side: Side, gives: &StyleGives<'_>) -> Option<String> {
    const WORD: &str = "borders";
    // (a line that names no fill is not drawn: nothing it says shows)
    own.fill.as_ref()?;
    let words = line(WORD, own);
    let given = gives
        .edge(side)
        .map_or_else(|| format!("{WORD} none"), |border| edge(WORD, border));
    (words != given).then_some(words)
}

/// Where `cells` of a table of so many rows and columns are, after its address: the one cell, the
/// column or the row they fill (but for a header); nothing where they are spread.
fn where_of(cells: &[(usize, usize)], (rows, columns): (usize, usize)) -> String {
    let Some((row, column)) = cells.first().copied() else {
        return String::new();
    };
    match cells.len() {
        1 => format!("/cell{row},{column}"),
        n if n + 1 >= rows && cells.iter().all(|(_, c)| *c == column) => format!(" column {column}"),
        n if n + 1 >= columns && cells.iter().all(|(r, _)| *r == row) => format!(" row {row}"),
        _ => String::new(),
    }
}

/// What the summary says of `found`.
pub(super) fn said(found: &Value) -> String {
    /// The most slides the summary names.
    const NAMED: usize = 5;
    let count = |kind: &str, counted: &str| -> usize {
        let entries = found.get(kind).and_then(Value::as_array);
        let counts = entries.into_iter().flatten();
        let of = |entry: &Value| {
            [counted, "single", "freeforms"]
                .iter()
                .find_map(|name| entry.get(*name)?.as_u64())
        };
        let counted = counts.filter_map(of).sum::<u64>();
        usize::try_from(counted).unwrap_or(usize::MAX)
    };
    let slides: Vec<String> = (found.get("slides").and_then(Value::as_array))
        .map(|slides| slides.iter().map(Value::to_string).collect())
        .unwrap_or_default();
    let no_looks = match found.get("shapes").is_some_and(Value::is_object) {
        true => "; the deck has no looks",
        false => "",
    };
    if slides.is_empty() {
        return format!(", nothing off the template{no_looks}");
    }
    let more = found.get("more_slides").and_then(Value::as_u64).unwrap_or(0);
    let more = usize::try_from(more).unwrap_or(0) + slides.len().saturating_sub(NAMED);
    let mut named = slides.into_iter().take(NAMED).collect::<Vec<_>>().join(", ");
    if more > 0 {
        named.push_str(&format!(" and {more} more"));
    }
    let kinds = [("tables", "count"), ("cells", "cells"), ("shapes", "count")];
    let told = kinds.iter().filter_map(|(kind, counted)| {
        let least = match found.get(format!("{kind}_left_out")).is_some() {
            true => "at least ",
            false => "",
        };
        let number = Some(count(kind, counted)).filter(|number| *number > 0)?;
        Some(format!("{least}{number} {}(s)", kind.trim_end_matches('s')))
    });
    let told = told.collect::<Vec<_>>().join(", ");
    format!(", off the template most on slides {named}: {told}{no_looks}")
}

#[cfg(test)]
mod tests;
