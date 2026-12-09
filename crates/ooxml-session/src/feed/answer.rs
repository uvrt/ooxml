//! Owns: a changes-feed answer, format-neutral (phase 3 changes-feed design, section 2):
//! what changed after a `since` ([`Changes`]: the parts, the blocks, and with pages each
//! changed page's groups -- sent whole where their content changed, by offset where they only
//! moved, by id where removed -- its order where it changed and the page list where it
//! changed; a deck's page names its slide beside it), a `since` read as a seq of this
//! session's ([`since_seq`]; a deck's token also names its field key, [`since_key`]), one
//! page's change from its records ([`page_change`]), and the answer in its wire shape
//! ([`wire`]: `{version, state, session, token, since, full, behind?, parts, blocks:
//! {changed, came, gone}, pages?: {list?: [{width, height, width_px, height_px, slide?}],
//! changed: [{page, slide?, order?, groups: {id: {dy, svg}}, moved: {id: dy}, removed,
//! defs: {id: markup}, pictures}]}}`), each picture by its content address, its bytes beside the changes, once.
//!
//! Must not: lay out, paint or keep records (the format's feed does).

use super::{BlockChanges, FeedAnswer, FeedBytes, PageSince};
use ooxml_scene::feed::{FeedFrame, FeedPage, FeedPicture};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

/// One group sent whole: its id, its offset and its content in its own coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupSvg {
    /// Its id.
    pub id: String,
    /// Its offset (`translate(0,dy)`).
    pub dy: i64,
    /// Its content.
    pub svg: String,
}

/// What changed on one page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageChange {
    /// The 1-based page.
    pub page: usize,
    /// A deck's slide, by its `sldId` (`None` for a document's page).
    pub slide: Option<u32>,
    /// Its groups' ids in drawing order, where that changed.
    pub order: Option<Vec<String>>,
    /// The groups whose content changed or that came.
    pub groups: Vec<GroupSvg>,
    /// The groups only moved: id and offset.
    pub moved: Vec<(String, i64)>,
    /// The groups removed.
    pub removed: Vec<String>,
    /// The resources of the groups sent whole, by group id (none where a group has none).
    pub defs: Vec<(String, String)>,
    /// The pictures the groups sent whole draw that were not drawn at `since`.
    pub pictures: Vec<FeedPicture>,
}

/// The pages of a [`Changes`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageChanges {
    /// Every page's frame, in order, where the list (its count or a page's size) changed.
    pub list: Option<Vec<FeedFrame>>,
    /// A deck's: each slide's `sldId`, in the list's order, where the list is given (empty
    /// for a document's pages).
    pub slides: Vec<u32>,
    /// The pages that changed, in order.
    pub changed: Vec<PageChange>,
}

/// What a format's changes feed answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes {
    /// The version answered: the store's seq.
    pub version: u64,
    /// Its state number.
    pub state: u64,
    /// The session's nonce: a `since` of another session's is stale.
    pub session: String,
    /// What the next call's `since` is: `<session>-<version>` (a deck's drawing adds the
    /// field key it was made under, `~<hash>`).
    pub token: String,
    /// The `since` given.
    pub since: Option<String>,
    /// Everything is sent: no `since`, or one the feed cannot answer exactly (another
    /// session's, below its floor, past the head).
    pub full: bool,
    /// The head's seq, where the answer is of an earlier version (the feed was being
    /// advanced by another caller).
    pub behind: Option<u64>,
    /// The parts changed after `since` (every part, where full).
    pub parts: Vec<String>,
    /// The blocks changed after `since` (none listed where full).
    pub blocks: BlockChanges,
    /// The pages, where asked.
    pub pages: Option<PageChanges>,
}

/// `since` read: the seq of a token of this session's, `None` for another's or none (a
/// deck's field key, `~<hash>`, set aside: [`since_key`]).
pub fn since_seq(since: &str, nonce: &str) -> Option<u64> {
    let (session, seq) = since_key(since).0.rsplit_once('-')?;
    (session == nonce).then(|| seq.parse().ok()).flatten()
}

/// A token split: its `<nonce>-<seq>`, and the field key a deck's drawing it names was made
/// under (`~<hash>`; `None` where it states none, as a document's or an older deck's token).
pub fn since_key(since: &str) -> (&str, Option<&str>) {
    match since.split_once('~') {
        Some((token, key)) => (token, Some(key)),
        None => (since, None),
    }
}

