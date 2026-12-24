//! Owns: what a change did to a deck, in the deck's own addresses (pptx-agent 0.1's
//! `edit/touched.py`, [`touched`]): for every call that changed the deck, undo included,
//! from the parts whose bytes differ between two versions, whatever the tool.
//!
//! - A slide part that changed is compared shape by shape (each shape's own XML, a group's
//!   without its members; its group; its place among its siblings) by the shapes' local ids:
//!   `shapes`, with `created` and `removed`; a change outside every shape (the background, a
//!   transition) is `whole`. A shape whose only change is its id stamp has not changed.
//! - A part a shape draws from (a chart, its workbook, a picture) counts as a change to the
//!   shape that refers to it, found through the relationships (a SmartArt's cached drawing,
//!   which its data model names, as one to its frame); a change to a slide's
//!   relationships, as one to the shapes that use them.
//! - Speaker notes and review comments are `notes` and `comments` on their slide's entry.
//! - A new or deleted slide is the slide `created` (`removed`).
//! - A layout or master is an entry as a slide is, with `affects`: the slides built on it. A
//!   theme is its master's, with `affects`.
//! - The deck itself is one entry: `order`, `size`, `text_styles`, `sections`,
//!   `table_styles`, `document_properties`, or the name of any other deck-level part's
//!   relationship, with `affects`.
//! - Anything else is its part.
//!
//! A slide's record of its sample's colours ([`crate::sample_colours`]) is no change: nothing of
//! it is entered, and a slide's own tags are a change outside its shapes only where another differs.
//!
//! Must not: read what an address only read, or judge a change.

use crate::ids::{ShapeIndex, STAMP_URI};
use crate::reshape::{node_path, shape_at};
use crate::sample_colours::other_tags;
use crate::Deck;
use ooxml_opc::{Package, Relationship};
use ooxml_xml::view::{attr, local};
use ooxml_xml::{Element, Node};
use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap};

/// The review comments' link on a slide (`p:extLst/p:ext`), no drawing.
const COMMENT_EXT_URI: &str = "{6950BFC3-D8DA-4A85-94F7-54DA5524770B}";
const RELATIONSHIPS: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    "http://purl.oclc.org/ooxml/officeDocument/relationships",
];
const SHAPES: [&str; 5] = ["sp", "pic", "cxnSp", "grpSp", "graphicFrame"];

/// What a sheet is, as an entry names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetKind {
    /// A slide (`s:256`).
    Slide,
    /// A layout (`L2`).
    Layout,
    /// A master (`M0`).
    Master,
}

/// One entry of what a change touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A slide, layout or master.
    Sheet {
        /// Which.
        kind: SheetKind,
        /// Its address.
        address: String,
        /// It came (`Some(true)`) or went (`Some(false)`) itself.
        made: Option<bool>,
        /// Its shapes changed, made and gone included.
        shapes: Vec<String>,
        /// Its shapes made.
        created: Vec<String>,
        /// Its shapes gone.
        removed: Vec<String>,
        /// A change outside its shapes: redraw it whole.
        whole: bool,
        /// Its speaker notes changed.
        notes: bool,
        /// Its review comments changed.
        comments: bool,
        /// A layout's or master's: the slides built on it.
        affects: Option<Vec<String>>,
    },
    /// A theme, by its master's key, with the slides on that master.
    Theme {
        /// The master's key.
        key: String,
        /// The slides.
        affects: Vec<String>,
    },
    /// The deck itself.
    Deck {
        /// What changed, by name.
        changes: Vec<String>,
        /// The slides that show it.
        affects: Vec<String>,
    },
    /// Any other part (`made`: it came or went).
    Part {
        /// The part.
        part: String,
        /// It came (`Some(true)`) or went (`Some(false)`).
        made: Option<bool>,
    },
}

/// What changed on one slide, layout or master.
#[derive(Default)]
struct Host {
    shapes: Vec<String>,
    created: Vec<String>,
    removed: Vec<String>,
    whole: bool,
    notes: bool,
    comments: bool,
    made: Option<bool>,
}

impl Host {
    fn says(&self) -> bool {
        self.made.is_some() || !self.shapes.is_empty() || self.whole || self.notes || self.comments
    }
}

