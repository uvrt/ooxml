//! Owns: a shape's 3-D seen from the front -- its top bevel's relief lit by its scene's light
//! rig and material, and its contour -- as an SVG filter on the shape's own geometry (or a
//! picture and its frame), by the application's [`Bevels`] rules.
//!
//! The relief is a height map: the shape's coverage blurred, then mapped through the bevel's
//! profile, so its edge rises over the bevel's width to the bevel's height. Each light of the
//! rig is a distant light over that map (`feDiffuseLighting`, `feSpecularLighting`), its slopes
//! stated per user unit (`kernelUnitLength`); the lights' diffuse sum multiplies the shape's
//! colours, their highlights and the material's lift are added, all on sRGB values (PowerPoint
//! lifts a white face no further and a grey one towards white: bevel-front's faces, 128 grey to
//! 137, white staying white), and the result is cut to the shape's coverage.
//!
//! Must not: draw the element the filter goes on, or turn a shape in 3-D (a camera other than
//! the rules' front views is not drawn here).

use crate::context::Painter;
use crate::units::emu_to_px_at;
use ooxml_drawingml::drawable::{Colour, ThreeD};
use ooxml_scene::markup::{Attr, Element, Tag, Value};

/// One distant light of a rig, as an SVG `feDistantLight` sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    /// Degrees clockwise from the x axis (y down), the rig unturned.
    pub azimuth: f64,
    /// Degrees above the shape's plane.
    pub elevation: f64,
    /// Its diffuse share.
    pub diffuse: f64,
    /// Its share of the material's highlight.
    pub highlight: f64,
}

/// A preset light rig (`a:lightRig@rig`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rig {
    /// The preset's name.
    pub name: &'static str,
    /// Light every surface takes, whatever its slope.
    pub ambient: f64,
    /// Its lights.
    pub lights: &'static [Light],
}

/// A preset material (`prstMaterial`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    /// The preset's name.
    pub name: &'static str,
    /// The highlight's strength.
    pub specular: f64,
    /// The highlight's exponent (1 to 128).
    pub exponent: f64,
}

/// The light added to every colour so a white face, seen square on, stays white: one less the
/// face's diffuse light and highlight (bevel-front: PowerPoint draws a white shape's face
/// white and lifts a grey one towards white, 128 to 137 under `threePt`).
fn lift(rig: &Rig, material: &Material) -> f64 {
    let (mut diffuse, mut highlight) = (rig.ambient, 0.0);
    for light in rig.lights {
        let elevation = light.elevation.to_radians();
        diffuse += (light.diffuse * elevation.sin().max(0.0)).min(1.0);
        // the half vector of the light and the view lies halfway up from the light
        highlight += light.highlight
            * ((std::f64::consts::FRAC_PI_2 - elevation) / 2.0)
                .cos()
                .powf(material.exponent.clamp(1.0, 128.0));
    }
    1.0 - diffuse.max(0.0) - (material.specular * highlight).min(1.0)
}

/// How an application draws a shape's 3-D from the front.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bevels {
    /// The cameras that look at the shape from the front (`a:camera@prst`).
    pub cameras: &'static [&'static str],
    /// The rigs; a rig not listed is drawn as the first.
    pub rigs: &'static [Rig],
    /// The materials; a material not listed is drawn as the first.
    pub materials: &'static [Material],
    /// Degrees an azimuth turns for each degree of the rig's `rev`.
    pub turn: f64,
}

/// Samples of the height map's profile table.
const PROFILE_SAMPLES: usize = 64;
/// The blur's standard deviation as a share of the bevel's width: the coverage reaches 0.977
/// at the bevel's inner edge.
const BLUR_SHARE: f64 = 0.5;

