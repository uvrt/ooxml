//! Owns: the checks a changing deck call's reply carries (pptx-agent 0.1's `common.checks`
//! and `_facts`), one home for every deck tool: the slides the call touched, with those a
//! layout or master it touched shows on (`affects`); on each, its text that overflows, its
//! shapes past the slide's edge, near a wrap or within the allowance, its empty
//! placeholders and its collisions, in points and by shape id ([`deck_checks`]); its text
//! below the application's minimum and its placeholders' size overrides (`text_facts`); the
//! layout facts about the shapes the call touched (`layout`, judged by
//! `ooxml_slides_layout::layout_facts`) and their text in faces typed off the theme
//! (`non_theme_fonts`, [`typefaces`]) and symbols typed as their text (`latin_symbols`,
//! [`glyphs`]), the text it left in low contrast ([`contrast`]), bold in faces that have none (`no_bold`) and words cut in two for want of width (`broken_word`), both of every shape on a check; the validation delta beside them; and a shape's fit
//! as a reply states it ([`fit_json`], [`shape_fit`]).
//!
//! Must not: measure (`ooxml_slides_layout::checks` does) or change the deck.

use crate::check::contrast::Shown;
use crate::minimum::{TextMinimums, TEXT_KINDS};
use crate::read::sheet::Sheet;
use crate::slide_refs::{missing_slides, LISTED_NUMBERS, MISSING_SLIDES_NOTE};
pub(crate) use broken::broken_json;
use broken::{broken_words, wrote_at};
use chart_labels::ChartLabels;
pub use contrast::ContrastAsked;
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_base::pyfmt::round2;
use ooxml_drawingml::layout::table::TableNeeds;
use ooxml_drawingml::tree::Table;
use ooxml_fonts::{FaceResolver, OfficeTables};
use ooxml_numfmt::{Locale, EN_US};
use ooxml_render::TableMeasurer;
use ooxml_slides::{Deck, SlideEntry, EMU_PER_POINT};
use ooxml_slides_layout::checks::lines::LaidLines;
use ooxml_slides_layout::checks::row_slack::RowSlack;
use ooxml_slides_layout::checks::{
    empty_placeholders, slide_report_with, Autofit, FitFacts, Overlap, Problem, SlideReport,
};
use ooxml_slides_layout::faces::{deck_measure, FaceMemo};
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_layout::fit::{fit_table, Broken, OneTable};
use ooxml_slides_layout::laid::{KeptLayouts, LayoutMemo};
use ooxml_slides_layout::layout_facts::{layout_facts, LayoutFact};
use ooxml_slides_layout::measured_items;
use ooxml_slides_layout::{resolve_slide, resolve_table, Fitting, OnlyCells, ResolvedSlide, SheetContext};
use ooxml_tools::problems::Validation;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;
pub(crate) use text_facts::overrides_of;
pub use text_facts::smallest_drawn;
use text_facts::{
    size_overrides, size_overrides_json, small_text_json, text_below, Holder, Names, SizeOverride, SmallText,
};
use typefaces::{typefaces, typefaces_json, Typed};

const ALLOWANCE_NOTE: &str =
    "fits while needed > available: up to 'allowance' pt is the empty bottom of the last line, which draws no ink";
const NEAR_WRAP_NOTE: &str = "near_wrap: a line has under 0.16 pt to spare; PowerPoint may break it where this measurement does not: give it a few points";
const EMPTY_PLACEHOLDERS_NOTE: &str = "empty_placeholders: PowerPoint shows 'Click to add ...' in an empty one while editing (a whitespace-only one shows a stray bullet, in the export too); fill them or delete them (ppt_manage_slides delete_empty_placeholders)";
const OVERRIDES_NOTE: &str = "overrides: a placeholder's text whose slide sets a size other than the one its layout (or master) gives: set is the slide's, layout the inherited, unscaled; levels when its levels differ. A fact, not a fault: like slides drift where some set it and some inherit. Each fix is a ppt_format_text item: size 0 removes every size the shape sets, so the layout's apply";
const CHART_TITLE_FONT_NOTE: &str = "chart_title_font: chart title states no font: PowerPoint draws it in Arial 18 pt (at its own size where it states one), not the theme's font. Run each fix (edit_chart): font +mn-lt is the theme's body font; bold false, or PowerPoint draws the restyled title bold; size 18.62 is what edit_chart add writes for a new title, given where the title states none";
const ROW_SLACK_NOTE: &str = "row_slack: table rows stored taller than their text (h, a minimum PowerPoint keeps when text gets shorter: rows copied from a sample keep its height), so gaps differ row to row; fix is the call that sets them to their text's height. Ignore if the heights are meant";
/// At most this many rows listed per table in `row_slack`; `more` counts the rest.
const ROW_SLACK_ROWS: usize = 10;
const SMALL_TABLE_NOTE: &str = "A table is one entry: how many cells are below its min, the smallest size and where it comes from; format the cells (<table>/cell1,1).";
const SMALL_CHART_NOTE: &str =
    "A chart is one entry, each part's smallest size: edit_chart set_text_style with that part and style.size.";
const ROWS_NOTE: &str = "rows_past: a table's rows grow to fit their text and PowerPoint cuts off what passes the slide's bottom; keep rows_fit rows and move the rest to a table on the next slide, or shorten the text";

/// At most this many layout facts in one result.
const LAYOUT_LIMIT: usize = 5;

