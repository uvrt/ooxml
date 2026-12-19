//! Owns: how the model reads an element -- the namespaces its names are matched in
//! ([`Ns`]: one per vocabulary, a transitional URI and, where ISO/IEC 29500 Strict names
//! the vocabulary otherwise, the strict one, so `Ns::W` holds transitional and strict
//! WordprocessingML alike); children and attributes in exactly their namespace (the
//! generated views, `crate::w`, read so), or by **local name** whatever the namespace (the
//! hand-written readers); integers as docx2svg reads them, and
//! WordprocessingML's on/off values.
//!
//! The names the model reads have ids ([`Name`], generated with the views): a name's keys
//! (`ooxml_xml::name_key` of its local name in each of its namespace's URIs) are computed at
//! compile time, so a child that is not the one wanted is passed over with an integer compare
//! ([`child_named`], [`children_named`]), several wanted children are found in one walk
//! ([`pick`]), and a name is told by a table lookup ([`Name::of`]). A key match is always
//! confirmed by comparing the strings: equal keys alone never decide a name. A name without an
//! id is read by the string path ([`child_in`]).
//!
//! Must not: know an element's meaning, or allocate where a borrow does.

use ooxml_base::pystr::py_int;
use ooxml_xml::{name_key, Element, Node, QName};
use std::sync::Arc;

pub use crate::w::{Name, NAMES};

/// Strict's DrawingML placing of a drawing in a document, which holds Word 2010's shapes
/// and groups too in a strict document Word writes.
const STRICT_WP: &str = "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing";

/// A vocabulary's namespace as the Word readers match names in it: its transitional URI,
/// and the URI ISO/IEC 29500 Strict gives it where that differs (a strict document's parts
/// are written in those). A name in either is in the vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ns {
    uri: &'static str,
    strict: Option<&'static str>,
}

impl Ns {
    /// WordprocessingML (`w:`).
    pub const W: Ns = Ns::strict_too(crate::parts::W, "http://purl.oclc.org/ooxml/wordprocessingml/main");
    /// Relationships named from a part (`r:id`, `r:embed`).
    pub const R: Ns = Ns::strict_too(
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
        "http://purl.oclc.org/ooxml/officeDocument/relationships",
    );
    /// DrawingML's placing of a drawing in a document (`wp:`).
    pub const WP: Ns = Ns::strict_too(crate::ids::WP, STRICT_WP);
    /// DrawingML (`a:`).
    pub const A: Ns = Ns::strict_too(
        "http://schemas.openxmlformats.org/drawingml/2006/main",
        "http://purl.oclc.org/ooxml/drawingml/main",
    );
    /// Word 2010's (`w14:`): the same in a strict document.
    pub const W14: Ns = Ns::only(crate::parts::W14);
    /// Word 2010's shapes (`wps:`); a strict document Word writes holds them in strict's
    /// `wp:` (`wp:wsp`, `wp:txbx`: measured, `strict-drawings-word.json`).
    pub const WPS: Ns = Ns::strict_too(
        "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
        STRICT_WP,
    );
    /// Word 2010's groups (`wpg:`); a strict document Word writes holds them in strict's `wp:`
    /// (`wp:wgp`: measured, `strict-drawings-word.json`).
    pub const WPG: Ns = Ns::strict_too(
        "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup",
        STRICT_WP,
    );
    /// VML (`v:`): the same in a strict document.
    pub const VML: Ns = Ns::only("urn:schemas-microsoft-com:vml");
    /// DrawingML's pictures (`pic:`).
    pub const PIC: Ns = Ns::strict_too(
        "http://schemas.openxmlformats.org/drawingml/2006/picture",
        "http://purl.oclc.org/ooxml/drawingml/picture",
    );
    /// DrawingML's charts (`c:`).
    pub const C: Ns = Ns::strict_too(
        "http://schemas.openxmlformats.org/drawingml/2006/chart",
        "http://purl.oclc.org/ooxml/drawingml/chart",
    );
    /// DrawingML's diagrams (`dgm:`, SmartArt).
    pub const DGM: Ns = Ns::strict_too(
        "http://schemas.openxmlformats.org/drawingml/2006/diagram",
        "http://purl.oclc.org/ooxml/drawingml/diagram",
    );

    /// A namespace one URI names, in transitional and strict documents alike.
    #[must_use]
    pub const fn only(uri: &'static str) -> Ns {
        Ns { uri, strict: None }
    }

    /// A namespace `uri` names, and `strict` in a strict document.
    #[must_use]
    pub const fn strict_too(uri: &'static str, strict: &'static str) -> Ns {
        Ns {
            uri,
            strict: Some(strict),
        }
    }

    /// Its transitional URI (what a document written here declares).
    #[must_use]
    pub const fn uri(self) -> &'static str {
        self.uri
    }

    /// Whether `namespace` (a name's) is this one.
    #[must_use]
    pub fn holds(self, namespace: Option<&str>) -> bool {
        namespace.is_some_and(|n| n == self.uri || Some(n) == self.strict)
    }

    /// Whether `element`'s name is `local` in this namespace.
    #[must_use]
    pub fn named(self, element: &Element, local: &str) -> bool {
        element.name().local() == local && self.holds(element.name().namespace())
    }
}

