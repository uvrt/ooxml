//! Owns: a sample's text body formatting laid on a copy's, the copy's text kept, as
//! pptx-agent 0.1.27 follows it (`_follow_body`): the frame (`a:bodyPr`, its autofit's scale
//! the copy's own) and list styles; each paragraph and run taking the formatting of the one at
//! its position where the copy's paragraphs line up with the sample's (as many, each with the
//! same runs, breaks and fields), else that of the sample's first paragraph at its level (a
//! level the sample lacks left as it is and reported), a run keeping what it states unlike
//! the formatting most of the copy's text at that level has (a bold word); a run's language
//! and hyperlinks always the copy's, the sample's hyperlinks never brought (main's ruling
//! `follow-no-stray-rels-2026-12-09`: 0.1 carried their relationships and left them stray). The
//! text's colour is as chosen for the whole body ([`super::colours`]): each run's own, or, where
//! the sample changed it, the sample's, also over one the copy states.
//!
//! Must not: read a deck, or decide which shapes follow.

use super::bring::{Sides, Unbrought};
use super::canon::{canon, Canon, Targets};
use super::colours::Choice;
use super::pair::{replace, Pair, STRUCTURE};
use ooxml_schema::orders::local::{PARAGRAPH, RUN_PROPERTIES, TEXT_BODY};
use ooxml_slides::sample_colours::fill_in;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, children, local};
use ooxml_xml::{Atom, Attribute, Children, Element, Node, QName};
use std::collections::BTreeSet;
use std::sync::Arc;

/// What a paragraph holds as its text: runs, breaks and fields.
const TEXT_ITEMS: [&str; 3] = ["r", "br", "fld"];
/// A run's attributes that belong to its text, not to the design: always the copy's.
const OWN_ATTRIBUTES: [&str; 7] = ["lang", "altLang", "dirty", "err", "smtClean", "smtId", "noProof"];
/// A run's children that belong to its text: always the copy's.
const OWN_CHILDREN: [&str; 2] = ["hlinkClick", "hlinkMouseOver"];

/// The sample's text body `theirs` on the copy's `mine`; `place` says where it is (`cell `),
/// `colour` whose text colour the copy ends with.
///
/// # Errors
/// [`Unbrought`] where the sample's formatting uses a relationship that cannot be carried.
pub(super) fn follow_body(
    pair: &mut Pair<'_, '_>,
    theirs: &Element,
    mine: &mut Owned,
    place: &str,
    colour: Choice,
) -> Result<(), Unbrought> {
    let sides = pair.sides;
    let before = canon(&mine.clone().close(), &sides.copy());
    let old_frame = mine.read_child("bodyPr");
    let frame_before = old_frame.as_deref().map(|f| canon(f, &sides.copy()));
    let scale: Vec<Attribute> = old_frame
        .as_deref()
        .and_then(|f| child(f, "normAutofit"))
        .map(|fit| fit.attributes().to_vec())
        .unwrap_or_default();
    if replace(sides, mine, "bodyPr", child(theirs, "bodyPr"), TEXT_BODY)? {
        // the autofit's scale is the copy's own: its text's
        if let Some(frame) = mine.child("bodyPr") {
            if let Some((at, fit)) = frame.place("normAutofit").and_then(|at| Some((at, frame.read(at)?))) {
                let kept = Element::new(
                    Arc::clone(fit.name()),
                    fit.namespaces().to_vec(),
                    scale,
                    fit.children().to_vec(),
                );
                frame.remove(at);
                frame.insert(at, Owned::open(&kept));
            }
        }
    }
    if mine.read_child("bodyPr").map(|f| canon(&f, &sides.copy())) != frame_before {
        pair.changed(&format!("{place}text frame"));
    }
    replace(sides, mine, "lstStyle", child(theirs, "lstStyle"), TEXT_BODY)?;
    let sample_paragraphs: Vec<&Element> = children(theirs, "p").collect();
    let places = mine.places("p");
    let copy_paragraphs: Vec<Arc<Element>> = places.iter().filter_map(|at| mine.read(*at)).collect();
    let shape = |ps: &[&Element]| -> Vec<Vec<String>> {
        ps.iter()
            .map(|p| items(p).iter().map(|i| local(i).to_owned()).collect())
            .collect()
    };
    let copies: Vec<&Element> = copy_paragraphs.iter().map(|p| &**p).collect();
    if shape(&sample_paragraphs) == shape(&copies) {
        for (s_par, at) in sample_paragraphs.iter().zip(&places) {
            let Some(paragraph) = mine.at(*at) else { continue };
            paragraph_properties(sides, paragraph, child(s_par, "pPr"), None)?;
            for (s_item, item) in items(s_par).iter().zip(item_places(paragraph)) {
                let own = paragraph.read(item).and_then(|i| child(&i, "rPr").cloned());
                let new = with_own(sides, child(s_item, "rPr"), own.as_ref(), None, colour)?;
                if let Some(item) = paragraph.at(item) {
                    set_run_properties(item, &new);
                }
            }
            end_properties(sides, paragraph, child(s_par, "endParaRPr"), colour)?;
        }
    } else {
        by_level(
            pair,
            &sample_paragraphs,
            (copies.as_slice(), places.as_slice()),
            mine,
            &before,
            place,
            colour,
        )?;
    }
    if rest_changed(&before, &canon(&mine.clone().close(), &sides.copy())) {
        pair.changed(&format!("{place}text format"));
    }
    Ok(())
}

