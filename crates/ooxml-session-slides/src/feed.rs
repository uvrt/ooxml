//! Owns: a deck's changes feed (phase 3 changes-feed design, section 2, decks; main's rulings
//! for CSL2): what changed after a `since` -- the parts, the shapes (as
//! `ooxml_slides::touched` names them), and with `pages` each changed slide's groups (each
//! top-level shape of the slide, its layout and its master by its address,
//! `<sldId>.<local>`, `L<n>.<local>`, `M<n>.<local>`, and the background, `bg`; a group shape
//! is one group), its order where it changed and the slide list where it changed -- in the
//! shape a document's feed answers ([`ooxml_session::feed::Changes`]), each page naming its
//! slide (`sldId`) beside its place. A slide's shapes are never offset: `moved` is empty and
//! every `dy` is 0.
//!
//! The feed keeps no history: per slide and group the seq it last changed at, tombstones with
//! a floor ([`PageRecords`], [`DocRecords`]), and each slide's groups, latest only, in an
//! evictable cache on the deck's memory budget ([`SvgCache`], keyed by `sldId`). Its
//! published state is read without a lock; one caller at a time advances it to the head (an
//! advancing mutex); a reader that comes while it advances answers from the published state,
//! `behind` the head. Writers never touch it. Undo and redo are versions like any other: only
//! their slides are painted.
//!
//! The slides painted again are those a changed part draws (the slide's part, its
//! relationships and what they lead to: its layout, master, theme, pictures, charts), those a
//! change to the deck itself affects (`touched`'s `affects`: order, size, text styles) and
//! those new; each group's digest then decides what is sent.
//!
//! Must not: change the deck, or answer below its floor.

use crate::deck_reads::DeckReads;
use crate::model::DeckDoc;
use arc_swap::ArcSwap;
use ooxml_base::CacheBudget;
use ooxml_opc::name::rels_for;
use ooxml_scene::drawing_num;
use ooxml_scene::feed::{FeedFrame, FeedGroup, FeedPage};
use ooxml_session::feed::{
    page_change, since_seq, wire, BlockChanges, Changes, DocRecords, DocStep, PageChanges, PageRecords, SvgCache,
};
use ooxml_session::{FeedAnswer, FeedAsk};
use ooxml_slides::ids::{ShapeId, Sheet};
use ooxml_slides::touched::{touched, Entry};
use ooxml_slides::{Deck, PartKind, SlideEntry};
use ooxml_slides_render::{render_slide, Drawn, RenderOptions, SlideFonts};
use ooxml_store::Snapshot;
use ooxml_tools::ToolError;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};

/// Where the feed's failures say they came from.
const WHERE: &str = "changes";

/// What the feed published: its records of the parts and shapes, and of the slides.
#[derive(Default)]
struct Published {
    doc: Option<Arc<DocAt>>,
    pages: Option<Arc<PagesAt>>,
}

/// The parts' and shapes' records, and the version they are of.
struct DocAt {
    records: DocRecords,
    at: Snapshot<DeckDoc>,
}

/// The slides' records, the version and options they were painted with, and each picture's
/// first seq.
struct PagesAt {
    records: PageRecords<u32>,
    state: u64,
    at: Snapshot<DeckDoc>,
    options: RenderOptions,
    pictures: Arc<HashMap<String, u64>>,
}

/// A deck's changes feed.
pub(crate) struct DeckFeed {
    budget: Arc<dyn CacheBudget>,
    decks: Arc<DeckReads>,
    published: ArcSwap<Published>,
    /// Held by the one caller advancing the feed.
    advancing: Mutex<()>,
    /// What the published records reserved of the budget.
    reserved: Mutex<usize>,
    cache: SvgCache<u32>,
}

impl Drop for DeckFeed {
    fn drop(&mut self) {
        let reserved = *self.reserved.get_mut().unwrap_or_else(PoisonError::into_inner);
        self.budget.release(reserved);
    }
}

fn failed(error: impl std::fmt::Display) -> ToolError {
    ToolError::internal(error.to_string(), WHERE)
}

impl DeckFeed {
    /// A feed that has painted nothing yet, within `budget`, reading versions through `decks`.
    pub(crate) fn new(budget: Arc<dyn CacheBudget>, decks: Arc<DeckReads>) -> DeckFeed {
        DeckFeed {
            cache: SvgCache::new(Arc::clone(&budget)),
            budget,
            decks,
            published: ArcSwap::from_pointee(Published::default()),
            advancing: Mutex::new(()),
            reserved: Mutex::new(0),
        }
    }