fn push(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// Where a change to a part lands: a slide, or a layout or master by part.
#[derive(Clone)]
enum At {
    Slide(u32),
    Sheet(String),
}

/// What going from `before` to `after` did to the deck, as entries; empty where no part
/// changed.
#[must_use]
pub fn touched(before: &Deck, after: &Deck) -> Vec<Entry> {
    let parts = after.package().changed_parts(before.package());
    if parts.is_empty() {
        return Vec::new();
    }
    Touched::new(before, after).entries(parts)
}

struct Touched<'d> {
    before: &'d Deck,
    after: &'d Deck,
    presentation: String,
    before_slides: Vec<(u32, String)>,
    after_slides: Vec<(u32, String)>,
    /// The deck's templates after, read where a part asks (a slide's edit does not).
    templates: OnceCell<Templates>,
    /// Target part -> its sources (owner, relationship), after: every relationship of the
    /// package, read where a part asks (a slide's or a template's edit does not).
    sources: OnceCell<HashMap<String, Vec<(String, Relationship)>>>,
    /// Each sheet's part -> what refers to its relationships, after and before ([`Users`]):
    /// read once, however many of them changed.
    users: HashMap<String, [Option<Users>; 2]>,
    slides: BTreeMap<u32, Host>,
    sheets: BTreeMap<String, Host>,
    sheet_order: Vec<String>,
    themes: Vec<String>,
    deck_changes: Vec<String>,
    deck_affects: Vec<String>,
    other: Vec<String>,
}

