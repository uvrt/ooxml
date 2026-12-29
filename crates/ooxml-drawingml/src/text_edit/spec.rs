//! Owns: a text spec written over old text ([`specified`]): what its runs and paragraphs state
//! ([`SpecParagraph`]), and this rule for what they leave out. A read that gives a text to send back
//! relies on it.
//!
//! What a run leaves out it takes of the old paragraph whose place it takes, else the place gives it:
//! - size, font, colour: what all text there has. Where every part of it has one of its own that is
//!   it, or where those differ its plain text's (`look::plain`).
//! - bold, italic, underline, link: the same, if no run of the spec states it; a link only if it is
//!   one.
//! - struck through, raised, capitals, letter spacing, language, and whatever else a run has no word
//!   for: the same, but words that stay keep their own. A symbol that stays keeps its face, and
//!   words that all stay a link within the deck, which a spec cannot state.
//! - a line break has the format of the run it is in (its size shows on a line without text).
//!
//! What a paragraph leaves out:
//! - level, bullet and its indents, alignment, line spacing, space before and after, if no paragraph
//!   of the spec states it: what all old paragraphs of that one's kind have (its level, bullet and
//!   plain look), the commonest; else the place gives it. The space before the first and after the
//!   last is not counted: nobody sees it. An alignment stays also where another paragraph states
//!   one: what centres the text of a shape is on its paragraphs alone.
//! - tabs, direction, and whatever else it has no word for: that paragraph's.
//!
//! So a text sent back with every property of its own stated is as it was: what a read leaves out,
//! some of the text did not have. A stated bullet of the sort the paragraph has keeps that one.
//!
//! Must not: relate a link, or work out how far a bullet hangs (the caller does).

use super::look::{is_unseen, Look, LINK};
use super::stated::within_deck;
use super::{a_child, blank_with, is_a, make_break, make_run, places, Inline, Made, Origin, Told, LINE_BREAK};
use crate::text_format::{format_paragraph, format_run, replace_choice, BULLETS};
use crate::text_format::{BulletFormat, ParagraphFormat, RunFormat};
use ooxml_base::difflib::words::{by_words, Tokenizer};
use ooxml_base::difflib::Tag;
use ooxml_base::pystr::py_space;
use ooxml_schema::orders::local::{PARAGRAPH, PARAGRAPH_PROPERTIES, RUN_PROPERTIES};
use ooxml_text::script::is_private_use;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::local;
use ooxml_xml::Element;
use std::sync::Arc;

/// A paragraph of a text spec: what it states.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpecParagraph {
    /// Its runs' texts and its line breaks (`\v` alone), each with its formatting; one empty text
    /// states that of a paragraph without any.
    pub pieces: Vec<(String, RunFormat)>,
    /// Its own formatting.
    pub format: ParagraphFormat,
}

/// The names a paragraph's bullet and what goes with it begin with (`buChar`, `buFont`).
const BULLET: &str = "bu";
/// What a run has a word for.
const WORDED: [&str; 7] = ["b", "i", "u", "sz", "latin", "solidFill", LINK];

/// The properties `new` states somewhere, by name: left out elsewhere they are the place's.
fn said(new: &[SpecParagraph]) -> Vec<&'static str> {
    let runs = |f: fn(&RunFormat) -> bool| new.iter().flat_map(|p| &p.pieces).any(|(_, format)| f(format));
    let lines = |f: fn(&ParagraphFormat) -> bool| new.iter().any(|p| f(&p.format));
    let space = lines(|f| f.space_before.is_some() || f.space_after.is_some());
    let all = [
        ("b", runs(|f| f.bold.is_some())),
        ("i", runs(|f| f.italic.is_some())),
        ("u", runs(|f| f.underline.is_some())),
        (LINK, runs(|f| f.hyperlink.is_some())),
        ("lvl", lines(|f| f.level.is_some())),
        (BULLET, lines(|f| f.bullet.is_some())),
        ("lnSpc", lines(|f| f.line_spacing.is_some())),
        ("spcBef", space),
        ("spcAft", space),
    ];
    all.into_iter()
        .filter(|(_, said)| *said)
        .map(|(name, _)| name)
        .collect()
}

