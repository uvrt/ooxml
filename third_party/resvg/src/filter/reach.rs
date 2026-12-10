// Copyright 2026 the ooxml authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! How far a filter's result reads its source (patched in for ooxml: see
//! third_party/PATCHES.md), so a filtered group's layer is drawn only as far beyond its canvas
//! as the canvas's pixels read.
//!
//! A primitive's result at a pixel reads its inputs within its reach of that pixel: a box blur
//! its boxes' radii summed, an offset its shift, a morphology its radius, a lighting the
//! pixels next to it; a pixel-wise primitive (a blend, composite, merge, flood, colour matrix
//! or component transfer) only that pixel. Where a layer is cut short, only its pixels within
//! the reach of the cut can differ, each primitive widening that band by its own reach, so the
//! pixels farther from the cut than every primitive's reach summed are the uncut layer's. An
//! IIR blur (its response never ends), a convolution (its edge modes read across the image), a
//! displacement map, a tile, an image or turbulence has no such reach: its filter's layer is
//! never cut.

use tiny_skia::IntRect;
use usvg::filter::Kind;

/// How far a group's filters read their source, in device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reach {
    /// Columns read to either side.
    pub x: u32,
    /// Rows read to either side.
    pub y: u32,
    /// The fewest columns and rows a layer has where its filters read it as they read a
    /// larger one: a lighting reads none below 3, a morphology's window shrinks below its own
    /// width.
    pub least: (u32, u32),
}

impl Reach {
    fn widened(self, x: u32, y: u32) -> Self {
        Reach {
            x: self.x.saturating_add(x),
            y: self.y.saturating_add(y),
            ..self
        }
    }

    fn at_least(self, x: u32, y: u32) -> Self {
        Reach {
            least: (self.least.0.max(x), self.least.1.max(y)),
            ..self
        }
    }
}

/// The reach of `filters` applied in turn under `ts`: `None` where one of them has none.
pub(crate) fn of(
    filters: &[std::sync::Arc<usvg::filter::Filter>],
    ts: tiny_skia::Transform,
) -> Option<Reach> {
    filters.iter().try_fold(Reach::default(), |reach, filter| {
        filter
            .primitives()
            .iter()
            .try_fold(reach, |reach, primitive| {
                primitive_reach(primitive.kind(), ts, reach)
            })
    })
}

/// `reach` widened by a primitive of `kind`, as `super::apply_inner` applies it.
fn primitive_reach(kind: &Kind, ts: tiny_skia::Transform, reach: Reach) -> Option<Reach> {
    match kind {
        Kind::Blend(_)
        | Kind::Composite(_)
        | Kind::Merge(_)
        | Kind::Flood(_)
        | Kind::ColorMatrix(_)
        | Kind::ComponentTransfer(_) => Some(reach),
        Kind::GaussianBlur(fe) => {
            let (x, y) = blur_reach(fe.std_dev_x().get(), fe.std_dev_y().get(), ts)?;
            Some(reach.widened(x, y))
        }
        Kind::DropShadow(fe) => {
            let (x, y) = blur_reach(fe.std_dev_x().get(), fe.std_dev_y().get(), ts)?;
            let (dx, dy) = shift(fe.dx(), fe.dy(), ts);
            Some(reach.widened(x.saturating_add(dx), y.saturating_add(dy)))
        }
        Kind::Offset(fe) => {
            let (dx, dy) = shift(fe.dx(), fe.dy(), ts);
            Some(reach.widened(dx, dy))
        }
        Kind::Morphology(fe) => {
            let (rx, ry) = super::scale_coordinates(fe.radius_x().get(), fe.radius_y().get(), ts)?;
            if !(rx > 0.0 && ry > 0.0) {
                // cleared: pixel-wise
                return Some(reach);
            }
            let (x, y) = (pixels(rx.ceil()), pixels(ry.ceil()));
            Some(
                reach
                    .widened(x, y)
                    .at_least(x.saturating_mul(2), y.saturating_mul(2)),
            )
        }
        Kind::DiffuseLighting(_) | Kind::SpecularLighting(_) => {
            Some(reach.widened(1, 1).at_least(3, 3))
        }
        Kind::ConvolveMatrix(_)
        | Kind::DisplacementMap(_)
        | Kind::Tile(_)
        | Kind::Image(_)
        | Kind::Turbulence(_) => None,
    }
}