/// One page's change: the groups `found` names, from `written`.
pub fn page_change<K>(
    found: &PageSince<K>,
    written: &FeedPage,
    pictures: &HashMap<String, u64>,
    since: Option<u64>,
) -> PageChange {
    let wanted: HashSet<&str> = found.groups.iter().map(String::as_str).collect();
    let mut change = PageChange {
        page: found.page + 1,
        slide: None,
        order: found.order.clone(),
        groups: Vec::new(),
        moved: found.moved.clone(),
        removed: found.removed.clone(),
        defs: Vec::new(),
        pictures: Vec::new(),
    };
    let mut seen = HashSet::new();
    for g in written.groups.iter().filter(|g| wanted.contains(g.id.as_str())) {
        change.groups.push(GroupSvg {
            id: g.id.clone(),
            dy: g.dy,
            svg: g.content.clone(),
        });
        if !g.defs.is_empty() {
            change.defs.push((g.id.clone(), g.defs.clone()));
        }
        for picture in &g.pictures {
            let new = since.is_none_or(|s| pictures.get(&picture.hash).is_none_or(|at| *at > s));
            if new && seen.insert(picture.hash.clone()) {
                change.pictures.push(picture.clone());
            }
        }
    }
    change
}

/// The changes in their wire shape, the pictures beside them.
pub fn wire(found: &Changes) -> FeedAnswer {
    let mut changes = Map::new();
    changes.insert("version".into(), Value::from(found.version));
    changes.insert("state".into(), Value::from(found.state));
    changes.insert("session".into(), Value::from(found.session.as_str()));
    changes.insert("token".into(), Value::from(found.token.as_str()));
    changes.insert("since".into(), found.since.as_deref().map_or(Value::Null, Value::from));
    changes.insert("full".into(), Value::from(found.full));
    if let Some(head) = found.behind {
        changes.insert("behind".into(), Value::from(head));
    }
    changes.insert("parts".into(), json!(found.parts));
    changes.insert(
        "blocks".into(),
        json!({"changed": found.blocks.changed, "came": found.blocks.came, "gone": found.blocks.gone}),
    );
    let mut pictures = Vec::new();
    if let Some(pages) = &found.pages {
        let mut out = Map::new();
        if let Some(list) = &pages.list {
            let frames: Vec<Value> = list
                .iter()
                .enumerate()
                .map(|(n, f)| {
                    let mut frame =
                        json!({"width": f.width, "height": f.height, "width_px": f.width_px, "height_px": f.height_px});
                    if let (Some(slide), Value::Object(frame)) = (pages.slides.get(n), &mut frame) {
                        frame.insert("slide".into(), Value::from(*slide));
                    }
                    frame
                })
                .collect();
            out.insert("list".into(), Value::Array(frames));
        }
        let changed: Vec<Value> = pages.changed.iter().map(|p| page(p, &mut pictures)).collect();
        out.insert("changed".into(), Value::Array(changed));
        changes.insert("pages".into(), Value::Object(out));
    }
    FeedAnswer { changes, pictures }
}

/// One page's change in its wire shape; its new pictures' bytes added to `pictures`, once.
fn page(change: &PageChange, pictures: &mut Vec<FeedBytes>) -> Value {
    let mut out = Map::new();
    out.insert("page".into(), Value::from(change.page));
    if let Some(slide) = change.slide {
        out.insert("slide".into(), Value::from(slide));
    }
    if let Some(order) = &change.order {
        out.insert("order".into(), json!(order));
    }
    let groups: Map<String, Value> = change
        .groups
        .iter()
        .map(|g| (g.id.clone(), json!({"dy": g.dy, "svg": g.svg})))
        .collect();
    out.insert("groups".into(), Value::Object(groups));
    let moved: Map<String, Value> = change
        .moved
        .iter()
        .map(|(id, dy)| (id.clone(), Value::from(*dy)))
        .collect();
    out.insert("moved".into(), Value::Object(moved));
    out.insert("removed".into(), json!(change.removed));
    let defs: Map<String, Value> = change
        .defs
        .iter()
        .map(|(id, d)| (id.clone(), Value::from(d.as_str())))
        .collect();
    out.insert("defs".into(), Value::Object(defs));
    let hashes: Vec<&str> = change.pictures.iter().map(|p| p.hash.as_str()).collect();
    out.insert("pictures".into(), json!(hashes));
    for p in &change.pictures {
        if !pictures.iter().any(|q| q.hash == p.hash) {
            pictures.push(FeedBytes {
                hash: p.hash.clone(),
                mime: p.mime.clone(),
                bytes: std::sync::Arc::clone(&p.bytes),
            });
        }
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::{since_key, since_seq};

    #[test]
    fn a_token_names_its_session_and_seq() {
        assert_eq!(since_seq("0123456789abcdef-42", "0123456789abcdef"), Some(42));
        assert_eq!(since_seq("fedcba9876543210-42", "0123456789abcdef"), None);
        assert_eq!(since_seq("0123456789abcdef-x", "0123456789abcdef"), None);
        assert_eq!(since_seq("42", "0123456789abcdef"), None);
        assert_eq!(since_seq("0123456789abcdef-42~a1b2c3", "0123456789abcdef"), Some(42));
        assert_eq!(
            since_key("0123456789abcdef-42~a1b2c3"),
            ("0123456789abcdef-42", Some("a1b2c3"))
        );
        assert_eq!(since_key("0123456789abcdef-42"), ("0123456789abcdef-42", None));
    }
}