/// The copy's paragraphs, which do not line up with the sample's, each formatted as the
/// sample's first paragraph at its level.
fn by_level(
    pair: &mut Pair<'_, '_>,
    sample_paragraphs: &[&Element],
    (copies, places): (&[&Element], &[usize]),
    mine: &mut Owned,
    before: &Canon,
    place: &str,
    colour: Choice,
) -> Result<(), Unbrought> {
    let mut chosen: Vec<(i64, &Element)> = Vec::new();
    for with_items in [true, false] {
        for s_par in sample_paragraphs {
            let level = level(s_par);
            if (!with_items || !items(s_par).is_empty()) && chosen.iter().all(|(l, _)| *l != level) {
                chosen.push((level, s_par));
            }
        }
    }
    // the copy's most used run formatting, per level
    let usual: Vec<(i64, Option<Element>)> = copies
        .iter()
        .map(|p| level(p))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|l| {
            let all: Vec<&Element> = copies.iter().filter(|p| level(p) == l).flat_map(|p| items(p)).collect();
            (l, dominant(&all))
        })
        .collect();
    let mut missing = BTreeSet::new();
    for (c_par, at) in copies.iter().zip(places) {
        let level = level(c_par);
        let Some((_, s_par)) = chosen.iter().find(|(l, _)| *l == level) else {
            if !items(c_par).is_empty() {
                missing.insert(level);
            }
            continue;
        };
        let end = child(s_par, "endParaRPr");
        let design = dominant(&items(s_par)).or_else(|| end.cloned());
        let base = usual.iter().find(|(l, _)| *l == level).and_then(|(_, b)| b.as_ref());
        let Some(paragraph) = mine.at(*at) else { continue };
        paragraph_properties(pair.sides, paragraph, child(s_par, "pPr"), Some(level))?;
        // (a run coloured unlike most of the copy's text keeps that: `base`)
        let runs = if colour == Choice::Take { Choice::Follow } else { colour };
        for item in item_places(paragraph) {
            let own = paragraph.read(item).and_then(|i| child(&i, "rPr").cloned());
            let new = with_own(pair.sides, design.as_ref(), own.as_ref(), base, runs)?;
            if let Some(item) = paragraph.at(item) {
                set_run_properties(item, &new);
            }
        }
        end_properties(pair.sides, paragraph, end.or(design.as_ref()), colour)?;
    }
    if rest_changed(before, &canon(&mine.clone().close(), &pair.sides.copy())) {
        pair.note(
            None,
            format!(
                "{place}text laid out unlike the sample's ({} paragraph(s), the sample {}): formatting followed by \
                 level",
                copies.len(),
                sample_paragraphs.len()
            ),
        );
    }
    for level in missing {
        pair.not_followed(
            STRUCTURE,
            format!(
                "{place}paragraphs at level {}: the sample has none at that level; their formatting is the copy's",
                level + 1
            ),
        );
    }
    Ok(())
}

/// A paragraph's runs, breaks and fields.
fn items(paragraph: &Element) -> Vec<&Element> {
    paragraph
        .child_elements()
        .map(|c| &**c)
        .filter(|c| TEXT_ITEMS.contains(&local(c)))
        .collect()
}

/// The places of an opened paragraph's runs, breaks and fields.
fn item_places(paragraph: &Owned) -> Vec<usize> {
    paragraph
        .elements()
        .into_iter()
        .filter(|(_, name)| TEXT_ITEMS.contains(&name.as_str()))
        .map(|(at, _)| at)
        .collect()
}

/// A paragraph's level, from 0.
fn level(paragraph: &Element) -> i64 {
    child(paragraph, "pPr")
        .and_then(|p| p.attribute(None, "lvl"))
        .map_or(0, |l| l.trim().parse().unwrap_or(0))
}

