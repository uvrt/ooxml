//! Owns: a text body resolved through its chain ([`crate::text_chain`]), as pptx2svg 0.3.10
//! resolves it (`resolve/text.py`):
//! - the styles by level ([`StyleChain`]): each layer's `lvl<n>pPr`, nearest first, with
//!   whether its decorations reach a run (only the body's own list style's, a `fontRef`'s
//!   and a table style's do: underline, strike, baseline and highlight are not inherited
//!   from a layout, master or default style; size, faces, colour, bold, italic and language
//!   are) and the part its relationships are read in;
//! - body properties merged master, layout, own, each stated property over the one below;
//! - a paragraph's properties, each the first stated along its own `a:pPr` and its level's
//!   styles;
//! - a run's properties over its paragraph's `a:defRPr` and its level's styles, with the
//!   theme's faces expanded (`+mn-lt`...), a face nothing states taken from the theme's body
//!   face (Arial in a plain text box, as PowerPoint draws one), and colours made concrete.
//!
//! Must not: lay text out, measure it, choose the face that draws East Asian characters
//! (the face a run names is resolved; which installed face draws it is the layout's), or
//! evaluate a field (a run keeps its field type and cached text: the text layout's).

use crate::text_chain::{
    default_paragraph_fallback, layers, unstated_colour, unstated_size, Holder, Layer, MasterStyle, Source,
};
use ooxml_colour::{ColourContext, SourceColour};
use ooxml_drawingml::drawable::{self, Colour, Hyperlink};
use ooxml_drawingml::read::theme::FontScheme;
use ooxml_drawingml::text::{
    Autofit, BodyProperties, Bullet, Capitals, Kern, ListStyle, ParagraphProperties, RunProperties, Spacing, TextBody,
    TextFill,
};
use ooxml_fonts::symbols::symbol_face;
use ooxml_slides::model::TextStyles;

/// One layer's list style, as the chain walks it.
#[derive(Debug, Clone, Copy)]
pub struct StyleEntry<'a> {
    /// Which layer it is.
    pub layer: Layer,
    /// Its style.
    pub style: &'a ListStyle,
    /// Whether its decorations reach a run.
    pub decorations: bool,
    /// The part its relationships are read in (`None`: the part being resolved).
    pub part: Option<&'a str>,
    /// Whether its `defPPr` stands in for a level it does not have.
    pub fallback: bool,
}

impl<'a> StyleEntry<'a> {
    /// Its properties for 0-based `level`.
    #[must_use]
    pub fn level(&self, level: usize) -> Option<&'a ParagraphProperties> {
        match self.style.levels.get(level) {
            Some(Some(found)) => Some(found),
            _ if self.fallback => self.style.default.as_ref(),
            _ => None,
        }
    }
}

/// Where a text body's inherited styles come from.
#[derive(Debug, Clone, Copy, Default)]
pub struct Inherited<'a> {
    /// The layout placeholder's body, and the layout's part.
    pub layout: Option<(&'a TextBody, &'a str)>,
    /// The master placeholder's body, and the master's part.
    pub master: Option<(&'a TextBody, &'a str)>,
    /// The master's text styles, and the master's part.
    pub master_styles: Option<(&'a TextStyles, &'a str)>,
    /// The presentation's default text style, and its part.
    pub default_style: Option<(&'a ListStyle, &'a str)>,
    /// A shape's `fontRef` or a table style's `a:tcTxStyle`, as a list style of a
    /// `defPPr` only.
    pub extra: Option<&'a ListStyle>,
}

/// The styles a body's levels inherit from, nearest first.
#[derive(Debug, Clone)]
pub struct StyleChain<'a> {
    /// The holder.
    pub holder: Holder,
    /// The entries.
    pub entries: Vec<StyleEntry<'a>>,
}

