// Copyright 2018 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use std::cell::OnceCell;
use std::rc::Rc;

use rgb::{FromSlice, RGBA8};
use tiny_skia::IntRect;
use usvg::{ApproxEqUlps, ApproxZeroUlps};

mod bands;
mod box_blur;
mod color_matrix;
mod component_transfer;
mod composite;
mod convolve_matrix;
mod displacement_map;
mod iir_blur;
mod lighting;
mod morphology;
pub(crate) mod reach;
mod turbulence;

// TODO: apply single primitive filters in-place

/// An image reference.
///
/// Image pixels should be stored in RGBA order.
///
/// Some filters will require premultiplied channels, some not.
/// See specific filter documentation for details.
#[derive(Clone, Copy)]
pub struct ImageRef<'a> {
    data: &'a [RGBA8],
    width: u32,
    height: u32,
}

impl<'a> ImageRef<'a> {
    /// Creates a new image reference.
    ///
    /// Doesn't clone the provided data.
    #[inline]
    pub fn new(width: u32, height: u32, data: &'a [RGBA8]) -> Self {
        ImageRef {
            data,
            width,
            height,
        }
    }

    #[inline]
    fn alpha_at(&self, x: u32, y: u32) -> i16 {
        self.data[(self.width * y + x) as usize].a as i16
    }
}

/// A mutable `ImageRef` variant.
pub struct ImageRefMut<'a> {
    data: &'a mut [RGBA8],
    width: u32,
    height: u32,
}

impl<'a> ImageRefMut<'a> {
    /// Creates a new mutable image reference.
    ///
    /// Doesn't clone the provided data.
    #[inline]
    pub fn new(width: u32, height: u32, data: &'a mut [RGBA8]) -> Self {
        ImageRefMut {
            data,
            width,
            height,
        }
    }

    #[inline]
    fn pixel_at(&self, x: u32, y: u32) -> RGBA8 {
        self.data[(self.width * y + x) as usize]
    }

    #[inline]
    fn pixel_at_mut(&mut self, x: u32, y: u32) -> &mut RGBA8 {
        &mut self.data[(self.width * y + x) as usize]
    }
}

#[derive(Debug)]
pub(crate) enum Error {
    InvalidRegion,
    NoResults,
}

trait PixmapExt: Sized {
    fn try_create(width: u32, height: u32) -> Result<tiny_skia::Pixmap, Error>;
    fn copy_region(&self, region: IntRect) -> Result<tiny_skia::Pixmap, Error>;
    fn clear(&mut self);
    fn into_srgb(&mut self);
    fn into_linear_rgb(&mut self);
}

impl PixmapExt for tiny_skia::Pixmap {
    fn try_create(width: u32, height: u32) -> Result<tiny_skia::Pixmap, Error> {
        tiny_skia::Pixmap::new(width, height).ok_or(Error::InvalidRegion)
    }

    fn copy_region(&self, region: IntRect) -> Result<tiny_skia::Pixmap, Error> {
        let rect = IntRect::from_xywh(region.x(), region.y(), region.width(), region.height())
            .ok_or(Error::InvalidRegion)?;
        self.clone_rect(rect).ok_or(Error::InvalidRegion)
    }

    fn clear(&mut self) {
        self.fill(tiny_skia::Color::TRANSPARENT);
    }

    fn into_srgb(&mut self) {
        demultiply_alpha(self.data_mut().as_rgba_mut());
        from_linear_rgb(self.data_mut().as_rgba_mut());
        multiply_alpha(self.data_mut().as_rgba_mut());
    }

    fn into_linear_rgb(&mut self) {
        demultiply_alpha(self.data_mut().as_rgba_mut());
        into_linear_rgb(self.data_mut().as_rgba_mut());
        multiply_alpha(self.data_mut().as_rgba_mut());
    }
}

// The pixel-wise passes below run in bands on several threads (patched in for ooxml: see
// third_party/PATCHES.md).

/// Multiplies provided pixels alpha.
fn multiply_alpha(data: &mut [RGBA8]) {
    bands::pixels(data, |p| {
        let a = p.a as f32 / 255.0;
        p.b = (p.b as f32 * a + 0.5) as u8;
        p.g = (p.g as f32 * a + 0.5) as u8;
        p.r = (p.r as f32 * a + 0.5) as u8;
    });
}

/// Demultiplies provided pixels alpha.
fn demultiply_alpha(data: &mut [RGBA8]) {
    bands::pixels(data, |p| {
        let a = p.a as f32 / 255.0;
        p.b = (p.b as f32 / a + 0.5) as u8;
        p.g = (p.g as f32 / a + 0.5) as u8;
        p.r = (p.r as f32 / a + 0.5) as u8;
    });
}

/// Precomputed sRGB to LinearRGB table.
///
/// Since we are storing the result in `u8`, there is no need to compute those
/// values each time. Mainly because it's very expensive.
///
/// ```text
/// if (C_srgb <= 0.04045)
///     C_lin = C_srgb / 12.92;
///  else
///     C_lin = pow((C_srgb + 0.055) / 1.055, 2.4);
/// ```
///
/// Thanks to librsvg for the idea.
#[rustfmt::skip]
const SRGB_TO_LINEAR_RGB_TABLE: &[u8; 256] = &[
    0,   0,   0,   0,   0,   0,  0,    1,   1,   1,   1,   1,   1,   1,   1,   1,
    1,   1,   2,   2,   2,   2,  2,    2,   2,   2,   3,   3,   3,   3,   3,   3,
    4,   4,   4,   4,   4,   5,  5,    5,   5,   6,   6,   6,   6,   7,   7,   7,
    8,   8,   8,   8,   9,   9,  9,   10,  10,  10,  11,  11,  12,  12,  12,  13,
    13,  13,  14,  14,  15,  15,  16,  16,  17,  17,  17,  18,  18,  19,  19,  20,
    20,  21,  22,  22,  23,  23,  24,  24,  25,  25,  26,  27,  27,  28,  29,  29,
    30,  30,  31,  32,  32,  33,  34,  35,  35,  36,  37,  37,  38,  39,  40,  41,
    41,  42,  43,  44,  45,  45,  46,  47,  48,  49,  50,  51,  51,  52,  53,  54,
    55,  56,  57,  58,  59,  60,  61,  62,  63,  64,  65,  66,  67,  68,  69,  70,
    71,  72,  73,  74,  76,  77,  78,  79,  80,  81,  82,  84,  85,  86,  87,  88,
    90,  91,  92,  93,  95,  96,  97,  99, 100, 101, 103, 104, 105, 107, 108, 109,
    111, 112, 114, 115, 116, 118, 119, 121, 122, 124, 125, 127, 128, 130, 131, 133,
    134, 136, 138, 139, 141, 142, 144, 146, 147, 149, 151, 152, 154, 156, 157, 159,
    161, 163, 164, 166, 168, 170, 171, 173, 175, 177, 179, 181, 183, 184, 186, 188,
    190, 192, 194, 196, 198, 200, 202, 204, 206, 208, 210, 212, 214, 216, 218, 220,
    222, 224, 226, 229, 231, 233, 235, 237, 239, 242, 244, 246, 248, 250, 253, 255,
];