/// The run properties most of `items`' text is written with (the first of those weighing
/// most); `None` where there is no text item but breaks, or the most is none.
fn dominant(items: &[&Element]) -> Option<Element> {
    let empty = Targets::default();
    let mut weights: Vec<(Option<Canon>, f64, Option<&Element>)> = Vec::new();
    for item in items.iter().filter(|i| local(i) != "br") {
        let properties = child(item, "rPr");
        let key = properties.map(|p| canon(p, &empty));
        #[allow(clippy::cast_precision_loss, reason = "a run's characters are far below 2^52")]
        let weight = match item.text_content().trim().chars().count() {
            0 => 0.5,
            n => n as f64,
        };
        match weights.iter_mut().find(|(k, _, _)| *k == key) {
            Some(slot) => slot.1 += weight,
            None => weights.push((key, weight, properties)),
        }
    }
    let mut best: Option<&(Option<Canon>, f64, Option<&Element>)> = None;
    for entry in &weights {
        if best.is_none_or(|b| entry.1 > b.1) {
            best = Some(entry);
        }
    }
    best.and_then(|(_, _, p)| p.cloned())
}

/// The paragraph's properties made the sample's `design` (none where it has none), at
/// `level` where given.
fn paragraph_properties(
    sides: &Sides<'_>,
    paragraph: &mut Owned,
    design: Option<&Element>,
    level: Option<i64>,
) -> Result<(), Unbrought> {
    let new = design.map(|d| sides.bring(d)).transpose()?;
    if let Some(at) = paragraph.place("pPr") {
        paragraph.remove(at);
    }
    if let Some(new) = new {
        let mut new = Owned::open(&new);
        match level {
            Some(0) => new.remove_attr("lvl"),
            Some(level) => new.set_attr("lvl", &level.to_string()),
            None => {}
        }
        let at = paragraph.first_after_text();
        paragraph.insert(at, new);
    }
    Ok(())
}

/// The paragraph's end properties made the sample's `design`, the copy's own kept.
fn end_properties(
    sides: &Sides<'_>,
    paragraph: &mut Owned,
    design: Option<&Element>,
    colour: Choice,
) -> Result<(), Unbrought> {
    let old = paragraph.read_child("endParaRPr");
    let Some(design) = design else {
        if colour == Choice::Keep && old.as_deref().and_then(fill_in).is_some() {
            return Ok(());
        }
        if let Some(at) = paragraph.place("endParaRPr") {
            paragraph.remove(at);
        }
        return Ok(());
    };
    let new = with_own(sides, Some(design), old.as_deref(), None, colour)?;
    if let Some(at) = paragraph.place("endParaRPr") {
        paragraph.remove(at);
    }
    let name = renamed(new.name(), "endParaRPr");
    let new = Element::new(
        name,
        new.namespaces().to_vec(),
        new.attributes().to_vec(),
        new.children().to_vec(),
    );
    paragraph.insert_ordered(Some(PARAGRAPH), Owned::open(&new));
    Ok(())
}

/// A run's properties made `item`'s: none where they are empty.
fn set_run_properties(item: &mut Owned, properties: &Element) {
    if let Some(at) = item.place("rPr") {
        item.remove(at);
    }
    if !properties.attributes().is_empty() || !properties.children().is_empty() {
        let at = item.first_after_text();
        item.insert(at, Owned::open(properties));
    }
}

/// `name`'s prefix and namespace with the local name `local`.
fn renamed(name: &QName, local: &str) -> Arc<QName> {
    Arc::new(QName::new(name.prefix(), local, name.namespace()))
}

