//! Owns: what a deck says of its design as a whole, as pptx-agent 0.1's `describe` reads it
//! ([`Deck::design`]): its theme (its first master's: every scheme name's colour under the
//! master's colour map, the major and minor faces), the roles the master and its layouts give
//! the theme's colours, each design colour's tints, and its table styles (its own and
//! PowerPoint's built-in, by name, with its default); and its core author, default language
//! and comment threads ([`Deck::comment_threads`]); and the theme one slide draws with
//! ([`Deck::slide_theme`]: through its layout's and its own colour-map overrides).
//!
//! The roles (0.1's `ThemeRoles`): count every theme colour the master and its layouts use
//! themselves (their background, shape tree and title style's first level), `tx2`/`bg2`...
//! through the colour map, leaving out `dk1`, `lt1` and the hyperlinks; `primary` is the most
//! used of `dk2` and the accents, `secondary` the next (a tie to `dk2`, then the accents in
//! order), `highlight` the most used remaining accent; where the template uses fewer, Office's
//! convention fills the gap (`dk2`, `accent1`, `accent2`); `neutral` is `lt2`.
//!
//! Must not: change a part, or resolve a slide's own inheritance (the resolver's).

use crate::deck::{Deck, SlidesError};
use ooxml_colour::{effective_colour_map, ColourMap, SourceColour, POWERPOINT};
use ooxml_drawingml::table_styles::TableStyles;
use ooxml_opc::Package;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::Element;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The theme's twelve slots, then the colour map's own names, in the order 0.1 lists them.
pub const COLOUR_NAMES: [&str; 16] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink",
    "bg1", "tx1", "bg2", "tx2",
];
/// The colour map's names a slide usually spells for a slot.
const MAPPED: [&str; 4] = ["bg1", "tx1", "bg2", "tx2"];
/// The slots a design draws its colours from (`dk1` and `lt1` are text and background).
const DESIGN_SLOTS: [&str; 7] = ["dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6"];
/// The accents among them.
const ACCENTS: [&str; 6] = ["accent1", "accent2", "accent3", "accent4", "accent5", "accent6"];
/// The slots a deck's tints are given for.
const RAMP_SLOTS: [&str; 8] = [
    "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
];
/// Each tint's `lumMod` and `lumOff` (%): of a mid-tone colour, a very dark one, a very light one.
const MID_STEPS: [(u32, u32); 5] = [(20, 80), (40, 60), (60, 40), (75, 0), (50, 0)];
const DARK_STEPS: [(u32, u32); 5] = [(10, 90), (25, 75), (50, 50), (75, 25), (90, 10)];
const LIGHT_STEPS: [(u32, u32); 5] = [(90, 0), (75, 0), (50, 0), (25, 0), (10, 0)];

const REL_MASTER: &str = "/slideMaster";
const REL_LAYOUT: &str = "/slideLayout";
const REL_TABLE_STYLES: &str = "/tableStyles";
const REL_COMMENTS: &str = "http://schemas.microsoft.com/office/2018/10/relationships/comments";