/// Precomputed LinearRGB to sRGB table.
///
/// Since we are storing the result in `u8`, there is no need to compute those
/// values each time. Mainly because it's very expensive.
///
/// ```text
/// if (C_lin <= 0.0031308)
///     C_srgb = C_lin * 12.92;
/// else
///     C_srgb = 1.055 * pow(C_lin, 1.0 / 2.4) - 0.055;
/// ```
///
/// Thanks to librsvg for the idea.
#[rustfmt::skip]
const LINEAR_RGB_TO_SRGB_TABLE: &[u8; 256] = &[
    0,  13,  22,  28,  34,  38,  42,  46,  50,  53,  56,  59,  61,  64,  66,  69,
    71,  73,  75,  77,  79,  81,  83,  85,  86,  88,  90,  92,  93,  95,  96,  98,
    99, 101, 102, 104, 105, 106, 108, 109, 110, 112, 113, 114, 115, 117, 118, 119,
    120, 121, 122, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136,
    137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 148, 149, 150, 151,
    152, 153, 154, 155, 155, 156, 157, 158, 159, 159, 160, 161, 162, 163, 163, 164,
    165, 166, 167, 167, 168, 169, 170, 170, 171, 172, 173, 173, 174, 175, 175, 176,
    177, 178, 178, 179, 180, 180, 181, 182, 182, 183, 184, 185, 185, 186, 187, 187,
    188, 189, 189, 190, 190, 191, 192, 192, 193, 194, 194, 195, 196, 196, 197, 197,
    198, 199, 199, 200, 200, 201, 202, 202, 203, 203, 204, 205, 205, 206, 206, 207,
    208, 208, 209, 209, 210, 210, 211, 212, 212, 213, 213, 214, 214, 215, 215, 216,
    216, 217, 218, 218, 219, 219, 220, 220, 221, 221, 222, 222, 223, 223, 224, 224,
    225, 226, 226, 227, 227, 228, 228, 229, 229, 230, 230, 231, 231, 232, 232, 233,
    233, 234, 234, 235, 235, 236, 236, 237, 237, 238, 238, 238, 239, 239, 240, 240,
    241, 241, 242, 242, 243, 243, 244, 244, 245, 245, 246, 246, 246, 247, 247, 248,
    248, 249, 249, 250, 250, 251, 251, 251, 252, 252, 253, 253, 254, 254, 255, 255,
];

/// Converts input pixel from sRGB into LinearRGB.
///
/// Provided pixels should have an **unpremultiplied alpha**.
///
/// RGB channels order of the input image doesn't matter, but alpha channel must be the last one.
fn into_linear_rgb(data: &mut [RGBA8]) {
    bands::pixels(data, |p| {
        p.r = SRGB_TO_LINEAR_RGB_TABLE[p.r as usize];
        p.g = SRGB_TO_LINEAR_RGB_TABLE[p.g as usize];
        p.b = SRGB_TO_LINEAR_RGB_TABLE[p.b as usize];
    });
}

/// Converts input pixel from LinearRGB into sRGB.
///
/// Provided pixels should have an **unpremultiplied alpha**.
///
/// RGB channels order of the input image doesn't matter, but alpha channel must be the last one.
fn from_linear_rgb(data: &mut [RGBA8]) {
    bands::pixels(data, |p| {
        p.r = LINEAR_RGB_TO_SRGB_TABLE[p.r as usize];
        p.g = LINEAR_RGB_TO_SRGB_TABLE[p.g as usize];
        p.b = LINEAR_RGB_TO_SRGB_TABLE[p.b as usize];
    });
}

// TODO: https://github.com/rust-lang/rust/issues/44095
#[inline]
fn f32_bound(min: f32, val: f32, max: f32) -> f32 {
    debug_assert!(min.is_finite());
    debug_assert!(max.is_finite());

    if val > max {
        max
    } else if val >= min {
        val
    } else {
        // Catches `val < min` as well as a NaN `val`.
        min
    }
}

#[derive(Clone)]
struct Image {
    /// Filter primitive result.
    ///
    /// All images have the same size which is equal to the current filter region.
    image: Rc<tiny_skia::Pixmap>,

    /// Image's region that has actual data.
    ///
    /// Region is in global coordinates and not in `image` one.
    ///
    /// Image's content outside this region will be transparent/cleared.
    ///
    /// Currently used only for `feTile`.
    region: IntRect,

    /// The current color space.
    color_space: usvg::filter::ColorInterpolation,
}

impl Image {
    fn from_image(image: tiny_skia::Pixmap, color_space: usvg::filter::ColorInterpolation) -> Self {
        let (w, h) = (image.width(), image.height());
        Image {
            image: Rc::new(image),
            region: IntRect::from_xywh(0, 0, w, h).unwrap(),
            color_space,
        }
    }

    fn into_color_space(
        self,
        color_space: usvg::filter::ColorInterpolation,
    ) -> Result<Self, Error> {
        if color_space != self.color_space {
            let region = self.region;

            let mut image = self.take()?;

            match color_space {
                usvg::filter::ColorInterpolation::SRGB => image.into_srgb(),
                usvg::filter::ColorInterpolation::LinearRGB => image.into_linear_rgb(),
            }

            Ok(Image {
                image: Rc::new(image),
                region,
                color_space,
            })
        } else {
            Ok(self)
        }
    }

    fn take(self) -> Result<tiny_skia::Pixmap, Error> {
        match Rc::try_unwrap(self.image) {
            Ok(v) => Ok(v),
            Err(v) => Ok((*v).clone()),
        }
    }

    fn width(&self) -> u32 {
        self.image.width()
    }

    fn height(&self) -> u32 {
        self.image.height()
    }

    fn as_ref(&self) -> &tiny_skia::Pixmap {
        &self.image
    }
}

struct FilterResult {
    name: String,
    image: Image,
}

