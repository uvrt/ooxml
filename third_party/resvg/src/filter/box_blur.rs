// Copyright 2020 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

// Based on https://github.com/fschutt/fastblur

#![allow(clippy::needless_range_loop)]

use super::ImageRefMut;
use rgb::RGBA8;
use std::cmp;

const STEPS: usize = 5;

/// Applies a box blur.
///
/// Input image pixels should have a **premultiplied alpha**.
///
/// A negative or zero `sigma_x`/`sigma_y` will disable the blur along that axis.
///
/// # Allocations
///
/// This method will allocate a copy of the `src` image as a back buffer.
pub fn apply(sigma_x: f64, sigma_y: f64, src: ImageRefMut) {
    let (width, height) = (src.width as usize, src.height as usize);
    blur(sigma_x, sigma_y, width, height, src.data);
}

/// Applies a box blur to the alpha channel only, leaving the colour channels as they are
/// (patched in for ooxml: see third_party/PATCHES.md).
///
/// The same alpha as [`apply`] gives, for a fraction of the work: for an image whose colour
/// channels are all zero (`SourceAlpha`), or whose colour is not read after the blur.
///
/// # Allocations
///
/// This method will allocate the alpha channel twice.
pub fn apply_alpha(sigma_x: f64, sigma_y: f64, src: ImageRefMut) {
    let (width, height) = (src.width as usize, src.height as usize);
    let mut alpha: Vec<u8> = src.data.iter().map(|p| p.a).collect();
    blur(sigma_x, sigma_y, width, height, &mut alpha);
    for (p, a) in src.data.iter_mut().zip(alpha) {
        p.a = a;
    }
}

/// The pixels a blur averages: an RGBA pixel, or one channel.
// The passes are generic over the channels they blur (patched in for ooxml: see PATCHES.md).
trait Channels: Copy + Default {
    /// A running sum of pixels.
    type Sum: Copy;

    /// `n` times `p`.
    fn times(n: isize, p: Self) -> Self::Sum;
    /// `sum` plus `p`.
    fn add(sum: &mut Self::Sum, p: Self);
    /// `sum` plus `other`.
    fn add_sum(sum: &mut Self::Sum, other: Self::Sum);
    /// `sum` plus `a` less `b`.
    fn add_difference(sum: &mut Self::Sum, a: Self, b: Self);
    /// `sum` times `iarr`, rounded.
    fn scaled(sum: Self::Sum, iarr: f32) -> Self;
}

impl Channels for RGBA8 {
    type Sum = [isize; 4];

    #[inline]
    fn times(n: isize, p: Self) -> Self::Sum {
        [
            n * p.r as isize,
            n * p.g as isize,
            n * p.b as isize,
            n * p.a as isize,
        ]
    }

    #[inline]
    fn add(sum: &mut Self::Sum, p: Self) {
        sum[0] += p.r as isize;
        sum[1] += p.g as isize;
        sum[2] += p.b as isize;
        sum[3] += p.a as isize;
    }

    #[inline]
    fn add_sum(sum: &mut Self::Sum, other: Self::Sum) {
        for (s, o) in sum.iter_mut().zip(other) {
            *s += o;
        }
    }

    #[inline]
    fn add_difference(sum: &mut Self::Sum, a: Self, b: Self) {
        sum[0] += sub(a.r, b.r);
        sum[1] += sub(a.g, b.g);
        sum[2] += sub(a.b, b.b);
        sum[3] += sub(a.a, b.a);
    }

    #[inline]
    fn scaled(sum: Self::Sum, iarr: f32) -> Self {
        RGBA8 {
            r: round(sum[0] as f32 * iarr) as u8,
            g: round(sum[1] as f32 * iarr) as u8,
            b: round(sum[2] as f32 * iarr) as u8,
            a: round(sum[3] as f32 * iarr) as u8,
        }
    }
}

impl Channels for u8 {
    type Sum = isize;

    #[inline]
    fn times(n: isize, p: Self) -> Self::Sum {
        n * p as isize
    }

    #[inline]
    fn add(sum: &mut Self::Sum, p: Self) {
        *sum += p as isize;
    }