/// `small_text_note` for the application's minimums: `of 12 pt` for one number for every
/// kind, else each kind's, with what a table's entry says where one is listed (0.1's
/// `small_text_note`).
fn small_text_note(minimums: &TextMinimums, found: &[SmallText]) -> String {
    let first = minimums.values().next().copied();
    let one = first.filter(|f| minimums.values().all(|v| v == f) && minimums.len() == TEXT_KINDS.len());
    let (minimum, at_least) = match one {
        Some(one) => (format!("of {} pt", fixed6_trimmed(one)), fixed6_trimmed(one)),
        _ => {
            let kinds: Vec<String> = TEXT_KINDS
                .iter()
                .filter_map(|k| minimums.get(*k).map(|p| format!("{k} {} pt", fixed6_trimmed(*p))))
                .collect();
            (format!("({})", kinds.join(", ")), "its kind's minimum".to_owned())
        }
    };
    let mut note = format!(
        "small_text: drawn below the application's minimum {minimum}; from says where the size comes from. Set a size of at least {at_least} on the shape (ppt_format_text), or on the layout or master it inherits from"
    );
    if found.iter().any(|f| matches!(f.holder, Holder::Table(_))) {
        note.push_str(". ");
        note.push_str(SMALL_TABLE_NOTE);
    }
    if found.iter().any(|f| matches!(f.holder, Holder::Chart(_))) {
        note.push_str(if note.ends_with('.') { " " } else { ". " });
        note.push_str(SMALL_CHART_NOTE);
    }
    note
}

/// The `sldId` an address belongs to: `s:256`, `256.5`, `256/notes` -> 256 (0.1's
/// `slide_id_of`).
#[must_use]
pub fn slide_id_of(address: &str) -> Option<u32> {
    let text = address.strip_prefix("s:").unwrap_or(address);
    let head = text.split('/').next()?.split('.').next()?.split('#').next()?;
    (!head.is_empty() && head.bytes().all(|b| b.is_ascii_digit()))
        .then(|| head.parse().ok())
        .flatten()
}

/// The layout or master an address is on: `L2`, `L2.5`, `M0.7/p0` -> `L2`, `L2`, `M0`
/// (0.1's `template_key_of`); `None` for a slide's.
#[must_use]
pub fn template_key_of(address: &str) -> Option<&str> {
    let head = address.split('/').next()?.split('.').next()?;
    let digits = head.strip_prefix('L').or_else(|| head.strip_prefix('M'))?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(head)
}

/// EMU as points, two decimals.
fn pt(emu: f64) -> Value {
    Value::from(round2(emu / EMU_PER_POINT))
}

/// A shape's fit as a reply states it (0.1's `fit_json`): points, the allowance stated
/// where it matters.
#[must_use]
pub fn fit_json(fit: &FitFacts) -> Value {
    let mut out = Map::new();
    out.insert("fits".into(), Value::from(!fit.overflows()));
    out.insert("needed".into(), pt(fit.needed as f64));
    out.insert("available".into(), pt(fit.available as f64));
    out.insert("lines".into(), Value::from(fit.lines.clone()));
    if fit.overflows() {
        out.insert("overflow".into(), pt(fit.overflow as f64));
        if let Some(told) = &fit.room {
            room::room_into(told, true, &mut out);
        }
    } else if fit.overflow > 0 {
        out.insert("within_allowance".into(), pt(fit.overflow as f64));
        out.insert("allowance".into(), pt(fit.slack as f64));
    }
    if let (true, Some(margin)) = (fit.near_wrap(), fit.margin_to_break) {
        out.insert("near_wrap".into(), pt(margin as f64));
    }
    if !fit.broken.is_empty() {
        out.insert("broken_word".into(), broken_json(&fit.broken));
    }
    if fit.autofit != Autofit::None {
        out.insert("autofit".into(), Value::from(fit.autofit.name()));
    }
    Value::Object(out)
}

/// How a call measures a deck's text: the moment its date fields show, the application's
/// font folders (`font_dirs`, `OOXML_FONT_DIRS`), whose faces are measured ahead of the host's
/// and the Office tables (0.1's `user_metrics`), and the deck's embedded faces as its session
/// keeps them.
#[derive(Debug, Clone, Copy)]
pub struct Measuring<'a> {
    /// The moment a date field shows.
    pub clock: Clock,
    /// The deck's embedded faces' tables, kept across its versions (`None`: decoded for
    /// each measure, a deck no session holds).
    pub faces: Option<&'a FaceMemo>,
    /// The deck's text bodies laid out, kept across its versions by its session with its
    /// faces (`None`: each laid out every time, a deck no session holds).
    pub layouts: Option<&'a LayoutMemo>,
    /// The locale a chart's numbers are drawn in.
    pub numbers: &'a Locale,
    /// The Office tables (the font bundle's).
    pub office: &'a Arc<OfficeTables>,
}

impl<'a> Measuring<'a> {
    /// At `clock`, with no font folder, the Office tables `office`'s.
    #[must_use]
    pub fn at(clock: Clock, office: &'a Arc<OfficeTables>) -> Measuring<'a> {
        Measuring {
            clock,
            faces: None,
            layouts: None,
            numbers: &EN_US,
            office,
        }
    }

    /// What answers `deck`'s face names: the session's, else its own faces with no folder.
    #[must_use]
    pub fn resolver(&self, deck: &Deck) -> Arc<FaceResolver> {
        match self.faces {
            Some(faces) => faces.resolver(deck, self.office),
            None => FaceMemo::default().resolver(deck, self.office),
        }
    }

    /// The measure `deck`'s slides are laid out with (`ooxml_slides_layout::faces::deck_measure`).
    #[must_use]
    pub fn measure(&self, deck: &Deck) -> SlideMeasure {
        let faces = self.resolver(deck);
        SlideMeasure {
            measure: deck_measure(&faces, self.office),
            faces,
        }
    }

    /// The fitting of slide `entry` of `deck` at this clock with `measure` (made by
    /// [`Measuring::measure`]), its bodies kept in the deck's memo where it has one.
    #[must_use]
    pub fn fitting<'f>(&self, deck: &'f Deck, entry: &'f SlideEntry, measure: &'f SlideMeasure) -> Fitting<'f>
    where
        'a: 'f,
    {
        let mut fitting = Fitting::new(deck, entry, self.clock, &measure.measure, self.office);
        fitting.numbers = self.numbers;
        match (self.faces, self.layouts) {
            (Some(_), Some(memo)) => fitting.keeping(KeptLayouts {
                memo,
                measure: &measure.faces,
            }),
            _ => fitting,
        }
    }
}

