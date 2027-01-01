//! Owns: a shape's fill, gradient, shadow and soft edge as the tools' arguments say them, read
//! ([`gradient_of`], [`effects_of`]) and written into any shape's properties ([`Look`],
//! [`looked`]: a new shape's, a changed one's, a picture's, a group's), over the effects its
//! theme style gives it ([`style_of`]).
//!
//! Must not: write DrawingML itself (`ooxml_drawingml::shape_props`, `shape_effects`).

use super::{change_shape, emu, frames::whole};
use crate::args::look::{Gradient as GradientArg, GradientKind, Shadow as ShadowArg};
use crate::edit::Working;
use crate::text::spec::{colour_refusal, deck_colour};
use crate::text::Found;
use ooxml_base::pyfmt::round2;
use ooxml_colour::SourceColour;
use ooxml_drawingml::read::fill::style_ref;
use ooxml_drawingml::resolve::Resolved;
use ooxml_drawingml::shape_effects::{set_effects, EffectsChange, Shadow, ShadowChange, Styled};
use ooxml_drawingml::shape_props::{set_fill, Fill, Gradient, Rings};
use ooxml_drawingml::transform::rotation_of;
use ooxml_schema::a::StyleRef;
use ooxml_slides::{Deck, EMU_PER_POINT};
use ooxml_slides_layout::{Element as Shown, Kind, SheetContext};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, children};
use ooxml_xml::{Element, Name};
use serde_json::{json, Value};

/// Where an internal error of this module says it is.
const WHERE: &str = "tools-slides:look";
/// The shadow a call that leaves out part of one gets: PowerPoint's first preset
/// (Offset: Bottom Right), in points and degrees.
const COLOUR: &str = "000000 alpha=40%";
const BLUR: f64 = 4.0;
const DISTANCE: f64 = 3.0;
const ANGLE: f64 = 45.0;

/// A gradient argument as `shape_props` writes it (0.1's `set_gradient_fill`): each stop's
/// position in thousandths of a percent, its angle (90 where not given) within one turn, or
/// its rings around the middle, where an angle says nothing (`notes` says so).
///
/// # Errors
/// Fewer than two stops; a colour that is not one.
pub(crate) fn gradient_of(given: &GradientArg, notes: &mut Vec<String>) -> Result<Gradient, ToolError> {
    if given.stops.len() < 2 {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "a gradient needs at least two stops",
            WayOut::one(json!({"stops": [{"position": 0, "color": "accent1"}, {"position": 100, "color": "accent2"}]})),
        ));
    }
    let mut stops = Vec::new();
    for stop in &given.stops {
        let colour = deck_colour(&stop.color).map_err(colour_refusal)?;
        stops.push((whole(stop.position / 100.0 * 100_000.0), colour));
    }
    let rings = match given.kind {
        None | Some(GradientKind::Linear) => None,
        Some(GradientKind::Circle) => Some(Rings::Circle),
        Some(GradientKind::Rect) => Some(Rings::Rect),
        Some(GradientKind::Shape) => Some(Rings::Shape),
    };
    if let (Some(rings), Some(_)) = (rings, given.angle) {
        let name = rings.name();
        notes.push(format!(
            "gradient.angle ignored: a {name} gradient goes from the middle outwards"
        ));
    }
    Ok(Gradient {
        stops,
        angle: rotation_of(given.angle.unwrap_or(90.0)),
        rings,
    })
}

/// The refusal of a fill and a gradient given together to the item `field`.
pub(crate) fn fill_and_gradient(field: &str) -> ToolError {
    ToolError::refusal(
        Refusal::InvalidArguments,
        "give fill or gradient, not both",
        WayOut::names(["fill", "gradient"]).unwrap_or_else(|| WayOut::one(Value::from("fill"))),
    )
    .at(format!("{field}.gradient"))
}