impl<'a> StyleChain<'a> {
    /// The chain of `own` (a body's list style), held by `holder` (a placeholder of type
    /// `kind`), over `inherited`.
    #[must_use]
    pub fn new(own: Option<&'a ListStyle>, holder: Holder, kind: Option<&str>, inherited: &Inherited<'a>) -> Self {
        let fallback = default_paragraph_fallback(holder);
        let mut entries = Vec::new();
        let mut push = |layer, style: Option<&'a ListStyle>, decorations, part: Option<&'a str>, fallback| {
            if let Some(style) = style {
                entries.push(StyleEntry {
                    layer,
                    style,
                    decorations,
                    part,
                    fallback,
                });
            }
        };
        for layer in layers(holder, kind) {
            match layer {
                Layer::ListStyle => push(layer, own, true, None, fallback),
                Layer::Layout => {
                    let (body, part) = inherited.layout.unzip();
                    push(layer, body.and_then(|b| b.list_style.as_ref()), false, part, fallback);
                }
                Layer::Master => {
                    let (body, part) = inherited.master.unzip();
                    push(layer, body.and_then(|b| b.list_style.as_ref()), false, part, fallback);
                }
                Layer::FontRef | Layer::TableStyle => push(layer, inherited.extra, true, None, true),
                Layer::MasterText(which) => {
                    let (styles, part) = inherited.master_styles.unzip();
                    // the shared text_chain names the style by placeholder type; pptx2svg asks
                    // the master for it with the shape's type only when it is a placeholder
                    let which = if matches!(holder, Holder::Placeholder | Holder::Notes) {
                        which
                    } else {
                        MasterStyle::Other
                    };
                    let style = styles.and_then(|s| match which {
                        MasterStyle::Title => s.title.as_ref(),
                        MasterStyle::Body => s.body.as_ref(),
                        MasterStyle::Other => s.other.as_ref(),
                        MasterStyle::Notes => s.notes.as_ref(),
                    });
                    push(layer, style, false, part, fallback);
                }
                Layer::DefaultTextStyle => {
                    let (style, part) = inherited.default_style.unzip();
                    push(layer, style, false, part, fallback);
                }
            }
        }
        StyleChain { holder, entries }
    }

    /// Each entry's properties for 0-based `level`, nearest first, with the entry.
    pub fn level(&self, level: usize) -> impl Iterator<Item = (&StyleEntry<'a>, Option<&'a ParagraphProperties>)> {
        self.entries.iter().map(move |e| (e, e.level(level)))
    }
}

/// What resolving needs beside the chain: the colours, the theme's faces, whether the body
/// is a plain text box (no placeholder but a date, a footer or a number, no `fontRef`, no table
/// cell: its unstated face is Arial), and a run's hyperlink by relationship id.
pub struct Resolving<'c> {
    /// The slide's colours.
    pub colours: &'c ColourContext,
    /// The theme's font scheme (`None`: no theme).
    pub fonts: Option<&'c FontScheme>,
    /// Whether the body is a plain text box, or a date, a footer or a number.
    pub plain: bool,
    /// A hyperlink by relationship id, in the part being resolved.
    pub link: &'c dyn Fn(&str) -> Option<String>,
}

/// A paragraph resolved: its properties, a picture bullet by relationship with the part to
/// read it in (the bullet in `properties` is then `None`), its runs and its end mark's
/// properties.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedParagraph {
    /// Its properties.
    pub properties: drawable::ParagraphProperties,
    /// A picture bullet: `(relationship id, the part it is in: None for the body's own)`.
    pub picture_bullet: Option<(String, Option<String>)>,
    /// Its runs.
    pub runs: Vec<ResolvedRun>,
    /// `a:endParaRPr` resolved.
    pub end: Option<drawable::RunProperties>,
    /// The size its level takes from its layout's or master's placeholder or the master's
    /// text style, points, unscaled: the first stated below the body's own list style, where
    /// that is a layout's or master's (`None` where the first is the presentation's or none
    /// states one; pptx-agent 0.1's `template_size`).
    pub template_size: Option<f64>,
    /// Space before and after as stated along the chain, `None` where nothing states it (a
    /// stated `0%` is a share of a line; pptx-agent 0.1's `paragraph_layout` tells them apart).
    pub stated_spacing: (Option<Spacing>, Option<Spacing>),
    /// The size, points, unscaled, a run with nothing of its own is drawn at here (an empty
    /// paragraph's, with no `a:endParaRPr`): the first its own defaults and its level's
    /// (its list style, its layout's and master's placeholders, the master's text style)
    /// state, else [`crate::text_chain::DEFAULT_SIZE`] (pptx-agent 0.1's `effective.size`
    /// of a paragraph without a run).
    pub default_size: f64,
}

