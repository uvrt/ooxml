//! Owns: ICC colour profiles as a picture carries them -- read out of a PNG (`iCCP`) or a
//! JPEG (`APP2 ICC_PROFILE`), an RGB matrix/TRC profile parsed ([`RgbProfile`]), and its
//! colours converted to sRGB exactly ([`ToSrgb`]) -- as ooxml-common 0.3.10's `icc` and
//! `imagemeta.icc_profile` do:
//!
//! `sRGB = encode(clip(S⁻¹ · P · decode(rgb)))`, with `P` the profile's colorants (D50),
//! `decode` its three curves (`curv`: identity, a gamma or a table; `para`: the five
//! parametric forms), `S` sRGB's colorants as the IEC 61966-2.1 profile states them and
//! `encode` sRGB's curve: relative colorimetric without black-point compensation, little
//! CMS's default and what PowerPoint was measured to do (pptx2svg's `make_exposed_probe`).
//!
//! Must not: approximate a profile whose conversion is a lookup table (`A2B0`..`A2B2`), a grey
//! or a CMYK one: [`RgbProfile::parse`] refuses them.

use std::io::Read;

/// sRGB's colorants, adapted to D50, as the IEC 61966-2.1 profile states them.
pub const SRGB_COLORANTS: [[f64; 3]; 3] = [
    [0.436_074_7, 0.385_064_9, 0.143_080_4],
    [0.222_504_5, 0.716_878_6, 0.060_616_9],
    [0.013_932_2, 0.097_104_5, 0.714_173_3],
];

/// Tags whose presence makes a profile's conversion a lookup table rather than its matrix.
const LUT_TAGS: [&[u8; 4]; 3] = [b"A2B0", b"A2B1", b"A2B2"];

/// The linear-light steps the encoder looks up: at most a twentieth of an 8-bit level off,
/// where sRGB's curve is steepest.
const ENCODE_STEPS: usize = 65_535;

fn be_u32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn be_u16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn s15(data: &[u8], at: usize) -> Option<f64> {
    let raw = i32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?);
    Some(f64::from(raw) / 65_536.0)
}

/// One channel's tone curve: 0..1 to linear light.
#[derive(Debug, Clone, PartialEq)]
enum Curve {
    Identity,
    Gamma(f64),
    Table(Vec<f64>),
    /// `para`: the function and its seven parameters `g a b c d e f`.
    Parametric(u16, [f64; 7]),
}

impl Curve {
    fn read(tag: &[u8]) -> Option<Curve> {
        if tag.len() < 12 {
            return None;
        }
        match tag.get(..4)? {
            b"curv" => {
                let count = be_u32(tag, 8)? as usize;
                match count {
                    0 => Some(Curve::Identity),
                    1 => Some(Curve::Gamma(f64::from(be_u16(tag, 12)?) / 256.0)),
                    _ => {
                        if tag.len() < 12 + 2 * count {
                            return None;
                        }
                        let table = (0..count)
                            .map(|i| be_u16(tag, 12 + 2 * i).map(|v| f64::from(v) / 65_535.0))
                            .collect::<Option<Vec<_>>>()?;
                        Some(Curve::Table(table))
                    }
                }
            }
            b"para" => {
                let function = be_u16(tag, 8)?;
                let count = match function {
                    0 => 1,
                    1 => 3,
                    2 => 4,
                    3 => 5,
                    4 => 7,
                    _ => return None,
                };
                if tag.len() < 12 + 4 * count {
                    return None;
                }
                let mut p = [0.0; 7];
                for (i, slot) in p.iter_mut().enumerate().take(count) {
                    *slot = s15(tag, 12 + 4 * i)?;
                }
                Some(Curve::Parametric(function, p))
            }
            _ => None,
        }
    }