    #[inline]
    fn add_sum(sum: &mut Self::Sum, other: Self::Sum) {
        *sum += other;
    }

    #[inline]
    fn add_difference(sum: &mut Self::Sum, a: Self, b: Self) {
        *sum += sub(a, b);
    }

    #[inline]
    fn scaled(sum: Self::Sum, iarr: f32) -> Self {
        round(sum as f32 * iarr) as u8
    }
}

fn blur<P: Channels>(sigma_x: f64, sigma_y: f64, width: usize, height: usize, data: &mut [P]) {
    let boxes_horz = create_box_gauss(sigma_x as f32);
    let boxes_vert = create_box_gauss(sigma_y as f32);
    let mut backbuf = data.to_vec();

    for (box_size_horz, box_size_vert) in boxes_horz.iter().zip(boxes_vert.iter()) {
        let radius_horz = ((box_size_horz - 1) / 2) as usize;
        let radius_vert = ((box_size_vert - 1) / 2) as usize;
        box_blur_impl(radius_horz, radius_vert, width, height, &mut backbuf, data);
    }
}

#[inline(never)]
fn create_box_gauss(sigma: f32) -> [i32; STEPS] {
    if sigma > 0.0 {
        let n_float = STEPS as f32;

        // Ideal averaging filter width
        let w_ideal = (12.0 * sigma * sigma / n_float).sqrt() + 1.0;
        let mut wl = w_ideal.floor() as i32;
        if wl % 2 == 0 {
            wl -= 1;
        }

        let wu = wl + 2;

        let wl_float = wl as f32;
        let m_ideal = (12.0 * sigma * sigma
            - n_float * wl_float * wl_float
            - 4.0 * n_float * wl_float
            - 3.0 * n_float)
            / (-4.0 * wl_float - 4.0);
        let m = m_ideal.round() as usize;

        let mut sizes = [0; STEPS];
        for i in 0..STEPS {
            if i < m {
                sizes[i] = wl;
            } else {
                sizes[i] = wu;
            }
        }

        sizes
    } else {
        [1; STEPS]
    }
}

#[inline]
fn box_blur_impl<P: Channels>(
    blur_radius_horz: usize,
    blur_radius_vert: usize,
    width: usize,
    height: usize,
    backbuf: &mut [P],
    frontbuf: &mut [P],
) {
    box_blur_vert(blur_radius_vert, width, height, frontbuf, backbuf);
    box_blur_horz(blur_radius_horz, width, height, backbuf, frontbuf);
}

#[inline]
fn box_blur_vert<P: Channels>(
    blur_radius: usize,
    width: usize,
    height: usize,
    backbuf: &[P],
    frontbuf: &mut [P],
) {
    if blur_radius == 0 {
        frontbuf.copy_from_slice(backbuf);
        return;
    }

    let iarr = 1.0 / (blur_radius + blur_radius + 1) as f32;
    let blur_radius_prev = blur_radius as isize - height as isize;
    let blur_radius_next = blur_radius as isize + 1;

    for i in 0..width {
        let col_start = i; //inclusive
        let col_end = i + width * (height - 1); //inclusive
        let mut ti = i;
        let mut li = ti;
        let mut ri = ti + blur_radius * width;

        let fv = P::default();
        let lv = P::default();

        let mut val = P::times(blur_radius_next, fv);

        // Get the pixel at the specified index, or the first pixel of the column
        // if the index is beyond the top edge of the image
        let get_top = |i| {
            if i < col_start { fv } else { backbuf[i] }
        };

        // Get the pixel at the specified index, or the last pixel of the column
        // if the index is beyond the bottom edge of the image
        let get_bottom = |i| {
            if i > col_end { lv } else { backbuf[i] }
        };

        for j in 0..cmp::min(blur_radius, height) {
            P::add(&mut val, backbuf[ti + j * width]);
        }
        if blur_radius > height {
            let before = P::times(blur_radius_prev, lv);
            P::add_sum(&mut val, before);
        }

        for _ in 0..cmp::min(height, blur_radius + 1) {
            let bb = get_bottom(ri);
            ri += width;
            P::add_difference(&mut val, bb, fv);

            frontbuf[ti] = P::scaled(val, iarr);
            ti += width;
        }

        if height <= blur_radius {
            // otherwise `(height - blur_radius)` will underflow
            continue;
        }

        for _ in (blur_radius + 1)..(height - blur_radius) {
            let bb1 = backbuf[ri];
            ri += width;
            let bb2 = backbuf[li];
            li += width;

            P::add_difference(&mut val, bb1, bb2);

            frontbuf[ti] = P::scaled(val, iarr);
            ti += width;
        }

        for _ in 0..cmp::min(height - blur_radius - 1, blur_radius) {
            let bb = get_top(li);
            li += width;

            P::add_difference(&mut val, lv, bb);

            frontbuf[ti] = P::scaled(val, iarr);
            ti += width;
        }
    }
}