impl<'d> Touched<'d> {
    fn new(before: &'d Deck, after: &'d Deck) -> Touched<'d> {
        let listed = |deck: &Deck| deck.slides().iter().map(|s| (s.id, s.part.clone())).collect();
        Touched {
            before,
            after,
            presentation: after.presentation().to_owned(),
            before_slides: listed(before),
            after_slides: listed(after),
            templates: OnceCell::new(),
            sources: OnceCell::new(),
            users: HashMap::new(),
            slides: BTreeMap::new(),
            sheets: BTreeMap::new(),
            sheet_order: Vec::new(),
            themes: Vec::new(),
            deck_changes: Vec::new(),
            deck_affects: Vec::new(),
            other: Vec::new(),
        }
    }

    /// The deck's templates after (read once).
    fn templates(&self) -> &BTreeMap<String, (String, bool)> {
        &self.templates.get_or_init(|| Templates::of(self.after)).by_part
    }

    /// Target part -> its sources (owner, relationship), after (read once).
    fn sources(&self) -> &HashMap<String, Vec<(String, Relationship)>> {
        self.sources.get_or_init(|| sources_of(self.after))
    }

    fn slide(&mut self, id: u32) -> &mut Host {
        self.slides.entry(id).or_default()
    }

    fn sheet(&mut self, part: &str) -> &mut Host {
        if !self.sheet_order.iter().any(|p| p == part) {
            self.sheet_order.push(part.to_owned());
        }
        self.sheets.entry(part.to_owned()).or_default()
    }

    fn host(&mut self, at: &At) -> &mut Host {
        match at {
            At::Slide(id) => self.slide(*id),
            At::Sheet(part) => self.sheet(part),
        }
    }

    fn key_of(&self, at: &At) -> String {
        match at {
            At::Slide(id) => id.to_string(),
            At::Sheet(part) => self
                .templates()
                .get(part)
                .map_or_else(|| part.clone(), |(k, _)| k.clone()),
        }
    }

    fn entries(mut self, mut parts: Vec<String>) -> Vec<Entry> {
        let (before, after) = (self.before_slides.clone(), self.after_slides.clone());
        for (id, part) in &after {
            match before.iter().find(|(b, _)| b == id) {
                None => self.slide(*id).made = Some(true),
                Some((_, was)) if was != part => self.slide(*id).whole = true,
                Some(_) => {}
            }
        }
        for (id, _) in &before {
            if !after.iter().any(|(a, _)| a == id) {
                self.slide(*id).made = Some(false);
            }
        }
        let was: Vec<u32> = before.iter().map(|(id, _)| *id).collect();
        let moved: Vec<String> = after
            .iter()
            .enumerate()
            .filter(|(n, (id, _))| was.iter().position(|w| w == id).is_some_and(|p| p != *n))
            .map(|(_, (id, _))| format!("s:{id}"))
            .collect();
        if !moved.is_empty() {
            push(&mut self.deck_changes, "order".into());
            for slide in moved {
                push(&mut self.deck_affects, slide);
            }
        }
        parts.sort();
        for part in &parts {
            self.part(part, &parts);
        }
        self.json()
    }

    fn at_of(&self, part: &str) -> Option<At> {
        let slide = |list: &[(u32, String)]| list.iter().find(|(_, p)| p == part).map(|(id, _)| *id);
        if let Some(id) = slide(&self.after_slides).or_else(|| slide(&self.before_slides)) {
            return Some(At::Slide(id));
        }
        self.templates().contains_key(part).then(|| At::Sheet(part.to_owned()))
    }

    fn part(&mut self, part: &str, parts: &[String]) {
        if part == "[Content_Types].xml" || part == "_rels/.rels" {
            return;
        }
        if let Some(owner) = owner_of_rels(part) {
            if owner == self.presentation {
                return; // the slide list says it
            }
            match self.at_of(&owner) {
                Some(at) => self.relationships(&owner, &at),
                None if !parts.contains(&owner) => self.drawn_from(&owner, &mut Vec::new()),
                None => {}
            }
            return;
        }
        if part == self.presentation {
            self.presentation_part();
            return;
        }
        match self.at_of(part) {
            Some(at) => self.shapes(part, &at),
            None => self.drawn_from(part, &mut Vec::new()),
        }
    }

    fn shapes(&mut self, part: &str, at: &At) {
        if self.host(at).made.is_some() {
            return;
        }
        let tree = |package: &Package| package.tree(part).ok().flatten();
        let (Some(old), Some(new)) = (tree(self.before.package()), tree(self.after.package())) else {
            if let At::Sheet(_) = at {
                let made = tree(self.before.package()).is_none();
                self.host(at).made = Some(made);
            }
            return;
        };
        let key = self.key_of(at);
        let (old, new) = (Shapes::of(old.root()), Shapes::of(new.root()));
        let entry = self.host(at);
        let (mut shapes, mut created, mut removed) = (Vec::new(), Vec::new(), Vec::new());
        for (local, own) in &new.own {
            match old.own.iter().find(|(l, _)| l == local) {
                None => push(&mut created, local.clone()),
                Some((_, was)) if was != own || old.parent.get(local) != new.parent.get(local) => {
                    push(&mut shapes, local.clone());
                }
                Some(_) => {}
            }
        }
        for (local, _) in &old.own {
            if !new.own.iter().any(|(l, _)| l == local) {
                push(&mut removed, local.clone());
            }
        }
        for (parent, order) in &new.order {
            let kept = |s: &Shapes, other: &Shapes, local: &String| {
                other.own.iter().any(|(l, _)| l == local)
                    && other.parent.get(local) == Some(parent)
                    && s.parent.contains_key(local)
            };
            let was: Vec<String> = old
                .order
                .get(parent)
                .map(|o| o.iter().filter(|l| kept(&old, &new, l)).cloned().collect())
                .unwrap_or_default();
            let now: Vec<String> = order.iter().filter(|l| kept(&new, &old, l)).cloned().collect();
            if was != now {
                for local in moved(&was, &now) {
                    push(&mut shapes, local);
                }
            }
        }
        if new.rest != old.rest {
            entry.whole = true;
        }
        let prefix = format!("{key}.");
        let named = |local: &String| {
            if local.starts_with(&prefix) {
                local.clone()
            } else {
                format!("{prefix}{local}")
            }
        };
        for local in shapes.iter().chain(&created).chain(&removed) {
            push(&mut entry.shapes, named(local));
        }
        for local in &created {
            push(&mut entry.created, named(local));
        }
        for local in &removed {
            push(&mut entry.removed, named(local));
        }
    }

    fn relationships(&mut self, owner: &str, at: &At) {
        if self.host(at).made.is_some() {
            return;
        }
        let rels = |package: &Package| -> BTreeMap<String, (String, String)> {
            package.relationships(owner).map_or_else(
                |_| BTreeMap::new(),
                |r| {
                    r.iter()
                        .map(|rel| {
                            let target = rel.target_part.clone().unwrap_or_else(|| rel.target.clone());
                            (rel.id.clone(), (rel.rel_type.clone(), target))
                        })
                        .collect()
                },
            )
        };
        let (old, new) = (rels(self.before.package()), rels(self.after.package()));
        let mut ids: Vec<&String> = old.keys().chain(new.keys()).collect();
        ids.sort();
        ids.dedup();
        for id in ids {
            if old.get(id) == new.get(id) {
                continue;
            }
            let Some((kind, _)) = new.get(id).or_else(|| old.get(id)) else {
                continue;
            };
            self.used(owner, at, id, kind);
        }
    }

    fn used(&mut self, owner: &str, at: &At, rid: &str, kind: &str) {
        let name = kind.rsplit('/').next().unwrap_or(kind);
        let is_master = self.templates().get(owner).is_some_and(|(_, m)| *m);
        match name {
            "slideLayout" | "slideMaster" => {
                if !is_master {
                    self.host(at).whole = true;
                }
                return;
            }
            "notesSlide" => {
                self.host(at).notes = true;
                return;
            }
            "comments" | "commentAuthors" => {
                self.host(at).comments = true;
                return;
            }
            _ => {}
        }
        let key = self.key_of(at);
        for (version, package) in [self.after.package(), self.before.package()].into_iter().enumerate() {
            let Some(tree) = package.tree(owner).ok().flatten() else {
                continue;
            };
            let users = self.users.entry(owner.to_owned()).or_default();
            let mut found = users.get_mut(version).map_or_else(Vec::new, |held| {
                let users = held.get_or_insert_with(|| users_of(tree.root()));
                users.get(rid).cloned().unwrap_or_default()
            });
            if found.is_empty() {
                // a SmartArt's cached drawing: named by its data model, not by the frame
                found = drawing_users(package, owner, tree.root(), rid);
            }
            if found.is_empty() {
                continue;
            }
            if name == "tags" {
                // the slide's own tags: a change only where another tool's differ
                let same = other_tags(self.before.package(), owner) == other_tags(self.after.package(), owner);
                found.retain(|local| local.is_some() || !same);
            }
            let entry = self.host(at);
            for local in found {
                match local {
                    None => entry.whole = true,
                    Some(local) => push(&mut entry.shapes, format!("{key}.{local}")),
                }
            }
            return;
        }
    }

    fn drawn_from(&mut self, part: &str, seen: &mut Vec<String>) {
        if seen.iter().any(|p| p == part) {
            return;
        }
        seen.push(part.to_owned());
        let sources = self.sources().get(part).cloned().unwrap_or_default();
        if sources.is_empty() {
            if self.after.package().has_part(part) {
                push(&mut self.other, part.to_owned());
            }
            return;
        }
        for (owner, rel) in &sources {
            let name = rel.rel_type.rsplit('/').next().unwrap_or(&rel.rel_type).to_owned();
            if owner.is_empty() {
                push(&mut self.deck_changes, "document_properties".into());
                continue;
            }
            if *owner == self.presentation {
                let theirs = name == "theme"
                    && sources
                        .iter()
                        .any(|(o, r)| self.templates().contains_key(o) && r.rel_type == rel.rel_type);
                if theirs {
                    continue; // its master's, said there
                }
                if name == "tableStyles" {
                    push(&mut self.deck_changes, "table_styles".into());
                    for slide in self.slides_with_tables() {
                        push(&mut self.deck_affects, slide);
                    }
                } else if name != "slideMaster" {
                    push(&mut self.deck_changes, name);
                }
                continue;
            }
            if name == "theme" {
                if let Some((key, _)) = self.templates().get(owner) {
                    let key = key.clone();
                    push(&mut self.themes, key);
                    continue;
                }
            }
            if let Some(at) = self.at_of(owner) {
                self.used(owner, &at, &rel.id, &rel.rel_type);
                continue;
            }
            if let Some(id) = self.notes_owner(owner) {
                self.slide(id).notes = true;
                continue;
            }
            if name == "theme" {
                push(&mut self.deck_changes, kind_of(owner));
                continue;
            }
            self.drawn_from(owner, seen);
        }
    }

    fn notes_owner(&self, part: &str) -> Option<u32> {
        self.sources()
            .get(part)?
            .iter()
            .find(|(_, r)| r.rel_type.ends_with("/notesSlide"))
            .and_then(|(owner, _)| self.after_slides.iter().find(|(_, p)| p == owner).map(|(id, _)| *id))
    }

    fn slides_with_tables(&self) -> Vec<String> {
        self.after_slides
            .iter()
            .filter(|(_, part)| {
                self.after
                    .package()
                    .read(part)
                    .ok()
                    .flatten()
                    .is_some_and(|bytes| bytes.windows(7).any(|w| w == b"<a:tbl>" || w == b"<a:tbl "))
            })
            .map(|(id, _)| format!("s:{id}"))
            .collect()
    }

    fn presentation_part(&mut self) {
        let children = |package: &Package| -> Option<BTreeMap<String, String>> {
            let tree = package.tree(&self.presentation).ok()??;
            let root = tree.root();
            let mut out = BTreeMap::new();
            out.insert(String::new(), attributes(root));
            for e in root.child_elements() {
                let mut text = String::new();
                canon(e, &mut text);
                out.entry(local(e).to_owned())
                    .or_insert_with(String::new)
                    .push_str(&text);
            }
            Some(out)
        };
        let (Some(old), Some(new)) = (children(self.before.package()), children(self.after.package())) else {
            push(&mut self.deck_changes, "presentation".into());
            return;
        };
        let mut names: Vec<&String> = old.keys().chain(new.keys()).collect();
        names.sort();
        names.dedup();
        for name in names {
            if old.get(name) == new.get(name) {
                continue;
            }
            let what = match name.as_str() {
                "sldIdLst" | "sldMasterIdLst" | "notesMasterIdLst" | "handoutMasterIdLst" => None,
                "sldSz" => Some("size"),
                "notesSz" => Some("notes_size"),
                "defaultTextStyle" => Some("text_styles"),
                "extLst" => {
                    let both = format!(
                        "{}{}",
                        old.get(name).map_or("", String::as_str),
                        new.get(name).map_or("", String::as_str)
                    );
                    Some(if both.contains("sectionLst") {
                        "sections"
                    } else {
                        "presentation"
                    })
                }
                _ => Some("presentation"),
            };
            if let Some(what) = what {
                push(&mut self.deck_changes, what.into());
            }
        }
        if self.deck_changes.iter().any(|c| c == "size" || c == "text_styles") {
            for (id, _) in self.after_slides.clone() {
                push(&mut self.deck_affects, format!("s:{id}"));
            }
        }
    }

    fn on(&self, part: &str) -> Vec<String> {
        self.after
            .slides()
            .iter()
            .filter(|s| s.layout.as_deref() == Some(part) || s.master.as_deref() == Some(part))
            .map(|s| format!("s:{}", s.id))
            .collect()
    }

    fn json(mut self) -> Vec<Entry> {
        let mut out = Vec::new();
        let gone: Vec<u32> = self
            .before_slides
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| !self.after_slides.iter().any(|(a, _)| a == id))
            .collect();
        let order: Vec<u32> = self.after_slides.iter().map(|(id, _)| *id).chain(gone).collect();
        for id in order {
            if let Some(host) = self.slides.remove(&id) {
                if host.says() {
                    out.push(sheet_entry(SheetKind::Slide, format!("s:{id}"), host, None));
                }
            }
        }
        // no template's host: the templates are not read
        let order = if self.sheets.is_empty() {
            Vec::new()
        } else {
            self.templates.get_or_init(|| Templates::of(self.after)).order.clone()
        };
        for part in order {
            let Some(host) = self.sheets.remove(&part) else {
                continue;
            };
            if !host.says() {
                continue;
            }
            let Some((key, master)) = self.templates().get(&part).cloned() else {
                continue;
            };
            let affects = host.made.is_none().then(|| self.on(&part));
            let kind = if master { SheetKind::Master } else { SheetKind::Layout };
            out.push(sheet_entry(kind, key, host, affects));
        }
        for part in self.sheet_order.clone() {
            if let Some(host) = self.sheets.remove(&part) {
                if host.says() {
                    out.push(Entry::Part { part, made: host.made });
                }
            }
        }
        for key in self.themes.clone() {
            let master = self
                .templates()
                .iter()
                .find(|(_, (k, m))| *m && *k == key)
                .map(|(p, _)| p.clone());
            out.push(Entry::Theme {
                key,
                affects: master.map(|p| self.on(&p)).unwrap_or_default(),
            });
        }
        if !self.deck_changes.is_empty() {
            out.push(Entry::Deck {
                changes: self.deck_changes,
                affects: self.deck_affects,
            });
        }
        out.extend(self.other.into_iter().map(|part| Entry::Part { part, made: None }));
        out
    }
}