/// The measure a slide's text is laid out with, and what answers its face names (what a body
/// kept is laid out again by: [`Measuring::layouts`]).
pub struct SlideMeasure {
    /// The measure.
    pub measure: TableMeasurer,
    /// What answers its face names.
    pub faces: Arc<FaceResolver>,
}

/// One slide measured: its report, its empty placeholders, its shapes' ids by path, its
/// text-size facts, and the layout facts about the shapes the call touched on it.
struct Measured {
    report: SlideReport,
    empty: Vec<ooxml_slides_layout::checks::EmptyPlaceholder>,
    ids: HashMap<Vec<usize>, String>,
    small: Vec<SmallText>,
    titles: Vec<Value>,
    slack: Vec<RowSlack>,
    overrides: Vec<SizeOverride>,
    layout: Vec<LayoutFact>,
    glyphs: Vec<glyphs::MissingGlyph>,
    /// The symbols typed as text: of every shape on a check, of the shapes the call touched
    /// after a change.
    latin: Vec<glyphs::LatinSymbols>,
    /// The text in typed faces of the shapes the call touched.
    typed: Vec<Typed>,
    /// Bold text in faces with no bold, by shape: of every shape on a check, of the shapes the
    /// call touched after a change.
    boldless: Vec<(String, String)>,
    /// The words cut in two, each with its shape's or its cell's address: of every shape on a check,
    /// of what the call touched after a change.
    broken: Vec<(String, Broken)>,
    /// The charts' axes whose labels do not fit.
    labels: Vec<ChartLabels>,
    /// Its shapes over a text its layout or master draws.
    covered: Vec<covered::Covered>,
    /// The lines of its tables' cells that PowerPoint does not draw: of every table on a check, of
    /// those the call touched after a change.
    hidden: Vec<Value>,
}

impl Measured {
    /// The id of the shape at `path`.
    fn id(&self, path: &[usize]) -> Value {
        self.ids.get(path).map_or(Value::Null, |id| Value::from(id.as_str()))
    }
}

/// What the checks ask of each slide: how the call measures, the application's minimum text
/// sizes, the addresses the call touched, how many layout facts are still wanted, and
/// whether text boxes whose boxes overlap are collisions too.
struct Asked<'a> {
    measuring: Measuring<'a>,
    minimums: &'a TextMinimums,
    touched: &'a [String],
    /// What the call wrote, whose words cut in two are told (`None`: every shape's).
    wrote: Option<&'a [String]>,
    layout_limit: usize,
    boxes: bool,
    /// Whether the charts' axes whose labels do not fit are told; `before`: the deck before the
    /// call, which showed some of them already.
    labels: bool,
    before: Option<Before<'a>>,
}

/// The deck before a call, read where something has to be compared with it (`None`: it cannot be
/// read).
pub type Before<'a> = &'a dyn Fn() -> Option<Deck>;

/// What a `check` asks of [`facts`]: the fit facts (`fit`), the collisions (`collisions`),
/// and with them the text boxes whose boxes overlap though their text does not (`boxes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
    /// Overflows, off-slide shapes, near wraps, allowances, empty placeholders, small text,
    /// chart title fonts, row slack and size overrides.
    pub fit: bool,
    /// Collisions.
    pub collisions: bool,
    /// Text boxes whose boxes overlap, among the collisions.
    pub boxes: bool,
    /// The charts' axes whose labels do not fit, laid out for it (`false` where the contrast asked
    /// beside it tells them from the charts it lays out).
    pub labels: bool,
}

impl Wanted {
    /// What a changing call's checks report: fit and collisions, no boxes.
    pub const CHECKS: Wanted = Wanted {
        fit: true,
        collisions: true,
        boxes: false,
        labels: true,
    };
}

/// The shapes `touched` on the slide `entry` (a paragraph's or a run's address names its shape).
fn shapes_on(entry: &SlideEntry, touched: &[String]) -> Vec<String> {
    let on = touched.iter().filter(|a| slide_id_of(a) == Some(entry.id));
    on.map(|a| a.split('/').next().unwrap_or_default().to_owned()).collect()
}

/// The axes of the slide's charts whose labels do not fit, as `asked`: of every chart on a check, of
/// those the call wrote after a change, but for what was so before. `laid`: those of the charts laid
/// out already.
fn labels_told(deck: &Deck, shown: Shown<'_>, asked: &Asked<'_>, laid: Option<Vec<ChartLabels>>) -> Vec<ChartLabels> {
    if !asked.labels {
        return Vec::new();
    }
    let written = asked.wrote.map(|wrote| shapes_on(shown.entry, wrote));
    let mine = |address: &str| {
        // (a slide the call made is written whole: `s:257`)
        let of = |written: &Vec<String>| written.iter().any(|own| own == address || !own.contains('.'));
        written.as_ref().is_none_or(of)
    };
    let found = match laid {
        Some(mut found) => {
            found.retain(|told| mine(&told.target));
            found
        }
        None => chart_labels::of_slide(deck, shown, asked.measuring, &mine),
    };
    chart_labels::new_since(found, asked.before, asked.measuring)
}