/// A name's keys: in its namespace's transitional URI, and in its strict one (the same key
/// twice where there is none).
const fn keys_of(ns: Ns, local: &str) -> [u32; 2] {
    let uri = name_key(Some(ns.uri), local);
    match ns.strict {
        Some(strict) => [uri, name_key(Some(strict), local)],
        None => [uri, uri],
    }
}

/// Every name's keys, in the order of [`NAMES`].
#[allow(clippy::indexing_slicing)] // `i` stays below the length
const KEYS: [[u32; 2]; NAMES.len()] = {
    let mut out = [[0; 2]; NAMES.len()];
    let mut i = 0;
    while i < NAMES.len() {
        out[i] = keys_of(NAMES[i].0, NAMES[i].1);
        i += 1;
    }
    out
};

/// Slots in [`SLOTS`] (a power of two, at least four times the names' keys).
const SLOT_COUNT: usize = 2048;
/// An empty slot.
const EMPTY: u16 = u16::MAX;

/// The open-addressing table of `entries`' keys: each key's slot (its low bits, then the
/// next free one) holds the entry's place. Equal keys of two entries take two slots.
#[allow(clippy::indexing_slicing)] // places masked to the table, `i` and `k` below their lengths
const fn slots_of<const N: usize>(entries: &[[u32; 2]; N]) -> [u16; SLOT_COUNT] {
    assert!(
        2 * N * 2 <= SLOT_COUNT && N < EMPTY as usize,
        "too many names for the table"
    );
    let mut slots = [EMPTY; SLOT_COUNT];
    let mut i = 0;
    while i < N {
        let mut k = 0;
        while k < 2 {
            let key = entries[i][k];
            if k == 0 || key != entries[i][0] {
                let mut slot = key as usize & (SLOT_COUNT - 1);
                while slots[slot] != EMPTY {
                    slot = (slot + 1) & (SLOT_COUNT - 1);
                }
                #[allow(clippy::cast_possible_truncation)]
                {
                    slots[slot] = i as u16;
                }
            }
            k += 1;
        }
        i += 1;
    }
    slots
}

/// [`Name::of`]'s table.
static SLOTS: [u16; SLOT_COUNT] = slots_of(&KEYS);

/// Whether `name` is `local` in `ns`, given that its key is one of `keys` -- the strings
/// compared; what confirms every key match.
fn confirmed(name: &QName, keys: [u32; 2], ns: Ns, local: &str) -> bool {
    let key = name.key();
    (key == keys[0] || key == keys[1]) && {
        #[cfg(test)]
        counts::confirm();
        name.local() == local && ns.holds(name.namespace())
    }
}

/// The place in `entries` of the entry `name` is, by the table `slots` of their keys.
fn find(slots: &[u16; SLOT_COUNT], keys: &[[u32; 2]], entries: &[(Ns, &str)], name: &QName) -> Option<usize> {
    let key = name.key();
    let mut slot = key as usize & (SLOT_COUNT - 1);
    loop {
        let at = *slots.get(slot)?;
        if at == EMPTY {
            return None;
        }
        let i = usize::from(at);
        if let (Some(&k), Some(&(ns, local))) = (keys.get(i), entries.get(i)) {
            if confirmed(name, k, ns, local) {
                return Some(i);
            }
        }
        slot = (slot + 1) & (SLOT_COUNT - 1);
    }
}

impl Name {
    /// Its namespace, local name and keys (a variant's place in the tables generated with it).
    #[allow(clippy::indexing_slicing)] // `Name::ALL` and `NAMES` are generated alike
    fn entry(self) -> (Ns, &'static str, [u32; 2]) {
        let i = self as usize;
        (NAMES[i].0, NAMES[i].1, KEYS[i])
    }

    /// The name `qname` is, if it has an id (`None` for any other: read it by its strings).
    #[must_use]
    pub fn of(qname: &QName) -> Option<Name> {
        find(&SLOTS, &KEYS, &NAMES, qname).and_then(|i| Name::ALL.get(i).copied())
    }

    /// The name `qname` is, if it has an id and is in its namespace's transitional URI (a
    /// reader that matches WordprocessingML's names in exactly `{W}`); `None` for any other.
    #[must_use]
    pub fn of_transitional(qname: &QName) -> Option<Name> {
        let name = Name::of(qname)?;
        let (ns, _, keys) = name.entry();
        // `of` confirmed the name in one of its URIs: the key tells which, unless both
        // URIs give the one key
        let transitional = match ns.strict {
            None => true,
            Some(_) if keys[0] != keys[1] => qname.key() == keys[0],
            Some(_) => qname.namespace() == Some(ns.uri),
        };
        transitional.then_some(name)
    }

    /// Whether `qname` is this name in its namespace's transitional URI (see
    /// [`Name::of_transitional`]).
    #[must_use]
    pub fn names_transitional(self, qname: &QName) -> bool {
        let (ns, local, keys) = self.entry();
        confirmed(qname, [keys[0]; 2], Ns::only(ns.uri), local)
    }