/// A blur's reach: its boxes' radii summed on each axis, `None` for an IIR blur.
fn blur_reach(std_dx: f32, std_dy: f32, ts: tiny_skia::Transform) -> Option<(u32, u32)> {
    match super::resolve_std_dev(std_dx, std_dy, ts) {
        None => Some((0, 0)),
        Some((x, y, true)) => Some((super::box_blur::reach(x), super::box_blur::reach(y))),
        Some((_, _, false)) => None,
    }
}

/// The device pixels an offset of `dx`, `dy` shifts by at most (`super::apply_offset` draws
/// at their whole part).
fn shift(dx: f32, dy: f32, ts: tiny_skia::Transform) -> (u32, u32) {
    super::scale_coordinates(dx, dy, ts).map_or((0, 0), |(dx, dy)| {
        (pixels(dx.abs().ceil()), pixels(dy.abs().ceil()))
    })
}

fn pixels(value: f32) -> u32 {
    if value.is_finite() && value > 0.0 {
        // saturating: an `as` cast of a float clamps
        value as u32
    } else if value > 0.0 {
        u32::MAX
    } else {
        0
    }
}

/// What of a filtered group's layer is drawn, and what of it its filters work on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cut {
    /// The layer drawn, in the canvas's pixels: the group's filter region, its right and
    /// bottom sides cut. Its top left corner is the region's, so the group's drawing is
    /// positioned by the same arithmetic as over the whole region.
    pub layer: IntRect,
    /// The part of the layer its filters work on and that is drawn on the canvas, in the
    /// layer's pixels; `None` for the whole layer.
    pub window: Option<IntRect>,
}

impl Cut {
    fn whole(layer: IntRect) -> Self {
        Cut {
            layer,
            window: None,
        }
    }
}

/// The layer of `group`, whose filters' region is `layer` in the canvas's pixels under `ts`,
/// over a canvas `size`: [`cut`] by its filters' reach, or the whole region where they have
/// none or the group is clipped or masked (a clip path or mask is drawn over the whole layer).
/// `None` where nothing of it is read.
pub(crate) fn layer(
    group: &usvg::Group,
    ts: tiny_skia::Transform,
    layer: IntRect,
    size: (u32, u32),
) -> Option<Cut> {
    let whole = Cut::whole(layer);
    #[cfg(test)]
    if tests::WHOLE.get() {
        return Some(whole);
    }
    if group.clip_path().is_some() || group.mask().is_some() {
        return Some(whole);
    }
    match of(group.filters(), ts) {
        Some(reach) => cut(layer, reach, size, content(group, ts)),
        None => Some(whole),
    }
}

/// The device pixels `group`'s children draw on under `ts`, a pixel more on every side for
/// their edges' anti-aliasing: their layers, or their strokes' bounds; `None` for none.
fn content(group: &usvg::Group, ts: tiny_skia::Transform) -> Option<IntRect> {
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    for child in group.children() {
        let rect = match child {
            usvg::Node::Group(g) => g
                .layer_bounding_box()
                .transform(g.transform())
                .map(|r| r.to_rect()),
            other => Some(other.stroke_bounding_box()),
        };
        let Some(rect) = rect.and_then(|r| r.transform(ts)) else {
            // a child whose bounds cannot be taken: as if it reached everywhere
            return IntRect::from_ltrb(i32::MIN / 2, i32::MIN / 2, i32::MAX / 2, i32::MAX / 2);
        };
        let (l, t, r, b) = bounds.unwrap_or((rect.left(), rect.top(), rect.right(), rect.bottom()));
        bounds = Some((
            l.min(rect.left()),
            t.min(rect.top()),
            r.max(rect.right()),
            b.max(rect.bottom()),
        ));
    }
    let (l, t, r, b) = bounds?;
    let whole = |v: f32| v.clamp(i32::MIN as f32 / 2.0, i32::MAX as f32 / 2.0) as i32;
    IntRect::from_ltrb(
        whole(l.floor()) - 1,
        whole(t.floor()) - 1,
        whole(r.ceil()) + 1,
        whole(b.ceil()) + 1,
    )
}