    fn deck(&self, at: &Snapshot<DeckDoc>) -> Result<Deck, ToolError> {
        self.decks.of(at).map_err(failed)
    }

    /// What changed after `ask`'s `since` at `head` (with pages, the slides too), in the wire
    /// shape.
    ///
    /// # Errors
    /// A version that cannot be read as a deck, or a slide that cannot be painted.
    pub(crate) fn changes(
        &self,
        ask: &FeedAsk<'_>,
        head: &dyn Fn() -> Snapshot<DeckDoc>,
    ) -> Result<FeedAnswer, ToolError> {
        let seq = ask.since.and_then(|s| since_seq(s, ask.nonce));
        let (published, behind) = self.current(ask, head)?;
        let mut answer = self.answer(ask, &published, seq)?;
        answer.since = ask.since.map(str::to_owned);
        answer.behind = behind;
        Ok(wire(&answer))
    }

    /// The published state at the head (advanced to it here where it is not), or -- where
    /// another caller is advancing it -- as published, with the head's seq it is behind.
    fn current(
        &self,
        ask: &FeedAsk<'_>,
        head: &dyn Fn() -> Snapshot<DeckDoc>,
    ) -> Result<(Arc<Published>, Option<u64>), ToolError> {
        let pages = ask.pages;
        let seq = head().seq().0;
        let at = |p: &Published, seq: u64| {
            p.doc.as_ref().is_some_and(|d| d.records.seq == seq)
                && (!pages || p.pages.as_ref().is_some_and(|q| q.records.seq == seq))
        };
        let published = self.published.load_full();
        if at(&published, seq) {
            return Ok((published, None));
        }
        // an answer of the published state is of one version
        let ready = |p: &Published| match (&p.doc, &p.pages) {
            (Some(_), _) if !pages => true,
            (Some(d), Some(q)) => d.records.seq == q.records.seq,
            _ => false,
        };
        let guard = match self.advancing.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) if ready(&published) => return Ok((published, Some(seq))),
            Err(_) => self.advancing.lock().unwrap_or_else(PoisonError::into_inner),
        };
        let head = head();
        let published = self.published.load_full();
        if at(&published, head.seq().0) {
            return Ok((published, None));
        }
        let now = self.deck(&head)?;
        let doc = match &published.doc {
            Some(d) => {
                let step = self.doc_step(&self.deck(&d.at)?, &now);
                Arc::new(DocAt {
                    records: d.records.advanced(head.seq().0, head.number(), &step),
                    at: Arc::clone(&head),
                })
            }
            None => Arc::new(DocAt {
                records: DocRecords::first(head.seq().0, head.number()),
                at: Arc::clone(&head),
            }),
        };
        let pages_at = match (&published.pages, pages) {
            (Some(p), _) if p.records.seq == head.seq().0 => Some(Arc::clone(p)),
            (previous, true) => Some(self.pages_advanced(ask, &head, &now, previous.as_deref())?),
            (previous, false) => previous.clone(),
        };
        let made = Arc::new(Published {
            doc: Some(doc),
            pages: pages_at,
        });
        // answered from what was made, even where its records had no room to be kept
        self.published.store(self.reserve(Arc::clone(&made)));
        drop(guard);
        Ok((made, None))
    }

    /// `made`, its records reserved from the budget: room made in the eviction order (the
    /// least recently sent slides' SVG, then the tombstones -- the floor raised); where there
    /// is still none, its slides' records are let go (the next call with pages paints afresh).
    fn reserve(&self, made: Arc<Published>) -> Arc<Published> {
        let mut reserved = self.reserved.lock().unwrap_or_else(PoisonError::into_inner);
        self.budget.release(*reserved);
        *reserved = 0;
        let mut made = made;
        loop {
            let weight = weight_of(&made);
            if self.budget.reserve(weight) {
                *reserved = weight;
                return made;
            }
            if self.cache.evict_one() {
                continue;
            }
            let pruned = made.pages.as_ref().and_then(|p| p.records.pruned().map(|r| (p, r)));
            let pages = match pruned {
                Some((p, records)) => Some(Arc::new(PagesAt {
                    records,
                    state: p.state,
                    at: Arc::clone(&p.at),
                    options: p.options.clone(),
                    pictures: Arc::clone(&p.pictures),
                })),
                None if made.pages.is_some() => None,
                None => return made,
            };
            made = Arc::new(Published {
                doc: made.doc.clone(),
                pages,
            });
        }
    }

    /// The change from `before` to `now` as the records take it: the parts that differ, and
    /// the shapes changed, come and gone as `touched` names them (a slide, layout or master
    /// that came or went by its own address).
    fn doc_step(&self, before: &Deck, now: &Deck) -> DocStep {
        let mut step = DocStep {
            parts: now.package().changed_parts(before.package()),
            ..DocStep::default()
        };
        for entry in touched(before, now) {
            let Entry::Sheet {
                address,
                made,
                shapes,
                created,
                removed,
                ..
            } = entry
            else {
                continue;
            };
            match made {
                Some(true) => step.came.push(address),
                Some(false) => step.gone.push(address),
                None => {
                    let other = |s: &String| !created.contains(s) && !removed.contains(s);
                    step.changed.extend(shapes.iter().filter(|s| other(s)).cloned());
                    step.came.extend(created);
                    step.gone.extend(removed);
                }
            }
        }
        step
    }

    /// The slides' records advanced to `head` (`now`) from `previous` (painted afresh where
    /// there is none): the slides [`changed_slides`] names, and those new, painted and kept
    /// in the cache.
    fn pages_advanced(
        &self,
        ask: &FeedAsk<'_>,
        head: &Snapshot<DeckDoc>,
        now: &Deck,
        previous: Option<&PagesAt>,
    ) -> Result<Arc<PagesAt>, ToolError> {
        let seq = head.seq().0;
        let keys: Vec<u32> = now.slides().iter().map(|s| s.id).collect();
        let options = match previous {
            Some(p) => p.options.clone(),
            None => feed_options(ask),
        };
        let to_paint: BTreeSet<u32> = match previous {
            Some(p) => {
                let had: HashSet<u32> = p.records.pages.iter().map(|(k, _)| *k).collect();
                let mut out = changed_slides(&self.deck(&p.at)?, now);
                out.extend(keys.iter().filter(|k| !had.contains(k)));
                out
            }
            None => keys.iter().copied().collect(),
        };
        let painter = Painter::new(now, &options)?;
        let mut written = BTreeMap::new();
        for entry in now.slides().iter().filter(|s| to_paint.contains(&s.id)) {
            written.insert(entry.id, painter.page(now, entry)?);
        }
        let mut pictures = previous.map_or_else(HashMap::new, |p| (*p.pictures).clone());
        for made in written.values() {
            for picture in made.groups.iter().flat_map(|g| &g.pictures) {
                pictures.entry(picture.hash.clone()).or_insert(seq);
            }
        }
        let records = match previous {
            Some(p) => p.records.advanced(seq, &keys, &written),
            // in slide order, not by key
            None => PageRecords::first(keys.iter().filter_map(|k| Some((*k, written.get(k)?))), seq),
        };
        let kept: HashSet<u32> = keys.iter().copied().collect();
        self.cache.retain(|k| kept.contains(k));
        for (key, made) in written {
            self.cache.keep(key, seq, &Arc::new(made), &|| false);
        }
        Ok(Arc::new(PagesAt {
            records,
            state: head.number(),
            at: Arc::clone(head),
            options,
            pictures: Arc::new(pictures),
        }))
    }

    /// What changed after `since` (everything where `None`, or where it is not answered
    /// exactly) in `published`.
    fn answer(&self, ask: &FeedAsk<'_>, published: &Published, since: Option<u64>) -> Result<Changes, ToolError> {
        let doc = published
            .doc
            .as_ref()
            .ok_or_else(|| failed("the feed holds no version"))?;
        let pages = published.pages.as_ref().filter(|_| ask.pages);
        let (version, state) = match pages {
            Some(p) => (p.records.seq, p.state),
            None => (doc.records.seq, doc.records.state),
        };
        let exact = since.filter(|s| doc.records.answers(*s) && pages.is_none_or(|p| p.records.answers(*s)));
        let (parts, blocks) = match exact {
            Some(s) => (doc.records.parts_since(s), doc.records.blocks_since(s)),
            None => (doc.at.doc().package().part_names(), BlockChanges::default()),
        };
        let pages = match pages {
            Some(p) => Some(self.page_changes(p, exact)?),
            None => None,
        };
        Ok(Changes {
            version,
            state,
            session: ask.nonce.to_owned(),
            token: format!("{}-{version}", ask.nonce),
            since: None,
            full: exact.is_none(),
            behind: None,
            parts,
            blocks,
            pages,
        })
    }

    /// The slides changed after `since` (every slide where `None`), their groups from the
    /// cache or painted again from the version the records are of.
    fn page_changes(&self, at: &PagesAt, since: Option<u64>) -> Result<PageChanges, ToolError> {
        let records = &at.records;
        let list = since
            .is_none_or(|s| records.list_since(s))
            .then(|| records.pages.iter().map(|(_, p)| p.frame.clone()).collect());
        let mut drawing: Option<(Deck, Painter)> = None;
        let mut changed = Vec::new();
        for found in records.since(since) {
            let Some((_, record)) = records.pages.get(found.page) else {
                continue;
            };
            let written = match self.cache.get(&found.key, record.changed..=records.seq) {
                Some(page) => page,
                None => {
                    if drawing.is_none() {
                        let deck = self.deck(&at.at)?;
                        let painter = Painter::new(&deck, &at.options)?;
                        drawing = Some((deck, painter));
                    }
                    let (deck, painter) = drawing.as_ref().ok_or_else(|| failed("no deck"))?;
                    let entry = deck
                        .slide(found.key)
                        .ok_or_else(|| failed("a slide its records name"))?;
                    let made = Arc::new(painter.page(deck, entry)?);
                    self.cache.keep(found.key, records.seq, &made, &|| false);
                    made
                }
            };
            let mut change = page_change(&found, &written, &at.pictures, since);
            change.slide = Some(found.key);
            changed.push(change);
        }
        let slides = if list.is_some() {
            records.pages.iter().map(|(k, _)| *k).collect()
        } else {
            Vec::new()
        };
        Ok(PageChanges { list, slides, changed })
    }
}