    /// Its namespace.
    #[must_use]
    pub fn ns(self) -> Ns {
        self.entry().0
    }

    /// Its local name.
    #[must_use]
    pub fn local(self) -> &'static str {
        self.entry().1
    }

    /// Whether `element`'s name is this one.
    #[must_use]
    pub fn is(self, element: &Element) -> bool {
        self.names(element.name())
    }

    /// Whether `qname` is this name.
    #[must_use]
    pub fn names(self, qname: &QName) -> bool {
        let (ns, local, keys) = self.entry();
        confirmed(qname, keys, ns, local)
    }
}

/// The first child element named `name`.
pub fn child_named(element: &Element, name: Name) -> Option<&Element> {
    element.child_elements().find(|e| name.is(e)).map(|e| &**e)
}

/// Every child element named `name`, in order.
pub fn children_named(element: &Element, name: Name) -> impl Iterator<Item = &Element> {
    element.child_elements().filter(move |e| name.is(e)).map(|e| &**e)
}

/// The first child element of each of `names`, found in one walk of `element`'s children
/// (it stops once each has been found): `out[i]` is the first named `names[i]`.
pub fn pick<const N: usize>(element: &Element, names: [Name; N]) -> [Option<&Element>; N] {
    let mut out = [None; N];
    let mut missing = N;
    for child in element.child_elements() {
        if missing == 0 {
            break;
        }
        #[cfg(test)]
        counts::walk();
        for (slot, name) in out.iter_mut().zip(names) {
            if slot.is_none() && name.is(child) {
                *slot = Some(&**child);
                missing -= 1;
            }
        }
    }
    out
}

/// The first child element named `name` in `ns`.
pub fn child_in<'a>(element: &'a Element, ns: Ns, name: &str) -> Option<&'a Element> {
    element.child_elements().find(|e| ns.named(e, name)).map(|e| &**e)
}

/// Every child element named `name` in `ns`, in order.
pub fn children_in<'a>(element: &'a Element, ns: Ns, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
    element
        .child_elements()
        .filter(move |e| ns.named(e, name))
        .map(|e| &**e)
}

/// An attribute named `name` in `ns`, or (`None`) in no namespace -- WordprocessingML's
/// attributes are in its namespace (`w:val`), DrawingML's in none (`cx`).
pub fn attr_in<'a>(element: &'a Element, ns: Option<Ns>, name: &str) -> Option<&'a str> {
    element
        .attributes()
        .iter()
        .find(|a| {
            a.name.local() == name
                && match ns {
                    Some(ns) => ns.holds(a.name.namespace()),
                    None => a.name.namespace().is_none(),
                }
        })
        .map(|a| &*a.value)
}

/// [`attr_in`] read as an integer ([`py_int`]).
pub fn attr_int_in(element: &Element, ns: Option<Ns>, name: &str) -> Option<i64> {
    attr_in(element, ns, name).and_then(py_int)
}

/// [`attr_in`] read as a measure in twips ([`twips`]).
pub fn attr_twips_in(element: &Element, ns: Option<Ns>, name: &str) -> Option<i64> {
    attr_in(element, ns, name).and_then(twips)
}

/// A measure in twips as Word reads one (`ST_TwipsMeasure`, `ST_SignedTwipsMeasure`): an
/// integer ([`py_int`]), a decimal number without a unit ([`decimal`]), or a universal
/// measure ([`universal`]) in twips (a twentieth of a point), as Word 16.106 reads one
/// (measured: `10.05mm` is 569 twips, `12.33pt` 246,
/// `crates/ooxml-oracle/word/observations/strict-word.json`; `-1.5pt` is -10,
/// `strict-sizes-word.json`). `None` for anything else.
#[must_use]
pub fn twips(text: &str) -> Option<i64> {
    py_int(text).or_else(|| decimal(text)).or_else(|| universal(text, 20.0))
}

/// A decimal number without a unit where a measure's integer belongs (`4514.5`, `100.0`,
/// `-855.0`, as some exporters write a grid column, a margin or a size): its number cut
/// toward zero, as Word reads one (measured in every kind of measure the layout reads --
/// grid columns, table indents and margins, row heights, indents, spacing, line pitches,
/// run sizes: `1000.6` is 1000, `1000.5` 1000, `-720.6` -720 (its fraction negative too,
/// unlike a universal measure's), `21.0` 21;
/// `crates/ooxml-oracle/word/observations/decimal-measures-word.json`). Digits on both
/// sides of the point, an optional sign, surrounding white space; `None` for anything else
/// (`1.`, `.5`, `1e2`, `1,5`).
#[must_use]
pub fn decimal(text: &str) -> Option<i64> {
    let s = text.trim_matches(|c: char| c.is_whitespace());
    let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
    let (whole, fraction) = digits.split_once('.')?;
    let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(whole) || !all_digits(fraction) {
        return None;
    }
    whole_units(s.parse::<f64>().ok()?)
}

