//! Owns: `ppt_edit_master set_footer`, Insert > Header & Footer as PowerPoint 16 writes it (0.1's
//! `templates.set_footer`, measured there): with no slides given, Apply to All -- the footer
//! text and the date on the master's and every layout's placeholders, the master's `p:hf`
//! saying what is off, the presentation's "Don't show on title slide" -- and on each slide given
//! (or every slide) its date, footer and slide-number placeholders written, copied from its
//! layout (an empty `spPr`: it keeps the layout's place), or taken out where they are off.
//!
//! Must not: read the machine's clock (the call's date is today).

use super::internal;
use crate::args::EditMaster;
use crate::call::{clock_at, DeckCall};
use crate::edit::{DeckEdit, Working};
use crate::read::read_slides::slide_numbers;
use ooxml_base::uuid::{braced_upper, uuid5};
use ooxml_schema::orders::local::{SHAPE, TEXT_BODY};
use ooxml_slides::new_parts::{a, default_language, p};
use ooxml_slides::LedgerKey;
use ooxml_slides_layout::fields::{
    date_format_index, format_date, table_language, Clock, DATE_FORMATS, DEFAULT_LANGUAGE,
};
use ooxml_tools::{Done, ToolError};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::{Element, Tree};
use serde_json::{json, Value};
use std::sync::Arc;

/// The footer placeholders Header & Footer writes, in its order.
const FOOTER_TYPES: [&str; 3] = ["dt", "ftr", "sldNum"];
/// The `uuid5` namespace of the field ids it makes (0.1's `_GUID_NAMESPACE`).
const GUIDS: [u8; 16] = [
    0x6f, 0x1d, 0x3c, 0x52, 0x8a, 0x7e, 0x4a, 0x43, 0x9a, 0x51, 0x2d, 0x1c, 0x6c, 0x0e, 0x9b, 0x7d,
];
/// What the presentation's "Don't show on title slide" is.
const ON_TITLE: &str = "showSpecialPlsOnTitleSld";

/// `set_footer`.
pub(super) fn set_footer(args: &EditMaster, call: &DeckCall<'_>) -> Result<Done<Value>, ToolError> {
    let deck = call.deck;
    let chosen = match &args.slides {
        Some(items) => Some(slide_numbers(deck, items)?),
        None => None,
    };
    let every = chosen.is_none();
    let now = clock_at(call.date);
    let edit = FooterEdit {
        text: args.text.as_deref().unwrap_or_default(),
        number: args.slide_number.unwrap_or(true),
        date: args.date.as_deref().filter(|d| !d.trim().is_empty()),
        slides: chosen,
        skip_title: !args.on_title_slide.unwrap_or(false),
        writing: Writing {
            language: default_language(deck.package(), deck.presentation(), Some(call.language)),
            fallback: call.language.to_owned(),
            today: Clock {
                hour: 0,
                minute: 0,
                second: 0,
                ..now
            },
        },
    };
    let edited = call.editor()?.run(&edit)?;
    let changed: Vec<String> = edited
        .out
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let scope = if every {
        "all slides, masters and layouts"
    } else {
        "the slides given"
    };
    let mut done = Done::new(format!(
        "Set the header and footer on {scope}; {} slide(s) changed",
        changed.len()
    ));
    done.data = Some(json!({"slides": changed}));
    if every {
        // 0.1's `call.touch` of each master: the checks cover every slide they show on
        let masters = deck.masters().map_err(|e| internal(&e))?;
        done.checked = masters.iter().map(|m| m.key.to_string()).collect();
    }
    done.changed = changed;
    Ok(done)
}

/// The edit; it returns the slides it changed (`s:<id>`).
struct FooterEdit<'a> {
    text: &'a str,
    number: bool,
    date: Option<&'a str>,
    /// The slides given (numbers from 1), or none: Apply to All.
    slides: Option<Vec<usize>>,
    skip_title: bool,
    writing: Writing,
}

/// What footer text and dates are written with.
struct Writing {
    /// New text's language.
    language: String,
    /// The locale's language: a date field's whose language has no table of formats.
    fallback: String,
    /// The call's date, at midnight.
    today: Clock,
}

