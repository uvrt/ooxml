// Copyright 2020 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::{ImageRefMut, f32_bound};
use usvg::filter::{ComponentTransfer, TransferFunction};

/// Applies component transfer functions for each `src` image channel.
///
/// Input image pixels should have an **unpremultiplied alpha**.
pub fn apply(fe: &ComponentTransfer, src: ImageRefMut) {
    // each function taken once for every value a channel holds, the pixels then looked up,
    // in bands on several threads (patched in for ooxml: see third_party/PATCHES.md)
    let table = |func: &TransferFunction| -> Option<[u8; 256]> {
        (!is_dummy(func)).then(|| std::array::from_fn(|c| transfer(func, c as u8)))
    };
    let (r, g, b, a) = (
        table(fe.func_r()),
        table(fe.func_g()),
        table(fe.func_b()),
        table(fe.func_a()),
    );
    super::bands::pixels(src.data, |pixel| {
        if let Some(r) = &r {
            pixel.r = r[pixel.r as usize];
        }

        if let Some(b) = &b {
            pixel.b = b[pixel.b as usize];
        }

        if let Some(g) = &g {
            pixel.g = g[pixel.g as usize];
        }

        if let Some(a) = &a {
            pixel.a = a[pixel.a as usize];
        }
    });
}

fn is_dummy(func: &TransferFunction) -> bool {
    match func {
        TransferFunction::Identity => true,
        TransferFunction::Table(values) => values.is_empty(),
        TransferFunction::Discrete(values) => values.is_empty(),
        TransferFunction::Linear { .. } => false,
        TransferFunction::Gamma { .. } => false,
    }
}

fn transfer(func: &TransferFunction, c: u8) -> u8 {
    let c = c as f32 / 255.0;
    let c = match func {
        TransferFunction::Identity => c,
        TransferFunction::Table(values) => {
            let n = values.len() - 1;
            let k = (c * (n as f32)).floor() as usize;
            let k = std::cmp::min(k, n);
            if k == n {
                values[k]
            } else {
                let vk = values[k];
                let vk1 = values[k + 1];
                let k = k as f32;
                let n = n as f32;
                vk + (c - k / n) * n * (vk1 - vk)
            }
        }
        TransferFunction::Discrete(values) => {
            let n = values.len();
            let k = (c * (n as f32)).floor() as usize;
            values[std::cmp::min(k, n - 1)]
        }
        TransferFunction::Linear { slope, intercept } => slope * c + intercept,
        TransferFunction::Gamma {
            amplitude,
            exponent,
            offset,
        } => amplitude * c.powf(*exponent) + offset,
    };

    (f32_bound(0.0, c, 1.0) * 255.0) as u8
}