/// A shadow and a soft edge argument as `shape_effects` writes them.
///
/// # Errors
/// A colour that is not one.
pub(crate) fn effects_of(shadow: Option<&ShadowArg>, soft_edge: Option<f64>) -> Result<EffectsChange, ToolError> {
    let shadow = match shadow {
        None => None,
        Some(given) => {
            let colour = given.color.as_deref().map_or(COLOUR, str::trim);
            Some(if colour.eq_ignore_ascii_case("none") {
                ShadowChange::None
            } else if colour.eq_ignore_ascii_case("inherit") {
                ShadowChange::Inherit
            } else {
                ShadowChange::Set(Shadow {
                    colour: deck_colour(colour).map_err(colour_refusal)?,
                    blur: emu(given.blur.unwrap_or(BLUR)),
                    distance: emu(given.distance.unwrap_or(DISTANCE)),
                    direction: rotation_of(given.angle.unwrap_or(ANGLE)),
                })
            })
        }
    };
    Ok(EffectsChange {
        shadow,
        soft_edge: soft_edge.map(emu),
    })
}

/// What a shape's properties are given: each part `None` or empty is left as it is.
#[derive(Debug, Default)]
pub(crate) struct Look {
    /// The fill, a gradient among them.
    pub fill: Option<Fill>,
    /// The shadow and the soft edge.
    pub effects: EffectsChange,
}

/// The theme's effects a shape shows while it states none.
pub(crate) struct Style {
    effects: Element,
    colour: Option<SourceColour>,
}

impl Style {
    /// Whether a shadow is among its effects.
    pub(crate) fn drops_shadow(&self) -> bool {
        let list = child(&self.effects, "effectLst");
        list.is_some_and(|list| ["outerShdw", "prstShdw"].iter().any(|name| child(list, name).is_some()))
    }

    /// The effects `theme` (an `a:theme`) gives `shape` by the style the shape itself states.
    pub(crate) fn stated_by(shape: &Element, theme: &Element) -> Option<Style> {
        let reference = child(shape, "style").and_then(|style| child(style, "effectRef"));
        let reference = style_ref(reference.map(StyleRef::new)).filter(|reference| reference.idx > 0)?;
        Style::of(theme, reference.idx, reference.colour)
    }

    /// The `idx`-th effect style of `theme`, from 1, its reference's `colour` in it.
    fn of(theme: &Element, idx: i64, colour: Option<SourceColour>) -> Option<Style> {
        let nth = usize::try_from(idx - 1).ok()?;
        let effects = child(theme, "themeElements")
            .and_then(|t| child(t, "fmtScheme"))
            .and_then(|f| child(f, "effectStyleLst"))
            .and_then(|l| children(l, "effectStyle").nth(nth))
            .cloned()?;
        Some(Style { effects, colour })
    }
}

/// The theme effects the shape `found` follows, where its style names any (a placeholder's along
/// its chain).
///
/// # Errors
/// As [`Working::deck_now`] and [`Working::tree`].
pub(crate) fn style_of(working: &mut Working, found: &Found) -> Result<Option<Style>, ToolError> {
    let deck = working.deck_now()?;
    let tree = working.tree(&found.part)?;
    let Some(path) = working.index(&tree).find(&found.local).map(|i| i.path.clone()) else {
        return Ok(None);
    };
    let context = SheetContext::new(&deck, working.office(), &found.part)
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    let named = context
        .as_ref()
        .and_then(|c| c.effect_reference_of(&path))
        .map(|(reference, theme)| (reference.idx, reference.colour.clone(), theme.to_owned()));
    let Some((idx, colour, theme)) = named else {
        return Ok(None);
    };
    let tree = working.tree(&theme)?;
    Ok(Style::of(tree.root(), idx, colour))
}