/// What the published records weigh on the budget.
fn weight_of(published: &Published) -> usize {
    published.doc.as_ref().map_or(0, |d| d.records.weight())
        + published.pages.as_ref().map_or(0, |p| {
            p.records.weight() + p.pictures.keys().map(|h| h.len() + 24).sum::<usize>()
        })
}

/// What the feed paints a slide with: its members marked for an editor (their resources
/// scoped to each, no positions), no hyperlinks, pictures by content address, and date fields
/// as `render` draws them -- at the call's date (else the session's clock), in the call's
/// language (else the session's, else `en-US`, as a tool call's) -- kept for every later
/// painting, so a slide painted again is the same.
fn feed_options(ask: &FeedAsk<'_>) -> RenderOptions {
    RenderOptions {
        hyperlinks: false,
        edit_marks: true,
        pictures_by_address: true,
        language: Some(ask.locale.map_or("en-US", |l| l.language.as_ref()).to_owned()),
        ..RenderOptions::at(ooxml_tools_slides::clock_at(ask.date))
    }
}

/// One version's painting of slides as the feed writes them.
struct Painter {
    options: RenderOptions,
    fonts: SlideFonts,
    /// Each layout's and master's part, with its address.
    sheets: HashMap<String, Sheet>,
}

impl Painter {
    fn new(deck: &Deck, options: &RenderOptions) -> Result<Painter, ToolError> {
        let templates = deck
            .masters()
            .map_err(failed)?
            .into_iter()
            .chain(deck.layouts().map_err(failed)?);
        Ok(Painter {
            options: options.clone(),
            fonts: SlideFonts::of_deck(deck),
            sheets: templates.map(|t| (t.part, t.key)).collect(),
        })
    }