/// `entry` measured for what is `asked`, its text in low contrast gathered in `told`, where asked.
fn measure(
    deck: &Deck,
    entry: &SlideEntry,
    asked: &Asked<'_>,
    told: Option<&mut contrast::Told<'_>>,
) -> Option<Measured> {
    let slide = resolve_slide(deck, asked.measuring.office, entry).ok()??;
    let context = SheetContext::new(deck, asked.measuring.office, &entry.part).ok()??;
    let measure = asked.measuring.measure(deck);
    let fitting = asked.measuring.fitting(deck, entry, &measure);
    let (width, height) = deck.size();
    let mut report = slide_report_with(&fitting, &slide, &context, (width as f64, height as f64), asked.boxes);
    let slack = std::mem::take(&mut report.row_slack);
    let empty = empty_placeholders(&context);
    let sheet = Sheet::of(deck, &entry.part).ok()?;
    let ids = sheet.addresses(entry.id);
    let covered = covered::of_slide((deck, entry), (&slide, &context), &fitting, &report, &ids);
    let shown = Shown {
        entry,
        slide: &slide,
        context: &context,
        sheet: &sheet,
    };
    let laid = told.map(|told| told.slide(shown));
    let found = charts::charts(deck, &entry.part, entry.id);
    let defaults = deck.properties().default_text_style.as_ref();
    let pieces: Vec<(Vec<usize>, String, Vec<charts::PieceSize>)> = if asked.minimums.contains_key("chart") {
        found
            .iter()
            .map(|(path, address, chart)| (path.clone(), address.clone(), charts::chart_text(chart, defaults)))
            .collect()
    } else {
        Vec::new()
    };
    let small = text_below(&slide, &ids, &Names::new(deck, entry), asked.minimums, &pieces);
    let titles = found
        .iter()
        .filter_map(|(_, address, chart)| charts::title_font_fix(address, chart))
        .collect();
    let overrides = size_overrides(&slide, &ids);
    let glyphs = glyphs::missing_glyphs(&slide, asked.measuring.office, &ids);
    let on_slide = shapes_on(entry, asked.touched);
    let labels = labels_told(deck, shown, asked, laid);
    let mut latin = glyphs::latin_symbols(&slide, asked.measuring.office, &ids);
    if !asked.touched.is_empty() {
        latin.retain(|l| on_slide.iter().any(|s| l.at.split('/').next() == Some(s.as_str())));
    }
    let typed = if on_slide.is_empty() {
        Vec::new()
    } else {
        let mut found = typefaces((deck, entry, &sheet), &slide, context.fonts(), &ids);
        found.retain(|t| on_slide.contains(&t.shape));
        found
    };
    let told = (!asked.touched.is_empty()).then_some(on_slide.as_slice());
    let boldless = no_bold::no_bold(&slide, &asked.measuring.resolver(deck), &ids, told);
    let hidden = hidden_lines::hidden_lines(&sheet, &ids, told);
    let mut broken = broken_words(&report, &ids);
    if let Some(wrote) = asked.wrote {
        broken.retain(|(at, _)| wrote_at(wrote, at));
    }
    let layout = if on_slide.is_empty() || asked.layout_limit == 0 {
        Vec::new()
    } else {
        let items = measured_items(&fitting, &slide, &context);
        let (boxes, ends) = layout::boxes(&sheet, &slide, &context, &items, entry.id);
        layout_facts(&boxes, &ends, &on_slide, asked.layout_limit)
    };
    Some(Measured {
        report,
        empty,
        ids,
        small,
        titles,
        slack,
        overrides,
        layout,
        glyphs,
        latin,
        typed,
        boldless,
        broken,
        labels,
        covered,
        hidden,
    })
}

/// The fit of each shape holding text on the slide `entry`, by its index path, as PowerPoint
/// draws it (0.1's `slide_report`'s fits); none where the slide cannot be resolved.
#[must_use]
pub fn slide_fits(deck: &Deck, entry: &SlideEntry, measuring: Measuring<'_>) -> Vec<(Vec<usize>, FitFacts)> {
    let (width, height) = deck.size();
    #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
    let size = (width as f64, height as f64);
    measured_slide(deck, entry, measuring, |fitting, slide, context| {
        slide_report_with(fitting, slide, context, size, false).fits
    })
    .unwrap_or_default()
}

/// What `measure` makes of the slide `entry` resolved and fitted as `measuring` measures;
/// `None` where the slide cannot be resolved.
pub(crate) fn measured_slide<T>(
    deck: &Deck,
    entry: &SlideEntry,
    measuring: Measuring<'_>,
    measure: impl FnOnce(&Fitting<'_>, &ResolvedSlide, &SheetContext<'_>) -> T,
) -> Option<T> {
    let slide = resolve_slide(deck, measuring.office, entry).ok()??;
    let context = SheetContext::new(deck, measuring.office, &entry.part).ok()??;
    let fonts = measuring.measure(deck);
    let fitting = measuring.fitting(deck, entry, &fonts);
    Some(measure(&fitting, &slide, &context))
}

/// The fit of the shape `address` names on a slide (`256.5`), as PowerPoint draws it,
/// whether it holds text or not (0.1's `_fit_of`); `None` for anything else.
#[must_use]
pub fn shape_fit(deck: &Deck, address: &str, measuring: Measuring<'_>) -> Option<FitFacts> {
    measured_shape(deck, address, measuring, |fitting, slide, context, path| {
        ooxml_slides_layout::checks::shape_fit(fitting, slide, context, path)
    })
}

/// The fit and the lines of the text of the shape `address` names on a slide, laid out as
/// PowerPoint draws it (0.1's `_lay_out`); `None` for anything else, or a shape with no
/// body laid out.
#[must_use]
pub fn shape_lines(deck: &Deck, address: &str, measuring: Measuring<'_>) -> Option<(FitFacts, LaidLines)> {
    measured_shape(deck, address, measuring, |fitting, slide, _, path| {
        ooxml_slides_layout::checks::lines::shape_lines(fitting, slide, path)
    })
}