/// A deck's templates: each one's part -> (key, is a master), and the layouts' then masters'
/// parts in the deck's order.
struct Templates {
    by_part: BTreeMap<String, (String, bool)>,
    order: Vec<String>,
}

impl Templates {
    fn of(deck: &Deck) -> Templates {
        let masters = deck.masters().unwrap_or_default();
        let layouts = deck.layouts().unwrap_or_default();
        let mut by_part = BTreeMap::new();
        for t in &masters {
            by_part.insert(t.part.clone(), (t.key.to_string(), true));
        }
        for t in &layouts {
            by_part.insert(t.part.clone(), (t.key.to_string(), false));
        }
        let order = layouts.iter().chain(&masters).map(|t| t.part.clone()).collect();
        Templates { by_part, order }
    }
}

/// Each part `deck` relates to internally -> its sources (owner, relationship).
fn sources_of(deck: &Deck) -> HashMap<String, Vec<(String, Relationship)>> {
    let mut sources: HashMap<String, Vec<(String, Relationship)>> = HashMap::new();
    for name in deck.package().part_names() {
        let Some(owner) = owner_of_rels(&name) else {
            continue;
        };
        let Ok(rels) = deck.relationships(&owner) else {
            continue;
        };
        for rel in rels.iter() {
            if let (false, Some(target)) = (rel.external, &rel.target_part) {
                sources
                    .entry(target.clone())
                    .or_default()
                    .push((owner.clone(), rel.clone()));
            }
        }
    }
    sources
}