/// A measure in half-points as Word reads one (`ST_HpsMeasure`, `ST_SignedHpsMeasure`: a
/// run's `w:sz`, `w:szCs`, `w:kern`, `w:position`): an integer ([`py_int`]), a decimal number
/// without a unit ([`decimal`]: `21.6` is 21, measured), or a universal measure
/// ([`universal`]) in half-points, as Word 16.106 reads one (measured: `10.3pt` is
/// 20, `7.2mm` 40, `-3.25mm` -15;
/// `crates/ooxml-oracle/word/observations/strict-sizes-word.json`). `None` for anything else.
#[must_use]
pub fn half_points(text: &str) -> Option<i64> {
    py_int(text).or_else(|| decimal(text)).or_else(|| universal(text, 2.0))
}

/// A measure in EMU as Word reads a DrawingML coordinate (`ST_Coordinate`,
/// `ST_Coordinate32`, and as Word reads them `ST_PositiveCoordinate` too: `a:off`, `a:ext`,
/// `wp:extent`, `wp:effectExtent`, `wp:simplePos`, a text box's insets): an integer
/// ([`py_int`]), or a universal measure ([`Universal`]) in EMU -- the number times the unit's
/// EMU (12,700 a point), as a double, cut toward zero -- as Word 16.106 reads one (measured:
/// `-2.3pt` is -29,209, `1.001in` 915,314, `0.00001in` 9;
/// `crates/ooxml-oracle/word/observations/strict-drawings-word.json`). Unlike
/// WordprocessingML's measures ([`twips`]), a negative number is read as written. Not
/// `wp:posOffset`, an integer: Word refuses a document with a measure there (a repair
/// prompt, measured alike). `None` for anything else.
#[must_use]
pub fn emu(text: &str) -> Option<i64> {
    py_int(text).or_else(|| Universal::of(text)?.emu())
}

/// [`attr_in`] read as a measure in EMU ([`emu`]).
pub fn attr_emu_in(element: &Element, ns: Option<Ns>, name: &str) -> Option<i64> {
    attr_in(element, ns, name).and_then(emu)
}

/// A universal measure, which ISO/IEC 29500 Strict writes (`35.40pt`): a decimal number --
/// an optional `-`, digits, and digits after a point -- and a unit: `pt`, `pc` or `pi` (a
/// pica, 12 points), `in`, `mm` or `cm`. The one rule both readings of one parse it by:
/// WordprocessingML's ([`universal`]) and DrawingML's ([`Universal::emu`]).
struct Universal<'t> {
    negative: bool,
    whole: &'t str,
    fraction: &'t str,
    unit: &'t str,
}

impl<'t> Universal<'t> {
    fn of(text: &'t str) -> Option<Universal<'t>> {
        let unit_at = text.len().checked_sub(2)?;
        let (number, unit) = (text.get(..unit_at)?, text.get(unit_at..)?);
        if !matches!(unit, "pt" | "pc" | "pi" | "in" | "mm" | "cm") {
            return None;
        }
        let (negative, digits) = match number.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, number),
        };
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
        let decimal = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        (decimal(whole) && decimal(fraction)).then_some(Universal {
            negative,
            whole,
            fraction,
            unit,
        })
    }

    /// Points in one of its unit.
    fn points_per_unit(&self) -> f64 {
        match self.unit {
            "pt" => 1.0,
            "pc" | "pi" => 12.0,
            "in" => 72.0,
            "mm" => 72.0 / 25.4,
            _ => 72.0 / 2.54,
        }
    }

    /// EMU in one of its unit (whole numbers: 12,700 a point).
    fn emu_per_unit(&self) -> f64 {
        match self.unit {
            "pt" => 12_700.0,
            "pc" | "pi" => 152_400.0,
            "in" => 914_400.0,
            "mm" => 36_000.0,
            _ => 360_000.0,
        }
    }

    /// Its number as written, signed.
    fn number(&self) -> Option<f64> {
        let magnitude: f64 = format!("{}.{}", self.whole, self.fraction).parse().ok()?;
        Some(if self.negative { -magnitude } else { magnitude })
    }

    /// In EMU as Word reads a DrawingML coordinate ([`emu`]).
    fn emu(&self) -> Option<i64> {
        whole_units(self.number()? * self.emu_per_unit())
    }
}

/// `units` cut toward zero, where it fits.
fn whole_units(units: f64) -> Option<i64> {
    let units = units.trunc();
    #[allow(clippy::cast_possible_truncation)]
    (units.is_finite() && units.abs() < 9.0e15).then_some(units as i64)
}

/// A universal measure ([`Universal`]) in units of which a point holds `per_point`, cut to a
/// whole unit toward zero, as Word 16.106 reads a WordprocessingML measure. Word reads a
/// negative number's fraction as positive: `-2.3pt` is -2 + 0.3 points, and `-0.7pt` is 0.7
/// points (measured, `strict-sizes-word.json`). `None` for anything else.
fn universal(text: &str, per_point: f64) -> Option<i64> {
    let measure = Universal::of(text)?;
    let whole: f64 = measure.whole.parse().ok()?;
    let fraction: f64 = format!("0.{}", measure.fraction).parse().ok()?;
    let value = if measure.negative {
        fraction - whole
    } else {
        whole + fraction
    };
    whole_units(value * measure.points_per_unit() * per_point)
}