/// A theme's colours by name and its major and minor faces.
type ThemeColours = (Vec<(&'static str, String)>, (Option<String>, Option<String>));

/// The theme a slide draws with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideTheme {
    /// Each of [`COLOUR_NAMES`] and its colour, `#RRGGBB`.
    pub colours: Vec<(&'static str, String)>,
    /// The theme's major (headings) and minor (body) Latin faces.
    pub fonts: (Option<String>, Option<String>),
}

/// A deck's design as `describe` gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Design {
    /// Each of [`COLOUR_NAMES`] and its colour, `#RRGGBB`.
    pub colours: Vec<(&'static str, String)>,
    /// The theme's major (headings) and minor (body) Latin faces.
    pub fonts: (Option<String>, Option<String>),
    /// `primary`, `secondary`, `neutral` and `highlight`: each the slot that plays it.
    pub roles: [(&'static str, &'static str); 4],
    /// Each ramp slot's tints, lightest first, as colour strings (`accent1 lumMod=20% lumOff=80%`).
    pub tints: Vec<(&'static str, Vec<String>)>,
    /// The table style the deck gives a new table: its name, else its id.
    pub default_table_style: Option<String>,
    /// The deck's own table styles (not PowerPoint's built-in), by name, else id.
    pub own_table_styles: Vec<String>,
}

impl Deck {
    /// The deck's design.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn design(&self) -> Result<Design, SlidesError> {
        let package = self.package();
        let master = related(package, self.presentation(), REL_MASTER)?.into_iter().next();
        let master_part = match &master {
            Some(part) => self.master(part)?,
            None => None,
        };
        let map = effective_colour_map(&[master_part.as_ref().and_then(|m| m.colour_map.as_ref())]);
        let (colours, fonts) = self.theme_under(master.as_deref(), map.clone())?;
        let usage = match &master {
            Some(part) => self.usage(part, &map)?,
            None => BTreeMap::new(),
        };
        let tints = RAMP_SLOTS
            .iter()
            .map(|slot| {
                let hex = colours.iter().find(|(n, _)| n == slot).map_or("#000000", |(_, h)| h);
                (*slot, tints(slot, luminance(hex)))
            })
            .collect();
        let (default_table_style, own_table_styles) = self.table_styles()?;
        Ok(Design {
            colours,
            fonts,
            roles: roles(&usage),
            tints,
            default_table_style,
            own_table_styles,
        })
    }

    /// The theme a slide draws with (0.1's `Slide.theme`): its master's, under the master's
    /// colour map with its layout's and its own overrides.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn slide_theme(&self, entry: &crate::SlideEntry) -> Result<SlideTheme, SlidesError> {
        let master = match entry.master.as_deref() {
            Some(part) => Some(part.to_owned()),
            None => related(self.package(), self.presentation(), REL_MASTER)?
                .into_iter()
                .next(),
        };
        let master_part = match &master {
            Some(part) => self.master(part)?,
            None => None,
        };
        let layout = match entry.layout.as_deref() {
            Some(part) => self.layout(part)?,
            None => None,
        };
        let slide = self.slide_part(&entry.part)?;
        let map = effective_colour_map(&[
            master_part.as_ref().and_then(|m| m.colour_map.as_ref()),
            layout.as_ref().and_then(|l| l.colour_override.as_ref()),
            slide.as_ref().and_then(|s| s.colour_override.as_ref()),
        ]);
        let (colours, fonts) = self.theme_under(master.as_deref(), map)?;
        Ok(SlideTheme { colours, fonts })
    }

    /// Each of [`COLOUR_NAMES`] as `#RRGGBB` under `map`, and the major and minor Latin faces,
    /// of the theme of `master` (0.1's `read_theme`).
    fn theme_under(&self, master: Option<&str>, map: ColourMap) -> Result<ThemeColours, SlidesError> {
        let theme = match master.and_then(|m| self.theme_of(m)) {
            Some(part) => self.theme(part)?,
            None => None,
        };
        let context = ooxml_drawingml::resolve::colour_context(theme.as_deref(), map, POWERPOINT);
        let colours: Vec<(&'static str, String)> = COLOUR_NAMES
            .iter()
            .map(|name| {
                let scheme = SourceColour::Scheme {
                    slot: (*name).to_owned(),
                    transforms: Vec::new(),
                };
                let rgb = context.resolve(&scheme).ok().flatten().map_or([0; 3], |c| c.rgb);
                (*name, format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]))
            })
            .collect();
        let fonts = theme.as_ref().map_or((None, None), |t| {
            let face = |f: &Option<String>| f.clone().filter(|f| !f.is_empty());
            (face(&t.fonts.major.latin), face(&t.fonts.minor.latin))
        });
        Ok((colours, fonts))
    }

    /// How often the master `master` and its layouts use each design slot.
    fn usage(&self, master: &str, map: &ColourMap) -> Result<BTreeMap<&'static str, usize>, SlidesError> {
        let package = self.package();
        let mut parts = vec![master.to_owned()];
        parts.extend(
            related(package, master, REL_LAYOUT)?
                .into_iter()
                .filter(|p| package.has_part(p)),
        );
        let mut counts = BTreeMap::new();
        for part in parts {
            let Some(tree) = package.tree(&part)? else {
                continue;
            };
            let root = tree.root();
            let sheet = child(root, "cSld");
            let holders = [
                sheet.and_then(|s| child(s, "bg")),
                sheet.and_then(|s| child(s, "spTree")),
                child(root, "txStyles")
                    .and_then(|s| child(s, "titleStyle"))
                    .and_then(|s| child(s, "lvl1pPr")),
            ];
            for holder in holders.into_iter().flatten() {
                every(holder, &mut |element| {
                    if local(element) != "schemeClr" {
                        return;
                    }
                    let name = attr(element, "val").unwrap_or("");
                    let slot = if MAPPED.contains(&name) {
                        map.get(name).map_or(name, String::as_str)
                    } else {
                        name
                    };
                    if let Some(slot) = DESIGN_SLOTS.iter().find(|s| **s == slot) {
                        *counts.entry(*slot).or_insert(0) += 1;
                    }
                });
            }
        }
        Ok(counts)
    }

    /// The deck's `ppt/tableStyles.xml` read (its default style's id and its own styles), from
    /// the presentation's first table styles relationship; `None` where it has none.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn table_style_list(&self) -> Result<Option<Arc<TableStyles>>, SlidesError> {
        let package = self.package();
        let Some(part) = related(package, self.presentation(), REL_TABLE_STYLES)?
            .into_iter()
            .next()
        else {
            return Ok(None);
        };
        Ok(self.models().table_styles(package, &part)?)
    }

    /// The deck's default table style and its own styles, by name (0.1's `table_styles`).
    fn table_styles(&self) -> Result<(Option<String>, Vec<String>), SlidesError> {
        let styles = self.table_style_entries()?;
        let shown = |e: &crate::table_styles::TableStyleEntry| {
            if e.name.is_empty() {
                e.id.clone()
            } else {
                e.name.clone()
            }
        };
        let default_style = styles.iter().find(|e| e.default).map(shown);
        let own = styles.iter().filter(|e| !e.builtin).map(shown).collect();
        Ok((default_style, own))
    }

    /// `dc:creator` in the core properties, its text.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn author(&self) -> Result<Option<String>, SlidesError> {
        let package = self.package();
        let rels = package.relationships("")?;
        let Some(core) = rels
            .iter()
            .filter(|r| !r.external && r.rel_type.ends_with("/core-properties"))
            .filter_map(|r| r.target_part.clone())
            .find(|p| package.has_part(p))
        else {
            return Ok(None);
        };
        let Some(tree) = package.tree(&core)? else {
            return Ok(None);
        };
        let author = elements(tree.root())
            .find(|e| local(e) == "creator")
            .map(ooxml_xml::view::text);
        Ok(author)
    }

    /// The deck's default text language (`p:defaultTextStyle`'s `a:defPPr`, else its first
    /// level's `a:defRPr@lang`), else `fallback` (0.1's `default_language`).
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn language(&self, fallback: &str) -> Result<String, SlidesError> {
        let Some(tree) = self.package().tree(self.presentation())? else {
            return Ok(fallback.to_owned());
        };
        let style = child(tree.root(), "defaultTextStyle");
        for level in ["defPPr", "lvl1pPr"] {
            let lang = style
                .and_then(|s| child(s, level))
                .and_then(|l| child(l, "defRPr"))
                .and_then(|r| attr(r, "lang"))
                .filter(|l| !l.is_empty());
            if let Some(lang) = lang {
                return Ok(lang.to_owned());
            }
        }
        Ok(fallback.to_owned())
    }

    /// The comment threads (PowerPoint's modern comments) on every slide: how many, and how
    /// many are not resolved.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn comment_threads(&self) -> Result<(usize, usize), SlidesError> {
        let package = self.package();
        let (mut threads, mut open) = (0, 0);
        for slide in self.slides() {
            let rels = package.relationships(&slide.part)?;
            let part = rels
                .iter()
                .filter(|r| !r.external && r.rel_type == REL_COMMENTS)
                .filter_map(|r| r.target_part.clone())
                .find(|p| package.has_part(p));
            let Some(part) = part else { continue };
            let Some(tree) = package.tree(&part)? else { continue };
            for thread in elements(tree.root()).filter(|e| local(e) == "cm") {
                threads += 1;
                if attr(thread, "status") != Some("resolved") {
                    open += 1;
                }
            }
        }
        Ok((threads, open))
    }
}