/// A run resolved: its text (a field's cached text), its field type and its properties.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedRun {
    /// Its text.
    pub text: String,
    /// `a:fld@type`.
    pub field_type: Option<String>,
    /// Its language (`a:rPr@lang`, else the first its defaults state): what a date field is
    /// formatted in.
    pub lang: Option<String>,
    /// Its properties.
    pub properties: drawable::RunProperties,
    /// Its colour as stated, unresolved: the nearest along the way (pptx-agent 0.1's
    /// `color_source`, what a fix writes to give another run this colour).
    pub stated_colour: Option<SourceColour>,
    /// Where each of its stated properties comes from.
    pub sources: RunSources,
    /// The faces its template states for it, as stated (`+mn-lt`, a name): what it would
    /// take with the slide's own faces taken out ([`template_faces`]).
    pub template_faces: TemplateFaces,
}

/// The faces a run's template states for it, unexpanded: the first a layout's or master's
/// placeholder, the master's text style, the presentation's `defaultTextStyle` or a shape's
/// `fontRef` states per slot (not the run, its paragraph, its body's own list style or a
/// table style); `None` where none does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TemplateFaces {
    /// The Latin face.
    pub latin: Option<String>,
    /// The East Asian face.
    pub east_asian: Option<String>,
    /// The complex-script face.
    pub complex_script: Option<String>,
}

/// Whether `source` is the template's: a layout's or master's placeholder, the master's text
/// style, `defaultTextStyle` or a `fontRef`.
#[must_use]
pub fn is_template(source: Source) -> bool {
    matches!(
        source,
        Source::Layer(
            Layer::Layout | Layer::Master | Layer::MasterText(_) | Layer::DefaultTextStyle | Layer::FontRef,
            _
        )
    )
}

/// The faces `defaults` (a run's, nearest first) give from the template's layers.
fn template_faces(defaults: &[Default<'_>]) -> TemplateFaces {
    let mut out = TemplateFaces::default();
    for (props, _, source) in defaults {
        let Some(p) = props.filter(|_| is_template(*source)) else {
            continue;
        };
        let stated = |v: &Option<String>| v.as_ref().filter(|f| !f.is_empty()).cloned();
        out.latin = out.latin.or_else(|| stated(&p.latin));
        out.east_asian = out.east_asian.or_else(|| stated(&p.east_asian));
        out.complex_script = out.complex_script.or_else(|| stated(&p.complex_script));
    }
    out
}

/// Where a run's properties come from, each tied to the value it gave; `None` where nothing
/// on the way states it (the value is then the default).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunSources {
    /// The size.
    pub size: Option<Source>,
    /// The character spacing.
    pub spacing: Option<Source>,
    /// The size its letters are kerned from.
    pub kern: Option<Source>,
    /// Whether it is shown in capitals.
    pub capitals: Option<Source>,
    /// The Latin face.
    pub latin: Option<Source>,
    /// The East Asian face.
    pub east_asian: Option<Source>,
    /// The complex-script face.
    pub complex_script: Option<Source>,
    /// The symbol face (`a:sym`).
    pub symbol: Option<Source>,
    /// The colour.
    pub colour: Option<Source>,
    /// Bold.
    pub bold: Option<Source>,
    /// Italic.
    pub italic: Option<Source>,
    /// The language.
    pub lang: Option<Source>,
    /// The alternative language.
    pub alt_lang: Option<Source>,
    /// The underline.
    pub underline: Option<Source>,
    /// The underline's style.
    pub underline_style: Option<Source>,
    /// The strikethrough.
    pub strike: Option<Source>,
    /// The baseline shift.
    pub baseline: Option<Source>,
    /// The highlight.
    pub highlight: Option<Source>,
    /// The text outline.
    pub outline: Option<Source>,
    /// A fill that is not one colour, stated nearer than any colour: the run is drawn with it,
    /// not with one colour (measured: `text-fill-non-solid-2026-12-02`). The drawn colour
    /// stays the nearest stated one, as painting draws it until the painter reads such fills.
    pub other_fill: Option<(TextFill, Source)>,
}