/// `filter` applied to `source`, the part of its group's layer whose top left corner is
/// `origin` in the layer's pixels (patched in for ooxml: see third_party/PATCHES.md); `ts`
/// draws the group on the layer.
pub fn apply(
    filter: &usvg::filter::Filter,
    ts: tiny_skia::Transform,
    origin: (i32, i32),
    source: &mut tiny_skia::Pixmap,
) {
    let result = apply_inner(filter, ts, origin, source);
    let result = result.and_then(|image| apply_to_canvas(image, source));

    // Clear on error.
    if result.is_err() {
        source.fill(tiny_skia::Color::TRANSPARENT);
    }

    match result {
        Ok(_) => {}
        Err(Error::InvalidRegion) => {
            log::warn!("Filter has an invalid region.");
        }
        Err(Error::NoResults) => {}
    }
}

fn apply_inner(
    filter: &usvg::filter::Filter,
    ts: usvg::Transform,
    origin: (i32, i32),
    source: &mut tiny_skia::Pixmap,
) -> Result<Image, Error> {
    // Regions are taken in the layer's pixels, as over the whole layer, and moved to the
    // part filtered (patched in for ooxml: see third_party/PATCHES.md).
    let in_part = |r: IntRect| {
        r.translate(-origin.0, -origin.1)
            .ok_or(Error::InvalidRegion)
    };
    let region = filter
        .rect()
        .transform(ts)
        .map(|r| r.to_int_rect())
        .ok_or(Error::InvalidRegion)
        .and_then(in_part)?;

    // The source pixmap is clamped to `max_bbox` in `render_group`, so the filter
    // region (derived directly from the unclamped filter rect) can be larger than
    // the buffer we actually render into.
    let source_rect =
        IntRect::from_xywh(0, 0, source.width(), source.height()).ok_or(Error::InvalidRegion)?;
    let region = crate::geom::fit_to_rect(region, source_rect).ok_or(Error::InvalidRegion)?;

    let mut results: Vec<FilterResult> = Vec::new();
    let source = Sources {
        pixmap: source,
        region,
        graphic: OnceCell::new(),
        alpha: OnceCell::new(),
    };
    let source = &source;

    for primitive in filter.primitives() {
        let mut subregion = primitive
            .rect()
            .transform(ts)
            .map(|r| r.to_int_rect())
            .ok_or(Error::InvalidRegion)
            .and_then(in_part)?;

        // `feOffset` inherits its region from the input.
        if let usvg::filter::Kind::Offset(fe) = primitive.kind() {
            if let usvg::filter::Input::Reference(name) = fe.input() {
                if let Some(res) = results.iter().rev().find(|v| v.name == *name) {
                    subregion = res.image.region;
                }
            }
        }

        let cs = primitive.color_interpolation();

        let mut result = match primitive.kind() {
            usvg::filter::Kind::Blend(fe) => {
                let input1 = get_input(fe.input1(), source, &results)?;
                let input2 = get_input(fe.input2(), source, &results)?;
                apply_blend(fe, cs, region, input1, input2)
            }
            usvg::filter::Kind::DropShadow(fe) => {
                let input = get_input(fe.input(), source, &results)?;
                apply_drop_shadow(fe, cs, ts, input)
            }
            usvg::filter::Kind::Flood(fe) => apply_flood(fe, region),
            usvg::filter::Kind::GaussianBlur(fe) => {
                let input = get_input(fe.input(), source, &results)?;
                apply_blur(fe, cs, ts, input)
            }
            usvg::filter::Kind::Offset(fe) => {
                let input = get_input(fe.input(), source, &results)?;
                apply_offset(fe, ts, input)
            }
            usvg::filter::Kind::Composite(fe) => {
                let input1 = get_input(fe.input1(), source, &results)?;
                let input2 = get_input(fe.input2(), source, &results)?;
                apply_composite(fe, cs, region, input1, input2)
            }
            usvg::filter::Kind::Merge(fe) => apply_merge(fe, cs, region, source, &results),
            usvg::filter::Kind::Tile(fe) => {
                let input = get_input(fe.input(), source, &results)?;
                apply_tile(input, region)
            }
            usvg::filter::Kind::Image(fe) => apply_image(fe, region, subregion, ts),
            usvg::filter::Kind::ComponentTransfer(fe) => {
                let input = get_input(fe.input(), source, &results)?;
                apply_component_transfer(fe, cs, input)
            }
            usvg::filter::Kind::ColorMatrix(fe) => {
                let input = get_input(fe.input(), source, &results)?;
                apply_color_matrix(fe, cs, input)
            }
            usvg::filter::Kind::ConvolveMatrix(fe) => {
                let input = get_input(fe.input(), source, &results)?;
                apply_convolve_matrix(fe, cs, input)
            }
            usvg::filter::Kind::Morphology(fe) => {
                let input = get_input(fe.input(), source, &results)?;
                apply_morphology(fe, cs, ts, input)
            }
            usvg::filter::Kind::DisplacementMap(fe) => {
                let input1 = get_input(fe.input1(), source, &results)?;
                let input2 = get_input(fe.input2(), source, &results)?;
                apply_displacement_map(fe, region, cs, ts, input1, input2)
            }
            usvg::filter::Kind::Turbulence(fe) => apply_turbulence(fe, region, cs, ts),
            usvg::filter::Kind::DiffuseLighting(fe) => {
                let input = get_input(fe.input(), source, &results)?;
                apply_diffuse_lighting(fe, region, origin, cs, ts, input)
            }
            usvg::filter::Kind::SpecularLighting(fe) => {
                let input = get_input(fe.input(), source, &results)?;
                apply_specular_lighting(fe, region, origin, cs, ts, input)
            }
        }?;

        if region != subregion {
            // Clip result.

            // TODO: explain
            let subregion2 = if let usvg::filter::Kind::Offset(..) = primitive.kind() {
                // We do not support clipping on feOffset.
                region.translate_to(0, 0)
            } else {
                subregion.translate(-region.x(), -region.y())
            }
            .unwrap();

            let color_space = result.color_space;

            let pixmap = {
                // This is cropping by clearing the pixels outside the region.
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(tiny_skia::Color::BLACK);
                paint.blend_mode = tiny_skia::BlendMode::Clear;

                let mut pixmap = result.take()?;
                let w = pixmap.width() as f32;
                let h = pixmap.height() as f32;

                if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, w, subregion2.y() as f32) {
                    pixmap.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
                }

                if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, subregion2.x() as f32, h) {
                    pixmap.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
                }

                if let Some(rect) = tiny_skia::Rect::from_xywh(subregion2.right() as f32, 0.0, w, h)
                {
                    pixmap.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
                }

                if let Some(rect) =
                    tiny_skia::Rect::from_xywh(0.0, subregion2.bottom() as f32, w, h)
                {
                    pixmap.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
                }

                pixmap
            };

            result = Image {
                image: Rc::new(pixmap),
                region: subregion,
                color_space,
            };
        }

        results.push(FilterResult {
            name: primitive.result().to_string(),
            image: result,
        });
    }

    if let Some(res) = results.pop() {
        Ok(res.image)
    } else {
        Err(Error::NoResults)
    }
}