/// Each row's height the text of the table `address` names needs, EMU, its stored height (a
/// minimum) left out (0.1's `row_text_heights`: the rows laid out at height 0, each rounded
/// half to even); `None` where it is no table on a slide.
#[must_use]
pub fn table_text_heights(deck: &Deck, address: &str, measuring: Measuring<'_>) -> Option<Vec<i64>> {
    measured_shape(deck, address, measuring, |fitting, slide, _, path| {
        let table = fit_table(fitting, slide, path)?;
        Some(whole_rows(&table.fit.text_heights()))
    })
}

/// Each table `entry` shows (its frame's index path) with each row's height its text needs,
/// EMU, its stored height left out ([`table_text_heights`] for every table of the slide);
/// empty where the slide does not resolve.
#[must_use]
pub fn slide_table_text_heights(
    deck: &Deck,
    entry: &SlideEntry,
    measuring: Measuring<'_>,
) -> Vec<(Vec<usize>, Vec<i64>)> {
    let Some(slide) = resolve_slide(deck, measuring.office, entry).ok().flatten() else {
        return Vec::new();
    };
    let fonts = measuring.measure(deck);
    let fitting = measuring.fitting(deck, entry, &fonts);
    let (_, tables) = ooxml_slides_layout::fit::fit_bodies_and_tables(&fitting, &slide);
    tables
        .into_iter()
        .map(|table| {
            let heights = whole_rows(&table.text_heights());
            (table.path, heights)
        })
        .collect()
}

/// What the cells of the table `address` names need, by which any of its rows' heights follows
/// ([`row_heights`]); `None` where it is no table on a slide.
#[must_use]
pub fn table_needs(deck: &Deck, address: &str, measuring: Measuring<'_>) -> Option<TableNeeds> {
    measured_shape(deck, address, measuring, |fitting, slide, _, path| {
        Some(fit_table(fitting, slide, path)?.fit.needs)
    })
}

/// Each row's height, EMU, as PowerPoint draws a table whose cells need `needs` and whose rows
/// state `stated`.
#[must_use]
#[allow(clippy::cast_precision_loss, reason = "a row's EMU are far below 2^53")]
pub fn row_heights(needs: &TableNeeds, stated: &[i64]) -> Vec<i64> {
    let stated: Vec<f64> = stated.iter().map(|h| *h as f64).collect();
    let heights: Vec<f64> = needs.heights(&stated).iter().map(|h| h.height).collect();
    whole_rows(&heights)
}

/// Rows' heights as whole EMU, rounded half to even, none below 0.
#[allow(clippy::cast_possible_truncation, reason = "a row's EMU are far below 2^53")]
fn whole_rows(heights: &[f64]) -> Vec<i64> {
    heights.iter().map(|h| (h.round_ties_even() as i64).max(0)).collect()
}

/// What `measure` makes of the shape `address` names on a slide: the slide resolved and
/// fitted, and the shape's index path.
pub(crate) fn measured_shape<T>(
    deck: &Deck,
    address: &str,
    measuring: Measuring<'_>,
    measure: impl FnOnce(&Fitting<'_>, &ResolvedSlide, &SheetContext<'_>, &[usize]) -> Option<T>,
) -> Option<T> {
    let (entry, path) = place_of(deck, address)?;
    let slide = resolve_slide(deck, measuring.office, entry).ok()??;
    let context = SheetContext::new(deck, measuring.office, &entry.part).ok()??;
    let fonts = measuring.measure(deck);
    let fitting = measuring.fitting(deck, entry, &fonts);
    measure(&fitting, &slide, &context, &path)
}

/// What `measure` makes of the table `address` names on a slide, laid out with those of its
/// cells `only` names: nothing else of the slide is resolved.
pub(crate) fn measured_table<T>(
    deck: &Deck,
    address: &str,
    only: impl FnOnce(&Table) -> OnlyCells,
    measuring: Measuring<'_>,
    measure: impl FnOnce(&OneTable<'_>) -> Option<T>,
) -> Option<T> {
    let (entry, path) = place_of(deck, address)?;
    let slide = resolve_table(deck, measuring.office, entry, &path, only).ok()??;
    let fonts = measuring.measure(deck);
    let fitting = measuring.fitting(deck, entry, &fonts);
    measure(&fit_table(&fitting, &slide, &path)?)
}

/// The slide of the shape `address` names, and the shape's index path.
fn place_of<'d>(deck: &'d Deck, address: &str) -> Option<(&'d SlideEntry, Vec<usize>)> {
    let entry = deck.slide(slide_id_of(address)?)?;
    if address.contains('/') || !address.contains('.') {
        return None;
    }
    let wanted = address.strip_prefix("s:").unwrap_or(address);
    let sheet = Sheet::of(deck, &entry.part).ok()?;
    let path = sheet
        .shapes()
        .into_iter()
        .find(|s| {
            s.local
                .as_ref()
                .is_some_and(|local| format!("{}.{local}", entry.id) == wanted)
        })?
        .path;
    Some((entry, path))
}

/// The checks after a call that touched `touched` (the addresses it changed or made: a
/// slide's, a shape's, a layout's or a master's), on `deck` as it left it, with `validate`
/// its validation delta and `renumbered` the slide numbers by reference it kept current
/// (`crate::slide_refs::merged`, at most [`LISTED_NUMBERS`] listed) -- 0.1's `checks`.
#[must_use]
pub fn deck_checks(
    deck: &Deck,
    touched: &[String],
    measuring: Measuring<'_>,
    minimums: &TextMinimums,
    checked: (&Validation, &[Value]),
) -> Map<String, Value> {
    let minimums = Minimums {
        text: minimums,
        contrast: None,
        before: None,
        told: &[],
    };
    deck_checks_of(deck, (touched, touched), measuring, minimums, checked)
}