/// The parts `source`'s relationships of a type ending `suffix` target, in their order.
fn related(package: &Package, source: &str, suffix: &str) -> Result<Vec<String>, SlidesError> {
    Ok(package
        .relationships(source)?
        .iter()
        .filter(|r| !r.external && r.rel_type.ends_with(suffix))
        .filter_map(|r| r.target_part.clone())
        .collect())
}

/// The roles from the slots' usage.
fn roles(usage: &BTreeMap<&'static str, usize>) -> [(&'static str, &'static str); 4] {
    let order = |slot: &str| DESIGN_SLOTS.iter().position(|s| *s == slot).unwrap_or(usize::MAX);
    let mut used: Vec<&'static str> = usage.iter().filter(|(_, n)| **n > 0).map(|(s, _)| *s).collect();
    used.sort_by_key(|s| (std::cmp::Reverse(usage.get(s).copied().unwrap_or(0)), order(s)));
    let accents = ACCENTS.as_slice();
    let mut taken: Vec<&'static str> = Vec::new();
    let mut pick = [""; 3];
    for ((role, fallback), at) in [
        ("primary", &["dk2", "accent1", "accent2"][..]),
        ("secondary", &["accent1", "dk2", "accent2"][..]),
        ("highlight", &["accent2"][..]),
    ]
    .into_iter()
    .zip(&mut pick)
    {
        let pool: Vec<&'static str> = if role == "highlight" {
            used.iter().copied().filter(|s| accents.contains(s)).collect()
        } else {
            used.clone()
        };
        let found = pool
            .into_iter()
            .find(|s| !taken.contains(s))
            .or_else(|| fallback.iter().chain(accents).copied().find(|s| !taken.contains(s)));
        *at = found.unwrap_or("accent1");
        taken.push(*at);
    }
    let [primary, secondary, highlight] = pick;
    [
        ("primary", primary),
        ("secondary", secondary),
        ("neutral", "lt2"),
        ("highlight", highlight),
    ]
}

