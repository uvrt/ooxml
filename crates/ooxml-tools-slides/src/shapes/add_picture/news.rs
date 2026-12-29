//! Owns: what a placed picture says that `ppt_add_picture`'s call does not ([`placed`]).
//!
//! Must not: read the deck (the tool hands over its answer).

use crate::args::AddPicture;
use ooxml_tools::news::News;
use serde_json::Value;

/// The picture `created` (none: a target's), the call's data `answer`: its box, unless it is the
/// one sent; and the image's own size where the box has other proportions, so it is stretched
/// or cropped.
pub(super) fn placed(args: &AddPicture, created: &[String], answer: &Value) -> News {
    let number = |at: &str| answer.pointer(at).and_then(Value::as_f64);
    let mut news = News::made(created);
    let sent = args.box_.as_ref().is_some_and(|b| {
        [("/box/x", b.x), ("/box/y", b.y), ("/box/w", b.w), ("/box/h", b.h)]
            .into_iter()
            .all(|(at, sent)| number(at).is_some_and(|is| (is - sent).abs() <= 0.01))
    });
    if !sent {
        news = news.of(answer, &["box"]);
    }
    let of = |w: &str, h: &str| number(w).zip(number(h)).filter(|(_, h)| *h > 0.0).map(|(w, h)| w / h);
    let shown = of("/box/w", "/box/h").zip(of("/native_px/0", "/native_px/1"));
    if shown.is_some_and(|(shown, own)| (shown / own - 1.0).abs() > 0.01) {
        news = news.of(answer, &["native_px"]);
    }
    news
}
