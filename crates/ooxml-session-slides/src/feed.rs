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
//! Date fields follow the ask (main's ruling on the CSL3 follow-up): the records are of one
//! painting (its date and locale, the first's); a slide that may show a date field or a chart is sent
//! painted under the ask's field key ([`crate::field_key`]) where that differs, and the token
//! names the key a caller's drawing was made under (`<nonce>-<seq>~<hash>`). Where the ask's
//! key differs from the token's, the answer adds those slides' groups that differ from the
//! caller's drawing (every group, where that drawing is not known: a token of no key, or one
//! whose drawing was let go). Paintings under another key are kept in the same cache, by
//! slide and key.
//!
//! Must not: change the deck, or answer below its floor.

use crate::deck_reads::DeckReads;
use crate::field_key::DeckFields;
use crate::model::DeckDoc;
use arc_swap::ArcSwap;
use ooxml_base::CacheBudget;
use ooxml_fonts::OfficeTables;
use ooxml_opc::name::rels_for;
use ooxml_scene::drawing_num;
use ooxml_scene::feed::{FeedFrame, FeedGroup, FeedPage};
use ooxml_session::feed::records::digest;
use ooxml_session::feed::{
    page_change, since_key, since_seq, wire, BlockChanges, Changes, DocRecords, DocStep, PageChanges, PageRecords,
    SvgCache,
};
use ooxml_session::{FeedAnswer, FeedAsk};
use ooxml_slides::ids::{ShapeId, Sheet};
use ooxml_slides::touched::{touched, Entry};
use ooxml_slides::{Deck, PartKind, SlideEntry};
use ooxml_slides_layout::faces::FaceMemo;
use ooxml_slides_render::{page_px, render_slide, Drawn, RenderOptions, SlideFonts};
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

/// The slides' records, the version and options they were painted with, each picture's
/// first seq, the version's date fields, the field key of the painting and the slides that
/// may show a date field or a chart.
struct PagesAt {
    records: PageRecords<u32>,
    state: u64,
    at: Snapshot<DeckDoc>,
    options: RenderOptions,
    pictures: Arc<HashMap<String, u64>>,
    fields: Arc<DeckFields>,
    home: String,
    dated: Arc<BTreeSet<u32>>,
}

/// A slide's painting in the cache: by its `sldId`, and the field key it was painted under
/// where that is not the records' (`None`).
type Painted = (u32, Option<String>);

