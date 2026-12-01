//! Owns: an SVG with its root's size restated in pixels for a rasteriser (ooxml-common's
//! `svgimage.with_pixel_size`, ported): the size PowerPoint draws an SVG at before
//! stretching it ([`pixel_size`]: px, pt, pc, in, cm, mm or a bare number at 96 to the inch;
//! `em` and `ex` of the root's font size, 12 px when it states none; a percentage or no
//! length: the `viewBox`'s size, else 500 px), written into the root's start tag in place,
//! with a `viewBox` of that size where it has none. resvg draws nothing for a root whose size
//! has another unit than px.
//!
//! Must not: change anything but those attributes of the root's start tag; read past it.

use super::{number, SVG_NS};

/// A root's `font-size` when it states none, px.
const DEFAULT_FONT_SIZE: f64 = 12.0;
/// The side of a root with no `viewBox` and no readable length, px; a percentage is of it.
const DEFAULT_SIDE: f64 = 500.0;

/// Pixels per unit, 96 to the inch.
fn per_unit(unit: &str) -> Option<f64> {
    Some(match unit {
        "" | "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        _ => return None,
    })
}

/// A length's value: pixels, or a percentage.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Length {
    Px(f64),
    Percent(f64),
}

/// A root's `width` or `height` as PowerPoint reads it (no spaces; the units as written).
fn length(value: Option<&str>, font_size: f64) -> Option<Length> {
    let (n, unit) = number(value?, true)?;
    Some(match unit {
        "%" => Length::Percent(n),
        "em" => Length::Px(n * font_size),
        "ex" => Length::Px(n * font_size / 2.0),
        unit => Length::Px(n * per_unit(unit)?),
    })
}

/// The `font-size` a `style` states first: its declaration's value.
fn style_font_size(style: &str) -> Option<&str> {
    style.split(';').find_map(|declaration| {
        let value = declaration
            .trim_start()
            .strip_prefix("font-size")?
            .trim_start()
            .strip_prefix(':')?
            .trim();
        let value = match value.find('!') {
            Some(at) if value.get(at..).map(str::trim_end) == Some("!important") => value.get(..at)?.trim_end(),
            Some(_) => return None,
            None => value,
        };
        (!value.is_empty()).then_some(value)
    })
}

/// The root's own font size in px, where it states an absolute one.
fn font_size(attribute: &dyn Fn(&str) -> Option<String>) -> f64 {
    let stated = attribute("style")
        .filter(|s| !s.is_empty())
        .and_then(|style| style_font_size(&style).map(str::to_owned))
        .or_else(|| attribute("font-size"));
    stated
        .and_then(|text| {
            let (n, unit) = number(text.trim(), true)?;
            let size = n * per_unit(unit)?;
            (size > 0.0).then_some(size)
        })
        .unwrap_or(DEFAULT_FONT_SIZE)
}

/// A stated `viewBox`'s four numbers; `Err` where it is stated but unusable.
fn view_box(value: Option<&str>) -> Result<Option<[f64; 4]>, ()> {
    let Some(value) = value else { return Ok(None) };
    let parts: Vec<f64> = value
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|p| !p.is_empty())
        .map(|p| {
            number(p, true)
                .filter(|(_, rest)| rest.is_empty())
                .map(|(n, _)| n)
                .ok_or(())
        })
        .collect::<Result<_, _>>()?;
    let box_: [f64; 4] = parts.try_into().map_err(|_| ())?;
    if box_[2] <= 0.0 || box_[3] <= 0.0 {
        return Err(());
    }
    Ok(Some(box_))
}

/// The size PowerPoint draws an SVG at before stretching it to its frame, px; `None` for a
/// size of zero or below, or an unusable `viewBox`.
fn pixel_size(attribute: &dyn Fn(&str) -> Option<String>) -> Option<(f64, f64)> {
    let box_ = view_box(attribute("viewBox").as_deref()).ok()?;
    let size = font_size(attribute);
    let width = length(attribute("width").as_deref(), size);
    let height = length(attribute("height").as_deref(), size);
    if [width, height]
        .iter()
        .any(|s| matches!(s, Some(Length::Px(n)) if *n <= 0.0))
    {
        return None;
    }
    let px = |s: Option<Length>| match s {
        Some(Length::Px(n)) => Some(n),
        _ => None,
    };
    if let Some(b) = box_ {
        return Some(match (px(width), px(height)) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w * b[3] / b[2]),
            (None, Some(h)) => (h * b[2] / b[3], h),
            (None, None) => (b[2], b[3]),
        });
    }
    let side = |s: Option<Length>| match s {
        None => Some(DEFAULT_SIDE),
        Some(Length::Px(n)) => Some(n),
        Some(Length::Percent(p)) if p > 0.0 => Some(DEFAULT_SIDE * p / 100.0),
        Some(Length::Percent(_)) => None,
    };
    Some((side(width)?, side(height)?))
}

/// A number as written into the root: six decimals at most, no trailing zeros.
fn written(value: f64) -> String {
    let text = format!("{value:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// Where the root's start tag begins: past the declaration, comments and processing
/// instructions; `None` at a document type or anything else.
fn root_start(text: &str) -> Option<usize> {
    let mut at = 0;
    loop {
        at += text.get(at..)?.len() - text.get(at..)?.trim_start().len();
        let rest = text.get(at..)?;
        if rest.starts_with("<?") {
            at += rest.find("?>")? + 2;
        } else if rest.starts_with("<!--") {
            at += rest.find("-->")? + 3;
        } else if rest.starts_with('<') && rest.get(1..2).is_some_and(|c| c != "!" && c != "/") {
            return Some(at);
        } else {
            return None;
        }
    }
}

/// The index past the `>` closing the start tag at `start`.
fn start_tag_end(text: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    for (at, c) in text.get(start + 1..)?.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(start + 1 + at + 1),
            _ => {}
        }
    }
    None
}

