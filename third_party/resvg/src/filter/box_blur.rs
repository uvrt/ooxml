// Copyright 2020 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

// Based on https://github.com/fschutt/fastblur

#![allow(clippy::needless_range_loop)]

use super::ImageRefMut;
use rgb::RGBA8;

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
    fn add_difference(sum: &mut Self::Sum, a: Self, b: Self) {
        *sum += sub(a, b);
    }

    #[inline]
    fn scaled(sum: Self::Sum, iarr: f32) -> Self {
        round(sum as f32 * iarr) as u8
    }
}

fn blur<P: Channels + Send + Sync>(
    sigma_x: f64,
    sigma_y: f64,
    width: usize,
    height: usize,
    data: &mut [P],
) {
    let boxes_horz = create_box_gauss(sigma_x as f32);
    let boxes_vert = create_box_gauss(sigma_y as f32);
    let mut backbuf = data.to_vec();

    for (box_size_horz, box_size_vert) in boxes_horz.iter().zip(boxes_vert.iter()) {
        let radius_horz = ((box_size_horz - 1) / 2) as usize;
        let radius_vert = ((box_size_vert - 1) / 2) as usize;
        box_blur_impl(radius_horz, radius_vert, width, height, &mut backbuf, data);
    }
}

/// The pixels a blur of `sigma` reads to either side: its boxes' radii summed (patched in for
/// ooxml: see third_party/PATCHES.md).
pub(crate) fn reach(sigma: f64) -> u32 {
    create_box_gauss(sigma as f32)
        .iter()
        .map(|size| ((size - 1) / 2) as u32)
        .sum()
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
fn box_blur_impl<P: Channels + Send + Sync>(
    blur_radius_horz: usize,
    blur_radius_vert: usize,
    width: usize,
    height: usize,
    backbuf: &mut [P],
    frontbuf: &mut [P],
) {
    box_blur_vert(blur_radius_vert, width, height, frontbuf, backbuf);
    box_blur_horz(blur_radius_horz, width, backbuf, frontbuf);
}

// The passes take each pixel's window sum, zero beyond the image, row by row in bands of rows
// on several threads (`super::bands`); the sums are whole numbers, so the pixels are the ones
// upstream's running sums down each column give (patched in for ooxml: see
// third_party/PATCHES.md).

/// `backbuf` blurred down its columns into `frontbuf`, `blur_radius` rows to either side.
#[inline]
fn box_blur_vert<P: Channels + Send + Sync>(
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
    let row = |y: usize| &backbuf[y * width..(y + 1) * width];

    super::bands::rows(frontbuf, width, |first, band| {
        // the window of the band's first row less its last row
        let mut sums = vec![P::times(0, P::default()); width];
        for y in first.saturating_sub(blur_radius)..(first + blur_radius).min(height) {
            for (sum, &p) in sums.iter_mut().zip(row(y)) {
                P::add(sum, p);
            }
        }
        for (i, out) in band.chunks_mut(width).enumerate() {
            let y = first + i;
            if y + blur_radius < height {
                for (sum, &p) in sums.iter_mut().zip(row(y + blur_radius)) {
                    P::add(sum, p);
                }
            }
            for (o, &sum) in out.iter_mut().zip(&sums) {
                *o = P::scaled(sum, iarr);
            }
            if y >= blur_radius {
                for (sum, &p) in sums.iter_mut().zip(row(y - blur_radius)) {
                    P::add_difference(sum, P::default(), p);
                }
            }
        }
    });
}

/// `backbuf` blurred along its rows into `frontbuf`, `blur_radius` columns to either side.
#[inline]
fn box_blur_horz<P: Channels + Send + Sync>(
    blur_radius: usize,
    width: usize,
    backbuf: &[P],
    frontbuf: &mut [P],
) {
    if blur_radius == 0 {
        frontbuf.copy_from_slice(backbuf);
        return;
    }

    let iarr = 1.0 / (blur_radius + blur_radius + 1) as f32;

    super::bands::rows(frontbuf, width, |first, band| {
        for (i, out) in band.chunks_mut(width).enumerate() {
            let row = &backbuf[(first + i) * width..(first + i + 1) * width];
            let mut sum = P::times(0, P::default());
            for &p in &row[..blur_radius.min(width)] {
                P::add(&mut sum, p);
            }
            for (x, o) in out.iter_mut().enumerate() {
                if let Some(&p) = row.get(x + blur_radius) {
                    P::add(&mut sum, p);
                }
                *o = P::scaled(sum, iarr);
                if x >= blur_radius {
                    P::add_difference(&mut sum, P::default(), row[x - blur_radius]);
                }
            }
        }
    });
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