fn sheet_entry(kind: SheetKind, address: String, host: Host, affects: Option<Vec<String>>) -> Entry {
    Entry::Sheet {
        kind,
        address,
        made: host.made,
        shapes: host.shapes,
        created: host.created,
        removed: host.removed,
        whole: host.whole,
        notes: host.notes,
        comments: host.comments,
        affects,
    }
}

/// The fewest shapes of `now` whose moving explains the new order (the rest, the longest
/// run in the order they had, stays).
fn moved(was: &[String], now: &[String]) -> Vec<String> {
    let places: Vec<usize> = now
        .iter()
        .map(|l| was.iter().position(|w| w == l).unwrap_or(0))
        .collect();
    let mut tails: Vec<usize> = Vec::new();
    let mut back: Vec<Option<usize>> = vec![None; now.len()];
    for (n, place) in places.iter().enumerate() {
        let low = tails.partition_point(|&t| places.get(t).is_some_and(|p| p < place));
        if let Some(slot) = back.get_mut(n) {
            *slot = low.checked_sub(1).and_then(|l| tails.get(l).copied());
        }
        if low == tails.len() {
            tails.push(n);
        } else if let Some(slot) = tails.get_mut(low) {
            *slot = n;
        }
    }
    let mut kept = Vec::new();
    let mut n = tails.last().copied();
    while let Some(at) = n {
        kept.push(at);
        n = back.get(at).copied().flatten();
    }
    now.iter()
        .enumerate()
        .filter(|(n, _)| !kept.contains(n))
        .map(|(_, l)| l.clone())
        .collect()
}