impl FooterEdit<'_> {
    fn wanted(&self, kind: &str) -> bool {
        match kind {
            "dt" => self.date.is_some(),
            "ftr" => !self.text.is_empty(),
            "sldNum" => self.number,
            _ => false,
        }
    }

    /// Apply to All on the presentation, the masters and the layouts.
    fn to_all(&self, working: &mut Working) -> Result<(), ToolError> {
        let deck = working.deck().clone();
        let presentation = deck.presentation();
        let skip = self.skip_title;
        changed(working, presentation, |root| {
            if skip {
                root.set_attr(ON_TITLE, "0");
            } else {
                root.remove_attr(ON_TITLE);
            }
        })?;
        let layouts = deck.layouts().map_err(|e| internal(&e))?;
        for master in deck.masters().map_err(|e| internal(&e))? {
            let parts = layouts.iter().filter(|l| l.master.as_deref() == Some(&master.part));
            for part in std::iter::once(&master.part).chain(parts.map(|l| &l.part)) {
                changed(working, part, |root| {
                    let Some(tree) = root.child("cSld").and_then(|c| c.child("spTree")) else {
                        return;
                    };
                    for place in placeholders(tree, "ftr").into_iter().filter(|_| !self.text.is_empty()) {
                        if let Some(sp) = tree.at(place) {
                            write_footer_text(sp, self.text, &self.writing.language);
                        }
                    }
                    for place in placeholders(tree, "dt") {
                        if let (Some(sp), Some(date)) = (tree.at(place), self.date) {
                            self.writing.write_date(sp, date, part);
                        }
                    }
                })?;
            }
            changed(working, &master.part, |root| {
                let place = match root.place("hf") {
                    Some(place) => place,
                    None => {
                        let at = ["txStyles", "extLst"].iter().find_map(|n| root.place(n));
                        let at = at.unwrap_or(root.len());
                        root.insert(at, p("hf"));
                        at
                    }
                };
                if let Some(hf) = root.at(place) {
                    for kind in ["sldNum", "hdr", "ftr", "dt"] {
                        hf.remove_attr(kind);
                    }
                    for kind in ["sldNum", "hdr", "ftr", "dt"] {
                        if !self.wanted(kind) {
                            hf.set_attr(kind, "0");
                        }
                    }
                }
            })?;
        }
        Ok(())
    }

    /// The footers of the slide `id` (its part `part`, its number `number`) written, copied or
    /// taken out; whether it changed.
    fn on_slide(
        &self,
        working: &mut Working,
        id: u32,
        part: &str,
        layout: Option<&Tree>,
        number: usize,
    ) -> Result<bool, ToolError> {
        let title_slide = layout.is_some_and(|l| attr(l.root(), "type") == Some("title"));
        let mut touched = false;
        for kind in FOOTER_TYPES {
            let show = self.wanted(kind) && !(self.skip_title && title_slide);
            let mut copy = false;
            changed(working, part, |root| {
                let Some(tree) = root.child("cSld").and_then(|c| c.child("spTree")) else {
                    return;
                };
                let existing = placeholders(tree, kind);
                touched |= !existing.is_empty();
                for place in existing.into_iter().rev() {
                    match (show, kind, tree.at(place)) {
                        (false, _, _) => {
                            tree.remove(place);
                        }
                        (true, "ftr", Some(sp)) => write_footer_text(sp, self.text, &self.writing.language),
                        (true, "dt", Some(sp)) => self.writing.write_date(sp, self.date.unwrap_or_default(), part),
                        _ => {}
                    }
                }
                copy = show && placeholders(tree, kind).is_empty();
            })?;
            let source = layout.and_then(|l| layout_placeholder(l.root(), kind));
            let (true, Some(source)) = (copy, source) else {
                continue;
            };
            let ids = working.new_shape_ids(&LedgerKey::Slide(id), part, 1)?;
            let shape_id = ids.first().copied().ok_or_else(|| internal(&"the ledger drew no id"))?;
            let sp = self.copied(source, kind, shape_id, number, part);
            changed(working, part, |root| {
                if let Some(tree) = root.child("cSld").and_then(|c| c.child("spTree")) {
                    let at = tree.place("extLst").unwrap_or(tree.len());
                    tree.insert(at, sp);
                }
            })?;
            touched = true;
        }
        Ok(touched)
    }

    /// A slide's copy of its layout's placeholder `source` of `kind`, as Header & Footer adds
    /// one (0.1's `_copy_to_slide`): its name and `p:ph`, an empty `spPr`, its content.
    fn copied(&self, source: &Element, kind: &str, id: u64, number: usize, part: &str) -> Owned {
        let source_nv = child(source, "nvSpPr");
        let name = source_nv
            .and_then(|n| child(n, "cNvPr"))
            .and_then(|c| attr(c, "name"))
            .filter(|n| !n.is_empty())
            .map_or_else(|| format!("{kind} placeholder"), str::to_owned);
        let mut ph = p("ph");
        if let Some(found) = source_nv.and_then(|n| child(n, "nvPr")).and_then(|n| child(n, "ph")) {
            for name in ["type", "orient", "sz", "idx"] {
                if let Some(value) = attr(found, name) {
                    ph.set_attr(name, value);
                }
            }
        }
        let non_visual = p("nvSpPr")
            .with(p("cNvPr").with_attr("id", &id.to_string()).with_attr("name", &name))
            .with(p("cNvSpPr").with(a("spLocks").with_attr("noGrp", "1")))
            .with(p("nvPr").with(ph));
        let language = &self.writing.language;
        let mut sp = p("sp")
            .with(non_visual)
            .with(p("spPr"))
            .with(p("txBody").with(a("bodyPr")).with(a("lstStyle")).with(a("p")));
        match kind {
            "sldNum" => {
                let field = first_field(source);
                let field_id = field
                    .and_then(|f| attr(f, "id"))
                    .map_or_else(|| guid(part, "sldNum"), str::to_owned);
                let paragraph = paragraph_of(&mut sp);
                paragraph.push(
                    a("fld")
                        .with_attr("id", &field_id)
                        .with_attr("type", "slidenum")
                        .with(a("rPr").with_attr("lang", language).with_attr("smtClean", "0"))
                        .with(a("t").with_text(&number.to_string())),
                );
                paragraph.push(a("endParaRPr").with_attr("lang", language));
            }
            "ftr" => write_footer_text(&mut sp, self.text, language),
            _ => self.writing.write_date(&mut sp, self.date.unwrap_or_default(), part),
        }
        sp
    }
}

