//! Owns: resolution's values made drawable -- a fill, an outline, effects, a frame and a
//! geometry, as pptx2svg 0.3.10's `resolve/view.py` hands them to the painter (`_resolve_fill`,
//! `_resolve_outline`, `_resolve_effects`, `_resolve_transform`, `_resolve_geometry`): a
//! gradient carries its stops, angle, kind, centre, path and focus, and not what 0.3.10's model
//! holds no field for (its scaling and turning with the shape).
//!
//! A picture's effects, insets and tiling likewise (`_resolve_blip_effects`, `_rect`, `_tile`).
//!
//! Must not: resolve a colour (resolution has), or load a picture (a picture fill's is
//! [`super::media`]'s).

use ooxml_drawingml::drawable::{
    self, ArrowEnd, BlipEffects, Colour, Effects, Fill, Geometry, Glow, GradientFill, GradientStop, ImageTile,
    InnerShadow, Insets, OuterShadow, Outline, ThreeD,
};
use ooxml_drawingml::resolve::{Resolved, ResolvedBlipEffects, ResolvedEffects, ResolvedOutline, ResolvedThreeD};
use ooxml_drawingml::source::{self, GradientKind, LineEnd};

/// A resolved fill as the painter takes it; `None` for a picture fill (its picture is
/// [`super::media`]'s to load).
#[must_use]
pub fn fill(resolved: &Resolved) -> Option<Fill> {
    Some(match resolved {
        Resolved::None => Fill::None,
        Resolved::Solid(c) => Fill::Solid(Colour::from(*c)),
        Resolved::Gradient(g) => Fill::Gradient(GradientFill {
            stops: g
                .stops
                .iter()
                .map(|s| GradientStop {
                    position: s.position,
                    colour: Colour::from(s.colour),
                })
                .collect(),
            angle: g.angle,
            gradient_type: match g.kind {
                GradientKind::Linear => "linear",
                GradientKind::Radial => "radial",
            }
            .to_owned(),
            center_x: g.centre.map(|(x, _)| x),
            center_y: g.centre.map(|(_, y)| y),
            path: g.path.clone(),
            focus: g.focus,
            reach: g.reach,
            scaled: g.scaled,
            rotate_with_shape: g.rotate_with_shape,
        }),
        Resolved::Pattern {
            preset,
            foreground,
            background,
        } => Fill::Pattern {
            preset: preset.clone(),
            foreground: Colour::from(*foreground),
            background: Colour::from(*background),
        },
        Resolved::Image(_) => return None,
    })
}

fn arrow(end: &LineEnd) -> ArrowEnd {
    ArrowEnd {
        kind: end.kind.clone(),
        width: end.width.clone(),
        length: end.length.clone(),
    }
}

/// A resolved outline as the painter takes it (its fill solid or a gradient, as resolution
/// keeps it).
#[must_use]
pub fn outline(resolved: &ResolvedOutline) -> Outline {
    Outline {
        width: resolved.width,
        fill: resolved.fill.as_ref().and_then(fill),
        dash_style: resolved.dash.clone(),
        custom_dash: resolved.custom_dash.clone(),
        line_cap: resolved.cap.clone(),
        line_join: resolved.join.clone(),
        miter_limit: resolved.miter_limit,
        head_end: resolved.head.as_ref().map(arrow),
        tail_end: resolved.tail.as_ref().map(arrow),
        compound: resolved.compound.clone(),
    }
}

/// Resolved effects as the painter takes them.
#[must_use]
pub fn effects(resolved: &ResolvedEffects) -> Effects {
    Effects {
        outer_shadow: resolved.outer_shadow.as_ref().map(|s| OuterShadow {
            blur_radius: s.blur,
            distance: s.distance,
            direction: s.direction,
            colour: Colour::from(s.colour),
            alignment: s.align.clone(),
            rotate_with_shape: s.rotate_with_shape,
        }),
        inner_shadow: resolved.inner_shadow.as_ref().map(|s| InnerShadow {
            blur_radius: s.blur,
            distance: s.distance,
            direction: s.direction,
            colour: Colour::from(s.colour),
        }),
        glow: resolved.glow.as_ref().map(|(radius, c)| Glow {
            radius: *radius,
            colour: Colour::from(*c),
        }),
        soft_edge: resolved.soft_edge,
    }
}

/// A resolved 3-D as the painter takes it.
#[must_use]
pub fn three_d(resolved: &ResolvedThreeD) -> ThreeD {
    ThreeD {
        camera: resolved.camera.clone(),
        rig: resolved.rig.clone(),
        revolution: resolved.revolution,
        material: resolved.material.clone(),
        bevel: resolved.top.as_ref().map(|b| (b.width, b.height, b.preset.clone())),
        contour: resolved.contour.as_ref().map(|(w, c)| (*w, Colour::from(*c))),
    }
}

/// A geometry as the painter takes it.
#[must_use]
pub fn geometry(geometry: &source::Geometry) -> Geometry {
    match geometry {
        source::Geometry::Preset { name, adjust } => Geometry::Preset {
            name: name.clone(),
            adjust: adjust.clone(),
        },
        source::Geometry::Custom(paths) => Geometry::Custom(
            paths
                .iter()
                .map(|p| drawable::CustomPath {
                    width: p.width,
                    height: p.height,
                    commands: p.commands.clone(),
                    no_fill: p.no_fill,
                    no_stroke: p.no_stroke,
                })
                .collect(),
        ),
    }
}

/// A picture's effects as the painter takes them.
#[must_use]
pub fn blip_effects(resolved: &ResolvedBlipEffects) -> BlipEffects {
    let pair = |p: Option<(_, _)>| p.map(|(a, b)| (Colour::from(a), Colour::from(b)));
    BlipEffects {
        grayscale: resolved.grayscale,
        bi_level: resolved.bi_level,
        blur: resolved.blur,
        lum: resolved.luminance,
        duotone: pair(resolved.duotone),
        clr_change: pair(resolved.colour_change),
        alpha: resolved.alpha,
    }
}

/// `a:srcRect` or `a:fillRect` as left, top, right and bottom insets.
#[must_use]
pub fn insets([left, top, right, bottom]: [f64; 4]) -> Insets {
    Insets {
        left,
        top,
        right,
        bottom,
    }
}

/// `a:tile` as the painter takes it.
#[must_use]
pub fn tile(tile: &source::Tile) -> ImageTile {
    ImageTile {
        tx: tile.tx,
        ty: tile.ty,
        sx: tile.sx,
        sy: tile.sy,
        flip: tile.flip.clone(),
        align: tile.align.clone(),
    }
}
