//! Owns: the shared `describe`'s deck handler ([`describe`]): the deck at a glance, as
//! pptx-agent 0.1.27's: its size; each slide's id, title, layout, shape count, content area
//! and notes; its theme (colours, faces, roles, tints, table styles); its masters and layouts
//! with their placeholders and own text; its properties; the problems it opened with; and its
//! comment threads. The size and font new text gets only where they are not 18 pt and the
//! theme's body font ([`default_text`]); the deck's looks for shapes, where it has any, each in its words, and which of them new shapes get. A master, layout or slide that states its own background gives it as
//! written ([`stated_background`]; decision slide-background-tool-2026-12-15); a slide whose
//! layout's name more than one layout has gives the background it shows, which its layout's
//! name cannot lead to. A slide's content area is 0.1's `content_area` ([`content_area`]).
//!
//! Must not: change the deck, or work out its design (`ooxml_slides::Design`'s).

use crate::call::DeckCall;
use crate::read::default_text::default_text;
use crate::read::sheet::{address, box_pt, master_frame, placeholders, pt, Frame, Placeholder, Shape, Sheet};
use crate::read::table_looks::insert_own;
use ooxml_base::Cancel;
use ooxml_drawingml::read::fill::fill as read_fill;
use ooxml_drawingml::source::Fill;
use ooxml_slides::default_shape::written;
use ooxml_slides::looks::default_look;
use ooxml_slides::{Deck, SlideEntry, SlidesError, Template};
use ooxml_tools::{Done, ToolError};
use ooxml_tools_shared::Describe;
use serde_json::{Map, Value};

/// One inch, EMU.
const INCH: i64 = 914_400;

/// `describe` on a deck.
///
/// # Errors
/// An internal error where a part the deck lists cannot be read.
pub fn describe(_: &Describe, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    described(call).map_err(|e| ToolError::internal(e.to_string(), "describe"))
}

fn described(call: &DeckCall<'_>) -> Result<Done, SlidesError> {
    let deck = call.deck;
    let masters = deck.masters()?;
    let master_sheets: Vec<Sheet> = masters
        .iter()
        .map(|m| Sheet::of(deck, &m.part))
        .collect::<Result<_, SlidesError>>()?;
    let (layout_items, layouts) = layouts(deck, &masters, &master_sheets)?;
    let slides = slides(deck, &layouts)?;
    let (width, height) = deck.size();
    let mut data = Map::new();
    data.insert("doc".into(), Value::from(call.doc));
    let mut size = Map::new();
    size.insert("w".into(), pt(width));
    size.insert("h".into(), pt(height));
    data.insert("size".into(), Value::Object(size));
    let summary = format!("{} slide(s), {} layout(s)", slides.len(), layout_items.len());
    data.insert("slides".into(), Value::Array(slides));
    let mut defaults = Vec::new();
    for master in &masters {
        defaults.push(default_text(call, &master.part)?);
    }
    let first = defaults.first().cloned().flatten();
    data.insert(
        "theme".into(),
        theme(deck, masters.first().map(|m| m.part.as_str()), first.clone())?,
    );
    let master_items = masters
        .iter()
        .zip(&master_sheets)
        .zip(defaults)
        .map(|((m, sheet), own)| {
            let mut item = master(&m.key.to_string(), &m.name, sheet);
            if own != first {
                item.insert("default_text".into(), own.unwrap_or_default());
            }
            Value::Object(item)
        })
        .collect();
    data.insert("masters".into(), Value::Array(master_items));
    data.insert("layouts".into(), Value::Array(layout_items));
    let mut properties = Map::new();
    properties.insert("title".into(), deck.title().map_or(Value::Null, Value::from));
    properties.insert("author".into(), deck.author()?.map_or(Value::Null, Value::from));
    properties.insert("language".into(), Value::from(deck.language(call.language)?));
    data.insert("properties".into(), Value::Object(properties));
    let problems = call
        .baseline
        .problems()
        .iter()
        .map(|p| Value::from(p.message.clone()))
        .collect();
    data.insert("baseline_problems".into(), Value::Array(problems));
    let (threads, open) = deck.comment_threads()?;
    if threads > 0 {
        let mut comments = Map::new();
        comments.insert("threads".into(), Value::from(threads));
        comments.insert("open".into(), Value::from(open));
        comments.insert("read".into(), Value::from("ppt_comments list"));
        data.insert("comments".into(), Value::Object(comments));
    }
    let mut done = Done::new(summary);
    done.data = Some(Value::Object(data).into());
    Ok(done)
}