/// A run's text scale (`w:w`, `ST_TextScale`) as Word reads one: an integer ([`py_int`]), or
/// a percentage as Word writes it in a strict document (`150%`), its number cut toward zero
/// (`33.5%` is 33) and a negative one read as a 16-bit unsigned number (`-50%` is 65,486), as
/// Word 16.106 reads it (measured: `strict-drawings-word.json`). `None` for anything else.
#[must_use]
pub fn text_scale(text: &str) -> Option<i64> {
    if let Some(n) = py_int(text) {
        return Some(n);
    }
    let number = text.strip_suffix('%')?;
    let (negative, digits) = match number.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, number),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
    let decimal = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !decimal(whole) || !decimal(fraction) {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    Some(if negative { (-whole).rem_euclid(1 << 16) } else { whole })
}

/// [`attr_in`] read as an `ST_OnOff` value: absent is on ([`attr_on`]).
pub fn attr_on_in(element: &Element, ns: Option<Ns>, name: &str) -> bool {
    attr_in(element, ns, name).is_none_or(is_on)
}

/// [`attr_in`] read as a DrawingML boolean ([`attr_flag`]).
pub fn attr_flag_in(element: &Element, ns: Option<Ns>, name: &str) -> Option<bool> {
    attr_in(element, ns, name).map(|v| !matches!(v, "0" | "false" | "off"))
}

/// An element's local name.
pub fn local(element: &Element) -> &str {
    element.name().local()
}

/// Every child element, in order (text, comments and processing instructions skipped).
pub fn elements(element: &Element) -> impl Iterator<Item = &Arc<Element>> {
    element.child_elements()
}

/// Every child element with local name `name`, in order.
pub fn children<'a>(element: &'a Element, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
    element.child_elements().filter(move |e| local(e) == name).map(|e| &**e)
}

/// The first child element with local name `name`.
pub fn child<'a>(element: &'a Element, name: &str) -> Option<&'a Element> {
    element.child_elements().find(|e| local(e) == name).map(|e| &**e)
}

/// An attribute by local name: one without a namespace first, then the first in document
/// order whose local name is `name` (ElementTree's `get` then a scan, as docx2svg reads).
pub fn attr<'a>(element: &'a Element, name: &str) -> Option<&'a str> {
    let attributes = element.attributes();
    attributes
        .iter()
        .find(|a| a.name.namespace().is_none() && a.name.local() == name)
        .or_else(|| attributes.iter().find(|a| a.name.local() == name))
        .map(|a| &*a.value)
}

/// An attribute in exactly namespace `namespace`.
pub fn attr_ns<'a>(element: &'a Element, namespace: &str, name: &str) -> Option<&'a str> {
    element.attribute(Some(namespace), name)
}

/// An integer attribute (docx2svg's `attr_int`): `None` where absent or not an integer.
pub fn attr_int(element: &Element, name: &str) -> Option<i64> {
    attr(element, name).and_then(py_int)
}

/// An `ST_OnOff` attribute (docx2svg's `attr_bool`): absent is on; else on for `1`,
/// `true`, `on` in any case.
pub fn attr_on(element: &Element, name: &str) -> bool {
    attr(element, name).is_none_or(is_on)
}

/// Whether an `ST_OnOff` value is on: `1`, `true` or `on`, in any case.
pub fn is_on(value: &str) -> bool {
    matches!(value.to_lowercase().as_str(), "1" | "true" | "on")
}

/// A DrawingML boolean as docx2svg reads one: `None` where absent, else whether the value
/// is not `0`, `false` or `off` (as written).
pub fn attr_flag(element: &Element, name: &str) -> Option<bool> {
    attr(element, name).map(|v| !matches!(v, "0" | "false" | "off"))
}

/// An element's text as ElementTree's `.text` holds it: the text before its first child
/// element (comments and processing instructions, which ElementTree drops, skipped).
pub fn text(element: &Element) -> String {
    let mut out = String::new();
    for node in element.children() {
        match node {
            Node::Text(t) => out.push_str(t),
            Node::Element(_) => break,
            _ => {}
        }
    }
    out
}

/// `text`, or `None` where the element holds none (ElementTree's `None`).
pub fn text_opt(element: &Element) -> Option<String> {
    let t = text(element);
    (!t.is_empty()).then_some(t)
}

/// How often a key match was confirmed by its strings, and how many children [`pick`]
/// walked, on this thread (tests read them to check a miss costs no string compare).
#[cfg(test)]
pub(crate) mod counts {
    use std::cell::Cell;