/// The application's minimums a changing call's checks hold its text to.
#[derive(Clone, Copy)]
pub struct Minimums<'a> {
    /// Its sizes.
    pub text: &'a TextMinimums,
    /// Its contrast (`None`: no minimum, or the call changed nothing).
    pub contrast: Option<ContrastAsked<'a>>,
    /// The deck before the call: what its charts showed already is not told again (`None`: all is
    /// told).
    pub before: Option<Before<'a>>,
    /// What the call's reply tells itself, not said again.
    pub told: &'a [Told],
}

/// [`deck_checks`], with the text the call left hard to read (`contrast`), and the words cut in two (`broken_word`) told only of `wrote`: the shapes and cells
/// the call wrote and the slides it made (`s:257`, every shape of it), for a slide or a template it
/// touched otherwise holds words that were cut before it.
#[must_use]
pub fn deck_checks_of(
    deck: &Deck,
    (touched, wrote): (&[String], &[String]),
    measuring: Measuring<'_>,
    Minimums {
        text: minimums,
        contrast,
        before,
        told: said,
    }: Minimums<'_>,
    (validate, renumbered): (&Validation, &[Value]),
) -> Map<String, Value> {
    let mut out = Map::new();
    let mut affects = Map::new();
    let mut wanted: Vec<u32> = touched.iter().filter_map(|a| slide_id_of(a)).collect();
    for address in touched {
        let Some(key) = template_key_of(address) else {
            continue;
        };
        if affects.contains_key(key) {
            continue;
        }
        let Some(part) = template_part(deck, key) else {
            continue; // deleted by the call
        };
        let on: Vec<u32> = deck
            .slides()
            .iter()
            .filter(|s| s.layout.as_deref() == Some(part.as_str()) || s.master.as_deref() == Some(part.as_str()))
            .map(|s| s.id)
            .collect();
        wanted.extend(&on);
        affects.insert(
            key.to_owned(),
            Value::from(on.iter().map(|id| format!("s:{id}")).collect::<Vec<_>>()),
        );
    }
    let slides: Vec<&SlideEntry> = deck.slides().iter().filter(|s| wanted.contains(&s.id)).collect();
    out.insert(
        "slides".into(),
        Value::from(slides.iter().map(|s| format!("s:{}", s.id)).collect::<Vec<_>>()),
    );
    if !affects.is_empty() {
        out.insert("affects".into(), Value::Object(affects));
    }
    let mut told = contrast.map(|asked| contrast::Told::new(deck, measuring, asked));
    let mut facts = Facts::default();
    // layout facts slide by slide in the order the call touched them, at most LAYOUT_LIMIT
    let mut layout: Vec<(u32, Vec<LayoutFact>)> = Vec::new();
    for entry in slides {
        let wanted = LAYOUT_LIMIT.saturating_sub(layout.iter().map(|(_, f)| f.len()).sum());
        let asked = Asked {
            measuring,
            minimums,
            touched,
            wrote: Some(wrote),
            layout_limit: wanted,
            boxes: false,
            labels: true,
            before,
        };
        if let Some(mut measured) = measure(deck, entry, &asked, told.as_mut()) {
            measured.leave_out(said);
            facts.add(&measured);
            facts.labels.add(&measured.labels, chart_labels::slide_size(deck));
            layout.push((entry.id, measured.layout));
        }
    }
    facts.minimums = minimums.clone();
    facts.gone = missing_slides(deck, &wanted);
    facts.into(deck, &mut out, Wanted::CHECKS);
    if let Some(mut told) = told {
        told.others(&wanted);
        told.into(&mut out);
    }
    let listed = listed_layout(touched, &layout);
    if !listed.is_empty() {
        out.insert("layout".into(), Value::from(listed));
    }
    with_last(out, validate, renumbered)
}

/// The layout facts found on each slide (`layout`) as the reply lists them: in the order the call
/// `touched` the slides' shapes, at most [`LAYOUT_LIMIT`].
fn listed_layout(touched: &[String], layout: &[(u32, Vec<LayoutFact>)]) -> Vec<Value> {
    let mut listed = Vec::new();
    let mut order: Vec<u32> = Vec::new();
    for id in touched
        .iter()
        .filter(|a| a.split('/').next().is_some_and(|h| h.contains('.')))
        .filter_map(|a| slide_id_of(a))
    {
        if !order.contains(&id) {
            order.push(id);
        }
    }
    for id in order {
        if let Some((_, found)) = layout.iter().find(|(s, _)| *s == id) {
            listed.extend(
                found
                    .iter()
                    .take(LAYOUT_LIMIT - listed.len().min(LAYOUT_LIMIT))
                    .map(layout::fact_json),
            );
        }
        if listed.len() >= LAYOUT_LIMIT {
            break;
        }
    }
    listed
}

/// A call's checks `out` with their last entries: the slide numbers by reference it kept
/// current (at most [`LISTED_NUMBERS`], with their total where there are more), then its
/// validation delta.
fn with_last(mut out: Map<String, Value>, validate: &Validation, renumbered: &[Value]) -> Map<String, Value> {
    if !renumbered.is_empty() {
        let kept: Vec<Value> = renumbered.iter().take(LISTED_NUMBERS).cloned().collect();
        out.insert("slide_numbers".into(), Value::from(kept));
        if renumbered.len() > LISTED_NUMBERS {
            out.insert("slide_numbers_total".into(), Value::from(renumbered.len()));
        }
    }
    out.insert("validate".into(), validate.to_json());
    out
}