/// The bullet of a paragraph's `properties`, or that it has none (`a:buNone`).
fn bullet(properties: &Element) -> Option<&Arc<Element>> {
    properties.child_elements().find(|e| BULLETS.contains(&local(e)))
}

/// An old paragraph, and what makes it one of a kind: its level, its bullet and the look of its
/// plain text.
type OfKind<'o> = (&'o Arc<Element>, (String, Option<Arc<Element>>, Option<Look>));

fn of_kind(paragraph: &Arc<Element>) -> OfKind<'_> {
    let looks = Inline::read(paragraph).looks();
    let look = looks.plain.and_then(|at| looks.all.get(*looks.of.get(at)?)).cloned();
    let properties = a_child(paragraph, "pPr");
    let level = properties.and_then(|p| p.attribute(None, "lvl")).unwrap_or("0");
    let bullet = properties.and_then(|p| bullet(p)).cloned();
    (paragraph, (level.to_owned(), bullet, look))
}

/// What the old paragraphs of `like`'s kind have of what `own` reads of a paragraph's properties,
/// where each has one of its own: the commonest, the first of those. The one `unseen` counts only
/// where there is no other.
fn usual<T: PartialEq>(
    old: &[OfKind<'_>],
    like: usize,
    unseen: Option<usize>,
    own: impl Fn(&Element) -> Option<T>,
) -> Option<T> {
    let (_, kind) = old.get(like)?;
    let alike = |k: &usize| old.get(*k).is_some_and(|(_, of)| of == kind);
    let mut all: Vec<usize> = (0..old.len()).filter(alike).collect();
    if all.iter().any(|k| Some(*k) != unseen) {
        all.retain(|k| Some(*k) != unseen);
    }
    let own = |k: usize| own(a_child(old.get(k)?.0, "pPr")?);
    let mut values = all.into_iter().map(own).collect::<Option<Vec<T>>>()?;
    let count = |value: &T| values.iter().filter(|v| *v == value).count();
    let most = values.iter().map(count).max()?;
    let at = values.iter().position(|v| count(v) == most)?;
    Some(values.swap_remove(at))
}

/// `paragraph`, like the old one `like`, which was an end and is none now: with the space its kind
/// has there (`name`: `spcBef`, `spcAft`), where it has one.
pub(super) fn spaced(old: &[Arc<Element>], like: usize, name: &str, paragraph: Arc<Element>) -> Arc<Element> {
    let old: Vec<OfKind<'_>> = old.iter().map(of_kind).collect();
    let Some(space) = usual(&old, like, Some(like), |p| a_child(p, name).cloned()) else {
        return paragraph;
    };
    let mut out = Owned::open(&paragraph);
    let named = out.name().clone();
    let properties = out.sub(&named, "pPr", Some(PARAGRAPH));
    replace_choice(properties, &[name], Some(Owned::open(&space)), PARAGRAPH_PROPERTIES);
    Arc::new(out.close())
}

/// `properties` with only those attributes and children whose names `keep` takes.
fn only(properties: &Element, keep: impl Fn(&str) -> bool) -> Owned {
    let mut out = Owned::open(properties);
    for name in properties
        .attributes()
        .iter()
        .map(|a| a.name.local())
        .filter(|n| !keep(n))
    {
        out.remove_attr(name);
    }
    for (at, _) in out.elements().into_iter().rev().filter(|(_, name)| !keep(name)) {
        out.remove(at);
    }
    out
}

/// What a run of `line`'s successor that states nothing is given: of its plain text's properties
/// those every part of it has one of its own of.
fn silent_run(line: &Inline<'_>, said: &[&str]) -> Option<Element> {
    let looks = line.looks();
    let used: Vec<&Look> = looks.used.iter().filter_map(|n| looks.all.get(*n)).collect();
    let one_link = used
        .windows(2)
        .all(|pair| matches!(pair, [a, b] if a.alike_in(LINK, b)));
    let keep = |name: &str| {
        let of_all = used.iter().all(|look| look.states(name));
        is_unseen(name) || (of_all && !said.contains(&name) && name != "sym" && (name != LINK || one_link))
    };
    let run = line.run_at(looks.plain.unwrap_or(0));
    line.properties(run).map(|p| only(p, keep).close())
}

/// `silent` for the words `text`, which are the old ones `from` as far as they stay: where all do,
/// with what a run has no word for of theirs, if it is one, a link within the deck among it; a symbol
/// that stays with its face.
fn staying(line: &Inline<'_>, silent: Option<&Element>, text: &str, from: &[Option<Origin>]) -> Option<Element> {
    let unworded = |p: &Element| only(p, |name| !WORDED.contains(&name) && name != "sym").close();
    let of = |o: &Option<Origin>| o.and_then(|o| line.properties(line.run_at(o.at)));
    let words = || text.chars().zip(from).filter(|(c, _)| !py_space(*c));
    let mut theirs: Vec<Option<Element>> = words().map(|(_, o)| of(o).map(unworded)).collect();
    theirs.dedup();
    let none = Owned::like(line.paragraph.name(), "rPr").close();
    let silent = silent.unwrap_or(&none);
    let (own, mut out) = (unworded(silent), Owned::open(silent));
    if let [Some(theirs)] = theirs.as_slice() {
        if theirs.attributes() != own.attributes() || theirs.children() != own.children() {
            out = only(silent, |name| WORDED.contains(&name));
            for attribute in theirs.attributes() {
                out.set_attr(attribute.name.local(), &attribute.value);
            }
            for child in theirs.child_elements() {
                out.insert_ordered(Some(RUN_PROPERTIES), Owned::open(child));
            }
        }
    }
    let within = |p| a_child(p, LINK).filter(|link| within_deck(link));
    let mut links: Vec<_> = words().map(|(_, o)| of(o).and_then(within)).collect();
    links.dedup();
    if let ([Some(link)], None) = (links.as_slice(), out.place(LINK)) {
        out.insert_ordered(Some(RUN_PROPERTIES), Owned::open(link));
    }
    let symbol = words().find(|(c, _)| is_private_use(*c)).and_then(|(_, o)| of(o));
    if let Some(face) = symbol.and_then(|p| a_child(p, "sym")) {
        out.insert_ordered(Some(RUN_PROPERTIES), Owned::open(face));
    }
    let out = out.close();
    (out != none).then_some(out)
}

/// The properties a paragraph in the place of the old one `like` has before those it states are
/// written; `format` is left without a bullet it has already.
fn silent_paragraph(old: &[OfKind<'_>], like: usize, said: &[&str], format: &mut ParagraphFormat) -> Option<Owned> {
    let (paragraph, _) = old.get(like)?;
    let own = a_child(paragraph, "pPr");
    let mut out = own.map_or_else(|| Owned::like(paragraph.name(), "pPr"), |p| Owned::open(p));
    if format.level.is_none() && said.contains(&"lvl") {
        out.remove_attr("lvl");
    }
    if format.align.is_none() {
        let align = usual(old, like, None, |p| p.attribute(None, "algn").map(str::to_owned));
        match align {
            Some(align) => out.set_attr("algn", &align),
            None => out.remove_attr("algn"),
        }
    }
    let sort = own.and_then(|p| bullet(p)).map(|b| local(b));
    let stays = match format.bullet {
        Some(BulletFormat::None) => sort == Some("buNone"),
        Some(BulletFormat::Char { .. }) => matches!(sort, Some("buChar" | "buBlip")),
        Some(BulletFormat::Number) => sort == Some("buAutoNum"),
        None => !said.contains(&BULLET),
    };
    if stays {
        format.bullet = None;
    } else if matches!(format.bullet, None | Some(BulletFormat::None)) {
        // the old bullet goes, and what it hung by with it
        for (at, _) in out
            .elements()
            .into_iter()
            .rev()
            .filter(|(_, name)| name.starts_with(BULLET))
        {
            out.remove(at);
        }
        if sort.is_some_and(|sort| sort != "buNone") {
            out.remove_attr("marL");
            out.remove_attr("indent");
        }
    }
    for (name, unseen) in [
        ("lnSpc", None),
        ("spcBef", Some(0)),
        ("spcAft", old.len().checked_sub(1)),
    ] {
        let space = usual(old, like, unseen, |p| a_child(p, name).cloned());
        let space = space.filter(|_| !said.contains(&name)).map(|e| Owned::open(&e));
        replace_choice(&mut out, &[name], space, PARAGRAPH_PROPERTIES);
    }
    Some(out)
}

/// The paragraphs `new` over the paragraphs `old`, whose texts are `texts`; those given a character
/// bullet are added to `bullets`.
pub(super) fn specified(
    old: &[Arc<Element>],
    texts: &[String],
    new: &[SpecParagraph],
    bullets: &mut Vec<usize>,
) -> (Vec<Made>, Vec<Told>) {
    let (said, kinds): (_, Vec<OfKind<'_>>) = (said(new), old.iter().map(of_kind).collect());
    let text = |p: &SpecParagraph| p.pieces.iter().map(|(text, _)| text.as_str()).collect::<String>();
    let lines: Vec<String> = new.iter().map(text).collect();
    let (mut made, mut told, mut bulleted) = (Vec::new(), Vec::new(), Vec::new());
    for (k, (place, paragraph)) in places(texts, &lines).into_iter().zip(new).enumerate() {
        let Some(like) = old.get(place.like) else { continue };
        let mut format = paragraph.format.clone();
        let properties = silent_paragraph(&kinds, place.like, &said, &mut format);
        let properties = properties.map(Owned::close);
        let own = properties.as_ref().and_then(bullet).filter(|b| local(b) != "buNone");
        if own.is_some() && paragraph.format.bullet.is_none() {
            bulleted.push(k);
        }
        if matches!(format.bullet, Some(BulletFormat::Char { .. })) {
            bullets.push(k);
        }
        let mut out = Owned::open(&runs(like, &paragraph.pieces, &said, &mut told));
        if let Some(at) = out.place("pPr") {
            out.remove(at);
        }
        if let Some(own) = properties.filter(|p| !p.attributes().is_empty() || !p.children().is_empty()) {
            out.insert(0, Owned::open(&own));
        }
        format_paragraph(&mut out, &format);
        made.push((place, Arc::new(out.close())));
    }
    let shown = lines.iter().filter(|line| !line.trim().is_empty()).count();
    if !bulleted.is_empty() && bulleted.len() < shown {
        told.push(Told::Bulleted(bulleted));
    }
    (made, told)
}

/// `like` with the runs and breaks `pieces` for its text.
fn runs(like: &Element, pieces: &[(String, RunFormat)], said: &[&str], told: &mut Vec<Told>) -> Element {
    let line = Inline::read(like);
    let silent = silent_run(&line, said);
    let new: Vec<char> = pieces.iter().flat_map(|(text, _)| text.chars()).collect();
    if new.is_empty() {
        // (what a run would look like, on the end)
        let mut run = Owned::open(&make_run(like, "", silent.as_ref()));
        pieces.iter().for_each(|(_, format)| format_run(&mut run, format));
        return blank_with(like, a_child(&run.close(), "rPr").map(|p| &**p));
    }
    let mut origins: Vec<Option<Origin>> = vec![None; new.len()];
    for op in by_words(&line.chars, &new, Tokenizer::ByScript) {
        let stay = (op.i1..op.i2).filter(|_| op.tag == Tag::Equal);
        for (at, origin) in stay.zip(origins.get_mut(op.j1..op.j2).unwrap_or_default()) {
            *origin = Some(Origin { at, kept: true });
        }
    }
    let (mut built, mut linked, mut at) = (Vec::new(), None, 0);
    for (text, format) in pieces {
        let end = at + text.chars().count();
        let from = origins.get(at..end).unwrap_or_default();
        let properties = staying(&line, silent.as_ref(), text, from);
        let field = line.items.iter().find(|item| {
            let kept = from.iter().map(|o| o.map(|o| o.at));
            is_a(item.element, "fld") && kept.eq(item.at.clone().map(Some))
        });
        let element = match field {
            Some(field) => Element::clone(field.element),
            None if text.chars().eq([LINE_BREAK]) => make_break(like, properties.as_ref()),
            None => make_run(like, text, properties.as_ref()),
        };
        let link = properties.as_ref().and_then(|p| a_child(p, LINK));
        let words = text.trim().to_owned();
        if link.is_some() && format.hyperlink.is_none() && from.contains(&None) && !words.is_empty() {
            linked = linked.or(Some(Told::Linked(words)));
        }
        let mut element = Owned::open(&element);
        format_run(&mut element, format);
        built.push((at, element.close()));
        at = end;
    }
    told.extend(linked);
    line.assembled(built, &origins)
}