/// A deck's changes feed.
pub(crate) struct DeckFeed {
    budget: Arc<dyn CacheBudget>,
    decks: Arc<DeckReads>,
    published: ArcSwap<Published>,
    /// Held by the one caller advancing the feed.
    advancing: Mutex<()>,
    /// What the published records reserved of the budget.
    reserved: Mutex<usize>,
    cache: SvgCache<Painted>,
    /// The deck's embedded faces, kept across its versions (the deck's own, shared with its
    /// tools): a version whose faces are unchanged is painted without decoding them again.
    faces: Arc<FaceMemo>,
    /// The Office tables its slides are painted with (the font bundle's).
    office: Arc<OfficeTables>,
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
    /// A feed that has painted nothing yet, within `budget`, reading versions through `decks`
    /// and their embedded faces through `faces`.
    pub(crate) fn new(
        budget: Arc<dyn CacheBudget>,
        decks: Arc<DeckReads>,
        faces: Arc<FaceMemo>,
        office: Arc<OfficeTables>,
    ) -> DeckFeed {
        DeckFeed {
            faces,
            office,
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
                    fields: Arc::clone(&p.fields),
                    home: p.home.clone(),
                    dated: Arc::clone(&p.dated),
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
        let (to_paint, fields): (BTreeSet<u32>, DeckFields) = match previous {
            Some(p) => {
                let before = self.deck(&p.at)?;
                let changed: HashSet<String> = now.package().changed_parts(before.package()).into_iter().collect();
                let had: HashSet<u32> = p.records.pages.iter().map(|(k, _)| *k).collect();
                let mut out = changed_slides(&before, now, &changed);
                out.extend(keys.iter().filter(|k| !had.contains(k)));
                (out, p.fields.advanced(now, &changed).map_err(failed)?)
            }
            None => (keys.iter().copied().collect(), DeckFields::of(now).map_err(failed)?),
        };
        let home = fields.key(&options);
        let dated: BTreeSet<u32> = now.slides().iter().filter(|s| fields.shows(s)).map(|s| s.id).collect();
        let painter = Painter::new(now, &options, (&self.faces, &self.office))?;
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
        // a slide painted again is let go under every other key too
        self.cache
            .retain(|(k, under)| kept.contains(k) && (under.is_none() || !to_paint.contains(k)));
        for (key, made) in written {
            self.cache.keep((key, None), seq, &Arc::new(made), &|| false);
        }
        Ok(Arc::new(PagesAt {
            records,
            state: head.number(),
            at: Arc::clone(head),
            options,
            pictures: Arc::new(pictures),
            fields: Arc::new(fields),
            home,
            dated: Arc::new(dated),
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
        let mut token = format!("{}-{version}", ask.nonce);
        let pages = match pages {
            Some(p) => {
                let options = feed_options(ask);
                let asked = p.fields.key(&options);
                let drawn = ask.since.and_then(|s| since_key(s).1);
                let changes = Paintings::new(self, p, &options, &asked).changes(exact, drawn)?;
                token = format!("{token}~{asked}");
                Some(changes)
            }
            None => None,
        };
        Ok(Changes {
            version,
            state,
            session: ask.nonce.to_owned(),
            token,
            since: None,
            full: exact.is_none(),
            behind: None,
            parts,
            blocks,
            pages,
        })
    }
}

/// One answer's drawings of the slides of the records' version: under the records' painting
/// or under the ask's field key, from the cache or painted (and kept there).
struct Paintings<'a> {
    feed: &'a DeckFeed,
    at: &'a PagesAt,
    /// The ask's options and field key.
    options: &'a RenderOptions,
    asked: &'a str,
    deck: Option<Deck>,
    /// The painters of the records' options and of the ask's.
    home_painter: Option<Painter>,
    asked_painter: Option<Painter>,
    /// Each slide's place in the records.
    places: HashMap<u32, usize>,
}

impl<'a> Paintings<'a> {
    fn new(feed: &'a DeckFeed, at: &'a PagesAt, options: &'a RenderOptions, asked: &'a str) -> Paintings<'a> {
        Paintings {
            feed,
            at,
            options,
            asked,
            deck: None,
            home_painter: None,
            asked_painter: None,
            places: at.records.pages.iter().enumerate().map(|(n, (k, _))| (*k, n)).collect(),
        }
    }

    /// The slides changed after `since` (every slide where `None`), each painted as the ask
    /// draws it; and where the caller's drawing was made under another field key than the
    /// ask's (`drawn`, its token's; `None`: unknown), the groups of the slides that may show
    /// a date field or a chart that differ from it.
    fn changes(&mut self, since: Option<u64>, drawn: Option<&str>) -> Result<PageChanges, ToolError> {
        let records = &self.at.records;
        let list = since
            .is_none_or(|s| records.list_since(s))
            .then(|| records.pages.iter().map(|(_, p)| p.frame.clone()).collect());
        let mut extra = BTreeMap::new();
        if since.is_some() && drawn != Some(self.asked) {
            for slide in self.at.dated.iter().copied() {
                let now = self.page(slide, true)?;
                let had = match drawn {
                    Some(key) => self.cached(slide, key)?,
                    None => None,
                };
                extra.insert(slide, differing(&now, had.as_deref()));
            }
        }
        let mut changed = Vec::new();
        for found in records.since_with(since, &extra) {
            let written = self.page(found.key, self.at.dated.contains(&found.key))?;
            let mut change = page_change(&found, &written, &self.at.pictures, since);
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

    /// Where slide `slide`'s painting is valid from: the seq it last changed at.
    fn valid(&self, slide: u32) -> Result<std::ops::RangeInclusive<u64>, ToolError> {
        let records = &self.at.records;
        let (_, record) = self
            .places
            .get(&slide)
            .and_then(|n| records.pages.get(*n))
            .ok_or_else(|| failed("a slide its records name"))?;
        Ok(record.changed..=records.seq)
    }

    /// Slide `slide` as the ask draws it: under the ask's field key where `dated` (it may
    /// show a date field or a chart) and that is not the records', else as the records' painting.
    fn page(&mut self, slide: u32, dated: bool) -> Result<Arc<FeedPage>, ToolError> {
        let under = (dated && self.asked != self.at.home).then(|| self.asked.to_owned());
        let key = (slide, under);
        if let Some(page) = self.feed.cache.get(&key, self.valid(slide)?) {
            return Ok(page);
        }
        if self.deck.is_none() {
            self.deck = Some(self.feed.deck(&self.at.at)?);
        }
        let deck = self.deck.as_ref().ok_or_else(|| failed("no deck"))?;
        let (painter, options) = match key.1 {
            Some(_) => (&mut self.asked_painter, self.options),
            None => (&mut self.home_painter, &self.at.options),
        };
        if painter.is_none() {
            *painter = Some(Painter::new(deck, options, (&self.feed.faces, &self.feed.office))?);
        }
        let painter = painter.as_ref().ok_or_else(|| failed("no painter"))?;
        let entry = deck.slide(slide).ok_or_else(|| failed("a slide its records name"))?;
        let made = Arc::new(painter.page(deck, entry)?);
        self.feed.cache.keep(key, self.at.records.seq, &made, &|| false);
        Ok(made)
    }

    /// Slide `slide` as drawn under field key `key`, where known: the records' painting, or
    /// one under that key still in the cache.
    fn cached(&mut self, slide: u32, key: &str) -> Result<Option<Arc<FeedPage>>, ToolError> {
        if key == self.at.home {
            return self.page(slide, false).map(Some);
        }
        Ok(self.feed.cache.get(&(slide, Some(key.to_owned())), self.valid(slide)?))
    }
}

/// The groups of `now` whose content differs from `had`'s (every group where `had` is not
/// known).
fn differing(now: &FeedPage, had: Option<&FeedPage>) -> Vec<String> {
    let Some(had) = had else {
        return now.groups.iter().map(|g| g.id.clone()).collect();
    };
    let before: HashMap<&str, _> = had.groups.iter().map(|g| (g.id.as_str(), digest(g))).collect();
    now.groups
        .iter()
        .filter(|g| before.get(g.id.as_str()) != Some(&digest(g)))
        .map(|g| g.id.clone())
        .collect()
}

/// What the published records weigh on the budget.
fn weight_of(published: &Published) -> usize {
    published.doc.as_ref().map_or(0, |d| d.records.weight())
        + published.pages.as_ref().map_or(0, |p| {
            p.records.weight() + p.pictures.keys().map(|h| h.len() + 24).sum::<usize>()
        })
}

/// What the feed paints a slide with for `ask`: its members marked for an editor (their
/// resources scoped to each, no positions), no hyperlinks, pictures by content address, and
/// date fields and charts as `render` draws them -- at the call's date (else the session's
/// clock), in the call's locale (else the session's, else `en-US`, as a tool call's). The first ask's are
/// the records' painting, kept for every later one, so a slide painted again is the same; a
/// later ask's matter where its field key differs.
fn feed_options(ask: &FeedAsk<'_>) -> RenderOptions {
    RenderOptions {
        hyperlinks: false,
        edit_marks: true,
        pictures_by_address: true,
        language: Some(ask.locale.map_or("en-US", |l| l.language.as_ref()).to_owned()),
        numbers: ask.locale.cloned().unwrap_or_default(),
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
    fn new(
        deck: &Deck,
        options: &RenderOptions,
        (faces, office): (&FaceMemo, &Arc<OfficeTables>),
    ) -> Result<Painter, ToolError> {
        let templates = deck
            .masters()
            .map_err(failed)?
            .into_iter()
            .chain(deck.layouts().map_err(failed)?);
        Ok(Painter {
            options: options.clone(),
            fonts: SlideFonts::of_faces(&faces.resolver(deck, office), office),
            sheets: templates.map(|t| (t.part, t.key)).collect(),
        })
    }

    /// Slide `entry` of `deck` as the feed writes it: its frame, its background (`bg`) and
    /// each top-level member by its address, in drawing order.
    fn page(&self, deck: &Deck, entry: &SlideEntry) -> Result<FeedPage, ToolError> {
        let drawn = render_slide(deck, entry, &self.fonts, &self.options).map_err(failed)?;
        let parts = drawn.map(|d| d.parts).unwrap_or_default();
        // the page render draws the slide on: its size in whole points, halves up, as
        // PowerPoint pages it (decision slide-page-whole-points-2026-12-10)
        let (width, height) = page_px(deck.size());
        let points = |px: f64| format!("{}pt", drawing_num(px * 0.75));
        #[allow(clippy::cast_possible_truncation)]
        let px = |px: f64| px.round() as i64;
        let frame = FeedFrame {
            width: points(width),
            height: points(height),
            width_px: px(width),
            height_px: px(height),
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
fn changed_slides(before: &Deck, now: &Deck, changed: &HashSet<String>) -> BTreeSet<u32> {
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
        if reach.changed(now, &entry.part, changed) {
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