/// One attribute at the start of `text` (`\s*name\s*=\s*"value"`): its length, its name,
/// and where its value starts.
fn attribute_at(text: &str) -> Option<(usize, &str, usize)> {
    let lead = text.len() - text.trim_start().len();
    let rest = text.get(lead..)?;
    let name_len = rest.find(|c: char| c.is_whitespace() || matches!(c, '=' | '/' | '>'))?;
    if name_len == 0 {
        return None;
    }
    let mut at = lead + name_len;
    at += text.get(at..)?.len() - text.get(at..)?.trim_start().len();
    if !text.get(at..)?.starts_with('=') {
        return None;
    }
    at += 1;
    at += text.get(at..)?.len() - text.get(at..)?.trim_start().len();
    let value_at = at;
    let quote = text.get(at..)?.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let close = text.get(at + 1..)?.find(quote)?;
    Some((at + 1 + close + 1, text.get(lead..lead + name_len)?, value_at))
}

/// `data`, an SVG, with its root's `width` and `height` restated in pixels as PowerPoint reads
/// them and a `viewBox` of that size where it has none; `None` where it is left alone: not
/// UTF-8, too large, not an `svg` root, no usable size, or already so.
#[must_use]
pub fn with_pixel_size(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() > REWRITE_LIMIT_BYTES {
        return None;
    }
    let (text, reencoded, declaration) = utf8_text(data)?;
    let tree = ooxml_xml::parse(text.as_bytes(), &ooxml_xml::Limits::default()).ok()?;
    let root = tree.root();
    if root.name().local() != "svg" || !matches!(root.name().namespace(), None | Some(SVG_NS)) {
        return None;
    }
    let attribute = |name: &str| root.attribute(None, name).map(str::to_owned);
    let (width, height) = pixel_size(&attribute)?;
    let stated_box = view_box(attribute("viewBox").as_deref()).ok()?;
    let mut stated: Vec<(&str, String)> = vec![("width", written(width)), ("height", written(height))];
    if stated_box.is_none() {
        let side = |n: &str| {
            stated
                .iter()
                .find(|(k, _)| *k == n)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let box_ = format!("0 0 {} {}", side("width"), side("height"));
        stated.push(("viewBox", box_));
    }
    let px = |name: &str| {
        attribute(name).and_then(|v| match number(&v, true) {
            Some((n, "" | "px")) => Some(n),
            _ => None,
        })
    };
    if !reencoded && stated_box.is_some() && px("width") == Some(width) && px("height") == Some(height) {
        return None;
    }
    let start = root_start(text)?;
    let end = start_tag_end(text, start)?;
    let rebuilt = restated(text.get(start..end)?, stated)?;
    let mut out = Vec::with_capacity(text.len() + 64);
    let before = text.get(..start)?;
    match (reencoded, declaration) {
        (true, Some(end)) => {
            out.extend_from_slice(b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
            out.extend_from_slice(before.get(end + 2..)?.as_bytes());
        }
        _ => out.extend_from_slice(before.as_bytes()),
    }
    out.extend_from_slice(rebuilt.as_bytes());
    out.extend_from_slice(text.get(end..)?.as_bytes());
    Some(out)
}

/// `data` as UTF-8 text (after a byte-order mark, which makes it re-encoded), with where its
/// declaration ends; `None` for any other encoding.
fn utf8_text(data: &[u8]) -> Option<(&str, bool, Option<usize>)> {
    let (text, reencoded) = match data.strip_prefix(b"\xEF\xBB\xBF") {
        Some(rest) => (std::str::from_utf8(rest).ok()?, true),
        None => (std::str::from_utf8(data).ok()?, false),
    };
    let declaration = text.starts_with("<?xml").then(|| text.find("?>")).flatten();
    if let Some(end) = declaration {
        let head = text.get(..end)?;
        if let Some(at) = head.find("encoding") {
            let named = head.get(at + 8..)?.trim_start().strip_prefix('=')?.trim_start();
            let name = named.get(1..)?.split(['"', '\'']).next()?.to_ascii_lowercase();
            if !matches!(name.as_str(), "utf-8" | "utf8" | "utf_8" | "u8") {
                return None;
            }
        }
    }
    Some((text, reencoded, declaration))
}

/// The root's start tag `tag` with each of `stated` written in place, those it lacked at its
/// end; an attribute ooxml-common's pattern does not read is dropped as there.
fn restated(tag: &str, mut stated: Vec<(&str, String)>) -> Option<String> {
    let closing = if tag.ends_with("/>") { "/>" } else { ">" };
    let body = tag.get(1..tag.len() - closing.len())?;
    let name_end = body
        .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
        .unwrap_or(body.len());
    let mut rebuilt = format!("<{}", body.get(..name_end)?);
    let mut at = name_end;
    while at < body.len() {
        let Some((len, name, value_at)) = attribute_at(body.get(at..)?) else {
            at += body.get(at..)?.chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let whole = body.get(at..at + len)?;
        match stated.iter().position(|(k, _)| *k == name) {
            Some(found) => {
                let (_, value) = stated.remove(found);
                rebuilt.push_str(whole.get(..value_at)?);
                rebuilt.push_str(&format!("\"{value}\""));
            }
            None => rebuilt.push_str(whole),
        }
        at += len;
    }
    for (name, value) in stated {
        rebuilt.push_str(&format!(" {name}=\"{value}\""));
    }
    rebuilt.push_str(closing);
    Some(rebuilt)
}

/// The largest SVG rewritten, bytes.
const REWRITE_LIMIT_BYTES: usize = super::REWRITE_LIMIT;