/// One part's shapes as compared.
struct Shapes {
    /// Each shape's own XML, by local id, in document order.
    own: Vec<(String, String)>,
    parent: HashMap<String, Option<String>>,
    order: BTreeMap<Option<String>, Vec<String>>,
    rest: String,
}

impl Shapes {
    fn of(root: &Element) -> Shapes {
        let index = ShapeIndex::of_part(root);
        let mut own = Vec::new();
        let mut parent = HashMap::new();
        let mut order: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();
        for shape in index.shapes() {
            let Some(element) = shape_at(root, &shape.path) else {
                continue;
            };
            let mut text = String::new();
            if local(element) == "grpSp" {
                text.push_str(&attributes(element));
                for c in element.child_elements().filter(|c| !SHAPES.contains(&local(c))) {
                    text.push('\0');
                    canon(c, &mut text);
                }
            } else {
                canon(element, &mut text);
            }
            let up = shape
                .path
                .split_last()
                .and_then(|(_, p)| (!p.is_empty()).then_some(p))
                .and_then(|p| index.local_at(p))
                .map(str::to_owned);
            own.push((shape.local.clone(), text));
            parent.insert(shape.local.clone(), up.clone());
            order.entry(up).or_default().push(shape.local.clone());
        }
        Shapes {
            own,
            parent,
            order,
            rest: rest(root),
        }
    }
}