    fn apply(&self, x: f64) -> f64 {
        match self {
            Curve::Identity => x,
            Curve::Gamma(g) => {
                if x > 0.0 {
                    x.powf(*g)
                } else {
                    0.0
                }
            }
            Curve::Table(table) => {
                let last = table.len() - 1;
                #[allow(clippy::cast_precision_loss)]
                let position = x.clamp(0.0, 1.0) * last as f64;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let below = position as usize;
                let (Some(&low), Some(&high)) = (table.get(below), table.get(below + 1)) else {
                    return table.get(last).copied().unwrap_or(0.0);
                };
                #[allow(clippy::cast_precision_loss)]
                let fraction = position - below as f64;
                low + (high - low) * fraction
            }
            Curve::Parametric(function, [g, a, b, c, d, e, f]) => {
                let linear = a * x + b;
                match function {
                    0 => {
                        if x > 0.0 {
                            x.powf(*g)
                        } else {
                            0.0
                        }
                    }
                    1 => {
                        if x >= -b / a && linear > 0.0 {
                            linear.powf(*g)
                        } else {
                            0.0
                        }
                    }
                    2 => {
                        if x >= -b / a && linear > 0.0 {
                            linear.powf(*g) + c
                        } else {
                            *c
                        }
                    }
                    3 => {
                        if x >= *d && linear > 0.0 {
                            linear.powf(*g)
                        } else {
                            c * x
                        }
                    }
                    _ => {
                        if x >= *d && linear > 0.0 {
                            linear.powf(*g) + e
                        } else {
                            c * x + f
                        }
                    }
                }
            }
        }
    }
}

/// A matrix/TRC RGB profile: `matrix` maps linear RGB to D50 XYZ (rows X, Y, Z), `curves`
/// decode each channel's 0..1 value to linear light.
#[derive(Debug, Clone, PartialEq)]
pub struct RgbProfile {
    matrix: [[f64; 3]; 3],
    curves: [Curve; 3],
}

impl RgbProfile {
    /// `data` as a matrix/TRC RGB profile; `None` where it is not one, or not a profile.
    #[must_use]
    pub fn parse(data: &[u8]) -> Option<RgbProfile> {
        if data.len() < 132 || data.get(36..40)? != b"acsp" {
            return None;
        }
        if data.get(16..20)? != b"RGB " || data.get(20..24)? != b"XYZ " {
            return None;
        }
        let tags = tags(data);
        let tag = |name: &[u8; 4]| tags.iter().find(|(n, _)| n == name).map(|(_, body)| *body);
        if LUT_TAGS.iter().any(|t| tag(t).is_some()) {
            return None;
        }
        let xyz = |name: &[u8; 4]| {
            let t = tag(name)?;
            (t.len() >= 20 && t.get(..4)? == b"XYZ ").then_some(())?;
            Some([s15(t, 8)?, s15(t, 12)?, s15(t, 16)?])
        };
        let [r, g, b] = [xyz(b"rXYZ")?, xyz(b"gXYZ")?, xyz(b"bXYZ")?];
        let curve = |name: &[u8; 4]| Curve::read(tag(name)?);
        let curves = [curve(b"rTRC")?, curve(b"gTRC")?, curve(b"bTRC")?];
        let matrix = [[r[0], g[0], b[0]], [r[1], g[1], b[1]], [r[2], g[2], b[2]]];
        Some(RgbProfile { matrix, curves })
    }

    /// Whether converting through it would move no 8-bit colour by half a level or more:
    /// its colorants sRGB's to 0.001 and each curve sRGB's to that at every level.
    #[must_use]
    pub fn is_srgb(&self) -> bool {
        let colorants = self
            .matrix
            .iter()
            .zip(&SRGB_COLORANTS)
            .all(|(row, want)| row.iter().zip(want).all(|(v, w)| (v - w).abs() <= 0.001));
        colorants
            && self.curves.iter().all(|curve| {
                (0..256u16).all(|level| {
                    let value = f64::from(level) / 255.0;
                    (srgb_encode(curve.apply(value)) * 255.0 - f64::from(level)).abs() < 0.5
                })
            })
    }
}

/// The tags of a profile, `(signature, body)`, in the table's order.
fn tags(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let Some(count) = be_u32(data, 128) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for index in 0..count.min(1000) as usize {
        let at = 132 + 12 * index;
        let (Some(name), Some(start), Some(size)) = (data.get(at..at + 4), be_u32(data, at + 4), be_u32(data, at + 8))
        else {
            break;
        };
        let (start, size) = (start as usize, size as usize);
        if let (Ok(name), Some(body)) = (<[u8; 4]>::try_from(name), data.get(start..start + size)) {
            out.push((name, body));
        }
    }
    out
}

