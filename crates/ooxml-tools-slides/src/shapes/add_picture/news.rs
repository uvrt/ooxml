//! Owns: what placed pictures say that `ppt_add_picture`'s call does not: of one ([`placed`]), and
//! of each of `items` ([`each`]).
//!
//! Must not: read the deck (the tool hands over its answer).

use super::items::LISTED;
use crate::args::{AddPicture, AddPictureItem, Bounds};
use ooxml_tools::news::News;
use ooxml_tools::Done;
use serde_json::{Map, Value};

/// The picture `created` (none: a target's), the call's data `answer`.
pub(super) fn placed(args: &AddPicture, created: &[String], answer: &Value) -> News {
    News {
        data: unlike(args.box_.as_ref(), answer),
        ..News::made(created)
    }
}

/// The pictures `done` made of `items`, with what the call `answers` of each: an entry, by its place in
/// the call, for each that has something to tell. The tile and the icon of a group are told where
/// `done` offers no ref to them (`$go_tile`, `$go_icon`).
pub(super) fn each(items: &[AddPictureItem], done: &Done, answers: &[Value]) -> News {
    let mut told = Vec::new();
    for (index, (item, answer)) in items.iter().zip(answers).enumerate() {
        let named = |id: &Value| done.offered.iter().any(|(_, address)| *id == **address);
        let mut entry = Map::new();
        entry.insert("item".into(), Value::from(index));
        for member in ["tile", "icon"] {
            let id = answer.get(member).filter(|id| !named(id));
            entry.extend(id.map(|id| (member.to_owned(), id.clone())));
        }
        entry.append(&mut unlike(item.box_.as_ref(), answer));
        if entry.len() > 1 {
            told.push(Value::Object(entry));
        }
    }
    let left_out = told.len().saturating_sub(LISTED);
    told.truncate(LISTED);
    News::made(&done.created)
        .with("items", told)
        .with("items_left_out", (left_out > 0).then_some(left_out))
}

/// Of the picture `answer` says: its box, unless it is the one `sent`; and the image's own size
/// where the box has other proportions, so it is stretched or cropped.
fn unlike(sent: Option<&Bounds>, answer: &Value) -> Map<String, Value> {
    let number = |at: &str| answer.pointer(at).and_then(Value::as_f64);
    let as_sent = sent.is_some_and(|b| {
        [("/box/x", b.x), ("/box/y", b.y), ("/box/w", b.w), ("/box/h", b.h)]
            .into_iter()
            .all(|(at, sent)| number(at).is_some_and(|is| (is - sent).abs() <= 0.01))
    });
    let of = |w: &str, h: &str| number(w).zip(number(h)).filter(|(_, h)| *h > 0.0).map(|(w, h)| w / h);
    let shown = of("/box/w", "/box/h").zip(of("/native_px/0", "/native_px/1"));
    let stretched = shown.is_some_and(|(shown, own)| (shown / own - 1.0).abs() > 0.01);
    let told = [("box", !as_sent), ("native_px", stretched)];
    let fields: Vec<&str> = told.iter().filter(|(_, tell)| *tell).map(|(field, _)| *field).collect();
    News::default().of(answer, &fields).data
}