/// The fit and collision facts of the slides `ids` (those the deck still has), in their
/// order, as `check` lists what `wanted` asks (0.1's `facts`); measured as `measuring` says
/// (date fields at its clock, its font folders' faces), text below `minimums` listed.
#[must_use]
pub fn facts(
    deck: &Deck,
    ids: &[u32],
    measuring: Measuring<'_>,
    minimums: &TextMinimums,
    wanted: Wanted,
) -> Map<String, Value> {
    let asked = Asked {
        measuring,
        minimums,
        touched: &[],
        wrote: None,
        layout_limit: 0,
        boxes: wanted.boxes,
        labels: wanted.labels,
        before: None,
    };
    let mut facts = Facts {
        minimums: minimums.clone(),
        ..Facts::default()
    };
    for entry in ids.iter().filter_map(|id| deck.slide(*id)) {
        if let Some(measured) = measure(deck, entry, &asked, None) {
            facts.add(&measured);
            facts.labels.add(&measured.labels, chart_labels::slide_size(deck));
        }
    }
    if wanted.fit {
        facts.gone = missing_slides(deck, ids);
    }
    let mut out = Map::new();
    facts.into(deck, &mut out, wanted);
    out
}

/// The part of the layout or master `key` names (`L2`, `M0`).
fn template_part(deck: &Deck, key: &str) -> Option<String> {
    let sheet = ooxml_slides::Sheet::parse(key)?;
    deck.template(&sheet).ok()?.map(|t| t.part)
}

/// The facts of the slides measured so far, as the reply lists them.
#[derive(Default)]
struct Facts {
    overflows: Vec<Value>,
    off_slide: Vec<Value>,
    collisions: Vec<Value>,
    near_wrap: Vec<Value>,
    allowance: Vec<Value>,
    empty: Vec<Value>,
    rows: bool,
    small: Vec<SmallText>,
    titles: Vec<Value>,
    slack: Vec<Value>,
    overrides: Vec<SizeOverride>,
    glyphs: Vec<glyphs::MissingGlyph>,
    latin: Vec<glyphs::LatinSymbols>,
    typed: Vec<Typed>,
    boldless: Vec<(String, String)>,
    broken: Vec<(String, Broken)>,
    /// The slide numbers written by reference whose slide is gone (`missing_slides`).
    gone: Vec<Value>,
    labels: chart_labels::Told,
    covered: Vec<covered::Covered>,
    hidden: Vec<Value>,
    minimums: TextMinimums,
}

impl Facts {
    fn add(&mut self, measured: &Measured) {
        self.small.extend(measured.small.iter().cloned());
        self.titles.extend(measured.titles.iter().cloned());
        self.overrides.extend(measured.overrides.iter().cloned());
        self.glyphs.extend(measured.glyphs.iter().cloned());
        self.latin.extend(measured.latin.iter().cloned());
        self.typed.extend(measured.typed.iter().cloned());
        self.boldless.extend(measured.boldless.iter().cloned());
        self.broken.extend(measured.broken.iter().cloned());
        self.covered.extend(measured.covered.iter().cloned());
        self.hidden.extend(measured.hidden.iter().cloned());
        let id = |path: &[usize]| measured.id(path);
        for table in &measured.slack {
            self.slack.push(row_slack_json(id(&table.path), table));
        }
        for placeholder in &measured.empty {
            let mut entry = Map::new();
            entry.insert("shape".into(), id(&placeholder.path));
            entry.insert(
                "type".into(),
                Value::from(placeholder.kind.as_deref().unwrap_or("content")),
            );
            entry.insert("idx".into(), placeholder.idx.map_or(Value::Null, Value::from));
            self.empty.push(Value::Object(entry));
        }
        let crossed = crossed::Crossed::of(&measured.report.problems);
        for problem in &measured.report.problems {
            if crossed.told(problem) {
                continue;
            }
            let mut entry = Map::new();
            match problem {
                Problem::Overflow { path, fit } => {
                    entry.insert("shape".into(), id(path));
                    if let Value::Object(fit) = fit_json(fit) {
                        entry.extend(fit);
                    }
                    self.overflows.push(Value::Object(entry));
                }
                Problem::Overlap {
                    detail,
                    shape,
                    other,
                    amount,
                } => {
                    entry.insert("detail".into(), Value::from(detail.name()));
                    entry.insert("shape".into(), id(shape));
                    entry.insert("other".into(), id(other));
                    if matches!(detail, Overlap::Line | Overlap::Edge) {
                        entry.insert("crossing".into(), pt(*amount as f64));
                    } else if *detail == Overlap::Past {
                        entry.insert("past".into(), pt(*amount as f64));
                    } else {
                        entry.insert("area".into(), covered::area(*amount));
                    }
                    self.collisions.push(Value::Object(entry));
                }
                Problem::OffSlide { path, past, text, rows } => {
                    entry.insert("shape".into(), id(path));
                    entry.insert("past".into(), pt(*past as f64));
                    if *text {
                        entry.insert("text".into(), Value::Bool(true));
                    }
                    if let Some(rows) = rows {
                        entry.insert("rows_past".into(), Value::from(vec![rows.first, rows.last]));
                        entry.insert("rows_fit".into(), Value::from(rows.fit));
                        self.rows = true;
                    }
                    self.off_slide.push(Value::Object(entry));
                }
            }
        }
        self.collisions.extend(crossed.entries(&id));
        self.add_near(measured);
    }

    /// The texts of `measured` that almost wrap or almost overflow.
    fn add_near(&mut self, measured: &Measured) {
        let id = |path: &[usize]| measured.id(path);
        for (path, fit) in &measured.report.fits {
            if let (true, Some(margin)) = (fit.near_wrap(), fit.margin_to_break) {
                let mut entry = Map::new();
                entry.insert("shape".into(), id(path));
                entry.insert("margin".into(), pt(margin as f64));
                self.near_wrap.push(Value::Object(entry));
            }
            if !fit.overflows() && fit.overflow > 0 {
                let mut entry = Map::new();
                entry.insert("shape".into(), id(path));
                entry.insert("over".into(), pt(fit.overflow as f64));
                entry.insert("allowance".into(), pt(fit.slack as f64));
                self.allowance.push(Value::Object(entry));
            }
        }
    }