/// A colour's lightness, 0-1: the mean of its largest and smallest channel.
fn luminance(hex: &str) -> f64 {
    let hex = hex.trim_start_matches('#');
    let channel = |i: usize| {
        f64::from(
            hex.get(i..i + 2)
                .and_then(|c| u8::from_str_radix(c, 16).ok())
                .unwrap_or(0),
        ) / 255.0
    };
    let (r, g, b) = (channel(0), channel(2), channel(4));
    (r.max(g).max(b) + r.min(g).min(b)) / 2.0
}

/// `slot`'s five tints for a colour of `luminance`.
fn tints(slot: &str, luminance: f64) -> Vec<String> {
    let steps = if luminance < 0.2 {
        DARK_STEPS
    } else if luminance > 0.8 {
        LIGHT_STEPS
    } else {
        MID_STEPS
    };
    steps
        .iter()
        .map(|(modulation, offset)| {
            if *offset == 0 {
                format!("{slot} lumMod={modulation}%")
            } else {
                format!("{slot} lumMod={modulation}% lumOff={offset}%")
            }
        })
        .collect()
}

/// `visit` on `root` and each element under it, in document order.
fn every<'a>(root: &'a Element, visit: &mut impl FnMut(&'a Element)) {
    visit(root);
    for child in root.child_elements() {
        every(child, visit);
    }
}

#[cfg(test)]
mod tests;