/// `layer`, a filtered group's layer, cut to what a canvas `width` by `height` reads through
/// filters of `reach`: the canvas widened by the reach on every side. The layer drawn keeps
/// its top and left sides, so its drawing's position is computed as before; its right or
/// bottom side is kept too where the group's `content` (what it draws, `None` for nothing)
/// reaches past the cut there, as tiny-skia draws a path cut short at a pixmap's edge with
/// other edge pixels. The window filtered is the cut; an axis of it is the layer's whole
/// where the cut would leave fewer pixels than `reach.least`. `None` where nothing of the
/// layer is read.
pub(crate) fn cut(
    layer: IntRect,
    reach: Reach,
    (width, height): (u32, u32),
    content: Option<IntRect>,
) -> Option<Cut> {
    let x = cut_axis(
        (layer.left(), layer.right()),
        (-i64::from(reach.x), i64::from(width) + i64::from(reach.x)),
        content.map(|c| c.right()),
        reach.least.0,
    )?;
    let y = cut_axis(
        (layer.top(), layer.bottom()),
        (-i64::from(reach.y), i64::from(height) + i64::from(reach.y)),
        content.map(|c| c.bottom()),
        reach.least.1,
    )?;
    let drawn = IntRect::from_ltrb(layer.left(), layer.top(), x.0, y.0)?;
    let window = IntRect::from_ltrb(x.1.0, y.1.0, x.1.1, y.1.1)?;
    Some(Cut {
        layer: drawn,
        window: (window.size() != drawn.size()).then_some(window),
    })
}