/// Everything of a sheet's part outside its shapes, but the link to its review comments and
/// a master's list of its layouts.
fn rest(root: &Element) -> String {
    let mut out = attributes(root);
    for c in root.child_elements() {
        match local(c) {
            "sldLayoutIdLst" => {}
            "extLst" => {
                let kept: Vec<_> = c
                    .child_elements()
                    .filter(|e| !(local(e) == "ext" && attr(e, "uri") == Some(COMMENT_EXT_URI)))
                    .collect();
                if !kept.is_empty() {
                    out.push('\0');
                    out.push_str(&attributes(c));
                    for e in kept {
                        canon(e, &mut out);
                    }
                }
            }
            "cSld" => {
                out.push('\0');
                out.push_str(&attributes(c));
                // (the slide's tags: their part tells what changed, [`Touched::used`])
                let only_tags =
                    |g: &Element| local(g) == "custDataLst" && g.child_elements().all(|n| local(n) == "tags");
                for g in c.child_elements().filter(|g| !only_tags(g)) {
                    out.push('\0');
                    if local(g) == "spTree" {
                        for n in g.child_elements().filter(|n| !SHAPES.contains(&local(n))) {
                            out.push('\0');
                            canon(n, &mut out);
                        }
                    } else {
                        canon(g, &mut out);
                    }
                }
            }
            _ => {
                out.push('\0');
                canon(c, &mut out);
            }
        }
    }
    out
}

/// A relationship's id -> the shapes whose XML refers to it (innermost); `None` for a
/// reference outside every shape.
type Users = HashMap<String, Vec<Option<String>>>;

/// What refers to each relationship of the sheet `root`.
fn users_of(root: &Element) -> Users {
    let index = ShapeIndex::of_part(root);
    // by place, never by node identity: the parser shares equal small subtrees
    let by_place: HashMap<Vec<usize>, String> = index
        .shapes()
        .iter()
        .filter_map(|s| node_path(root, &s.path).map(|nodes| (nodes, s.local.clone())))
        .collect();
    let mut found = Users::new();
    walk_users(root, None, &mut Vec::new(), &by_place, &mut found);
    found
}

/// The SmartArt frames of `owner` (its tree `root`) whose data model names its cached
/// drawing by `owner`'s relationship `rid` (`dsp:dataModelExt@relId`): the drawing is drawn
/// for them, as the data model is.
fn drawing_users(package: &Package, owner: &str, root: &Element, rid: &str) -> Vec<Option<String>> {
    let Ok(relationships) = package.relationships(owner) else {
        return Vec::new();
    };
    let names_drawing = |frame: &Element| {
        let model = ooxml_xml::view::child(frame, "graphic")
            .and_then(|g| ooxml_xml::view::child(g, "graphicData"))
            .and_then(|d| ooxml_xml::view::child(d, "relIds"))
            .and_then(|ids| ids.attribute(Some(RELATIONSHIPS[0]), "dm"))
            .and_then(|dm| relationships.get(dm))
            .and_then(|r| r.target_part.clone())
            .and_then(|part| package.tree(&part).ok().flatten());
        model.is_some_and(|m| ooxml_drawingml::diagram_edit::drawing_relationship(m.root()) == Some(rid))
    };
    ShapeIndex::of_part(root)
        .shapes()
        .iter()
        .filter(|s| shape_at(root, &s.path).is_some_and(|e| local(e) == "graphicFrame" && names_drawing(e)))
        .map(|s| Some(s.local.clone()))
        .collect()
}