impl DeckEdit for FooterEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        if self.slides.is_none() {
            self.to_all(working)?;
        }
        let deck = working.deck().clone();
        let targets: Vec<usize> = match &self.slides {
            Some(numbers) => numbers.iter().map(|n| n.saturating_sub(1)).collect(),
            None => (0..deck.slides().len()).collect(),
        };
        let mut out = Vec::new();
        for index in targets {
            let Some(entry) = deck.slides().get(index) else {
                continue;
            };
            let layout = match &entry.layout {
                Some(part) => Some(working.tree(part)?),
                None => None,
            };
            if self.on_slide(working, entry.id, &entry.part, layout.as_ref(), index + 1)? {
                out.push(Value::from(format!("s:{}", entry.id)));
            }
        }
        Ok(Value::Array(out))
    }
}

impl Writing {
    /// The date `date` written into `sp` (0.1's `_write_date`): `auto` a date field -- its kind
    /// kept where it is a date's, else `datetime1` -- holding today's date, else the text.
    fn write_date(&self, sp: &mut Owned, date: &str, part: &str) {
        let paragraph = paragraph_of(sp);
        let old = paragraph
            .place("fld")
            .and_then(|at| paragraph.read(at))
            .and_then(|f| attr(&f, "type").map(str::to_owned));
        let kept = cleared(paragraph);
        let node = if date == "auto" {
            let kind = old
                .filter(|k| k.starts_with("datetime") && k != "datetimeFigureOut")
                .unwrap_or_else(|| "datetime1".to_owned());
            let properties = run_properties(kept.as_deref(), &self.language, true);
            let text = self.date_text(&kind, properties.attr("lang"));
            a("fld")
                .with_attr("id", &guid(part, "dt"))
                .with_attr("type", &kind)
                .with(properties)
                .with(a("t").with_text(&text))
        } else {
            a("r")
                .with(run_properties(kept.as_deref(), &self.language, false))
                .with(a("t").with_text(date))
        };
        put_content(paragraph, node, &self.language);
    }

    /// A new date field's cached text (0.1's `_date_text`): today in the format of `kind` in
    /// the field's `language`, else the locale's, else en-US.
    fn date_text(&self, kind: &str, language: Option<&str>) -> String {
        let index = date_format_index(kind).unwrap_or(1);
        let key = table_language(language)
            .or_else(|| table_language(Some(&self.fallback)))
            .unwrap_or(DEFAULT_LANGUAGE);
        let pattern = DATE_FORMATS
            .iter()
            .find(|(k, _)| *k == key)
            .and_then(|(_, formats)| formats.get(index - 1))
            .copied()
            .unwrap_or("M/d/yy");
        format_date(&self.today, pattern, key)
    }
}