#[inline]
fn box_blur_horz<P: Channels>(
    blur_radius: usize,
    width: usize,
    height: usize,
    backbuf: &[P],
    frontbuf: &mut [P],
) {
    if blur_radius == 0 {
        frontbuf.copy_from_slice(backbuf);
        return;
    }

    let iarr = 1.0 / (blur_radius + blur_radius + 1) as f32;
    let blur_radius_prev = blur_radius as isize - width as isize;
    let blur_radius_next = blur_radius as isize + 1;

    for i in 0..height {
        let row_start = i * width; // inclusive
        let row_end = (i + 1) * width - 1; // inclusive
        let mut ti = i * width; // VERTICAL: $i;
        let mut li = ti;
        let mut ri = ti + blur_radius;

        let fv = P::default();
        let lv = P::default();

        let mut val = P::times(blur_radius_next, fv);

        // Get the pixel at the specified index, or the first pixel of the row
        // if the index is beyond the left edge of the image
        let get_left = |i| {
            if i < row_start { fv } else { backbuf[i] }
        };

        // Get the pixel at the specified index, or the last pixel of the row
        // if the index is beyond the right edge of the image
        let get_right = |i| {
            if i > row_end { lv } else { backbuf[i] }
        };

        for j in 0..cmp::min(blur_radius, width) {
            P::add(&mut val, backbuf[ti + j]); // VERTICAL: ti + j * width
        }
        if blur_radius > width {
            let before = P::times(blur_radius_prev, lv);
            P::add_sum(&mut val, before);
        }

        // Process the left side where we need pixels from beyond the left edge
        for _ in 0..cmp::min(width, blur_radius + 1) {
            let bb = get_right(ri);
            ri += 1;
            P::add_difference(&mut val, bb, fv);

            frontbuf[ti] = P::scaled(val, iarr);
            ti += 1; // VERTICAL : ti += width, same with the other areas
        }

        if width <= blur_radius {
            // otherwise `(width - blur_radius)` will underflow
            continue;
        }

        // Process the middle where we know we won't bump into borders
        // without the extra indirection of get_left/get_right. This is faster.
        for _ in (blur_radius + 1)..(width - blur_radius) {
            let bb1 = backbuf[ri];
            ri += 1;
            let bb2 = backbuf[li];
            li += 1;

            P::add_difference(&mut val, bb1, bb2);

            frontbuf[ti] = P::scaled(val, iarr);
            ti += 1;
        }

        // Process the right side where we need pixels from beyond the right edge
        for _ in 0..cmp::min(width - blur_radius - 1, blur_radius) {
            let bb = get_left(li);
            li += 1;

            P::add_difference(&mut val, lv, bb);

            frontbuf[ti] = P::scaled(val, iarr);
            ti += 1;
        }
    }
}

/// Fast rounding for x <= 2^23.
/// This is orders of magnitude faster than built-in rounding intrinsic.
///
/// Source: https://stackoverflow.com/a/42386149/585725
#[inline]
fn round(mut x: f32) -> f32 {
    x += 12582912.0;
    x -= 12582912.0;
    x
}

#[inline]
fn sub(c1: u8, c2: u8) -> isize {
    c1 as isize - c2 as isize
}