/// `design` (a sample's run properties, or none) for a copy's run whose properties are
/// `own`: the run's language and hyperlinks stay its own, and -- given the copy's `base`,
/// its most used run properties -- whatever it states unlike that base (a bold word) too; its
/// colour as `colour` chose.
fn with_own(
    sides: &Sides<'_>,
    design: Option<&Element>,
    own: Option<&Element>,
    base: Option<&Element>,
    colour: Choice,
) -> Result<Element, Unbrought> {
    let a = "http://schemas.openxmlformats.org/drawingml/2006/main";
    let empty = Element::new(Arc::new(QName::new(Some("a"), "rPr", Some(a))), vec![], vec![], vec![]);
    // the sample's hyperlinks are dropped before it is brought: their relationships are not
    // carried (main's ruling follow-no-stray-rels-2026-12-09; 0.1 carried them, then dropped
    // the links, leaving the relationships behind)
    let design = match design {
        Some(d) => sides.bring(
            &d.with_children(Children::from_vec(
                d.children()
                    .iter()
                    .filter(|n| !n.as_element().is_some_and(|e| OWN_CHILDREN.contains(&local(e))))
                    .cloned()
                    .collect(),
            )),
        )?,
        None => empty.clone(),
    };
    let name = renamed(design.name(), "rPr");
    let mut attributes = design.attributes().to_vec();
    let kept: Vec<Node> = design
        .children()
        .iter()
        .filter(|n| !n.as_element().is_some_and(|e| OWN_CHILDREN.contains(&local(e))))
        .cloned()
        .collect();
    let mut body = Owned::open(&Element::new(
        Arc::clone(&name),
        design.namespaces().to_vec(),
        vec![],
        kept,
    ));
    for wanted in OWN_ATTRIBUTES {
        attributes.retain(|a| !plain(a, wanted));
        if let Some(value) = own.and_then(|o| o.attribute(None, wanted)) {
            set(
                &mut attributes,
                &Attribute {
                    name: Arc::new(QName::new(None, wanted, None)),
                    value: Atom::from(value),
                },
            );
        }
    }
    for item in own.into_iter().flat_map(|o| o.child_elements()) {
        if OWN_CHILDREN.contains(&local(item)) {
            body.insert_ordered(Some(RUN_PROPERTIES), Owned::open(item));
        }
    }
    if base.is_some() || own.is_some() {
        let mine = own.unwrap_or(&empty);
        let usual = base.unwrap_or(&empty);
        let nothing = Targets::default();
        if canon(mine, &nothing) != canon(usual, &nothing) {
            differences(mine, usual, &mut attributes, &mut body);
        }
    }
    let fill = match colour {
        Choice::Keep => Some(own.and_then(fill_in)),
        Choice::Take => Some(fill_in(&design)),
        Choice::Follow => None,
    };
    if let Some(fill) = fill {
        while let Some(at) = fill_in(&body.clone().close()).and_then(|f| body.place(local(f))) {
            body.remove(at);
        }
        if let Some(fill) = fill {
            body.insert_ordered(Some(RUN_PROPERTIES), Owned::open(fill));
        }
    }
    let closed = body.close();
    Ok(Element::new(
        name,
        closed.namespaces().to_vec(),
        attributes,
        closed.children().to_vec(),
    ))
}

/// What `mine` states unlike `usual`, laid over the new properties.
fn differences(mine: &Element, usual: &Element, attributes: &mut Vec<Attribute>, body: &mut Owned) {
    let mut names: Vec<&Attribute> = mine.attributes().iter().collect();
    for extra in usual.attributes() {
        if names.iter().all(|a| a.name != extra.name) {
            names.push(extra);
        }
    }
    for attribute in names {
        let key = &attribute.name;
        if key.namespace().is_none() && OWN_ATTRIBUTES.contains(&key.local()) {
            continue;
        }
        let value = |e: &Element| e.attribute(key.namespace(), key.local()).map(str::to_owned);
        let (theirs, usual_value) = (value(mine), value(usual));
        if theirs == usual_value {
            continue;
        }
        match theirs {
            None => attributes.retain(|a| a.name != *key),
            Some(v) => set(
                attributes,
                &Attribute {
                    name: Arc::clone(key),
                    value: Atom::from(v.as_str()),
                },
            ),
        }
    }
    let mut kinds: Vec<&str> = Vec::new();
    for e in mine.child_elements().chain(usual.child_elements()) {
        if !OWN_CHILDREN.contains(&local(e)) && !kinds.contains(&local(e)) {
            kinds.push(local(e));
        }
    }
    let nothing = Targets::default();
    for kind in kinds {
        let a: Vec<&Element> = children(mine, kind).collect();
        let b: Vec<&Element> = children(usual, kind).collect();
        if a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| canon(x, &nothing) == canon(y, &nothing)) {
            continue;
        }
        while let Some(at) = body.place(kind) {
            body.remove(at);
        }
        for item in a {
            body.insert_ordered(Some(RUN_PROPERTIES), Owned::open(item));
        }
    }
}

/// Whether `attribute` is the plain (no namespace) `name`.
fn plain(attribute: &Attribute, name: &str) -> bool {
    attribute.name.namespace().is_none() && attribute.name.local() == name
}

/// `attribute` set: in its place where there is one of its name, else last.
fn set(attributes: &mut Vec<Attribute>, attribute: &Attribute) {
    match attributes.iter_mut().find(|a| a.name == attribute.name) {
        Some(slot) => slot.value = attribute.value.clone(),
        None => attributes.push(attribute.clone()),
    }
}

/// Whether two text bodies as compared differ apart from their frame.
fn rest_changed(before: &Canon, after: &Canon) -> bool {
    let rest = |c: &Canon| -> Vec<Canon> { c.children.iter().filter(|c| !c.is("bodyPr")).cloned().collect() };
    rest(before) != rest(after)
}