/// What a slide's entry needs of its layout: its part, name, placeholders and every shape's
/// frame (for the content area).
struct LayoutFacts {
    part: String,
    name: String,
    /// Its background as stated, else its master's.
    background: Option<String>,
    placeholders: Vec<Placeholder>,
    frames: Vec<Frame>,
}

/// `describe`'s `layouts`, and each layout's facts.
fn layouts(
    deck: &Deck,
    masters: &[Template],
    master_sheets: &[Sheet],
) -> Result<(Vec<Value>, Vec<LayoutFacts>), SlidesError> {
    let mut items = Vec::new();
    let mut facts = Vec::new();
    for layout in deck.layouts()? {
        let sheet = Sheet::of(deck, &layout.part)?;
        let shapes = sheet.shapes();
        let master = masters
            .iter()
            .zip(master_sheets)
            .find(|(m, _)| Some(&m.part) == layout.master.as_ref())
            .map(|(_, s)| s.shapes())
            .unwrap_or_default();
        let (found, frames) = layout_area(&sheet, &master);
        let key = layout.key.to_string();
        let mut item = Map::new();
        item.insert("id".into(), Value::from(key.clone()));
        item.insert("name".into(), Value::from(layout.name.clone()));
        let listed = found.iter().map(|p| placeholder(&key, p)).collect();
        item.insert("placeholders".into(), Value::Array(listed));
        if masters.len() > 1 {
            let master = masters.iter().find(|m| Some(&m.part) == layout.master.as_ref());
            item.insert(
                "master".into(),
                master.map_or(Value::Null, |m| Value::from(m.key.to_string())),
            );
        }
        let text = own_text(&key, &shapes);
        if !text.is_empty() {
            item.insert("text".into(), Value::Array(text));
        }
        let own = sheet.root().and_then(stated_background);
        if let Some(background) = &own {
            item.insert("background".into(), Value::from(background.clone()));
        }
        if let Some(gradient) = sheet.root().and_then(background_gradient) {
            item.insert("background_gradient".into(), gradient);
        }
        let background = own.or_else(|| {
            masters
                .iter()
                .zip(master_sheets)
                .find(|(m, _)| Some(&m.part) == layout.master.as_ref())
                .and_then(|(_, s)| s.root().and_then(stated_background))
        });
        items.push(Value::Object(item));
        facts.push(LayoutFacts {
            part: layout.part,
            name: layout.name,
            background,
            placeholders: found,
            frames,
        });
    }
    Ok((items, facts))
}