    /// Slide `entry` of `deck` as the feed writes it: its frame, its background (`bg`) and
    /// each top-level member by its address, in drawing order.
    fn page(&self, deck: &Deck, entry: &SlideEntry) -> Result<FeedPage, ToolError> {
        let drawn = render_slide(deck, entry, &self.fonts, &self.options).map_err(failed)?;
        let parts = drawn.map(|d| d.parts).unwrap_or_default();
        let (cx, cy) = deck.size();
        #[allow(clippy::cast_precision_loss)]
        let points = |emu: i64| format!("{}pt", drawing_num(emu as f64 / 12_700.0));
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let px = |emu: i64| ooxml_drawingml::units::emu_to_px(emu as f64).round() as i64;
        let frame = FeedFrame {
            width: points(cx),
            height: points(cy),
            width_px: px(cx),
            height_px: px(cy),
        };
        let mut used = HashSet::new();
        let mut groups = vec![group("bg".to_owned(), &parts.background)];
        used.insert("bg".to_owned());
        for (n, member) in parts.elements.iter().enumerate() {
            let mut id = self.address(deck, entry, member).unwrap_or_else(|| format!("#{n}"));
            if used.contains(&id) {
                id = format!("{id}#{n}");
            }
            used.insert(id.clone());
            groups.push(group(id, member));
        }
        Ok(FeedPage { frame, groups })
    }