    thread_local! {
        static CONFIRMS: Cell<usize> = const { Cell::new(0) };
        static WALKS: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn confirm() {
        CONFIRMS.with(|c| c.set(c.get() + 1));
    }

    pub(super) fn walk() {
        WALKS.with(|c| c.set(c.get() + 1));
    }

    /// The counts so far (confirms, walks), reset.
    pub(crate) fn take() -> (usize, usize) {
        (CONFIRMS.with(|c| c.replace(0)), WALKS.with(|c| c.replace(0)))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        attr_in, child_named, confirmed, counts, decimal, elements, emu, find, half_points, keys_of, local, name_key,
        pick, slots_of, text_scale, twips, Element, Name, Ns, QName, KEYS,
    };

    #[test]
    fn a_universal_measure_is_read_in_twips_as_word_reads_it() {
        // Word 16.106 read each `w:pgMar` value written so and saved it in twips
        // (crates/ooxml-oracle/word/observations/strict-word.json, "units")
        let measured = [
            ("1in", 1440),
            ("25.4mm", 1440),
            ("2.54cm", 1440),
            ("6pc", 1440),
            ("3pi", 720),
            ("35.4pt", 708),
            ("0.5in", 720),
            ("1.27cm", 720),
            ("12.7mm", 720),
            ("0.75in", 1080),
            ("17.95pt", 359),
            ("1.5pc", 360),
            ("2.25pi", 540),
            ("1mm", 56),
            ("1.001in", 1441),
            ("10.05mm", 569),
            ("3.333cm", 1889),
            ("12.33pt", 246),
            ("0.1pc", 24),
            ("7.7pi", 1848),
            ("0.03in", 43),
        ];
        for (written, word) in measured {
            assert_eq!(twips(written), Some(word), "{written}");
        }
    }

    #[test]
    fn a_run_size_written_as_a_universal_measure_is_read_as_word_reads_it() {
        // Word 16.106 read each run property written so and saved it as an integer
        // (crates/ooxml-oracle/word/observations/strict-sizes-word.json): half-points for
        // w:sz, w:szCs, w:kern and w:position, twips for w:spacing
        let half = [
            ("10.3pt", 20),
            ("9.9pt", 19),
            ("10.75pt", 21),
            ("1pc", 24),
            ("0.5cm", 28),
            ("3mm", 17),
            ("0.15in", 21),
            ("1.5pi", 36),
            ("12.74pt", 25),
            ("7.2mm", 40),
            ("8.99pt", 17),
            ("14.5pt", 29),
            ("0.2in", 28),
            ("1.01pc", 24),
            ("2.3pt", 4),
            ("1.74pt", 3),
            ("-2.3pt", -3),
            ("-0.1cm", 5),
            ("-3.25mm", -15),
            ("-1.5pt", -1),
            ("-2pt", -4),
            ("-0.75pc", 18),
        ];
        for (written, word) in half {
            assert_eq!(half_points(written), Some(word), "{written}");
        }
        let spacing = [
            ("1.33pt", 26),
            ("-0.7pt", 14),
            ("0.1in", 144),
            ("2.5mm", 141),
            ("-1.5pt", -10),
            ("-1in", -1440),
            ("-0.5in", 720),
            ("-2.75cm", -708),
        ];
        for (written, word) in spacing {
            assert_eq!(twips(written), Some(word), "{written}");
        }
        assert_eq!(half_points("22"), Some(22));
        assert_eq!(half_points("11 pt"), None);
        assert_eq!(half_points("pt"), None);
    }

    #[test]
    fn a_drawingml_coordinate_written_as_a_universal_measure_is_read_as_word_reads_it() {
        // Word 16.106 read each coordinate written so, in either strict-probe twin, and saved
        // it in EMU (crates/ooxml-oracle/word/observations/strict-drawings-word.json):
        // a:off, a:ext, wp:extent, wp:effectExtent, wp:simplePos and wp:posOffset alike
        let measured = [
            ("1in", 914_400),
            ("-2.3pt", -29_209),
            ("10.05mm", 361_800),
            ("3.333cm", 1_199_880),
            ("0.5mm", 18_000),
            ("1.001in", 915_314),
            ("12.33pt", 156_591),
            ("-0.1cm", -36_000),
            ("0.00001in", 9),
            ("2.54cm", 914_400),
            ("-1.5pt", -19_050),
            ("0.03in", 27_432),
            ("25.4mm", 914_400),
            ("6pc", 914_400),
            ("1.5pi", 228_600),
            ("-0.75pc", -114_300),
            ("1mm", 36_000),
            ("-1in", -914_400),
            ("0.1in", 91_440),
            ("1.27cm", 457_200),
            ("7.2mm", 259_200),
            ("-3.25mm", -117_000),
            ("8.99pt", 114_173),
            ("0.15in", 137_160),
            ("144.33pt", 1_832_991),
            ("12pc", 1_828_800),
        ];
        for (written, word) in measured {
            assert_eq!(emu(written), Some(word), "{written}");
        }
        assert_eq!(emu("457200"), Some(457_200));
        assert_eq!(emu("-12"), Some(-12));
        for not in ["", "pt", "1.pt", ".5pt", "1px", "1 pt", "1e2pt", "12%"] {
            assert_eq!(emu(not), None, "{not:?}");
        }
    }

    #[test]
    fn a_text_scale_written_as_a_percentage_is_read_as_word_reads_it() {
        // Word 16.106 read each w:w written so, in either strict-probe twin, and saved it as
        // a number (strict-drawings-word.json, "scales"); Word's own strict writes `150%`
        let measured = [
            ("150%", 150),
            ("66%", 66),
            ("600%", 600),
            ("0%", 0),
            ("33.5%", 33),
            ("1.5%", 1),
            ("-50%", 65_486),
            ("700%", 700),
        ];
        for (written, word) in measured {
            assert_eq!(text_scale(written), Some(word), "{written}");
        }
        assert_eq!(text_scale("90"), Some(90));
        for not in ["", "%", "1.%", ".5%", "50 %", "50pt", "1e2%"] {
            assert_eq!(text_scale(not), None, "{not:?}");
        }
    }

    #[test]
    fn an_integer_is_read_as_before_and_anything_else_is_not_a_measure() {
        assert_eq!(twips("708"), Some(708));
        assert_eq!(twips(" -12 "), Some(-12));
        // Word reads the fraction as positive: -12 + 0.5 points (strict-sizes-word.json)
        assert_eq!(twips("-12.5pt"), Some(-230));
        for not in [
            "", "pt", "1.pt", ".5pt", "1px", "1 pt", "1e2pt", "1,5pt", "12%", "1.", ".5", "1e2", "1,5",
        ] {
            assert_eq!(twips(not), None, "{not:?}");
        }
    }

    #[test]
    fn a_decimal_number_without_a_unit_is_cut_toward_zero_as_word_reads_it() {
        // Word for Mac drew each decimal document as its twin with the integer toward zero,
        // and apart from the twin one away from zero and the one without the attribute
        // (crates/ooxml-oracle/word/observations/decimal-measures-word.json)
        let measured = [
            ("1000.6", 1000),
            ("1000.5", 1000),
            ("100.6", 100),
            ("500.6", 500),
            ("720.6", 720),
            ("300.6", 300),
            ("276.6", 276),
            ("-360.6", -360),
            // not -720 + 0.6, as a universal measure's negative number is read
            ("-720.6", -720),
            ("0.9999999999999964", 0),
            (" 4514.5 ", 4514),
        ];
        for (written, word) in measured {
            assert_eq!(twips(written), Some(word), "{written}");
        }
        assert_eq!(half_points("21.6"), Some(21));
        assert_eq!(half_points("21.0"), Some(21));
        assert_eq!(decimal("708"), None, "an integer is py_int's");
    }

    const W_URI: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    const W_STRICT: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";

    fn parsed(xml: &str) -> ooxml_xml::Tree {
        ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap()
    }

    /// A made-up run whose properties hold `children` (in `w:`, the default namespace or
    /// strict's, as `ns` declares).
    fn run(ns: &str, children: &str) -> ooxml_xml::Tree {
        parsed(&format!(
            r#"<w:r {ns}><w:rPr>{children}</w:rPr><w:t>made up</w:t></w:r>"#
        ))
    }

    fn rpr(tree: &ooxml_xml::Tree) -> &Element {
        child_named(tree.root(), Name::WRPr).unwrap()
    }

    #[test]
    fn a_name_is_told_by_its_namespace_and_local_name_whatever_the_prefix() {
        let w = format!(r#"xmlns:w="{W_URI}""#);
        let tree = parsed(&format!(
            r#"<w:p {w} xmlns:x="{W_URI}" xmlns="{W_URI}"><w:pPr/><x:r/><r/><w:unknownThing/></w:p>"#
        ));
        let names: Vec<Option<Name>> = elements(tree.root()).map(|e| Name::of(e.name())).collect();
        assert_eq!(names, [Some(Name::WPPr), Some(Name::WR), Some(Name::WR), None]);
        assert_eq!(Name::of(tree.root().name()), Some(Name::WP));
        assert_eq!((Name::WP.ns(), Name::WP.local()), (Ns::W, "p"));
        // strict's URI is the same name; transitional readers tell it apart
        let strict = parsed(&format!(r#"<w:p xmlns:w="{W_STRICT}"><w:r/></w:p>"#));
        assert_eq!(Name::of(strict.root().name()), Some(Name::WP));
        assert!(Name::WP.is(strict.root()));
        assert_eq!(Name::of_transitional(strict.root().name()), None);
        assert_eq!(Name::of_transitional(tree.root().name()), Some(Name::WP));
        assert!(!Name::WP.names_transitional(strict.root().name()));
        assert!(Name::WP.names_transitional(tree.root().name()));
        // the same local name in another namespace, or none, has no id
        let other = parsed(r#"<w:p xmlns:w="urn:made-up"><p/></w:p>"#);
        assert_eq!(Name::of(other.root().name()), None);
        assert!(!Name::WP.is(other.root()));
        assert_eq!(elements(other.root()).map(|e| Name::of(e.name())).next(), Some(None));
    }

    #[test]
    fn every_name_is_found_by_its_keys_and_keys_rarely_collide() {
        for (i, name) in Name::ALL.into_iter().enumerate() {
            assert_eq!(name as usize, i);
            for uri in [Some(name.ns().uri)].into_iter().chain([name.ns().strict]).flatten() {
                let qname = QName::new(Some("x"), name.local(), Some(uri));
                assert_eq!(Name::of(&qname), Some(name), "{uri} {}", name.local());
                assert!(name.names(&qname));
            }
        }
        let mut keys: Vec<u32> = KEYS.iter().flatten().copied().collect();
        keys.sort_unstable();
        keys.dedup();
        let distinct: usize = KEYS.iter().map(|k| if k[0] == k[1] { 1 } else { 2 }).sum();
        assert_eq!(keys.len(), distinct, "no two known names share a key");
    }

    #[test]
    fn a_key_match_alone_never_decides_a_name() {
        // two made-up local names whose keys collide (FNV-1a, found by search)
        let mut seen = std::collections::HashMap::new();
        let (a, b) = (0u32..)
            .find_map(|n| {
                let local = format!("made{n}");
                let key = name_key(Some(W_URI), &local);
                seen.insert(key, local.clone()).map(|other| (other, local))
            })
            .unwrap();
        let ns = Ns::only(W_URI);
        let keys = [keys_of(ns, &a), keys_of(ns, &b)];
        assert_eq!(keys[0], keys[1]);
        let slots = slots_of(&keys);
        let entries = [(ns, a.as_str()), (ns, b.as_str())];
        let qa = QName::new(Some("w"), &a, Some(W_URI));
        let qb = QName::new(Some("w"), &b, Some(W_URI));
        assert_eq!(qa.key(), qb.key());
        assert_eq!(find(&slots, &keys, &entries, &qa), Some(0));
        assert_eq!(find(&slots, &keys, &entries, &qb), Some(1));
        assert!(!confirmed(&qb, keys[0], ns, &a), "same key, other name");
        assert!(confirmed(&qa, keys[0], ns, &a));
        let qc = QName::new(Some("w"), &a, Some("urn:made-up"));
        assert_eq!(find(&slots, &keys, &entries, &qc), None);
    }

    #[test]
    fn pick_finds_the_first_of_each_name_in_one_walk() {
        let w = format!(r#"xmlns:w="{W_URI}""#);
        let tree = run(
            &w,
            r#"<w:i w:val="1"/><w:b w:val="first"/><w:sz w:val="24"/><w:b w:val="second"/><w:x/>"#,
        );
        let rpr = rpr(&tree);
        let _ = counts::take();
        let [b, color, i, sz] = pick(rpr, [Name::WB, Name::WColor, Name::WI, Name::WSz]);
        assert_eq!(b.and_then(|e| attr_in(e, Some(Ns::W), "val")), Some("first"));
        assert!(color.is_none());
        assert_eq!(i.map(local), Some("i"));
        assert_eq!(sz.map(local), Some("sz"));
        // every child walked (w:color is missing), one string compare per hit
        assert_eq!(counts::take(), (3, 5));
        // all found: the walk stops at the last one
        let [i, b] = pick(rpr, [Name::WI, Name::WB]);
        assert!(i.is_some() && b.is_some());
        assert_eq!(counts::take(), (2, 2));
        // the same name twice: both get the first
        let [b1, b2] = pick(rpr, [Name::WB, Name::WB]);
        assert!(std::ptr::eq(b1.unwrap(), b2.unwrap()));
        let _ = counts::take();
    }

    #[test]
    fn reading_a_made_up_run_compares_strings_only_for_the_children_it_reads() {
        // the generated views: a miss costs an integer compare, never a string compare
        for ns in [format!(r#"xmlns:w="{W_URI}""#), format!(r#"xmlns:w="{W_STRICT}""#)] {
            let tree = run(
                &ns,
                r#"<w:rStyle w:val="Made"/><w:rFonts w:ascii="Aptos"/><w:b/><w:i/><w:caps/><w:color w:val="FF0000"/><w:kern w:val="2"/><w:sz w:val="24"/><w:szCs w:val="24"/><w:lang w:val="en-US"/>"#,
            );
            let _ = counts::take();
            let r = crate::w::R::of(tree.root()).unwrap();
            let p = r.properties().unwrap();
            assert!(p.bold().is_some() && p.italic().is_some() && p.strike().is_none());
            assert_eq!(p.size().and_then(|v| v.val()), Some("24"));
            assert!(p.color().is_some());
            // R::of, properties, bold, italic, size, color: one confirm each; strike none
            assert_eq!(counts::take(), (6, 0), "{ns}");
        }
    }

    #[test]
    fn a_vocabulary_holds_its_strict_uri_beside_its_transitional_one() {
        assert!(Ns::W.holds(Some("http://schemas.openxmlformats.org/wordprocessingml/2006/main")));
        assert!(Ns::W.holds(Some("http://purl.oclc.org/ooxml/wordprocessingml/main")));
        assert!(!Ns::W.holds(Some("http://schemas.microsoft.com/office/word/2010/wordml")));
        assert!(!Ns::W.holds(None));
        assert!(Ns::W14.holds(Some("http://schemas.microsoft.com/office/word/2010/wordml")));
    }
}