    /// The facts `wanted` asks for, as the reply lists them.
    fn into(mut self, deck: &Deck, out: &mut Map<String, Value>, wanted: Wanted) {
        let collisions = std::mem::take(&mut self.collisions);
        let covered = std::mem::take(&mut self.covered);
        if wanted.fit {
            self.fit_into(out);
        }
        if wanted.collisions {
            covered::list(deck, collisions, &covered, out);
        }
    }

    fn fit_into(self, out: &mut Map<String, Value>) {
        out.insert("overflows".into(), Value::Array(self.overflows));
        out.insert("off_slide".into(), Value::Array(self.off_slide));
        if !self.near_wrap.is_empty() {
            out.insert("near_wrap".into(), Value::Array(self.near_wrap));
            out.insert("near_wrap_note".into(), Value::from(NEAR_WRAP_NOTE));
        }
        broken::list(&self.broken, out);
        if !self.allowance.is_empty() {
            out.insert("within_allowance".into(), Value::Array(self.allowance));
            out.insert("allowance_note".into(), Value::from(ALLOWANCE_NOTE));
        }
        if self.rows {
            out.insert("rows_note".into(), Value::from(ROWS_NOTE));
        }
        if !self.empty.is_empty() {
            out.insert("empty_placeholders".into(), Value::Array(self.empty));
            out.insert("empty_placeholders_note".into(), Value::from(EMPTY_PLACEHOLDERS_NOTE));
        }
        if !self.small.is_empty() {
            out.insert(
                "small_text".into(),
                Value::from(small_text_json(&self.small, &self.minimums)),
            );
            out.insert(
                "small_text_note".into(),
                Value::from(small_text_note(&self.minimums, &self.small)),
            );
        }
        if !self.titles.is_empty() {
            out.insert("chart_title_font".into(), Value::Array(self.titles));
            out.insert("chart_title_font_note".into(), Value::from(CHART_TITLE_FONT_NOTE));
        }
        if !self.slack.is_empty() {
            out.insert("row_slack".into(), Value::Array(self.slack));
            out.insert("row_slack_note".into(), Value::from(ROW_SLACK_NOTE));
        }
        hidden_lines::list(self.hidden, out);
        if !self.overrides.is_empty() {
            out.insert("overrides".into(), Value::from(size_overrides_json(&self.overrides)));
            out.insert("overrides_note".into(), Value::from(OVERRIDES_NOTE));
        }
        if !self.glyphs.is_empty() {
            let listed = self
                .glyphs
                .iter()
                .take(glyphs::MISSING_GLYPHS_LISTED)
                .map(glyphs::MissingGlyph::json);
            out.insert("missing_glyphs".into(), Value::from(listed.collect::<Vec<_>>()));
            if self.glyphs.len() > glyphs::MISSING_GLYPHS_LISTED {
                out.insert("missing_glyphs_total".into(), Value::from(self.glyphs.len()));
            }
            out.insert("missing_glyphs_note".into(), Value::from(glyphs::MISSING_GLYPHS_NOTE));
        }
        if !self.latin.is_empty() {
            let listed = self
                .latin
                .iter()
                .take(glyphs::LATIN_SYMBOLS_LISTED)
                .map(glyphs::LatinSymbols::json);
            out.insert("latin_symbols".into(), Value::from(listed.collect::<Vec<_>>()));
            if self.latin.len() > glyphs::LATIN_SYMBOLS_LISTED {
                out.insert("latin_symbols_total".into(), Value::from(self.latin.len()));
            }
            out.insert("latin_symbols_note".into(), Value::from(glyphs::LATIN_SYMBOLS_NOTE));
        }
        if !self.typed.is_empty() {
            let (listed, left_out) = typefaces_json(&self.typed, typefaces::PER_SLIDE);
            let note = typefaces::note(&listed);
            out.insert("non_theme_fonts".into(), Value::from(listed));
            if left_out > 0 {
                out.insert("non_theme_fonts_left_out".into(), Value::from(left_out));
            }
            out.insert("non_theme_fonts_note".into(), Value::from(note));
        }
        self.labels.into(out);
        no_bold::list(&self.boldless, out);
        if !self.gone.is_empty() {
            out.insert("missing_slides".into(), Value::Array(self.gone));
            out.insert("missing_slides_note".into(), Value::from(MISSING_SLIDES_NOTE));
        }
    }
}

/// `row_slack`'s entry for a table (0.1's `row_slack_json`): its rows stored taller than their
/// text, points, at most [`ROW_SLACK_ROWS`], and the `fit_rows` call that fits them.
fn row_slack_json(shape: Value, table: &RowSlack) -> Value {
    let rows: Vec<Value> = table
        .rows
        .iter()
        .take(ROW_SLACK_ROWS)
        .map(|(row, stored, text)| {
            let mut entry = Map::new();
            entry.insert("row".into(), Value::from(*row));
            entry.insert("h".into(), pt(*stored));
            entry.insert("text".into(), pt(*text));
            Value::Object(entry)
        })
        .collect();
    let mut fix = Map::new();
    fix.insert("tool".into(), Value::from("ppt_edit_table"));
    fix.insert("target".into(), shape.clone());
    fix.insert("action".into(), Value::from("fit_rows"));
    let mut entry = Map::new();
    entry.insert("shape".into(), shape);
    entry.insert("rows".into(), Value::from(rows));
    entry.insert("fix".into(), Value::Object(fix));
    if table.rows.len() > ROW_SLACK_ROWS {
        entry.insert("more".into(), Value::from(table.rows.len() - ROW_SLACK_ROWS));
    }
    Value::Object(entry)
}

pub use told::Told;

mod broken;
pub(crate) mod chart_labels;
mod charts;
mod contrast;
pub(crate) mod covered;
mod crossed;
pub(crate) mod glyphs;
mod hidden_lines;
mod layout;
mod no_bold;
pub(crate) mod room;
mod text_facts;
mod told;
pub(crate) mod typefaces;

#[cfg(test)]
mod tests;