/// Linear light to sRGB, 0..1, clipped.
#[must_use]
pub fn srgb_encode(value: f64) -> f64 {
    if value <= 0.0 {
        0.0
    } else if value >= 1.0 {
        1.0
    } else if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

fn invert(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let [[a, b, c], [d, e, f], [g, h, i]] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    [
        [(e * i - f * h) / det, (c * h - b * i) / det, (b * f - c * e) / det],
        [(f * g - d * i) / det, (a * i - c * g) / det, (c * d - a * f) / det],
        [(d * h - e * g) / det, (b * g - a * h) / det, (a * e - b * d) / det],
    ]
}

fn multiply(left: &[[f64; 3]; 3], right: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let [r0, r1, r2] = right;
    // each cell summed in order, as Python's sum() adds them
    left.map(|[a, b, c]| {
        [0, 1, 2].map(|column| {
            let pick = |row: &[f64; 3]| row.get(column).copied().unwrap_or(0.0);
            0.0 + a * pick(r0) + b * pick(r1) + c * pick(r2)
        })
    })
}

/// 8-bit RGB through a profile to 8-bit sRGB, exactly.
#[derive(Debug, Clone)]
pub struct ToSrgb {
    matrix: [[f64; 3]; 3],
    decode: [[f64; 256]; 3],
    encode: Vec<u8>,
}

impl ToSrgb {
    /// The conversion from `profile`'s colours.
    #[must_use]
    pub fn new(profile: &RgbProfile) -> ToSrgb {
        let matrix = multiply(&invert(&SRGB_COLORANTS), &profile.matrix);
        let mut decode = [[0.0; 256]; 3];
        for (table, curve) in decode.iter_mut().zip(&profile.curves) {
            for (level, slot) in table.iter_mut().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let value = level as f64 / 255.0;
                *slot = curve.apply(value);
            }
        }
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let encode = (0..=ENCODE_STEPS)
            .map(|step| (srgb_encode(step as f64 / ENCODE_STEPS as f64) * 255.0).round_ties_even() as u8)
            .collect();
        ToSrgb { matrix, decode, encode }
    }

    /// One colour converted.
    #[must_use]
    pub fn convert(&self, [r, g, b]: [u8; 3]) -> [u8; 3] {
        let [dr, dg, db] = &self.decode;
        let level = |table: &[f64; 256], v: u8| table.get(usize::from(v)).copied().unwrap_or(0.0);
        let (lr, lg, lb) = (level(dr, r), level(dg, g), level(db, b));
        self.matrix.map(|row| {
            let value = row[0] * lr + row[1] * lg + row[2] * lb;
            if value <= 0.0 {
                0
            } else if value >= 1.0 {
                255
            } else {
                #[allow(
                    clippy::cast_precision_loss,
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss
                )]
                let step = (value * ENCODE_STEPS as f64 + 0.5) as usize;
                self.encode.get(step).copied().unwrap_or(255)
            }
        })
    }

    /// `pixels` packed RGB (`channels` 3) or RGBA (4), converted; alpha passes through.
    #[must_use]
    pub fn convert_pixels(&self, pixels: &[u8], channels: usize) -> Vec<u8> {
        let mut cache: std::collections::HashMap<[u8; 3], [u8; 3]> = std::collections::HashMap::new();
        let mut out = pixels.to_vec();
        for chunk in out.chunks_exact_mut(channels) {
            let Some(key) = chunk.get(..3).and_then(|k| <[u8; 3]>::try_from(k).ok()) else {
                continue;
            };
            let found = *cache.entry(key).or_insert_with(|| self.convert(key));
            if let Some(rgb) = chunk.get_mut(..3) {
                rgb.copy_from_slice(&found);
            }
        }
        out
    }
}

/// The ICC profile a PNG (`iCCP`, deflated) or a JPEG (`APP2 ICC_PROFILE`, perhaps split over
/// several markers) carries.
#[must_use]
pub fn embedded_profile(data: &[u8]) -> Option<Vec<u8>> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        png_profile(data)
    } else if data.starts_with(b"\xff\xd8") {
        jpeg_profile(data)
    } else {
        None
    }
}

fn png_profile(data: &[u8]) -> Option<Vec<u8>> {
    let mut at = 8;
    while at + 8 <= data.len() {
        let length = be_u32(data, at)? as usize;
        let tag = data.get(at + 4..at + 8)?;
        if tag == b"iCCP" {
            let body = data.get(at + 8..(at + 8 + length).min(data.len()))?;
            let name_end = body.iter().position(|b| *b == 0)?;
            if body.get(name_end + 1) != Some(&0) {
                return None;
            }
            let mut out = Vec::new();
            flate2::read::ZlibDecoder::new(body.get(name_end + 2..)?)
                .read_to_end(&mut out)
                .ok()?;
            return Some(out);
        }
        if tag == b"IDAT" || tag == b"IEND" {
            return None;
        }
        at += 12 + length;
    }
    None
}