/// What a content area reads of a layout: its placeholders over its `master`'s, every shape's
/// frame, and those of the texts of the master that show on it.
fn layout_area(layout: &Sheet, master: &[Shape<'_>]) -> (Vec<Placeholder>, Vec<Frame>) {
    let shapes = layout.shapes();
    let own = shapes.iter().filter_map(|s| {
        let inherited = s.placeholder.and_then(|_| master_frame(master, s.placeholder_type()));
        s.bounds(inherited)
    });
    let hides = layout
        .root()
        .and_then(|root| ooxml_xml::view::attr(root, "showMasterSp"));
    let shown = !matches!(hides, Some("0" | "false"));
    let texts = master.iter().filter(|s| shown && draws_text(s) && !s.hidden());
    let frames = own.chain(texts.filter_map(|s| s.bounds(None))).collect();
    (placeholders(&shapes, master), frames)
}

/// Whether a layout's or master's shape is text of its own, not a placeholder's.
fn draws_text(shape: &Shape<'_>) -> bool {
    shape.placeholder.is_none() && shape.kind() == "sp" && !shape.text().trim().is_empty()
}

/// The content area of the slide `entry` (0.1's `Slide.content_area`), from its layout.
///
/// # Errors
/// The package's error for a part it cannot read.
pub(crate) fn slide_content_area(deck: &Deck, entry: &SlideEntry) -> Result<Frame, SlidesError> {
    let layouts = deck.layouts()?;
    let Some(layout) = layouts.iter().find(|l| Some(&l.part) == entry.layout.as_ref()) else {
        return Ok(content_area(deck.size(), &[], &[]));
    };
    let sheet = Sheet::of(deck, &layout.part)?;
    let master = layout.master.as_ref().map(|m| Sheet::of(deck, m)).transpose()?;
    let master_shapes = master.as_ref().map(Sheet::shapes).unwrap_or_default();
    let (found, frames) = layout_area(&sheet, &master_shapes);
    Ok(content_area(deck.size(), &found, &frames))
}

/// A layout placeholder's entry.
fn placeholder(sheet: &str, p: &Placeholder) -> Value {
    let mut entry = Map::new();
    entry.insert("id".into(), address(sheet, p.local.as_deref()));
    entry.insert(
        "type".into(),
        Value::from(p.kind.clone().unwrap_or_else(|| "content".into())),
    );
    entry.insert("idx".into(), p.idx.map_or(Value::Null, Value::from));
    entry.insert("box".into(), box_pt(p.bounds));
    if let Some(prompt) = &p.prompt {
        entry.insert("prompt".into(), Value::from(prompt.clone()));
    }
    Value::Object(entry)
}

/// `describe`'s `slides`.
fn slides(deck: &Deck, layouts: &[LayoutFacts]) -> Result<Vec<Value>, SlidesError> {
    let size = deck.size();
    let mut out = Vec::new();
    for (n, entry) in deck.slides().iter().enumerate() {
        let sheet = Sheet::of(deck, &entry.part)?;
        let shapes = sheet.shapes();
        let title = shapes
            .iter()
            .find(|s| s.placeholder.is_some() && matches!(s.placeholder_type(), Some("title" | "ctrTitle")))
            .map_or(Value::Null, |s| Value::from(s.text()));
        let layout = layouts.iter().find(|l| Some(&l.part) == entry.layout.as_ref());
        let area = content_area(
            size,
            layout.map_or(&[][..], |l| l.placeholders.as_slice()),
            layout.map_or(&[][..], |l| l.frames.as_slice()),
        );
        let mut item = Map::new();
        item.insert("id".into(), Value::from(format!("s:{}", entry.id)));
        item.insert("n".into(), Value::from(n + 1));
        item.insert("title".into(), title);
        item.insert(
            "layout".into(),
            layout.map_or(Value::Null, |l| Value::from(l.name.clone())),
        );
        item.insert("shapes".into(), Value::from(shapes.iter().filter(|s| s.top).count()));
        item.insert("content_area".into(), box_pt(Some(area)));
        item.insert("notes".into(), Value::from(entry.notes.is_some()));
        let shared_name = layout.is_some_and(|l| layouts.iter().filter(|o| o.name == l.name).count() > 1);
        let background = match sheet.root().and_then(stated_background) {
            Some(own) => Some(own),
            None if shared_name => layout.and_then(|l| l.background.clone()),
            None => None,
        };
        if let Some(background) = background {
            item.insert("background".into(), Value::from(background));
        }
        if let Some(gradient) = sheet.root().and_then(background_gradient) {
            item.insert("background_gradient".into(), gradient);
        }
        out.push(Value::Object(item));
    }
    Ok(out)
}

/// A master's entry: its id, name, own text and footer and date text.
fn master(key: &str, name: &str, sheet: &Sheet) -> Map<String, Value> {
    let shapes = sheet.shapes();
    let mut item = Map::new();
    item.insert("id".into(), Value::from(key));
    item.insert("name".into(), Value::from(name));
    let text = own_text(key, &shapes);
    if !text.is_empty() {
        item.insert("text".into(), Value::Array(text));
    }
    let mut footer = Map::new();
    for (kind, label) in [("ftr", "footer"), ("dt", "date")] {
        let found = shapes
            .iter()
            .find(|s| s.placeholder.is_some() && s.placeholder_type() == Some(kind));
        if let Some(shape) = found {
            let text = shape.text();
            if !text.is_empty() {
                let mut entry = Map::new();
                entry.insert("id".into(), address(key, shape.local.as_deref()));
                entry.insert("text".into(), Value::from(text));
                footer.insert(label.into(), Value::Object(entry));
            }
        }
    }
    if !footer.is_empty() {
        item.insert("footer".into(), Value::Object(footer));
    }
    if let Some(background) = sheet.root().and_then(stated_background) {
        item.insert("background".into(), Value::from(background));
    }
    if let Some(gradient) = sheet.root().and_then(background_gradient) {
        item.insert("background_gradient".into(), gradient);
    }
    item
}

/// The background `root` (a slide's, layout's or master's) states, as written: a solid
/// fill's colour or a background reference's (`accent1`, `#FF0000`, `bg1`), else `none`,
/// `gradient`, `picture` or `pattern`; `None` where it states none (it follows the layout or
/// master above it).
pub(crate) fn stated_background(root: &ooxml_xml::Element) -> Option<String> {
    use ooxml_xml::view::{child, elements, local};
    let background = ooxml_slides::background_change::background_of(root)?;
    let colour_of = |holder: &ooxml_xml::Element| elements(holder).next().map(crate::read::geometry::colour_text);
    if let Some(reference) = child(background, "bgRef") {
        return colour_of(reference);
    }
    let fill = elements(child(background, "bgPr")?).next()?;
    Some(match local(fill) {
        "solidFill" => colour_of(fill)?,
        "noFill" => "none".to_owned(),
        "gradFill" => "gradient".to_owned(),
        "blipFill" => "picture".to_owned(),
        "pattFill" => "pattern".to_owned(),
        other => other.to_owned(),
    })
}

/// The gradient of the background `root` states, as the tools' `gradient` takes one.
fn background_gradient(root: &ooxml_xml::Element) -> Option<Value> {
    let background = ooxml_slides::background_change::background_of(root)?;
    match read_fill(ooxml_xml::view::child(background, "bgPr"))? {
        Fill::Gradient(stated) => Some(crate::read::effects::gradient_json(&stated)),
        _ => None,
    }
}

/// `describe`'s `theme`, of a deck whose first master is `master`; its `default_text` ([`default_text`]) where it has one.
fn theme(deck: &Deck, master: Option<&str>, default_text: Option<Value>) -> Result<Value, SlidesError> {
    let design = deck.design()?;
    let colours = design
        .colours
        .iter()
        .map(|(n, hex)| ((*n).to_owned(), Value::from(hex.clone())))
        .collect::<Map<_, _>>();
    let mut fonts = Map::new();
    fonts.insert("major".into(), design.fonts.0.map_or(Value::Null, Value::from));
    fonts.insert("minor".into(), design.fonts.1.map_or(Value::Null, Value::from));
    let roles = design
        .roles
        .iter()
        .map(|(role, slot)| ((*role).to_owned(), Value::from(*slot)))
        .collect::<Map<_, _>>();
    let tints = design
        .tints
        .iter()
        .map(|(slot, steps)| ((*slot).to_owned(), Value::from(steps.clone())))
        .collect::<Map<_, _>>();
    let mut styles = Map::new();
    styles.insert(
        "default".into(),
        design.default_table_style.map_or(Value::Null, Value::from),
    );
    insert_own(deck, design.own_table_styles, &mut styles)?;
    styles.insert("builtin".into(), Value::from(BUILTIN_NAMES));
    let mut out = Map::new();
    out.insert("colors".into(), Value::Object(colours));
    out.insert("fonts".into(), Value::Object(fonts));
    out.insert("roles".into(), Value::Object(roles));
    out.insert("tints".into(), Value::Object(tints));
    out.insert("table_styles".into(), Value::Object(styles));
    let looks = ooxml_slides::looks::kept_under(deck, master)?;
    let default = default_shape(deck, master)?;
    if let Some(default) = default {
        out.insert("default_shape".into(), default.into());
    }
    if !looks.is_empty() {
        let said = looks.into_iter().map(|look| (look.name, Value::from(look.words)));
        out.insert("looks".into(), Value::Object(said.collect()));
    }
    if let Some(default) = default_text {
        out.insert("default_text".into(), default);
    }
    Ok(Value::Object(out))
}

/// The look new shapes get, one of those `deck` keeps in the theme of its `first` master; said with it
/// where a person set another default since, on some masters or all.
fn default_shape(deck: &Deck, first: Option<&str>) -> Result<Option<String>, SlidesError> {
    let tree = |theme: Option<&str>| Ok::<_, SlidesError>(theme.map(|t| deck.package().tree(t)).transpose()?.flatten());
    let home = tree(first.and_then(|first| deck.theme_of(first)))?;
    let Some(look) = home.and_then(|home| default_look(home.root())) else {
        return Ok(None);
    };
    let (mut theirs, mut ours) = (0, 0);
    for master in deck.masters()? {
        match tree(deck.theme_of(&master.part))?.and_then(|theme| written(theme.root())) {
            Some(there) if there.stands => ours += 1,
            Some(_) => theirs += 1,
            None => {}
        }
    }
    Ok(Some(match (theirs, ours) {
        (0, _) => look.name,
        (_, 0) => format!("{}, but a person set another default", look.name),
        _ => format!("{}, but on {theirs} master(s) a person set another default", look.name),
    }))
}

/// How the built-in table styles' names go, in brief (0.1's `BUILTIN_NAMES`).
const BUILTIN_NAMES: &str = "No Style, No Grid; No Style, Table Grid; Themed Style 1|2 - Accent 1-6; \
     Light Style 1|2|3, Medium Style 1|2|3|4 and Dark Style 1, each plain or - Accent 1-6; \
     Dark Style 2, plain or - Accent 1/Accent 2, 3/4, 5/6";

/// A layout's or master's text that is not a placeholder's (a legal line, a classification
/// mark), which every slide on it shows: each text shape's address and text.
fn own_text(sheet: &str, shapes: &[crate::read::sheet::Shape<'_>]) -> Vec<Value> {
    shapes
        .iter()
        .filter(|s| draws_text(s))
        .map(|s| {
            let mut entry = Map::new();
            entry.insert("id".into(), address(sheet, s.local.as_deref()));
            entry.insert("text".into(), Value::from(s.text()));
            Value::Object(entry)
        })
        .collect()
}

/// A slide's content area, EMU (0.1's `content_area`):
/// - the union of its layout's body and content placeholders, where it has any;
/// - else the title's left and right edges, from 0.15 in below the title (or below a rule
///   drawn under it) down to 0.08 in above the highest layout shape, or text of its master, in
///   the bottom fifth of the slide, or 0.4 in above the slide's foot;
/// - without a title, 0.4 in in from each side, from 1.2 in down.
pub(crate) fn content_area(size: (i64, i64), placeholders: &[Placeholder], frames: &[Frame]) -> Frame {
    let (width, height) = size;
    let bodies: Vec<Frame> = placeholders
        .iter()
        .filter(|p| matches!(p.kind.as_deref(), None | Some("body" | "obj")))
        .filter_map(|p| p.bounds)
        .filter(|b| b.2 > 0 && b.3 > 0)
        .collect();
    if !bodies.is_empty() {
        let left = bodies.iter().map(|b| b.0).min().unwrap_or(0);
        let top = bodies.iter().map(|b| b.1).min().unwrap_or(0);
        let right = bodies.iter().map(|b| b.0 + b.2).max().unwrap_or(0);
        let bottom = bodies.iter().map(|b| b.1 + b.3).max().unwrap_or(0);
        return (left, top, right - left, bottom - top);
    }
    let title = placeholders
        .iter()
        .find(|p| matches!(p.kind.as_deref(), Some("title" | "ctrTitle")) && p.bounds.is_some())
        .and_then(|p| p.bounds);
    let (left, right, mut top) = match title {
        Some((x, y, w, h)) => (x, x + w, y + h),
        None => (INCH * 4 / 10, width - INCH * 4 / 10, INCH * 12 / 10),
    };
    let held: Vec<Frame> = placeholders.iter().filter_map(|p| p.bounds).collect();
    let mut bottom = height - INCH * 4 / 10;
    #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
    let (half, fifth) = (height as f64 / 2.0, height as f64 * 0.8);
    for frame in frames {
        if held.contains(frame) {
            continue;
        }
        #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
        let y = frame.1 as f64;
        if frame.3 == 0 && top - INCH / 2 <= frame.1 && y < half {
            top = top.max(frame.1);
        } else if y > fifth {
            bottom = bottom.min(frame.1 - INCH * 8 / 100);
        }
    }
    top += INCH * 15 / 100;
    (left, top, right - left, (bottom - top).max(0))
}

#[cfg(test)]
mod tests;