fn walk_users(
    element: &Element,
    shape: Option<&String>,
    at: &mut Vec<usize>,
    by_place: &HashMap<Vec<usize>, String>,
    found: &mut Users,
) {
    let shape = by_place.get(at.as_slice()).or(shape);
    for a in element.attributes() {
        if a.name.namespace().is_some_and(|ns| RELATIONSHIPS.contains(&ns)) || a.name.local().ends_with("relId") {
            let users = found.entry(a.value.to_string()).or_default();
            if !users.iter().any(|held| held.as_ref() == shape) {
                users.push(shape.cloned());
            }
        }
    }
    for (k, node) in element.children().iter().enumerate() {
        if let Some(c) = node.as_element() {
            at.push(k);
            walk_users(c, shape, at, by_place, found);
            at.pop();
        }
    }
}

/// An element's attributes, sorted, as compared.
fn attributes(element: &Element) -> String {
    let mut all: Vec<String> = element
        .attributes()
        .iter()
        .map(|a| format!("{{{}}}{}={}", a.name.namespace().unwrap_or(""), a.name.local(), a.value))
        .collect();
    all.sort();
    all.join(" ")
}

/// Whether `element` is the tools' id stamp (`a:ext` of [`STAMP_URI`]).
fn is_stamp(element: &Element) -> bool {
    local(element) == "ext" && attr(element, "uri") == Some(STAMP_URI)
}

/// `element` as [`canon`] writes it: two elements alike by this are alike as drawn.
pub(crate) fn canonical(element: &Element) -> String {
    let mut out = String::new();
    canon(element, &mut out);
    out
}

/// `element` as compared: its name, attributes and content, without namespace declarations
/// (which say where a prefix was declared, not what is drawn) and without the tools' id
/// stamps (and an `a:extLst` they leave empty).
pub(crate) fn canon(element: &Element, out: &mut String) {
    if is_stamp(element) {
        return;
    }
    if local(element) == "extLst"
        && element.child_elements().next().is_some()
        && element.child_elements().all(|e| is_stamp(e))
    {
        return;
    }
    out.push('<');
    out.push_str(element.name().namespace().unwrap_or(""));
    out.push(':');
    out.push_str(local(element));
    out.push(' ');
    out.push_str(&attributes(element));
    out.push('>');
    for node in element.children().iter() {
        match node {
            Node::Element(e) => canon(e, out),
            other => {
                if let Some(text) = other.as_text() {
                    out.push_str(text);
                }
            }
        }
    }
    out.push_str("</>");
}

/// The part a relationships part belongs to (`""` for the package's own); `None` for any
/// other part.
fn owner_of_rels(part: &str) -> Option<String> {
    let name = part.strip_suffix(".rels")?;
    let (dir, file) = name.rsplit_once('/').map_or(("", name), |(d, f)| (d, f));
    let dir = dir.strip_suffix("_rels")?;
    let dir = dir.strip_suffix('/').unwrap_or(dir);
    Some(if dir.is_empty() {
        file.to_owned()
    } else {
        format!("{dir}/{file}")
    })
}

/// `notesMaster` for `ppt/notesMasters/notesMaster1.xml`: a part's kind by name.
fn kind_of(part: &str) -> String {
    let base = part.rsplit('/').next().unwrap_or(part);
    let stem = base.strip_suffix(".xml").unwrap_or(base);
    let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    if stem.is_empty() {
        part.to_owned()
    } else {
        stem.to_owned()
    }
}

#[cfg(test)]
mod tests;
