// Copyright 2020 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::{ImageRef, ImageRefMut, f32_bound};
use rgb::RGBA8;
use usvg::ApproxZeroUlps;

/// Performs an arithmetic composition.
///
/// - `src1` and `src2` image pixels should have a **premultiplied alpha**.
/// - `dest` image pixels will have a **premultiplied alpha**.
///
/// `src1`, `src2` and `dest` dimensions must match.
pub fn arithmetic(
    k1: f32,
    k2: f32,
    k3: f32,
    k4: f32,
    src1: ImageRef,
    src2: ImageRef,
    dest: ImageRefMut,
) {
    debug_assert!(src1.width == src2.width && src1.width == dest.width);
    debug_assert!(src1.height == src2.height && src1.height == dest.height);

    let calc = |i1, i2, max| {
        let i1 = i1 as f32 / 255.0;
        let i2 = i2 as f32 / 255.0;
        let result = k1 * i1 * i2 + k2 * i1 + k3 * i2 + k4;
        f32_bound(0.0, result, max)
    };

    // rows in bands on several threads, a large image's sums taken once for every pair of
    // values from a table (patched in for ooxml: see third_party/PATCHES.md)
    let width = dest.width as usize;
    if dest.data.len() >= TABLE_FROM {
        let index = |i1: u8, i2: u8| (i1 as usize) << 8 | i2 as usize;
        let sums: Vec<f32> = (0..=u16::MAX)
            .map(|i| {
                let [i1, i2] = i.to_be_bytes();
                calc(i1, i2, f32::MAX)
            })
            .collect();
        // an alpha taken to 1, `NAN` where it is zero (and the pixel left transparent)
        let alphas: Vec<f32> = sums
            .iter()
            .map(|&sum| {
                let a = f32_bound(0.0, sum, 1.0);
                if a.approx_zero_ulps(4) { f32::NAN } else { a }
            })
            .collect();
        super::bands::rows(dest.data, width, |first, band| {
            let start = first * width;
            let pairs = src1.data[start..].iter().zip(&src2.data[start..]);
            for (dest, (c1, c2)) in band.iter_mut().zip(pairs) {
                let a = alphas[index(c1.a, c2.a)];
                if a.is_nan() {
                    continue;
                }

                let r = (f32_bound(0.0, sums[index(c1.r, c2.r)], a) * 255.0) as u8;
                let g = (f32_bound(0.0, sums[index(c1.g, c2.g)], a) * 255.0) as u8;
                let b = (f32_bound(0.0, sums[index(c1.b, c2.b)], a) * 255.0) as u8;
                let a = (a * 255.0) as u8;

                *dest = RGBA8 { r, g, b, a };
            }
        });
        return;
    }

    super::bands::rows(dest.data, width, |first, band| {
        let start = first * width;
        let pairs = src1.data[start..].iter().zip(&src2.data[start..]);
        for (dest, (c1, c2)) in band.iter_mut().zip(pairs) {
            let a = calc(c1.a, c2.a, 1.0);
            if a.approx_zero_ulps(4) {
                continue;
            }

            let r = (calc(c1.r, c2.r, a) * 255.0) as u8;
            let g = (calc(c1.g, c2.g, a) * 255.0) as u8;
            let b = (calc(c1.b, c2.b, a) * 255.0) as u8;
            let a = (a * 255.0) as u8;

            *dest = RGBA8 { r, g, b, a };
        }
    });
}

/// The pixels from which an arithmetic composite takes its sums from a table: about as many as
/// the table holds.
const TABLE_FROM: usize = 1 << 16;