/// A filter's source graphic, and the images made of it, each made once for all the
/// primitives that read it (patched in for ooxml: see third_party/PATCHES.md).
struct Sources<'a> {
    pixmap: &'a tiny_skia::Pixmap,
    region: IntRect,
    graphic: OnceCell<Image>,
    alpha: OnceCell<Image>,
}

impl Sources<'_> {
    fn image(&self, pixmap: tiny_skia::Pixmap) -> Image {
        Image {
            image: Rc::new(pixmap),
            region: self.region,
            color_space: usvg::filter::ColorInterpolation::SRGB,
        }
    }
}

fn get_input(
    input: &usvg::filter::Input,
    source: &Sources,
    results: &[FilterResult],
) -> Result<Image, Error> {
    match input {
        usvg::filter::Input::SourceGraphic => Ok(source
            .graphic
            .get_or_init(|| source.image(source.pixmap.clone()))
            .clone()),
        usvg::filter::Input::SourceAlpha => Ok(source
            .alpha
            .get_or_init(|| {
                let mut image = source.pixmap.clone();
                // Set RGB to black. Keep alpha as is.
                bands::pixels(image.data_mut().as_rgba_mut(), |p| {
                    p.r = 0;
                    p.g = 0;
                    p.b = 0;
                });
                source.image(image)
            })
            .clone()),
        usvg::filter::Input::Reference(name) => {
            if let Some(v) = results.iter().rev().find(|v| v.name == *name) {
                Ok(v.image.clone())
            } else {
                // Technically unreachable.
                log::warn!("Unknown filter primitive reference '{}'.", name);
                get_input(&usvg::filter::Input::SourceGraphic, source, results)
            }
        }
    }
}