    /// A top-level member's address: its layer's sheet (from its id's prefix, `lay:`, `mst:`
    /// or the slide's `sldId.`) and its local id in that layer's part, by its index path.
    fn address(&self, deck: &Deck, entry: &SlideEntry, member: &Drawn) -> Option<String> {
        let id = member.id.as_deref()?;
        let (part, sheet) = if id.starts_with("lay:") {
            let part = entry.layout.as_deref()?;
            (part, self.sheets.get(part)?.clone())
        } else if id.starts_with("mst:") {
            let part = entry.master.as_deref()?;
            (part, self.sheets.get(part)?.clone())
        } else {
            (entry.part.as_str(), Sheet::Slide(entry.id))
        };
        let path: Vec<usize> = member
            .path
            .as_deref()?
            .split('-')
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        let index = deck.shape_index(part).ok()?;
        let local = index.local_at(&path)?.to_owned();
        Some(ShapeId { sheet, local }.to_string())
    }
}

/// One member as a group: its markup on a line of its own, its resources, its pictures.
fn group(id: String, member: &Drawn) -> FeedGroup {
    FeedGroup {
        id,
        dy: 0,
        content: format!("\n{}", member.markup),
        defs: member.defs.concat(),
        pictures: member.pictures.clone(),
    }
}

/// The slides of `now` a change from `before` may draw differently: each slide one of whose
/// drawn parts changed -- its part, its relationships, and the parts they lead to, its layout,
/// master and theme among them, but no other slide, notes or comments -- and those the deck's
/// own change affects (`touched`: order, size, text styles).
fn changed_slides(before: &Deck, now: &Deck) -> BTreeSet<u32> {
    let changed: HashSet<String> = now.package().changed_parts(before.package()).into_iter().collect();
    if changed.is_empty() {
        return BTreeSet::new();
    }
    let mut out = BTreeSet::new();
    for entry in touched(before, now) {
        let affects = match entry {
            Entry::Deck { affects, .. } | Entry::Theme { affects, .. } => affects,
            Entry::Sheet { affects, .. } => affects.unwrap_or_default(),
            Entry::Part { .. } => Vec::new(),
        };
        out.extend(affects.iter().filter_map(|s| s.strip_prefix("s:")?.parse::<u32>().ok()));
    }
    let mut reach = Reach::default();
    for entry in now.slides() {
        if reach.changed(now, &entry.part, &changed) {
            out.insert(entry.id);
        }
    }
    out
}

/// Whether what a part draws from changed, each part's answer kept.
#[derive(Default)]
struct Reach {
    known: HashMap<String, bool>,
}

impl Reach {
    /// Whether `part`, its relationships or a part they lead to is in `changed`: a slide's
    /// layout followed from the slide only, never another slide or notes.
    fn changed(&mut self, deck: &Deck, part: &str, changed: &HashSet<String>) -> bool {
        if let Some(known) = self.known.get(part) {
            return *known;
        }
        // a part met again on its own path reads as unchanged there
        self.known.insert(part.to_owned(), false);
        let mut found = changed.contains(part) || changed.contains(&rels_for(part));
        if !found {
            let kind = deck.kind_of(part);
            let rels = deck.package().relationships(part).unwrap_or_default();
            for target in rels.iter().filter_map(|r| r.target_part.as_deref()) {
                let follows = match deck.kind_of(target) {
                    Some(PartKind::Slide | PartKind::Notes | PartKind::NotesMaster | PartKind::Presentation) => false,
                    Some(PartKind::Layout) => kind == Some(PartKind::Slide),
                    _ => true,
                };
                if follows && self.changed(deck, target, changed) {
                    found = true;
                    break;
                }
            }
        }
        self.known.insert(part.to_owned(), found);
        found
    }
}