/// One axis of [`cut`]: the layer's span `from..to` within `low..high`: where the layer drawn
/// ends (`to`, where `content` ends past the cut), and the window filtered, from the layer's
/// start.
fn cut_axis(
    (from, to): (i32, i32),
    (low, high): (i64, i64),
    content: Option<i32>,
    least: u32,
) -> Option<(i32, (i32, i32))> {
    let (a, b) = (i64::from(from).max(low), i64::from(to).min(high));
    if a >= b {
        return None;
    }
    let (a, b) = (i32::try_from(a).ok()?, i32::try_from(b).ok()?);
    let least = i64::from(least);
    let end = if content.is_some_and(|end| end > b) || i64::from(b) - i64::from(from) < least {
        to
    } else {
        b
    };
    let window = if i64::from(b) - i64::from(a) < least {
        (0, end - from)
    } else {
        (a - from, b - from)
    };
    Some((end, window))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        /// Filtered layers drawn whole, as before they were cut.
        pub(crate) static WHOLE: Cell<bool> = const { Cell::new(false) };
    }

    /// `svg` drawn on a canvas 60 x 40, its filtered layers cut, and drawn whole.
    fn drawn_cut_and_whole(svg: &str) -> (Vec<u8>, Vec<u8>) {
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap();
        let drawn = |whole: bool| {
            WHOLE.set(whole);
            let mut pixmap = tiny_skia::Pixmap::new(60, 40).unwrap();
            crate::render(
                &tree,
                tiny_skia::Transform::identity(),
                &mut pixmap.as_mut(),
            );
            WHOLE.set(false);
            pixmap.data().to_vec()
        };
        (drawn(false), drawn(true))
    }

    /// `shapes` under a filter of `primitives` whose region reaches far past a 60 x 40
    /// canvas.
    fn filtered(primitives: &str, shapes: &str) -> String {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40">
            <filter id="f" x="-400" y="-300" width="900" height="700" filterUnits="userSpaceOnUse"
              color-interpolation-filters="sRGB">{primitives}</filter>
            <g filter="url(#f)">{shapes}</g></svg>"##
        )
    }

    /// Shapes within the canvas, turned and at fractions of a pixel, up to its edges.
    const INSIDE: &str = r##"<rect x="2.3" y="3.7" width="30.2" height="20.1" fill="#3a7" opacity="0.8"
        transform="rotate(13.7 17 13)"/><circle cx="42.4" cy="24.6" r="13.3" fill="#c42"/>"##;

    /// Shapes reaching past every side of the canvas.
    const ACROSS: &str = r##"<rect x="-150.4" y="-90.2" width="190.6" height="115.3" fill="#3a7" opacity="0.8"
        transform="rotate(7.1 20 10)"/><circle cx="52.5" cy="35.2" r="17.6" fill="#c42"/>"##;

    /// The cut of the layer `svg`'s first group is drawn on over a canvas 60 x 40, the
    /// filters' region being `region`.
    fn layer_of(svg: &str, region: IntRect) -> Option<Cut> {
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap();
        let usvg::Node::Group(group) = &tree.root().children()[0] else {
            panic!("a group");
        };
        layer(group, tiny_skia::Transform::identity(), region, (60, 40))
    }

    const SHADOW: &str = r##"<feGaussianBlur in="SourceAlpha" stdDeviation="6"/><feOffset dx="9" dy="-7" result="s"/>
        <feFlood flood-color="#123" flood-opacity="0.6"/><feComposite in2="s" operator="in"/>
        <feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge>"##;

    const LIT: &str = r##"<feGaussianBlur in="SourceAlpha" stdDeviation="3" result="c"/>
        <feComponentTransfer in="c" result="h"><feFuncA type="table" tableValues="0 0.5 1"/></feComponentTransfer>
        <feDiffuseLighting in="h" surfaceScale="4" result="d"><feDistantLight azimuth="225" elevation="40"/></feDiffuseLighting>
        <feSpecularLighting in="h" surfaceScale="4" specularExponent="20" result="s"><fePointLight x="70" y="-20" z="30"/></feSpecularLighting>
        <feComposite in="SourceGraphic" in2="d" operator="arithmetic" k1="1" result="l"/>
        <feComposite in="l" in2="s" operator="arithmetic" k2="1" k3="1" result="o"/>
        <feComposite in="o" in2="SourceAlpha" operator="in"/>"##;

    const CONTOUR: &str = r##"<feMorphology in="SourceAlpha" operator="dilate" radius="3.5" result="m"/>
        <feMorphology in="m" operator="erode" radius="1.2" result="e"/>
        <feColorMatrix in="e" type="matrix" values="0 0 0 0 0.2  0 0 0 0 0.3  0 0 0 0 0.9  0 0 0 1 0" result="c"/>
        <feComposite in="SourceGraphic" in2="c" operator="over"/>"##;

    /// A drop shadow, a lighting and a contour, whose regions reach far past the canvas, are
    /// drawn over a layer cut to the canvas plus their reach, and draw the same pixels as over
    /// the whole layer, whether the shapes are within the canvas or reach past it.
    #[test]
    fn a_filter_reaching_past_the_canvas_is_cut_and_draws_the_same() {
        let region = IntRect::from_ltrb(-400, -300, 500, 400).unwrap();
        for primitives in [SHADOW, LIT, CONTOUR] {
            for shapes in [INSIDE, ACROSS] {
                let svg = filtered(primitives, shapes);
                let cut = layer_of(&svg, region).unwrap();
                let window = cut.window.expect("a window");
                assert!(window.width() < 150 && window.height() < 150, "{cut:?}");
                let (cut, whole) = drawn_cut_and_whole(&svg);
                assert!(cut.iter().any(|&b| b != 0));
                assert!(cut == whole, "{primitives} {shapes}");
            }
        }
    }

    /// The layer drawn keeps its top and left sides, and its right or bottom side where the
    /// shapes reach past the cut there; a clipped group's layer is not cut.
    #[test]
    fn a_layer_keeps_its_start_and_a_side_the_shapes_reach_past() {
        let region = IntRect::from_ltrb(-400, -300, 500, 400).unwrap();
        let inside = layer_of(&filtered(SHADOW, INSIDE), region).unwrap();
        assert_eq!((inside.layer.left(), inside.layer.top()), (-400, -300));
        assert!(
            inside.layer.right() < 150 && inside.layer.bottom() < 150,
            "{inside:?}"
        );
        assert_eq!(inside.window.map(|w| (w.left(), w.top())), Some((370, 272)));
        let far = r##"<rect x="10.5" y="5.5" width="300" height="250" fill="#3a7"/>"##;
        let far = layer_of(&filtered(SHADOW, far), region).unwrap();
        assert_eq!(far.layer, region);
        assert!(far.window.is_some());
        let clipped = filtered(SHADOW, INSIDE).replace(
            r#"<g filter="url(#f)">"#,
            r#"<clipPath id="c"><rect width="50" height="30"/></clipPath><g filter="url(#f)" clip-path="url(#c)">"#,
        );
        assert_eq!(layer_of(&clipped, region), Some(Cut::whole(region)));
    }

    /// A box blur reaches its boxes' radii summed.
    #[test]
    fn a_box_blur_reaches_its_radii_summed() {
        let reach = |sigma: f32| {
            blur_reach(sigma, sigma, tiny_skia::Transform::identity())
                .unwrap()
                .0
        };
        assert_eq!(reach(0.0), 0);
        // five boxes of 3 at sigma 2, four of 9 and one of 11 at sigma 6
        assert_eq!(reach(2.0), 5);
        assert_eq!(reach(6.0), 21);
        assert_eq!(
            blur_reach(2.0, 2.0, tiny_skia::Transform::from_scale(3.0, 3.0)),
            Some((reach(6.0), reach(6.0)))
        );
    }

    /// An IIR blur, turbulence, a tile or a convolution cannot be cut: their layers stay
    /// whole.
    #[test]
    fn a_filter_that_cannot_be_cut_keeps_its_layer() {
        let region = IntRect::from_ltrb(-400, -300, 500, 400).unwrap();
        for primitives in [
            r#"<feGaussianBlur stdDeviation="1.5"/>"#,
            r#"<feTurbulence baseFrequency="0.05" numOctaves="2"/><feComposite in2="SourceAlpha" operator="in"/>"#,
            r#"<feOffset dx="3" result="o"/><feTile in="o"/>"#,
            r#"<feConvolveMatrix order="3" kernelMatrix="1 0 0 0 1 0 0 0 1" edgeMode="wrap"/>"#,
        ] {
            let cut = layer_of(&filtered(primitives, INSIDE), region);
            assert_eq!(cut, Some(Cut::whole(region)), "{primitives}");
        }
    }

    /// The window is the canvas plus the reach, an axis of it the layer's whole where too few
    /// pixels would be left; a layer nothing of which is read is dropped.
    #[test]
    fn a_layer_is_cut_to_the_canvas_and_its_reach() {
        let reach = Reach {
            x: 5,
            y: 2,
            least: (3, 3),
        };
        let size = (200, 80);
        let layer = IntRect::from_ltrb(-100, -50, 300, 90).unwrap();
        assert_eq!(
            cut(layer, reach, size, None),
            Some(Cut {
                layer: IntRect::from_ltrb(-100, -50, 205, 82).unwrap(),
                window: IntRect::from_ltrb(95, 48, 305, 132),
            })
        );
        let inside = IntRect::from_ltrb(10, 10, 20, 20).unwrap();
        assert_eq!(
            cut(inside, reach, size, Some(inside)),
            Some(Cut::whole(inside))
        );
        // two columns would be left of a lighting's layer: its columns stay whole
        let edge = IntRect::from_ltrb(-60, 10, -3, 20).unwrap();
        assert_eq!(cut(edge, reach, size, None), Some(Cut::whole(edge)));
        let start = IntRect::from_ltrb(204, 10, 300, 20).unwrap();
        assert_eq!(cut(start, reach, size, None), Some(Cut::whole(start)));
        let away = IntRect::from_ltrb(-60, 10, -6, 20).unwrap();
        assert_eq!(cut(away, reach, size, None), None);
    }
}