/// `look` written into `properties` (a `spPr` or `grpSpPr` of any shape), over the theme
/// effects of `style`.
///
/// # Errors
/// A shape whose effects are an `a:effectDag`.
pub(crate) fn written(properties: &mut Owned, a: &Name, look: &Look, style: Option<&Style>) -> Result<(), ToolError> {
    if let Some(fill) = &look.fill {
        set_fill(properties, a, fill);
    }
    let styled = style.map(|s| Styled {
        style: &s.effects,
        colour: s.colour.as_ref(),
    });
    set_effects(properties, a, &look.effects, styled).map_err(|_| {
        ToolError::refusal(
            Refusal::Refused,
            "its effects are an effect graph (a:effectDag), which has no shadow or soft edge to change",
            WayOut::one(Value::from("ppt_add_shape")),
        )
    })
}

/// `look` written on the shape `found`, whose properties are its `holder` (`spPr`, `grpSpPr`).
///
/// # Errors
/// As [`written`] and [`style_of`].
pub(crate) fn looked(working: &mut Working, found: &Found, holder: &str, look: &Look) -> Result<(), ToolError> {
    let style = if look.effects == EffectsChange::default() {
        None
    } else {
        style_of(working, found)?
    };
    change_shape(working, &found.part, &found.local, |shape, a| {
        Some(written(shape.child(holder)?, a, look, style.as_ref()))
    })?
    .unwrap_or(Ok(()))
}

/// What the shape `found` (`address`) shows of the shadow and soft edge just given it that a
/// reader of the call would not expect, put in `warnings`: a text box without a fill casts its
/// text's shadow, and a soft edge as wide as half the shape leaves nothing of it.
///
/// # Errors
/// As [`style_of`].
pub(crate) fn effects_said(
    working: &mut Working,
    found: &Found,
    address: &str,
    effects: &EffectsChange,
    warnings: &mut Vec<String>,
) -> Result<(), ToolError> {
    let shadowed = matches!(effects.shadow, Some(ShadowChange::Set(_)));
    let radius = effects.soft_edge.filter(|r| *r > 0);
    if !shadowed && radius.is_none() {
        return Ok(());
    }
    let deck = working.deck_now()?;
    let Some(shape) = resolved(&deck, working, found)? else {
        return Ok(());
    };
    #[allow(clippy::cast_precision_loss, reason = "a radius is far below 2^52")]
    if let Some(radius) = radius.map(|r| r as f64) {
        let side = shape.transform.extent_width.min(shape.transform.extent_height);
        if side > 0.0 && radius * 2.0 >= side {
            let most = round2(side / 2.0 / EMU_PER_POINT);
            warnings.push(format!(
                "{address}: a soft edge of {most} pt or more leaves nothing of this shape to see; about {} pt fades its \
                 edge",
                round2(most / 5.0)
            ));
        }
    }
    if let Kind::Shape(look) = &shape.kind {
        let filled = look.fill.as_ref().is_some_and(|f| f.fill != Resolved::None);
        if shadowed && !filled && look.outline.is_none() && look.text.is_some() {
            warnings.push(format!(
                "{address} has no fill, so the shadow is its text's; give it a fill for a card's shadow"
            ));
        }
    }
    Ok(())
}

/// The shape `found` as `deck` shows it.
fn resolved(deck: &Deck, working: &mut Working, found: &Found) -> Result<Option<Shown>, ToolError> {
    let tree = deck.package().tree(&found.part);
    let tree = tree.map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    let path = tree.and_then(|tree| Some(working.index(&tree).find(&found.local)?.path.clone()));
    let Some(path) = path else { return Ok(None) };
    let context = SheetContext::new(deck, working.office(), &found.part);
    let context = context.map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    Ok(context.and_then(|c| c.shape(&path)))
}

/// The element of a shape's kind that holds its properties; `None` for a graphic frame.
pub(crate) fn holder_of(kind: &str) -> Option<&'static str> {
    match kind {
        "grpSp" => Some("grpSpPr"),
        "sp" | "pic" | "cxnSp" => Some("spPr"),
        _ => None,
    }
}