/// A text body resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedBody {
    /// Its body properties.
    pub properties: drawable::BodyProperties,
    /// Its paragraphs.
    pub paragraphs: Vec<ResolvedParagraph>,
}

/// `body` resolved through `chain`, its body properties over `inherited` (nearest first).
#[must_use]
pub fn body(
    body: &TextBody,
    inherited: &[Option<&BodyProperties>],
    chain: &StyleChain<'_>,
    at: &Resolving<'_>,
) -> ResolvedBody {
    let mut merged: Option<BodyProperties> = None;
    for layer in inherited.iter().rev() {
        merged = merge_body(merged, *layer);
    }
    merged = merge_body(merged, body.properties.as_ref());
    ResolvedBody {
        properties: body_properties(merged.as_ref()),
        paragraphs: body.paragraphs.iter().map(|p| paragraph(p, chain, at)).collect(),
    }
}

/// `local` over `inherited`, each stated property winning; then only a `normAutofit` keeps
/// a scale (the other two reset it).
fn merge_body(inherited: Option<BodyProperties>, local: Option<&BodyProperties>) -> Option<BodyProperties> {
    let Some(local) = local else {
        return inherited;
    };
    let mut merged = inherited.unwrap_or_default();
    macro_rules! over {
        ($($f:ident),*) => {$(if local.$f.is_some() { merged.$f = local.$f.clone(); })*};
    }
    over!(
        inset_left,
        inset_right,
        inset_top,
        inset_bottom,
        anchor,
        anchor_centre,
        wrap,
        autofit,
        font_scale,
        line_reduction,
        columns,
        column_spacing,
        vert,
        rotation,
        tab_size
    );
    match merged.autofit {
        Some(Autofit::Normal) => {
            merged.font_scale = Some(merged.font_scale.unwrap_or(1.0));
            merged.line_reduction = Some(merged.line_reduction.unwrap_or(0.0));
        }
        Some(Autofit::Shape | Autofit::None) => {
            merged.font_scale = Some(1.0);
            merged.line_reduction = Some(0.0);
        }
        None => {}
    }
    Some(merged)
}

fn body_properties(stated: Option<&BodyProperties>) -> drawable::BodyProperties {
    let default = drawable::BodyProperties::default();
    let Some(p) = stated else {
        return default;
    };
    drawable::BodyProperties {
        anchor: p.anchor.clone().filter(|a| !a.is_empty()).unwrap_or(default.anchor),
        anchor_centre: p.anchor_centre.unwrap_or(default.anchor_centre),
        margin_left: p.inset_left.unwrap_or(default.margin_left),
        margin_right: p.inset_right.unwrap_or(default.margin_right),
        margin_top: p.inset_top.unwrap_or(default.margin_top),
        margin_bottom: p.inset_bottom.unwrap_or(default.margin_bottom),
        wrap: p.wrap.clone().filter(|w| !w.is_empty()).unwrap_or(default.wrap),
        auto_fit: match p.autofit {
            Some(Autofit::Normal) => "normAutofit".into(),
            Some(Autofit::Shape) => "spAutofit".into(),
            Some(Autofit::None) => "noAutofit".into(),
            None => default.auto_fit,
        },
        font_scale: p.font_scale.unwrap_or(1.0),
        line_reduction: p.line_reduction.unwrap_or(0.0),
        columns: p.columns.unwrap_or(1),
        column_spacing: p.column_spacing.unwrap_or(0.0),
        vert: p.vert.clone().filter(|v| !v.is_empty()).unwrap_or(default.vert),
        rotation: p.rotation.unwrap_or(0.0) / 60_000.0,
        default_tab_size: p.tab_size.unwrap_or(default.default_tab_size),
        line_share: default.line_share,
    }
}