/// `part` written again where `change` changes its root.
fn changed(working: &mut Working, part: &str, change: impl FnOnce(&mut Owned)) -> Result<(), ToolError> {
    let tree = working.tree(part)?;
    let mut root = Owned::open(tree.root());
    change(&mut root);
    let root = root.close();
    if root != **tree.root() {
        working.put(part, tree.with_root(Arc::new(root)));
    }
    Ok(())
}

/// The places of the `p:sp` placeholders of `kind` among `tree`'s children.
fn placeholders(tree: &Owned, kind: &str) -> Vec<usize> {
    tree.places("sp")
        .into_iter()
        .filter(|&place| tree.read(place).is_some_and(|sp| placeholder_type(&sp) == Some(kind)))
        .collect()
}

/// The first `p:sp` placeholder of `kind` on a layout (its root).
fn layout_placeholder<'e>(root: &'e Element, kind: &str) -> Option<&'e Element> {
    let tree = child(root, "cSld").and_then(|c| child(c, "spTree"))?;
    elements(tree).find(|s| local(s) == "sp" && placeholder_type(s) == Some(kind))
}

fn placeholder_type(sp: &Element) -> Option<&str> {
    let ph = child(sp, "nvSpPr")
        .and_then(|n| child(n, "nvPr"))
        .and_then(|n| child(n, "ph"))?;
    attr(ph, "type")
}

/// The first `a:fld` in `element`, in document order.
fn first_field(element: &Element) -> Option<&Element> {
    elements(element).find_map(|e| if local(e) == "fld" { Some(e) } else { first_field(e) })
}

/// A field id for `part` (0.1's `_guid`).
fn guid(part: &str, kind: &str) -> String {
    braced_upper(&uuid5(&GUIDS, &format!("{part}:{kind}")))
}

/// The footer `text` written into `sp` (0.1's `_write_footer_text`): its one paragraph's
/// runs replaced by one, formatted as its first was.
fn write_footer_text(sp: &mut Owned, text: &str, language: &str) {
    let paragraph = paragraph_of(sp);
    let kept = cleared(paragraph);
    if !text.is_empty() {
        let run = a("r")
            .with(run_properties(kept.as_deref(), language, false))
            .with(a("t").with_text(text));
        put_content(paragraph, run, language);
    }
}

/// `sp`'s one paragraph, its text body made where it has none (0.1's `_paragraph`).
fn paragraph_of(sp: &mut Owned) -> &mut Owned {
    let body = sp.child_or_insert("txBody", Some(SHAPE), || p("txBody"));
    body.child_or_insert("bodyPr", Some(TEXT_BODY), || a("bodyPr"));
    body.child_or_insert("lstStyle", Some(TEXT_BODY), || a("lstStyle"));
    for extra in body.places("p").into_iter().skip(1).rev() {
        body.remove(extra);
    }
    body.child_or_insert("p", Some(TEXT_BODY), || a("p"))
}

/// `paragraph` emptied but for its `a:pPr` and `a:endParaRPr` (0.1's `_clear`); the first
/// run's or field's `a:rPr`, to keep its formatting.
fn cleared(paragraph: &mut Owned) -> Option<Arc<Element>> {
    let mut kept = None;
    for (place, name) in paragraph.elements().into_iter().rev() {
        if name == "r" || name == "fld" {
            if let Some(properties) = paragraph
                .read(place)
                .and_then(|r| child(&r, "rPr").map(|p| Arc::new(p.clone())))
            {
                kept = Some(properties);
            }
        }
        if name != "pPr" && name != "endParaRPr" {
            paragraph.remove(place);
        }
    }
    kept
}

/// A run's `a:rPr`: `kept`'s copy or a new one, its language set where it has none (0.1's
/// `_rpr`); `smart` marks it `smtClean="0"`.
fn run_properties(kept: Option<&Element>, language: &str, smart: bool) -> Owned {
    let mut properties = kept.map_or_else(|| a("rPr"), Owned::open);
    let lang = properties
        .attr("lang")
        .filter(|l| !l.is_empty())
        .unwrap_or(language)
        .to_owned();
    properties.set_attr("lang", &lang);
    if smart {
        properties.set_attr("smtClean", "0");
    }
    properties
}

/// `node` put before `paragraph`'s `a:endParaRPr`, made in `language` where it has none (0.1's
/// `_insert_content`).
fn put_content(paragraph: &mut Owned, node: Owned, language: &str) {
    let end = match paragraph.place("endParaRPr") {
        Some(end) => end,
        None => {
            paragraph.push(a("endParaRPr").with_attr("lang", language));
            paragraph.len().saturating_sub(1)
        }
    };
    paragraph.insert(end, node);
}
