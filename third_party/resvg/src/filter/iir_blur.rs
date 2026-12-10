// Copyright 2020 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

// An IIR blur.
//
// Based on http://www.getreuer.info/home/gaussianiir
//
// Licensed under 'Simplified BSD License'.
//
//
// Implements the fast Gaussian convolution algorithm of Alvarez and Mazorra,
// where the Gaussian is approximated by a cascade of first-order infinite
// impulsive response (IIR) filters.  Boundaries are handled with half-sample
// symmetric extension.
//
// Gaussian convolution is approached as approximating the heat equation and
// each timestep is performed with an efficient recursive computation.  Using
// more steps yields a more accurate approximation of the Gaussian.  A
// reasonable default value for `numsteps` is 4.
//
// Reference:
// Alvarez, Mazorra, "Signal and Image Restoration using Shock Filters and
// Anisotropic Diffusion," SIAM J. on Numerical Analysis, vol. 31, no. 2,
// pp. 590-605, 1994.

// TODO: Blurs right and bottom sides twice for some reason.

use super::ImageRefMut;

struct BlurData {
    width: usize,
    sigma_x: f64,
    sigma_y: f64,
    steps: usize,
}

/// Applies an IIR blur.
///
/// Input image pixels should have a **premultiplied alpha**.
///
/// A negative or zero `sigma_x`/`sigma_y` will disable the blur along that axis.
///
/// # Allocations
///
/// This method will allocate a 2x `src` buffer.
pub fn apply(sigma_x: f64, sigma_y: f64, src: ImageRefMut) {
    let buf_size = (src.width * src.height) as usize;
    let mut buf = vec![0.0; buf_size];
    let buf = &mut buf;

    let d = BlurData {
        width: src.width as usize,
        sigma_x,
        sigma_y,
        steps: 4,
    };

    let data = bytemuck::cast_slice_mut(src.data);
    gaussian_channel(data, &d, 0, buf);
    gaussian_channel(data, &d, 1, buf);
    gaussian_channel(data, &d, 2, buf);
    gaussian_channel(data, &d, 3, buf);
}

/// Applies an IIR blur to the alpha channel only, leaving the colour channels as they are: the
/// same alpha as [`apply`] gives, for an image whose colour channels are all zero
/// (`SourceAlpha`), or whose colour is not read after the blur (patched in for ooxml: see
/// third_party/PATCHES.md).
///
/// # Allocations
///
/// This method will allocate a 2x `src` buffer.
pub fn apply_alpha(sigma_x: f64, sigma_y: f64, src: ImageRefMut) {
    let buf_size = (src.width * src.height) as usize;
    let mut buf = vec![0.0; buf_size];

    let d = BlurData {
        width: src.width as usize,
        sigma_x,
        sigma_y,
        steps: 4,
    };

    let data = bytemuck::cast_slice_mut(src.data);
    gaussian_channel(data, &d, 3, &mut buf);
}

fn gaussian_channel(data: &mut [u8], d: &BlurData, channel: usize, buf: &mut [f64]) {
    for i in 0..data.len() / 4 {
        buf[i] = data[i * 4 + channel] as f64 / 255.0;
    }

    gaussianiir2d(d, buf);

    for i in 0..data.len() / 4 {
        data[i * 4 + channel] = (buf[i] * 255.0) as u8;
    }
}

// Each row is filtered on its own, rows in bands on several threads, and each column on its
// own, columns in strips on several threads, every value by the same steps in the same order
// as upstream's loops, so the pixels are the same (patched in for ooxml: see
// third_party/PATCHES.md).
fn gaussianiir2d(d: &BlurData, buf: &mut [f64]) {
    // Filter horizontally along each row.
    let (lambda_x, dnu_x) = if d.sigma_x > 0.0 {
        let (lambda, dnu) = gen_coefficients(d.sigma_x, d.steps);

        super::bands::rows(buf, d.width, |_, band| {
            for row in band.chunks_mut(d.width) {
                for _ in 0..d.steps {
                    // Filter rightwards.
                    for x in 1..d.width {
                        row[x] += dnu * row[x - 1];
                    }

                    // Filter leftwards.
                    for x in (1..d.width).rev() {
                        row[x - 1] += dnu * row[x];
                    }
                }
            }
        });

        (lambda, dnu)
    } else {
        (1.0, 1.0)
    };

    // Filter vertically along each column.
    let (lambda_y, dnu_y) = if d.sigma_y > 0.0 {
        let (lambda, dnu) = gen_coefficients(d.sigma_y, d.steps);
        super::bands::columns(buf, d.width, |rows| {
            for _ in 0..d.steps {
                // Filter downwards.
                for y in 1..rows.len() {
                    let (above, below) = rows.split_at_mut(y);
                    for (v, &a) in below[0].iter_mut().zip(above[y - 1].iter()) {
                        *v += dnu * a;
                    }
                }

                // Filter upwards.
                for y in (1..rows.len()).rev() {
                    let (above, below) = rows.split_at_mut(y);
                    for (v, &b) in above[y - 1].iter_mut().zip(below[0].iter()) {
                        *v += dnu * b;
                    }
                }
            }
        });

        (lambda, dnu)
    } else {
        (1.0, 1.0)
    };

    let post_scale =
        ((dnu_x * dnu_y).sqrt() / (lambda_x * lambda_y).sqrt()).powi(2 * d.steps as i32);
    super::bands::pixels(buf, |v| *v *= post_scale);
}

fn gen_coefficients(sigma: f64, steps: usize) -> (f64, f64) {
    let lambda = (sigma * sigma) / (2.0 * steps as f64);
    let dnu = (1.0 + 2.0 * lambda - (1.0 + 4.0 * lambda).sqrt()) / (2.0 * lambda);
    (lambda, dnu)
}