/// A paragraph's 0-based outline level, for its styles (a level stated 0 or none is 0).
fn style_level(own: Option<&ParagraphProperties>) -> usize {
    own.and_then(|p| p.level)
        .filter(|l| *l != 0)
        .map_or(0, |l| usize::try_from(l).unwrap_or(usize::MAX))
}

fn paragraph(p: &ooxml_drawingml::text::Paragraph, chain: &StyleChain<'_>, at: &Resolving<'_>) -> ResolvedParagraph {
    let own = p.properties.as_ref();
    let level = style_level(own);
    let levels: Vec<(&StyleEntry<'_>, Option<&ParagraphProperties>)> = chain.level(level).collect();
    let (properties, picture_bullet) = paragraph_properties(own, &levels, at);
    let mut defaults: Vec<Default<'_>> = vec![(own.and_then(|p| p.default_run.as_ref()), true, Source::Paragraph)];
    defaults.extend(levels.iter().map(|(e, props)| {
        (
            props.and_then(|p| p.default_run.as_ref()),
            e.decorations,
            Source::Layer(e.layer, level),
        )
    }));
    ResolvedParagraph {
        properties,
        picture_bullet,
        runs: p
            .runs
            .iter()
            .map(|r| {
                let (mut properties, sources) = run(r.properties.as_ref(), &defaults, at);
                properties.font_size = properties.font_size.or(unstated_size(chain.holder));
                if properties.colour.is_none() && sources.other_fill.is_none() {
                    properties.colour = unstated_colour(chain.holder).and_then(|c| colour(at, Some(&c)));
                }
                ResolvedRun {
                    text: r.text.clone(),
                    field_type: r.field_type.clone(),
                    lang: r
                        .properties
                        .as_ref()
                        .and_then(|p| p.lang.clone())
                        .or_else(|| defaults.iter().find_map(|(p, ..)| p.and_then(|p| p.lang.clone()))),
                    stated_colour: r
                        .properties
                        .as_ref()
                        .and_then(|p| p.colour.clone())
                        .or_else(|| defaults.iter().find_map(|(p, ..)| p.and_then(|p| p.colour.clone()))),
                    properties,
                    sources,
                    template_faces: template_faces(&defaults),
                }
            })
            .collect(),
        end: p.end.as_ref().map(|e| run(Some(e), &defaults, at).0),
        stated_spacing: (
            stated(own, &levels, |p| p.space_before),
            stated(own, &levels, |p| p.space_after),
        ),
        default_size: defaults
            .iter()
            .find_map(|(p, ..)| p.and_then(|p| p.size))
            .unwrap_or(crate::text_chain::DEFAULT_SIZE),
        template_size: levels
            .iter()
            .filter(|(e, _)| e.layer != Layer::ListStyle)
            .find_map(|(e, props)| {
                props
                    .and_then(|p| p.default_run.as_ref())
                    .and_then(|r| r.size)
                    .map(|size| (e.layer, size))
            })
            .and_then(|(layer, size)| {
                matches!(layer, Layer::Layout | Layer::Master | Layer::MasterText(_)).then_some(size)
            }),
    }
}

/// The first of the paragraph's own properties and its level's styles that states `get`.
fn stated<T>(
    own: Option<&ParagraphProperties>,
    levels: &[(&StyleEntry<'_>, Option<&ParagraphProperties>)],
    get: impl Fn(&ParagraphProperties) -> Option<T>,
) -> Option<T> {
    own.and_then(&get)
        .or_else(|| levels.iter().find_map(|(_, p)| p.and_then(&get)))
}

/// A paragraph's properties: each the first stated along its own and its level's styles.
#[allow(clippy::type_complexity)]
fn paragraph_properties(
    own: Option<&ParagraphProperties>,
    levels: &[(&StyleEntry<'_>, Option<&ParagraphProperties>)],
    at: &Resolving<'_>,
) -> (drawable::ParagraphProperties, Option<(String, Option<String>)>) {
    // (properties, the part they are read in: None for the body's own part)
    let along: Vec<(&ParagraphProperties, Option<&str>)> = own
        .map(|p| (p, None))
        .into_iter()
        .chain(levels.iter().filter_map(|(e, p)| p.map(|p| (p, e.part))))
        .collect();
    let pick = |get: &dyn Fn(&ParagraphProperties) -> bool| along.iter().find(|(p, _)| get(p)).copied();
    macro_rules! first {
        ($f:ident) => {
            pick(&|p| p.$f.is_some()).and_then(|(p, _)| p.$f.clone())
        };
    }
    let (bullet, picture) = match pick(&|p| p.bullet.is_some()) {
        Some((p, part)) => match &p.bullet {
            Some(Bullet::Picture(rel)) => (None, Some((rel.clone(), part.map(str::to_owned)))),
            Some(Bullet::None) => (Some(drawable::Bullet::None), None),
            Some(Bullet::Char(c)) => (Some(drawable::Bullet::Char(c.clone())), None),
            Some(Bullet::AutoNumber { scheme, start }) => (
                Some(drawable::Bullet::AutoNumber {
                    scheme: scheme.clone(),
                    start: *start,
                }),
                None,
            ),
            None => (None, None),
        },
        None => (None, None),
    };
    let bullet_colour: Option<SourceColour> = first!(bullet_colour);
    (
        drawable::ParagraphProperties {
            alignment: Some(first!(align).filter(|a| !a.is_empty()).unwrap_or_else(|| "l".into())),
            line_spacing: first!(line_spacing),
            space_before: first!(space_before).unwrap_or(Spacing::Percent(0.0)),
            space_after: first!(space_after).unwrap_or(Spacing::Percent(0.0)),
            level: own.and_then(|p| p.level).unwrap_or(0),
            bullet,
            bullet_font: first!(bullet_font),
            bullet_colour: colour(at, bullet_colour.as_ref()),
            bullet_size_percent: first!(bullet_size_percent),
            bullet_size_points: first!(bullet_size_points),
            margin_left: first!(margin_left),
            indent: first!(indent),
            tab_stops: first!(tabs).unwrap_or_default(),
            hanging_punct: first!(hanging_punct).unwrap_or(true),
        },
        picture,
    )
}

/// A level's run defaults: its `defRPr`, whether its decorations reach a run, and its source.
type Default<'a> = (Option<&'a RunProperties>, bool, Source);

/// The capitals `stated` for text in `family`: a symbol face's letters are codes, which
/// PowerPoint keeps (text-caps.json: `symbol-all`).
fn capitals(stated: Option<Capitals>, family: Option<&str>) -> Capitals {
    match stated.unwrap_or_default() {
        Capitals::None => Capitals::None,
        _ if family.and_then(symbol_face).is_some() => Capitals::None,
        stated => stated,
    }
}

/// The outline of letters `m` states: none of no width, or of a colour that names nothing.
fn outline(m: &RunProperties, at: &Resolving<'_>) -> Option<drawable::TextOutline> {
    Some(drawable::TextOutline {
        width: m.outline_width.filter(|w| *w != 0.0)?,
        colour: colour(at, m.outline_colour.as_ref())?,
    })
}

/// A run's properties over `defaults` (its paragraph's `defRPr` first, then each level
/// style's, each with whether its decorations reach the run), with where each comes from.
fn run(
    local: Option<&RunProperties>,
    defaults: &[Default<'_>],
    at: &Resolving<'_>,
) -> (drawable::RunProperties, RunSources) {
    let mut m = local.cloned().unwrap_or_default();
    let mut from = RunSources::default();
    // the run's own properties first: a property is the first stated along the way
    let own: Default<'_> = (local, true, Source::Run);
    for &(props, decorations, source) in std::iter::once(&own).chain(defaults) {
        let Some(p) = props else {
            continue;
        };
        if from.colour.is_none() && from.other_fill.is_none() && p.colour.is_none() {
            from.other_fill = p.other_fill.map(|fill| (fill, source));
        }
        macro_rules! under {
            ($($f:ident),*) => {$(if from.$f.is_none() && p.$f.is_some() {
                m.$f = p.$f.clone();
                from.$f = Some(source);
            })*};
        }
        under!(
            size,
            spacing,
            kern,
            capitals,
            latin,
            east_asian,
            complex_script,
            symbol,
            colour,
            bold,
            italic,
            lang,
            alt_lang
        );
        if decorations {
            under!(underline, underline_style, strike, baseline, highlight);
        }
        if from.outline.is_none() && p.outline_width.is_some() {
            m.outline_width = p.outline_width;
            m.outline_colour = p.outline_colour.clone();
            from.outline = Some(source);
        }
    }
    let outline = outline(&m, at);
    let underline = m.underline.unwrap_or(false);
    let family = typeface(at.fonts, m.latin.as_deref()).or_else(|| body_latin(at));
    let properties = drawable::RunProperties {
        font_size: m.size,
        font_family_ea: east_asian_name(
            at.fonts,
            m.east_asian.as_deref(),
            m.lang.as_deref(),
            m.alt_lang.as_deref(),
        ),
        font_family_cs: complex_script_name(at.fonts, m.complex_script.as_deref(), m.lang.as_deref()),
        font_family_sym: typeface(at.fonts, m.symbol.as_deref()),
        bold: m.bold.unwrap_or(false),
        italic: m.italic.unwrap_or(false),
        underline,
        underline_style: if underline { m.underline_style.clone() } else { None },
        strikethrough: m.strike.unwrap_or(false),
        colour: colour(at, m.colour.as_ref()),
        baseline: m.baseline.unwrap_or(0.0),
        spacing: m.spacing.unwrap_or(0.0),
        kern: Kern::From(m.kern),
        capitals: capitals(m.capitals, family.as_deref()),
        small: false,
        hyperlink: m.hyperlink.as_deref().and_then(|rel| {
            Some(Hyperlink {
                url: (at.link)(rel)?,
                tooltip: m.tooltip.clone(),
            })
        }),
        outline,
        highlight: colour(at, m.highlight.as_ref()),
        font_family: family,
        lang: m.lang.clone(),
        alt_lang: m.alt_lang.clone(),
    };
    (properties, from)
}

/// A colour made concrete (`None`: it names nothing, or names an unreadable value).
fn colour(at: &Resolving<'_>, c: Option<&SourceColour>) -> Option<Colour> {
    at.colours.resolve(c?).ok().flatten().map(Colour::from)
}

fn non_empty(value: Option<&String>) -> Option<String> {
    value.filter(|v| !v.is_empty()).cloned()
}

/// A face name with the theme's pointers (`+mj-lt`, `+mn-ea`...) expanded; a pointer that
/// names nothing is no face.
#[must_use]
pub fn typeface(fonts: Option<&FontScheme>, name: Option<&str>) -> Option<String> {
    let name = name?;
    let Some(f) = fonts else {
        return (!name.starts_with('+')).then(|| name.to_owned());
    };
    match name {
        "+mj-lt" => non_empty(f.major.latin.as_ref()),
        "+mn-lt" => non_empty(f.minor.latin.as_ref()),
        "+mj-ea" => non_empty(f.major.east_asian.as_ref()).or_else(|| non_empty(f.major.east_asian_script.as_ref())),
        "+mn-ea" => non_empty(f.minor.east_asian.as_ref()).or_else(|| non_empty(f.minor.east_asian_script.as_ref())),
        "+mj-cs" => non_empty(f.major.complex_script.as_ref()),
        "+mn-cs" => non_empty(f.minor.complex_script.as_ref()),
        other => Some(other.to_owned()),
    }
}

/// The face of a run that names none anywhere: Arial in a plain text box, a date, a footer
/// and a number (measured), else the theme's body face, else its heading face.
fn body_latin(at: &Resolving<'_>) -> Option<String> {
    if at.plain {
        return Some("Arial".into());
    }
    let f = at.fonts?;
    non_empty(f.minor.latin.as_ref()).or_else(|| non_empty(f.major.latin.as_ref()))
}

/// The East Asian face a run names: its own, or what the theme's pointer names for its
/// language (the theme's per-script face: `Jpan` for a Japanese run, `Hang` Korean, `Hant`
/// Chinese of Taiwan, Hong Kong or Macao, `Hans` other Chinese, where the theme has one;
/// else `a:ea`); a run naming none is read as `+mn-ea`
/// (`powerpoint/observations/glyph-fallback.json`).
#[must_use]
pub fn east_asian_name(
    fonts: Option<&FontScheme>,
    name: Option<&str>,
    lang: Option<&str>,
    alt: Option<&str>,
) -> Option<String> {
    script_face(
        fonts,
        name.filter(|n| !n.is_empty()).unwrap_or("+mn-ea"),
        east_asian_script(lang, alt),
    )
}

/// The complex-script face a run names: its own, or what the theme's pointer names for its
/// language (the `Thai` face for a Thai run, where the theme has one; else `a:cs`); a run
/// naming none is read as `+mn-cs` (`powerpoint/observations/glyph-fallback.json`).
#[must_use]
pub fn complex_script_name(fonts: Option<&FontScheme>, name: Option<&str>, lang: Option<&str>) -> Option<String> {
    let script = (primary(lang) == "th").then_some("Thai");
    script_face(fonts, name.filter(|n| !n.is_empty()).unwrap_or("+mn-cs"), script)
}

/// `name`, a theme pointer expanded: the collection's face for `script` where it has one,
/// else its `a:ea` (`+mj-ea`, `+mn-ea`) or `a:cs` (`+mj-cs`, `+mn-cs`).
fn script_face(fonts: Option<&FontScheme>, name: &str, script: Option<&str>) -> Option<String> {
    if !name.starts_with('+') {
        return Some(name.to_owned());
    }
    let f = fonts?;
    let pick = |c: &ooxml_drawingml::read::theme::FontCollection, own: Option<&String>| {
        let per_script = script.and_then(|s| c.scripts.iter().find(|(k, t)| k == s && !t.trim().is_empty()));
        match per_script {
            Some((_, face)) => Some(face.clone()),
            None => own.filter(|s| !s.trim().is_empty()).cloned(),
        }
    };
    match name {
        "+mj-ea" => pick(&f.major, f.major.east_asian.as_ref()),
        "+mn-ea" => pick(&f.minor, f.minor.east_asian.as_ref()),
        "+mj-cs" => pick(&f.major, f.major.complex_script.as_ref()),
        "+mn-cs" => pick(&f.minor, f.minor.complex_script.as_ref()),
        other => typeface(fonts, Some(other)),
    }
}

fn primary(lang: Option<&str>) -> String {
    let lang = lang.unwrap_or("").to_lowercase();
    lang.split('-').next().unwrap_or("").to_owned()
}

/// The theme script of a run's East Asian language: its `lang`, or its `altLang` where `lang`
/// names no East Asian language.
fn east_asian_script(lang: Option<&str>, alt: Option<&str>) -> Option<&'static str> {
    let of = |tag: Option<&str>| {
        let lower = tag.unwrap_or("").to_lowercase();
        let mut parts = lower.split('-');
        match parts.next() {
            Some("ja") => Some("Jpan"),
            Some("ko") => Some("Hang"),
            Some("zh") => {
                let rest: Vec<&str> = parts.collect();
                let traditional = rest.iter().any(|p| matches!(*p, "tw" | "hk" | "mo" | "hant"));
                Some(if traditional { "Hant" } else { "Hans" })
            }
            _ => None,
        }
    };
    of(lang).or_else(|| of(alt))
}

/// A shape's `fontRef` as the run defaults it stands for (its colour and the theme face its
/// collection names), as a list style of a `defPPr` only; `None` where it states neither.
#[must_use]
pub fn font_ref_style(reference: Option<&ooxml_drawingml::source::StyleRef>) -> Option<ListStyle> {
    let r = reference?;
    let face = match r.collection.as_deref() {
        Some("major") => Some("+mj-lt"),
        Some("minor") => Some("+mn-lt"),
        _ => None,
    };
    if r.colour.is_none() && face.is_none() {
        return None;
    }
    Some(ListStyle {
        default: Some(ParagraphProperties {
            default_run: Some(RunProperties {
                colour: r.colour.clone(),
                latin: face.map(str::to_owned),
                ..RunProperties::default()
            }),
            ..ParagraphProperties::default()
        }),
        levels: Box::default(),
    })
}

#[cfg(test)]
mod tests;