trait PixmapToImageRef<'a> {
    fn as_image_ref(&'a self) -> ImageRef<'a>;
    fn as_image_ref_mut(&'a mut self) -> ImageRefMut<'a>;
}

impl<'a> PixmapToImageRef<'a> for tiny_skia::Pixmap {
    fn as_image_ref(&'a self) -> ImageRef<'a> {
        ImageRef::new(self.width(), self.height(), self.data().as_rgba())
    }

    fn as_image_ref_mut(&'a mut self) -> ImageRefMut<'a> {
        ImageRefMut::new(self.width(), self.height(), self.data_mut().as_rgba_mut())
    }
}

fn apply_drop_shadow(
    fe: &usvg::filter::DropShadow,
    cs: usvg::filter::ColorInterpolation,
    ts: usvg::Transform,
    input: Image,
) -> Result<Image, Error> {
    let (dx, dy) = match scale_coordinates(fe.dx(), fe.dy(), ts) {
        Some(v) => v,
        None => return Ok(input),
    };

    let mut pixmap = tiny_skia::Pixmap::try_create(input.width(), input.height())?;
    let input_pixmap = input.into_color_space(cs)?.take()?;
    let color = tiny_skia::Color::from_rgba8(
        fe.color().red,
        fe.color().green,
        fe.color().blue,
        fe.opacity().to_u8(),
    );
    let blur = resolve_std_dev(fe.std_dev_x().get(), fe.std_dev_y().get(), ts);
    let mut shadow_pixmap = flooded_shadow(&input_pixmap, blur, color, true);

    match cs {
        usvg::filter::ColorInterpolation::SRGB => shadow_pixmap.into_srgb(),
        usvg::filter::ColorInterpolation::LinearRGB => shadow_pixmap.into_linear_rgb(),
    }

    copy_onto_clear(&mut pixmap, &shadow_pixmap, dx as i32, dy as i32);

    pixmap.draw_pixmap(
        0,
        0,
        input_pixmap.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        tiny_skia::Transform::identity(),
        None,
    );

    Ok(Image::from_image(pixmap, cs))
}

/// The shadow of `input`: its alpha blurred as `blur` says, flooded with `color`. The flood
/// reads the blurred alpha only, so with `alpha_only` the colour channels are not blurred
/// (patched in for ooxml: see third_party/PATCHES.md).
fn flooded_shadow(
    input: &tiny_skia::Pixmap,
    blur: Option<(f64, f64, bool)>,
    color: tiny_skia::Color,
    alpha_only: bool,
) -> tiny_skia::Pixmap {
    let mut shadow_pixmap = input.clone();
    if let Some((std_dx, std_dy, use_box_blur)) = blur {
        match (use_box_blur, alpha_only) {
            (true, false) => box_blur::apply(std_dx, std_dy, shadow_pixmap.as_image_ref_mut()),
            (true, true) => box_blur::apply_alpha(std_dx, std_dy, shadow_pixmap.as_image_ref_mut()),
            (false, false) => iir_blur::apply(std_dx, std_dy, shadow_pixmap.as_image_ref_mut()),
            (false, true) => {
                iir_blur::apply_alpha(std_dx, std_dy, shadow_pixmap.as_image_ref_mut())
            }
        }
    }

    // flood
    bands::pixels(shadow_pixmap.pixels_mut(), |p| {
        let mut color = color;
        color.apply_opacity(p.alpha() as f32 / 255.0);
        *p = color.premultiply().to_color_u8();
    });
    shadow_pixmap
}

fn apply_blur(
    fe: &usvg::filter::GaussianBlur,
    cs: usvg::filter::ColorInterpolation,
    ts: usvg::Transform,
    input: Image,
) -> Result<Image, Error> {
    let (std_dx, std_dy, use_box_blur) =
        match resolve_std_dev(fe.std_dev_x().get(), fe.std_dev_y().get(), ts) {
            Some(v) => v,
            None => return Ok(input),
        };

    let mut pixmap = input.into_color_space(cs)?.take()?;

    // An image with no colour, such as `SourceAlpha`, blurs to no colour: only its alpha is
    // blurred (patched in for ooxml: see third_party/PATCHES.md).
    let alpha_only = pixmap
        .pixels()
        .iter()
        .all(|p| p.red() == 0 && p.green() == 0 && p.blue() == 0);
    match (use_box_blur, alpha_only) {
        (true, false) => box_blur::apply(std_dx, std_dy, pixmap.as_image_ref_mut()),
        (true, true) => box_blur::apply_alpha(std_dx, std_dy, pixmap.as_image_ref_mut()),
        (false, false) => iir_blur::apply(std_dx, std_dy, pixmap.as_image_ref_mut()),
        (false, true) => iir_blur::apply_alpha(std_dx, std_dy, pixmap.as_image_ref_mut()),
    }

    Ok(Image::from_image(pixmap, cs))
}

fn apply_offset(
    fe: &usvg::filter::Offset,
    ts: usvg::Transform,
    input: Image,
) -> Result<Image, Error> {
    let (dx, dy) = match scale_coordinates(fe.dx(), fe.dy(), ts) {
        Some(v) => v,
        None => return Ok(input),
    };

    if dx.approx_zero_ulps(4) && dy.approx_zero_ulps(4) {
        return Ok(input);
    }

    let mut pixmap = tiny_skia::Pixmap::try_create(input.width(), input.height())?;
    copy_onto_clear(&mut pixmap, input.as_ref(), dx as i32, dy as i32);

    Ok(Image::from_image(pixmap, input.color_space))
}

fn apply_blend(
    fe: &usvg::filter::Blend,
    cs: usvg::filter::ColorInterpolation,
    region: IntRect,
    input1: Image,
    input2: Image,
) -> Result<Image, Error> {
    let input1 = input1.into_color_space(cs)?;
    let input2 = input2.into_color_space(cs)?;

    let mut pixmap = copied(input2, region)?;

    pixmap.draw_pixmap(
        0,
        0,
        input1.as_ref().as_ref(),
        &tiny_skia::PixmapPaint {
            blend_mode: crate::render::convert_blend_mode(fe.mode()),
            ..tiny_skia::PixmapPaint::default()
        },
        tiny_skia::Transform::identity(),
        None,
    );

    Ok(Image::from_image(pixmap, cs))
}

fn apply_composite(
    fe: &usvg::filter::Composite,
    cs: usvg::filter::ColorInterpolation,
    region: IntRect,
    input1: Image,
    input2: Image,
) -> Result<Image, Error> {
    use usvg::filter::CompositeOperator as Operator;

    let input1 = input1.into_color_space(cs)?;
    let input2 = input2.into_color_space(cs)?;

    if let Operator::Arithmetic { k1, k2, k3, k4 } = fe.operator() {
        let mut pixmap = tiny_skia::Pixmap::try_create(region.width(), region.height())?;
        // the inputs read where they are, not copied (patched in for ooxml: see
        // third_party/PATCHES.md)
        composite::arithmetic(
            k1,
            k2,
            k3,
            k4,
            input1.as_ref().as_image_ref(),
            input2.as_ref().as_image_ref(),
            pixmap.as_image_ref_mut(),
        );

        return Ok(Image::from_image(pixmap, cs));
    }

    let mut pixmap = copied(input2, region)?;

    let blend_mode = match fe.operator() {
        Operator::Over => tiny_skia::BlendMode::SourceOver,
        Operator::In => tiny_skia::BlendMode::SourceIn,
        Operator::Out => tiny_skia::BlendMode::SourceOut,
        Operator::Atop => tiny_skia::BlendMode::SourceAtop,
        Operator::Xor => tiny_skia::BlendMode::Xor,
        Operator::Arithmetic { .. } => tiny_skia::BlendMode::SourceOver,
    };

    pixmap.draw_pixmap(
        0,
        0,
        input1.as_ref().as_ref(),
        &tiny_skia::PixmapPaint {
            blend_mode,
            ..tiny_skia::PixmapPaint::default()
        },
        tiny_skia::Transform::identity(),
        None,
    );

    Ok(Image::from_image(pixmap, cs))
}

fn apply_merge(
    fe: &usvg::filter::Merge,
    cs: usvg::filter::ColorInterpolation,
    region: IntRect,
    source: &Sources,
    results: &[FilterResult],
) -> Result<Image, Error> {
    let mut pixmap = tiny_skia::Pixmap::try_create(region.width(), region.height())?;

    for (i, input) in fe.inputs().iter().enumerate() {
        let input = get_input(input, source, results)?;
        let input = input.into_color_space(cs)?;
        if i == 0 {
            // patched in for ooxml: see `copy_onto_clear`
            copy_onto_clear(&mut pixmap, input.as_ref(), 0, 0);
            continue;
        }
        pixmap.draw_pixmap(
            0,
            0,
            input.as_ref().as_ref(),
            &tiny_skia::PixmapPaint::default(),
            tiny_skia::Transform::identity(),
            None,
        );
    }

    Ok(Image::from_image(pixmap, cs))
}

fn apply_flood(fe: &usvg::filter::Flood, region: IntRect) -> Result<Image, Error> {
    let c = fe.color();

    let mut pixmap = tiny_skia::Pixmap::try_create(region.width(), region.height())?;
    pixmap.fill(tiny_skia::Color::from_rgba8(
        c.red,
        c.green,
        c.blue,
        fe.opacity().to_u8(),
    ));

    Ok(Image::from_image(
        pixmap,
        usvg::filter::ColorInterpolation::SRGB,
    ))
}

fn apply_tile(input: Image, region: IntRect) -> Result<Image, Error> {
    let subregion = input.region.translate(-region.x(), -region.y()).unwrap();

    let tile_pixmap = input.image.copy_region(subregion)?;
    let mut paint = tiny_skia::Paint::default();
    paint.shader = tiny_skia::Pattern::new(
        tile_pixmap.as_ref(),
        tiny_skia::SpreadMode::Repeat,
        tiny_skia::FilterQuality::Bicubic,
        1.0,
        tiny_skia::Transform::from_translate(subregion.x() as f32, subregion.y() as f32),
    );

    let mut pixmap = tiny_skia::Pixmap::try_create(region.width(), region.height())?;
    let rect = tiny_skia::Rect::from_xywh(0.0, 0.0, region.width() as f32, region.height() as f32)
        .unwrap();
    pixmap.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);

    Ok(Image::from_image(
        pixmap,
        usvg::filter::ColorInterpolation::SRGB,
    ))
}

fn apply_image(
    fe: &usvg::filter::Image,
    region: IntRect,
    subregion: IntRect,
    ts: usvg::Transform,
) -> Result<Image, Error> {
    let mut pixmap = tiny_skia::Pixmap::try_create(region.width(), region.height())?;

    let (sx, sy) = ts.get_scale();
    let transform = tiny_skia::Transform::from_row(
        sx,
        0.0,
        0.0,
        sy,
        subregion.x() as f32,
        subregion.y() as f32,
    );

    let ctx = crate::render::Context {
        max_bbox: tiny_skia::IntRect::from_xywh(0, 0, region.width(), region.height()).unwrap(),
    };

    crate::render::render_nodes(fe.root(), &ctx, transform, &mut pixmap.as_mut());

    Ok(Image::from_image(
        pixmap,
        usvg::filter::ColorInterpolation::SRGB,
    ))
}

fn apply_component_transfer(
    fe: &usvg::filter::ComponentTransfer,
    cs: usvg::filter::ColorInterpolation,
    input: Image,
) -> Result<Image, Error> {
    let mut pixmap = input.into_color_space(cs)?.take()?;

    demultiply_alpha(pixmap.data_mut().as_rgba_mut());
    component_transfer::apply(fe, pixmap.as_image_ref_mut());
    multiply_alpha(pixmap.data_mut().as_rgba_mut());

    Ok(Image::from_image(pixmap, cs))
}

fn apply_color_matrix(
    fe: &usvg::filter::ColorMatrix,
    cs: usvg::filter::ColorInterpolation,
    input: Image,
) -> Result<Image, Error> {
    let mut pixmap = input.into_color_space(cs)?.take()?;

    demultiply_alpha(pixmap.data_mut().as_rgba_mut());
    color_matrix::apply(fe.kind(), pixmap.as_image_ref_mut());
    multiply_alpha(pixmap.data_mut().as_rgba_mut());

    Ok(Image::from_image(pixmap, cs))
}

fn apply_convolve_matrix(
    fe: &usvg::filter::ConvolveMatrix,
    cs: usvg::filter::ColorInterpolation,
    input: Image,
) -> Result<Image, Error> {
    let mut pixmap = input.into_color_space(cs)?.take()?;

    if fe.preserve_alpha() {
        demultiply_alpha(pixmap.data_mut().as_rgba_mut());
    }

    convolve_matrix::apply(fe, pixmap.as_image_ref_mut());

    Ok(Image::from_image(pixmap, cs))
}

fn apply_morphology(
    fe: &usvg::filter::Morphology,
    cs: usvg::filter::ColorInterpolation,
    ts: usvg::Transform,
    input: Image,
) -> Result<Image, Error> {
    let mut pixmap = input.into_color_space(cs)?.take()?;

    let (rx, ry) = match scale_coordinates(fe.radius_x().get(), fe.radius_y().get(), ts) {
        Some(v) => v,
        None => return Ok(Image::from_image(pixmap, cs)),
    };

    if !(rx > 0.0 && ry > 0.0) {
        pixmap.clear();
        return Ok(Image::from_image(pixmap, cs));
    }

    morphology::apply(fe.operator(), rx, ry, pixmap.as_image_ref_mut());

    Ok(Image::from_image(pixmap, cs))
}

fn apply_displacement_map(
    fe: &usvg::filter::DisplacementMap,
    region: IntRect,
    cs: usvg::filter::ColorInterpolation,
    ts: usvg::Transform,
    input1: Image,
    input2: Image,
) -> Result<Image, Error> {
    let pixmap1 = input1.into_color_space(cs)?.take()?;
    let pixmap2 = input2.into_color_space(cs)?.take()?;

    let mut pixmap = tiny_skia::Pixmap::try_create(region.width(), region.height())?;

    let (sx, sy) = match scale_coordinates(fe.scale(), fe.scale(), ts) {
        Some(v) => v,
        None => return Ok(Image::from_image(pixmap1, cs)),
    };

    displacement_map::apply(
        fe,
        sx,
        sy,
        pixmap1.as_image_ref(),
        pixmap2.as_image_ref(),
        pixmap.as_image_ref_mut(),
    );

    Ok(Image::from_image(pixmap, cs))
}

fn apply_turbulence(
    fe: &usvg::filter::Turbulence,
    region: IntRect,
    cs: usvg::filter::ColorInterpolation,
    ts: usvg::Transform,
) -> Result<Image, Error> {
    let mut pixmap = tiny_skia::Pixmap::try_create(region.width(), region.height())?;

    let (sx, sy) = ts.get_scale();
    if sx.approx_zero_ulps(4) || sy.approx_zero_ulps(4) {
        return Ok(Image::from_image(pixmap, cs));
    }

    turbulence::apply(
        region.x() as f64 - ts.tx as f64,
        region.y() as f64 - ts.ty as f64,
        sx as f64,
        sy as f64,
        fe.base_frequency_x().get() as f64,
        fe.base_frequency_y().get() as f64,
        fe.num_octaves(),
        fe.seed(),
        fe.stitch_tiles(),
        fe.kind() == usvg::filter::TurbulenceKind::FractalNoise,
        pixmap.as_image_ref_mut(),
    );

    multiply_alpha(pixmap.data_mut().as_rgba_mut());

    Ok(Image::from_image(pixmap, cs))
}

fn apply_diffuse_lighting(
    fe: &usvg::filter::DiffuseLighting,
    region: IntRect,
    origin: (i32, i32),
    cs: usvg::filter::ColorInterpolation,
    ts: usvg::Transform,
    input: Image,
) -> Result<Image, Error> {
    let mut pixmap = tiny_skia::Pixmap::try_create(region.width(), region.height())?;

    // the light placed from the region in the layer's pixels (patched in for ooxml)
    let in_layer = region
        .translate(origin.0, origin.1)
        .ok_or(Error::InvalidRegion)?;
    let light_source = transform_light_source(fe.light_source(), in_layer, ts);

    // patched in for ooxml: the device pixels a kernel unit spans.
    let (sx, sy) = ts.get_scale();
    let unit = fe
        .kernel_unit_length()
        .map_or((1.0, 1.0), |(x, y)| (x * sx, y * sy));
    lighting::diffuse_lighting(
        fe,
        light_source,
        unit,
        input.as_ref().as_image_ref(),
        pixmap.as_image_ref_mut(),
    );

    Ok(Image::from_image(pixmap, cs))
}

fn apply_specular_lighting(
    fe: &usvg::filter::SpecularLighting,
    region: IntRect,
    origin: (i32, i32),
    cs: usvg::filter::ColorInterpolation,
    ts: usvg::Transform,
    input: Image,
) -> Result<Image, Error> {
    let mut pixmap = tiny_skia::Pixmap::try_create(region.width(), region.height())?;

    // the light placed from the region in the layer's pixels (patched in for ooxml)
    let in_layer = region
        .translate(origin.0, origin.1)
        .ok_or(Error::InvalidRegion)?;
    let light_source = transform_light_source(fe.light_source(), in_layer, ts);

    // patched in for ooxml: the device pixels a kernel unit spans.
    let (sx, sy) = ts.get_scale();
    let unit = fe
        .kernel_unit_length()
        .map_or((1.0, 1.0), |(x, y)| (x * sx, y * sy));
    lighting::specular_lighting(
        fe,
        light_source,
        unit,
        input.as_ref().as_image_ref(),
        pixmap.as_image_ref_mut(),
    );

    Ok(Image::from_image(pixmap, cs))
}

// TODO: do not modify LightSource
fn transform_light_source(
    mut source: usvg::filter::LightSource,
    region: IntRect,
    ts: usvg::Transform,
) -> usvg::filter::LightSource {
    use std::f32::consts::SQRT_2;
    use usvg::filter::LightSource;

    match &mut source {
        LightSource::DistantLight(..) => {}
        LightSource::PointLight(light) => {
            let mut point = tiny_skia::Point::from_xy(light.x, light.y);
            ts.map_point(&mut point);
            light.x = point.x - region.x() as f32;
            light.y = point.y - region.y() as f32;
            light.z = light.z * (ts.sx * ts.sx + ts.sy * ts.sy).sqrt() / SQRT_2;
        }
        LightSource::SpotLight(light) => {
            let sz = (ts.sx * ts.sx + ts.sy * ts.sy).sqrt() / SQRT_2;

            let mut point = tiny_skia::Point::from_xy(light.x, light.y);
            ts.map_point(&mut point);
            light.x = point.x - region.x() as f32;
            light.y = point.y - region.y() as f32;
            light.z *= sz;

            let mut point = tiny_skia::Point::from_xy(light.points_at_x, light.points_at_y);
            ts.map_point(&mut point);
            light.points_at_x = point.x - region.x() as f32;
            light.points_at_y = point.y - region.y() as f32;
            light.points_at_z *= sz;
        }
    }

    source
}

fn apply_to_canvas(input: Image, pixmap: &mut tiny_skia::Pixmap) -> Result<(), Error> {
    let input = input.into_color_space(usvg::filter::ColorInterpolation::SRGB)?;

    if input.width() == pixmap.width() && input.height() == pixmap.height() {
        pixmap.data_mut().copy_from_slice(input.as_ref().data());
    } else {
        pixmap.fill(tiny_skia::Color::TRANSPARENT);
        copy_onto_clear(pixmap, input.as_ref(), 0, 0);
    }

    Ok(())
}

/// `src` drawn at `dx`, `dy` (whole pixels) over `dst`, every pixel of which is transparent:
/// its pixels copied there. tiny-skia's source-over draw stores a pixel drawn over a
/// transparent one as it loaded it (`d * (1 - a) + s` is `s`, and a channel taken to `[0, 1]`
/// and back is itself), so the pixels are the draw's (patched in for ooxml: see
/// third_party/PATCHES.md).
fn copy_onto_clear(dst: &mut tiny_skia::Pixmap, src: &tiny_skia::Pixmap, dx: i32, dy: i32) {
    let (dw, sw) = (dst.width() as i64, src.width() as i64);
    let (x0, x1) = ((dx as i64).max(0), (dx as i64 + sw).min(dw));
    let (y0, y1) = (
        (dy as i64).max(0),
        (dy as i64 + src.height() as i64).min(dst.height() as i64),
    );
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let (from, to) = (src.data(), dst.data_mut());
    for y in y0..y1 {
        let d = ((y * dw + x0) * 4) as usize;
        let s = (((y - dy as i64) * sw + x0 - dx as i64) * 4) as usize;
        let n = ((x1 - x0) * 4) as usize;
        to[d..d + n].copy_from_slice(&from[s..s + n]);
    }
}

/// `image` drawn over a transparent pixmap the size of `region`, as [`copy_onto_clear`]
/// draws it: the image itself where it is that size.
fn copied(image: Image, region: IntRect) -> Result<tiny_skia::Pixmap, Error> {
    if image.width() == region.width() && image.height() == region.height() {
        return image.take();
    }
    let mut pixmap = tiny_skia::Pixmap::try_create(region.width(), region.height())?;
    copy_onto_clear(&mut pixmap, image.as_ref(), 0, 0);
    Ok(pixmap)
}

/// Calculates Gaussian blur sigmas for the current world transform.
///
/// If the last flag is set, then a box blur should be used. Or IIR otherwise.
fn resolve_std_dev(std_dx: f32, std_dy: f32, ts: usvg::Transform) -> Option<(f64, f64, bool)> {
    let (mut std_dx, mut std_dy) = scale_coordinates(std_dx, std_dy, ts)?;

    // 'A negative value or a value of zero disables the effect of the given filter primitive
    // (i.e., the result is the filter input image).'
    if std_dx.approx_eq_ulps(&0.0, 4) && std_dy.approx_eq_ulps(&0.0, 4) {
        return None;
    }

    // Ignore tiny sigmas. In case of IIR blur it can lead to a transparent image.
    if std_dx < 0.05 {
        std_dx = 0.0;
    }

    if std_dy < 0.05 {
        std_dy = 0.0;
    }

    const BLUR_SIGMA_THRESHOLD: f32 = 2.0;
    // Check that the current feGaussianBlur filter can be applied using a box blur.
    let box_blur = std_dx >= BLUR_SIGMA_THRESHOLD || std_dy >= BLUR_SIGMA_THRESHOLD;

    Some((std_dx as f64, std_dy as f64, box_blur))
}

fn scale_coordinates(x: f32, y: f32, ts: usvg::Transform) -> Option<(f32, f32)> {
    let (sx, sy) = ts.get_scale();
    Some((x * sx, y * sy))
}

#[cfg(test)]
mod tests {
    // the alpha-only blurs' tests (patched in for ooxml: see third_party/PATCHES.md)
    use super::*;

    /// A premultiplied pixmap of colour and alpha that vary everywhere.
    fn colourful(width: u32, height: u32) -> tiny_skia::Pixmap {
        let mut pixmap = tiny_skia::Pixmap::new(width, height).unwrap();
        let mut state = 0x9e37_79b9_u32;
        for p in pixmap.data_mut().chunks_mut(4) {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let [r, g, b, a] = state.to_le_bytes();
            // a step of alpha with noise, so edges and flat runs both blur
            let a = if a < 64 { 0 } else { a };
            p.copy_from_slice(&[
                (u16::from(r) * u16::from(a) / 255) as u8,
                (u16::from(g) * u16::from(a) / 255) as u8,
                (u16::from(b) * u16::from(a) / 255) as u8,
                a,
            ]);
        }
        pixmap
    }

    /// Blurring the alpha alone gives the alpha that blurring every channel gives, box and IIR.
    #[test]
    fn an_alpha_blur_is_the_full_blur_s_alpha() {
        let input = colourful(37, 23);
        for (sx, sy) in [
            (0.6, 0.6),
            (1.5, 0.3),
            (2.0, 2.0),
            (3.5, 7.0),
            (12.0, 1.0),
            (0.0, 4.0),
        ] {
            let (mut full, mut alpha) = (input.clone(), input.clone());
            if sx >= 2.0 || sy >= 2.0 {
                box_blur::apply(sx, sy, full.as_image_ref_mut());
                box_blur::apply_alpha(sx, sy, alpha.as_image_ref_mut());
            } else {
                iir_blur::apply(sx, sy, full.as_image_ref_mut());
                iir_blur::apply_alpha(sx, sy, alpha.as_image_ref_mut());
            }
            for (f, a) in full.pixels().iter().zip(alpha.pixels()) {
                assert_eq!(f.alpha(), a.alpha(), "sigma {sx} {sy}");
            }
        }
    }

    /// An image with no colour blurs to the same pixels either way.
    #[test]
    fn a_colourless_blur_is_the_same_pixels() {
        let mut input = colourful(41, 19);
        for p in input.data_mut().chunks_mut(4) {
            p[..3].fill(0);
        }
        for (sx, sy) in [(0.8, 1.2), (2.5, 2.5), (9.0, 3.0)] {
            let (mut full, mut alpha) = (input.clone(), input.clone());
            if sx >= 2.0 || sy >= 2.0 {
                box_blur::apply(sx, sy, full.as_image_ref_mut());
                box_blur::apply_alpha(sx, sy, alpha.as_image_ref_mut());
            } else {
                iir_blur::apply(sx, sy, full.as_image_ref_mut());
                iir_blur::apply_alpha(sx, sy, alpha.as_image_ref_mut());
            }
            assert_eq!(full.data(), alpha.data(), "sigma {sx} {sy}");
        }
    }

    /// A drop shadow's flood reads only the blurred alpha: with flood colours and opacities
    /// that vary, the shadow is the same pixels whether the colour was blurred or not.
    #[test]
    fn a_drop_shadow_is_the_same_with_its_alpha_blurred_alone() {
        let input = colourful(33, 29);
        let floods = [
            (0, 0, 0, 255),
            (255, 255, 255, 255),
            (200, 40, 90, 128),
            (13, 250, 7, 1),
            (90, 90, 255, 77),
            (255, 0, 0, 0),
        ];
        for blur in [
            None,
            Some((0.7, 1.3, false)),
            Some((2.0, 5.0, true)),
            Some((6.0, 0.0, true)),
        ] {
            for (r, g, b, a) in floods {
                let color = tiny_skia::Color::from_rgba8(r, g, b, a);
                let full = flooded_shadow(&input, blur, color, false);
                let alpha = flooded_shadow(&input, blur, color, true);
                assert_eq!(full.data(), alpha.data(), "{blur:?} {:?}", (r, g, b, a));
            }
        }
    }

    // the copies standing for draws and the composite's table (patched in for ooxml: see
    // third_party/PATCHES.md)

    /// A pixmap drawn over a transparent one is copied there, wherever it is drawn.
    #[test]
    fn a_draw_over_transparent_pixels_is_a_copy() {
        let src = colourful(37, 23);
        for (w, h, dx, dy) in [
            (37, 23, 0, 0),
            (50, 40, 7, 3),
            (20, 15, -5, -9),
            (37, 23, 40, 0),
        ] {
            let mut drawn = tiny_skia::Pixmap::new(w, h).unwrap();
            drawn.draw_pixmap(
                dx,
                dy,
                src.as_ref(),
                &tiny_skia::PixmapPaint::default(),
                tiny_skia::Transform::identity(),
                None,
            );
            let mut copied = tiny_skia::Pixmap::new(w, h).unwrap();
            copy_onto_clear(&mut copied, &src, dx, dy);
            assert_eq!(drawn.data(), copied.data(), "{dx} {dy}");
        }
    }

    /// An arithmetic composite of a large image (its sums from a table) is the composite of
    /// each of its rows on its own.
    #[test]
    fn an_arithmetic_composite_from_its_table_is_the_same() {
        let (a, mut b) = (colourful(400, 200), colourful(400, 200));
        b.data_mut().reverse();
        let composite = |[k1, k2, k3, k4]: [f32; 4], a: &[u8], b: &[u8], height| {
            let size = tiny_skia::IntSize::from_wh(400, height).unwrap();
            let pixmap = |data: &[u8]| tiny_skia::Pixmap::from_vec(data.to_vec(), size).unwrap();
            let (a, b, mut out) = (
                pixmap(a),
                pixmap(b),
                tiny_skia::Pixmap::new(400, height).unwrap(),
            );
            let (a, b) = (a.as_image_ref(), b.as_image_ref());
            composite::arithmetic(k1, k2, k3, k4, a, b, out.as_image_ref_mut());
            out.data().to_vec()
        };
        for k in [
            [0.0, 1.0, 1.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
            [0.3, -0.7, 1.2, 0.05],
        ] {
            let whole = composite(k, a.data(), b.data(), 200);
            let rows = a.data().chunks(1600).zip(b.data().chunks(1600));
            let by_rows: Vec<u8> = rows.flat_map(|(a, b)| composite(k, a, b, 1)).collect();
            assert!(whole == by_rows, "{k:?}");
        }
    }

    // `kernelUnitLength` on the lighting primitives (patched in for ooxml: see
    // third_party/PATCHES.md)

    /// A ramp lit by a distant light it faces, drawn at `scale`: the lit grey at the ramp's
    /// middle (242 where its slope is per user unit).
    fn lit_ramp(kernel: &str, scale: f32) -> u8 {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20">
            <defs><linearGradient id="g"><stop offset="0" stop-opacity="0"/><stop offset="1"/></linearGradient>
            <filter id="f" x="0" y="0" width="40" height="20" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB">
            <feDiffuseLighting in="SourceAlpha" surfaceScale="10" {kernel}><feDistantLight azimuth="180" elevation="45"/>
            </feDiffuseLighting></filter></defs>
            <rect width="40" height="20" fill="url(#g)" filter="url(#f)"/></svg>"#
        );
        let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).unwrap();
        let size = (40.0 * scale) as u32;
        let mut pixmap = tiny_skia::Pixmap::new(size, size / 2).unwrap();
        crate::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        pixmap.pixel(size / 2, size / 4).unwrap().red()
    }

    /// With `kernelUnitLength`, a surface is lit alike whatever the size it is drawn at;
    /// without it, its slopes are per device pixel.
    #[test]
    fn a_kernel_unit_keeps_slopes_per_user_unit() {
        let unit = "kernelUnitLength=\"1\"";
        let (one, two, four) = (
            lit_ramp(unit, 1.0),
            lit_ramp(unit, 2.0),
            lit_ramp(unit, 4.0),
        );
        assert!(
            one.abs_diff(two) <= 4 && one.abs_diff(four) <= 4,
            "{one} {two} {four}"
        );
        assert!(lit_ramp("", 1.0).abs_diff(lit_ramp("", 4.0)) > 10);
    }
}