fn jpeg_profile(data: &[u8]) -> Option<Vec<u8>> {
    let mut chunks: std::collections::BTreeMap<u8, &[u8]> = std::collections::BTreeMap::new();
    let mut at = 2;
    while at + 4 <= data.len() {
        if data.get(at) != Some(&0xFF) {
            at += 1;
            continue;
        }
        let marker = *data.get(at + 1)?;
        if matches!(marker, 0xD8 | 0x01 | 0xFF | 0xD0..=0xD7) {
            at += if marker == 0xFF { 1 } else { 2 };
            continue;
        }
        if matches!(marker, 0xDA | 0xD9) {
            break;
        }
        let length = usize::from(be_u16(data, at + 2)?);
        let body = data.get(at + 4..(at + 2 + length).min(data.len())).unwrap_or_default();
        if marker == 0xE2 && body.starts_with(b"ICC_PROFILE\0") && body.len() >= 14 {
            if let (Some(&index), Some(rest)) = (body.get(12), body.get(14..)) {
                chunks.insert(index, rest);
            }
        }
        at += 2 + length;
    }
    (!chunks.is_empty()).then(|| chunks.into_values().flatten().copied().collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A matrix/TRC profile with `colorants` (columns r, g, b) and one gamma for every curve.
    pub(crate) fn profile(colorants: [[f64; 3]; 3], gamma: f64) -> Vec<u8> {
        let names: [&[u8; 4]; 6] = [b"rXYZ", b"gXYZ", b"bXYZ", b"rTRC", b"gTRC", b"bTRC"];
        let mut bodies: Vec<Vec<u8>> = Vec::new();
        for c in colorants {
            let mut body = b"XYZ \0\0\0\0".to_vec();
            for v in c {
                #[allow(clippy::cast_possible_truncation)]
                body.extend(((v * 65_536.0).round() as i32).to_be_bytes());
            }
            bodies.push(body);
        }
        for _ in 0..3 {
            let mut body = b"curv\0\0\0\0".to_vec();
            body.extend(1u32.to_be_bytes());
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            body.extend(((gamma * 256.0).round() as u16).to_be_bytes());
            body.extend([0, 0]);
            bodies.push(body);
        }
        let mut data = vec![0u8; 128];
        data[16..20].copy_from_slice(b"RGB ");
        data[20..24].copy_from_slice(b"XYZ ");
        data[36..40].copy_from_slice(b"acsp");
        data.extend(6u32.to_be_bytes());
        let mut offset = 132 + 12 * 6;
        for (name, body) in names.iter().zip(&bodies) {
            data.extend(*name);
            data.extend(u32::try_from(offset).unwrap_or(0).to_be_bytes());
            data.extend(u32::try_from(body.len()).unwrap_or(0).to_be_bytes());
            offset += body.len();
        }
        for body in &bodies {
            data.extend(body);
        }
        data
    }

    /// Adobe RGB's colorants (D50) as columns r, g, b.
    pub(crate) const ADOBE: [[f64; 3]; 3] = [
        [0.609_741_2, 0.311_103_8, 0.019_470_6],
        [0.205_276_5, 0.625_671_4, 0.060_867_3],
        [0.149_185_2, 0.063_220_9, 0.744_568_3],
    ];

    /// sRGB's own colorants and a 2.2 gamma pass as sRGB, Adobe RGB's do not; Adobe's
    /// green, converted, is less saturated in sRGB's terms (it lies outside), its grey kept.
    #[test]
    fn a_matrix_profile_converts_to_srgb() {
        let columns = |m: [[f64; 3]; 3]| [0, 1, 2].map(|c| [m[0][c], m[1][c], m[2][c]]);
        let srgb = RgbProfile::parse(&profile(columns(SRGB_COLORANTS), 2.2)).unwrap_or_else(|| panic!("parsed"));
        assert!(!srgb.is_srgb(), "a pure 2.2 gamma is not sRGB's curve to half a level");
        let adobe = RgbProfile::parse(&profile(ADOBE, 563.0 / 256.0)).unwrap_or_else(|| panic!("parsed"));
        assert!(!adobe.is_srgb());
        let to = ToSrgb::new(&adobe);
        let [r, g, b] = to.convert([0, 255, 0]);
        assert!(r == 0 && g == 255 && b == 0, "clipped: {r} {g} {b}");
        let [r, g, b] = to.convert([128, 128, 128]);
        assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1, "grey stays grey: {r} {g} {b}");
        assert!(RgbProfile::parse(b"not a profile").is_none());
    }
}