/// The standard normal distribution's cumulative function (Abramowitz and Stegun 7.1.26,
/// within 1.5e-7).
fn normal_cdf(x: f64) -> f64 {
    let z = x.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let poly =
        t * (0.254_829_592 + t * (-0.284_496_736 + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let erf = 1.0 - poly * (-z * z).exp();
    0.5 * (1.0 + if x < 0.0 { -erf } else { erf })
}

/// The inverse of [`normal_cdf`] by bisection.
fn normal_quantile(p: f64) -> f64 {
    let (mut lo, mut hi) = (-8.0_f64, 8.0_f64);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if normal_cdf(mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// A preset's height (0 to 1) at `t` (0 at the shape's edge, 1 at the bevel's inner edge):
/// `angle` a straight slope, every other preset a quarter circle (`circle`, the default).
fn profile(preset: &str, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match preset {
        "angle" => t,
        _ => (1.0 - (1.0 - t) * (1.0 - t)).sqrt(),
    }
}

/// The table taking the blurred coverage to the height: a coverage `v` lies `Φ⁻¹(v)` standard
/// deviations inside a straight edge.
fn profile_table(preset: &str) -> String {
    let mut out = Vec::with_capacity(PROFILE_SAMPLES + 1);
    for i in 0..=PROFILE_SAMPLES {
        let v = i as f64 / PROFILE_SAMPLES as f64;
        let height = if v <= 0.5 {
            0.0
        } else if i == PROFILE_SAMPLES {
            1.0
        } else {
            profile(preset, normal_quantile(v) * BLUR_SHARE)
        };
        out.push(format!("{height:.4}"));
    }
    out.join(" ")
}

fn el(tag: Tag, attrs: &[(&'static str, String)]) -> Element {
    let mut e = Element::empty(tag);
    for (name, value) in attrs {
        e.set(name, Value::Word(value.clone()));
    }
    e
}

fn num(value: f64) -> String {
    ooxml_scene::drawing_num(value)
}

fn arithmetic(a: &str, b: &str, k: [f64; 4], result: &str) -> Element {
    el(
        Tag::FeComposite,
        &[
            ("in", a.to_owned()),
            ("in2", b.to_owned()),
            ("operator", "arithmetic".to_owned()),
            ("k1", num(k[0])),
            ("k2", num(k[1])),
            ("k3", num(k[2])),
            ("k4", num(k[3])),
            ("result", result.to_owned()),
        ],
    )
}

fn distant(light: &Light, turn: f64) -> Element {
    el(
        Tag::FeDistantLight,
        &[
            ("azimuth", num((light.azimuth + turn).rem_euclid(360.0))),
            ("elevation", num(light.elevation)),
        ],
    )
}

impl Bevels {
    /// The rig and material `three_d` is lit with: `None` where its camera is not a front view
    /// (a rig or material not listed is drawn as the first).
    fn lighting(&self, three_d: &ThreeD) -> Option<(&Rig, &Material)> {
        if !self.cameras.contains(&three_d.camera.as_str()) {
            return None;
        }
        let rig = self.rigs.iter().find(|r| r.name == three_d.rig).or(self.rigs.first())?;
        let material = self
            .materials
            .iter()
            .find(|m| m.name == three_d.material)
            .or(self.materials.first())?;
        Some((rig, material))
    }
}

/// The height map's primitives, pushed to `out`: the coverage blurred over the bevel's width
/// and taken through its profile. Returns the map's result and its height (`SourceAlpha` and 0,
/// flat, without a bevel).
fn height_map(bevel: Option<&(f64, f64, String)>, dpi: f64, out: &mut Vec<Element>) -> (&'static str, f64) {
    let Some((width, height, preset)) = bevel.filter(|(w, h, _)| *w > 0.0 && *h > 0.0) else {
        return ("SourceAlpha", 0.0);
    };
    out.push(el(
        Tag::FeGaussianBlur,
        &[
            ("in", "SourceAlpha".to_owned()),
            ("stdDeviation", num(emu_to_px_at(*width, dpi) * BLUR_SHARE)),
            ("result", "bevelCover".to_owned()),
        ],
    ));
    out.push(
        Element::open(Tag::FeComponentTransfer)
            .word("in", "bevelCover")
            .word("result", "bevelHeight")
            .holding(vec![el(
                Tag::FeFuncA,
                &[("type", "table".to_owned()), ("tableValues", profile_table(preset))],
            )]),
    );
    // half the height: the lighting primitives' Sobel normals (factor 1/4) are twice the
    // surface's slope
    ("bevelHeight", emu_to_px_at(*height, dpi) / 2.0)
}

/// A height map lit by a rig's lights.
struct Surface<'a> {
    height: &'static str,
    scale: f64,
    turn: f64,
    material: &'a Material,
}

impl Surface<'_> {
    /// `tag` (diffuse or specular lighting) of `light`, its constant set.
    fn lit(&self, tag: Tag, light: &Light, constant: (&'static str, f64), result: &str) -> Element {
        let mut e = el(
            tag,
            &[
                ("in", self.height.to_owned()),
                ("surfaceScale", num(self.scale)),
                (constant.0, num(constant.1)),
                ("kernelUnitLength", "1".to_owned()),
                ("lighting-color", "#ffffff".to_owned()),
                ("result", result.to_owned()),
            ],
        );
        if tag == Tag::FeSpecularLighting {
            e.set(
                "specularExponent",
                Value::Word(num(self.material.exponent.clamp(1.0, 128.0))),
            );
        }
        e.holding(vec![distant(light, self.turn)])
    }

    /// `tag` for each light `strength` gives a strength (its `constant`), the results named
    /// from `name` and summed: the sum's result, `None` without a light.
    fn summed(
        &self,
        (tag, constant, name): (Tag, &'static str, &str),
        lights: &[Light],
        strength: impl Fn(&Light) -> f64,
        out: &mut Vec<Element>,
    ) -> Option<String> {
        let mut sum: Option<String> = None;
        for (i, light) in lights.iter().enumerate().filter(|(_, l)| strength(l) > 0.0) {
            let name = format!("{name}{i}");
            out.push(self.lit(tag, light, (constant, strength(light)), &name));
            sum = Some(match sum {
                Some(before) => {
                    out.push(arithmetic(&before, &name, [0.0, 1.0, 1.0, 0.0], &format!("{name}Sum")));
                    format!("{name}Sum")
                }
                None => name,
            });
        }
        sum
    }
}

/// The filter primitives lighting `three_d` over an element: `None` where the rules draw no
/// 3-D or its camera is not a front view.
fn primitives(three_d: &ThreeD, rules: &Bevels, dpi: f64) -> Option<Vec<Element>> {
    let (rig, material) = rules.lighting(three_d)?;
    let mut out = Vec::new();
    let (height, scale) = height_map(three_d.bevel.as_ref(), dpi, &mut out);
    let surface = Surface {
        height,
        scale,
        turn: three_d.revolution * rules.turn,
        material,
    };
    // the diffuse sum, the ambient light added last, all divided by `share` so no partial sum
    // passes 1 (a primitive's result is clamped there)
    let share = rig.lights.iter().map(|l| l.diffuse.max(0.0)).sum::<f64>().max(1.0);
    let diffuse = surface.summed(
        (Tag::FeDiffuseLighting, "diffuseConstant", "bevelDiffuse"),
        rig.lights,
        |l| l.diffuse / share,
        &mut out,
    )?;
    out.push(arithmetic(
        &diffuse,
        &diffuse,
        [0.0, 1.0, 0.0, rig.ambient / share],
        "bevelDiffuse",
    ));
    // the element's colours made opaque, lit, the highlights and lift added
    out.push(
        Element::open(Tag::FeComponentTransfer)
            .word("in", "SourceGraphic")
            .word("result", "bevelOpaque")
            .holding(vec![el(
                Tag::FeFuncA,
                &[("type", "discrete".to_owned()), ("tableValues", "1".to_owned())],
            )]),
    );
    out.push(arithmetic(
        "bevelOpaque",
        "bevelDiffuse",
        [share, 0.0, 0.0, 0.0],
        "bevelLit",
    ));
    let lit = match surface.summed(
        (Tag::FeSpecularLighting, "specularConstant", "bevelHighlight"),
        rig.lights,
        |l| material.specular * l.highlight,
        &mut out,
    ) {
        Some(highlights) => {
            out.push(arithmetic(
                "bevelLit",
                &highlights,
                [0.0, 1.0, 1.0, 0.0],
                "bevelHighlit",
            ));
            "bevelHighlit"
        }
        None => "bevelLit",
    };
    out.push(arithmetic(
        lit,
        lit,
        [0.0, 1.0, 0.0, lift(rig, material)],
        "bevelShaded",
    ));
    out.push(el(
        Tag::FeComposite,
        &[
            ("in", "bevelShaded".to_owned()),
            ("in2", "SourceAlpha".to_owned()),
            ("operator", "in".to_owned()),
            ("result", "bevelOut".to_owned()),
        ],
    ));
    if let Some((width, colour)) = &three_d.contour {
        out.extend(contour(emu_to_px_at(*width, dpi), colour));
    }
    Some(out)
}

/// The contour's primitives over `bevelOut`: a ring `width` wide outside the shape's edge
/// (bevel-front's case-contour: 0.6 pt of 333333 beyond the rectangle).
fn contour(width: f64, colour: &Colour) -> Vec<Element> {
    let composite = |a: &str, b: &str, operator: &str, result: Option<&str>| {
        let mut attrs = vec![
            ("in", a.to_owned()),
            ("in2", b.to_owned()),
            ("operator", operator.to_owned()),
        ];
        attrs.extend(result.map(|r| ("result", r.to_owned())));
        el(Tag::FeComposite, &attrs)
    };
    let mut flood = el(
        Tag::FeFlood,
        &[
            ("flood-color", colour.hex.clone()),
            ("result", "contourColour".to_owned()),
        ],
    );
    if colour.alpha < 1.0 {
        flood.set("flood-opacity", Value::Word(num(colour.alpha)));
    }
    vec![
        el(
            Tag::FeMorphology,
            &[
                ("in", "SourceAlpha".to_owned()),
                ("operator", "dilate".to_owned()),
                ("radius", num(width)),
                ("result", "contourOuter".to_owned()),
            ],
        ),
        composite("contourOuter", "SourceAlpha", "out", Some("contourRing")),
        flood,
        composite("contourColour", "contourRing", "in", Some("contourPaint")),
        composite("contourPaint", "bevelOut", "over", None),
    ]
}

/// `filter="url(#...)"` lighting `three_d` over an element drawing within `bounds` (`x0, y0,
/// x1, y1`, user units), the filter declared; `None` where the painter's rules draw no 3-D,
/// or its camera is not a front view.
pub fn render_bevel(three_d: Option<&ThreeD>, painter: &mut Painter<'_>, bounds: (f64, f64, f64, f64)) -> Option<Attr> {
    let rules = painter.rules.bevels?;
    let three_d = three_d?;
    let primitives = primitives(three_d, rules, painter.dpi)?;
    let id = painter.new_id("bevel");
    // room for the blur to spread (three deviations: a blur cut at the filter's edge loses
    // coverage at the shape's edge) and for the contour
    let blur = three_d
        .bevel
        .as_ref()
        .map_or(0.0, |(w, _, _)| emu_to_px_at(*w, painter.dpi) * BLUR_SHARE * 3.0);
    let reach = blur
        + three_d
            .contour
            .as_ref()
            .map_or(0.0, |(w, _)| emu_to_px_at(*w, painter.dpi));
    let (x0, y0, x1, y1) = (bounds.0 - reach, bounds.1 - reach, bounds.2 + reach, bounds.3 + reach);
    painter.add_def(
        Element::open(Tag::Filter)
            .word("id", &id)
            .word("filterUnits", "userSpaceOnUse")
            .num("x", x0)
            .num("y", y0)
            .num("width", x1 - x0)
            .num("height", y1 - y0)
            .word("color-interpolation-filters", "sRGB")
            .holding(primitives),
    );
    Some(Attr {
        name: "filter",
        value: Value::Url(id),
    })
}

/// PowerPoint's, measured (bevel-front-2026-12-08; powerpoint/observations/bevel-front.json,
/// probes/bevel_probe.py): fitted to its screen captures of hemispheres (a circle bevel as wide
/// and high as the circle's radius) under each rig and material, on sRGB values, the face
/// weighted six times and its lift kept to the white-face rule ([`lift`]). The materials are
/// `threePt`'s fit; a rig's other lights are fitted with them held.
pub const POWERPOINT: Bevels = Bevels {
    cameras: &["orthographicFront"],
    rigs: &[THREE_POINT, TWO_POINT, CONTRASTING, BALANCED],
    materials: &[
        Material {
            name: "warmMatte",
            specular: 0.3912,
            exponent: 27.2219,
        },
        Material {
            name: "plastic",
            specular: 0.7622,
            exponent: 41.4221,
        },
        Material {
            name: "matte",
            specular: 0.0828,
            exponent: 2.9662,
        },
    ],
    // bevel-front: a rig turned by `rev` 20 degrees is the unturned rig turned 20 degrees
    // clockwise on the screen (within 0.6 of 255, mean over the hemisphere)
    turn: 1.0,
};

/// `threePt` (the hemispheres `dome-threePt*`: warmMatte grey, blue and white, plastic grey and
/// red, matte grey; the materials fitted with it, the face weighted).
const THREE_POINT: Rig = Rig {
    name: "threePt",
    ambient: -0.0722,
    lights: &[
        Light {
            azimuth: 118.2,
            elevation: 0.0,
            diffuse: 0.3208,
            highlight: 0.0,
        },
        Light {
            azimuth: 71.27,
            elevation: 29.24,
            diffuse: 0.4629,
            highlight: 0.218,
        },
        Light {
            azimuth: 250.31,
            elevation: 42.72,
            diffuse: 1.0641,
            highlight: 0.822,
        },
    ],
};

/// `twoPt` (the hemisphere `dome-twoPt-rev7200000`, warmMatte grey: RMS 1.2 of 255).
const TWO_POINT: Rig = Rig {
    name: "twoPt",
    ambient: 0.2862,
    lights: &[
        Light {
            azimuth: 342.73,
            elevation: 36.49,
            diffuse: 0.0,
            highlight: 0.0417,
        },
        Light {
            azimuth: 127.58,
            elevation: 46.37,
            diffuse: 0.7998,
            highlight: 0.6286,
        },
        Light {
            azimuth: 283.17,
            elevation: 23.38,
            diffuse: 0.2777,
            highlight: 0.2593,
        },
    ],
};

/// `contrasting` (the hemisphere `dome-contrasting-rev3000000`, warmMatte grey: RMS 3.3 of
/// 255).
const CONTRASTING: Rig = Rig {
    name: "contrasting",
    ambient: 1.0,
    lights: &[
        Light {
            azimuth: 179.95,
            elevation: 0.0,
            diffuse: 0.0228,
            highlight: 0.754,
        },
        Light {
            azimuth: 0.01,
            elevation: 0.17,
            diffuse: 0.0208,
            highlight: 0.7599,
        },
        Light {
            azimuth: 180.52,
            elevation: 76.27,
            diffuse: 0.0031,
            highlight: 0.0,
        },
    ],
};

/// `balanced` (the hemisphere `dome-balanced-plastic`, plastic grey: RMS 11.0 of 255).
const BALANCED: Rig = Rig {
    name: "balanced",
    ambient: 0.6331,
    lights: &[
        Light {
            azimuth: 128.84,
            elevation: 31.0,
            diffuse: 0.2209,
            highlight: 0.0,
        },
        Light {
            azimuth: 128.64,
            elevation: 46.3,
            diffuse: 0.3069,
            highlight: 0.889,
        },
        Light {
            azimuth: 290.5,
            elevation: 3.61,
            diffuse: 0.6159,
            highlight: 0.7222,
        },
    ],
};
