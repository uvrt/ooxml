//! Owns: the colours and fonts a drawing has on this slide -- a hex that is one theme colour's
//! exactly, as the slide shows it, that theme colour; the theme's font by its name the theme's,
//! so that it follows the theme; a family the deck has not, the next one, else by its name;
//! text that names none in the theme's default face for new text ([`Unnamed`]), where it has one --
//! and a shape's element: its geometry, fill, outline and shadow, each stated, so that nothing of
//! the theme's style for new shapes shows through.

use super::super::emu;
use super::{Kind, Node, WHERE};
use crate::text::spec::{colour_refusal, deck_colour};
use ooxml_colour::spec::{ColourSpec, SpecKind};
use ooxml_colour::wcag::luminance;
use ooxml_colour::{SourceColour, Transform as Transformed, TransformKind};
use ooxml_drawingml::connectors::straight_frame;
use ooxml_drawingml::shape_effects::{set_effects, EffectsChange, Shadow, ShadowChange};
use ooxml_drawingml::shape_props::{
    preset_geometry, set_fill, set_outline, Fill, Gradient, Outline, OutlineColour, Rings, Transform,
};
use ooxml_drawingml::svg_design::{self, Colour, Form, Run, Shape, Stroke, Way};
use ooxml_fonts::FaceResolver;
use ooxml_schema::orders::local::SHAPE_PROPERTIES;
use ooxml_slides::default_text::{DefaultText, Made};
use ooxml_slides::new_shapes::{connector, drawn_by, Look, NewShape};
use ooxml_slides_layout::SheetContext;
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::sync::Arc;

/// The theme colours a hex may be; text and background first, as a slide shows them.
const SLOTS: [&str; 12] = [
    "tx1", "bg1", "tx2", "bg2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink",
];
/// 60,000ths of a degree in a degree.
const DEGREE: f64 = 60_000.0;

/// The faces the theme's default gives text that names none (`ooxml_slides::default_text`):
/// `None` for what the presentation gives.
#[derive(Debug, Clone, Default)]
pub(super) struct Unnamed {
    /// In a text box.
    pub text_box: Option<String>,
    /// In another shape.
    pub shape: Option<String>,
}

impl Unnamed {
    /// Those of `theme` (its `a:theme`).
    pub(super) fn of(theme: &Element) -> Unnamed {
        Unnamed {
            text_box: DefaultText::of(theme, Made::TextBox).face,
            shape: DefaultText::of(theme, Made::Shape).face,
        }
    }
}

/// The slide's colours and fonts, and what of the drawing took them.
#[derive(Clone)]
pub(super) struct Palette<'d> {
    context: &'d SheetContext<'d>,
    slots: Vec<(&'static str, [u8; 3])>,
    faces: Arc<FaceResolver>,
    unnamed: Unnamed,
    /// How many colours are the theme's now.
    pub themed: usize,
    /// Each family the deck has not, with what its text is in.
    missing: Vec<(String, String)>,
}

impl<'d> Palette<'d> {
    pub(super) fn new(context: &'d SheetContext<'d>, faces: Arc<FaceResolver>, unnamed: Unnamed) -> Palette<'d> {
        let mut palette = Palette {
            context,
            slots: Vec::new(),
            faces,
            unnamed,
            themed: 0,
            missing: Vec::new(),
        };
        palette.slots = SLOTS
            .iter()
            .filter_map(|slot| Some((*slot, palette.look(slot)?)))
            .collect();
        palette
    }

    /// The colour the specification `spec` comes to on the slide.
    pub(super) fn look(&self, spec: &str) -> Option<[u8; 3]> {
        let spec = deck_colour(spec).ok()?;
        #[allow(clippy::cast_precision_loss, reason = "a modifier is far below 2^52")]
        let transforms = spec.modifiers().iter().filter_map(|(name, value)| {
            Some(Transformed {
                kind: TransformKind::from_name(name)?,
                value: value.unwrap_or(0) as f64,
            })
        });
        let transforms = transforms.collect();
        let colour = match spec.kind() {
            SpecKind::Scheme => SourceColour::Scheme {
                slot: spec.value().to_owned(),
                transforms,
            },
            SpecKind::Rgb => SourceColour::Srgb {
                hex: spec.value().to_owned(),
                transforms,
                linear: None,
            },
        };
        self.context.colours().resolve(&colour).ok()?.map(|c| c.rgb)
    }

    /// `colour` as the theme colour it is exactly, where it is one alone.
    fn themed(&mut self, colour: &mut Colour) {
        if colour.theme.is_none() {
            let mut same = self.slots.iter().filter(|(_, rgb)| *rgb == colour.rgb);
            if let (Some((slot, _)), None) = (same.next(), same.next()) {
                colour.theme = Some((*slot).to_owned());
            }
        }
        // (a look's colour is as the look says it, which may be a hex)
        self.themed += usize::from(colour.theme.as_ref().is_some_and(|theme| !theme.starts_with('#')));
    }

    /// `nodes` in the slide's colours and fonts. Text the SVG gives no colour is `tx1`, as new
    /// text is; over a shape of the drawing it is black as the SVG has it where `tx1` is light.
    pub(super) fn dressed(&mut self, mut nodes: Vec<Node>) -> Vec<Node> {
        let light = self
            .look("tx1")
            .is_some_and(|[r, g, b]| luminance(&format!("#{r:02X}{g:02X}{b:02X}")) > 0.4);
        let mut under = Vec::new();
        self.dress(&mut nodes, light, &mut under);
        nodes
    }

    fn dress(&mut self, nodes: &mut [Node], light: bool, under: &mut Vec<super::Box4>) {
        for node in nodes {
            let taken = matches!(node.kind, Kind::Shape(..)).then(|| super::bounds(node));
            match &mut node.kind {
                Kind::Group(members) => self.dress(members, light, under),
                Kind::Picture(picture, _) => {
                    if let Some(colour) = &mut picture.fill {
                        self.themed(colour);
                    }
                }
                Kind::Shape(shape, _) => {
                    let line = shape.stroke.as_mut().map(|stroke| &mut stroke.paint);
                    for paint in shape.fill.iter_mut().chain(line) {
                        match paint {
                            svg_design::Fill::Solid(colour) => self.themed(colour),
                            svg_design::Fill::Gradient { stops, .. } => {
                                stops.iter_mut().for_each(|(_, c)| self.themed(c));
                            }
                        }
                    }
                    if shape.fill.is_some() {
                        under.extend(taken);
                    }
                }
                Kind::Text(words) => {
                    words.unnamed = self.unnamed.clone();
                    let at = words.block.at;
                    let over = under
                        .iter()
                        .any(|b| b[0] <= at.0 && at.0 <= b[2] && b[1] <= at.1 && at.1 <= b[3]);
                    for run in words.block.lines.iter_mut().flatten() {
                        if run.colour.stated || (light && over) {
                            self.themed(&mut run.colour);
                        } else {
                            run.colour.theme = Some("tx1".to_owned());
                        }
                        run.families = self.face(run).into_iter().collect();
                    }
                }
            }
        }
    }

    /// The face of `run`: the first of its families the deck has, the theme's as the theme's
    /// (`+mn-lt`: a text box may be in another by default), else the first it names, which
    /// another machine may have; `None` for text that names none: the theme's default face
    /// ([`Unnamed`]), else what the deck's text boxes are in.
    fn face(&mut self, run: &Run) -> Option<String> {
        let fonts = self.context.fonts();
        let is = |face: Option<&String>, name: &str| face.is_some_and(|f| f.eq_ignore_ascii_case(name));
        let mut missed = Vec::new();
        let mut found = None;
        for name in &run.families {
            if is(fonts.and_then(|f| f.minor.latin.as_ref()), name) || name == "+mn-lt" {
                found = Some("+mn-lt".to_owned());
                break;
            }
            if is(fonts.and_then(|f| f.major.latin.as_ref()), name) || name == "+mj-lt" {
                found = Some("+mj-lt".to_owned());
                break;
            }
            if name.contains("sans-serif")
                || matches!(name.as_str(), "system-ui" | "-apple-system" | "BlinkMacSystemFont")
            {
                break;
            }
            if !generic(name) && self.faces.face(name).known() {
                found = Some(name.clone());
                break;
            }
            missed.push(name.clone());
        }
        let kept = missed.iter().find(|name| found.is_none() && !generic(name)).cloned();
        let used = match (&found, &kept) {
            (Some(face), _) if face == "+mn-lt" => "the theme's body font".to_owned(),
            (Some(face), _) if face == "+mj-lt" => "the theme's heading font".to_owned(),
            (Some(face), _) => face.clone(),
            (None, Some(name)) => format!("{name} by name, drawn here in another font"),
            (None, None) if self.unnamed.text_box.is_some() => "the deck's default font".to_owned(),
            (None, None) => "the text boxes' own font".to_owned(),
        };
        let found = found.or(kept);
        for name in missed {
            if !self.missing.iter().any(|(m, _)| *m == name) {
                self.missing.push((name, used.clone()));
            }
        }
        found
    }

    /// Each family not in the deck, with what is used for it.
    pub(super) fn fonts_said(&self) -> Map<String, Value> {
        let said = |(name, used): &(String, String)| (name.clone(), Value::from(used.as_str()));
        self.missing.iter().map(said).collect()
    }
}

/// Whether `family` is a kind of font, not one, that no theme font stands for.
fn generic(family: &str) -> bool {
    matches!(family, "serif" | "monospace" | "cursive" | "fantasy")
}

/// `colour` as a colour argument takes it.
pub(super) fn written(colour: &Colour) -> String {
    let [r, g, b] = colour.rgb;
    let mut text = colour.theme.clone().unwrap_or_else(|| format!("{r:02X}{g:02X}{b:02X}"));
    if colour.alpha < 0.9995 {
        text.push_str(&format!(" alpha={:.1}%", colour.alpha * 100.0));
    }
    text
}

/// `colour` as DrawingML takes it.
pub(super) fn spec(colour: &Colour) -> Result<ColourSpec, ToolError> {
    deck_colour(&written(colour)).map_err(colour_refusal)
}

#[allow(clippy::cast_possible_truncation, reason = "shares and angles")]
pub(super) fn whole(value: f64) -> i64 {
    value.round() as i64
}

/// `fill` as a shape's properties take it.
fn filled(fill: Option<&svg_design::Fill>) -> Result<Fill, ToolError> {
    Ok(match fill {
        None => Fill::None,
        Some(svg_design::Fill::Solid(colour)) => Fill::Solid(spec(colour)?),
        Some(svg_design::Fill::Gradient { stops, way }) => {
            let share = |v: f64| whole(v * 100_000.0);
            Fill::Gradient(Gradient {
                stops: stops
                    .iter()
                    .map(|(o, c)| Ok((share(*o), spec(c)?)))
                    .collect::<Result<_, ToolError>>()?,
                angle: match way {
                    Way::Along(degrees) => whole(degrees * DEGREE) % 21_600_000,
                    _ => 0,
                },
                rings: match way {
                    Way::Along(_) => None,
                    Way::Circles => Some(Rings::Circle),
                    Way::Outlines => Some(Rings::Shape),
                    Way::Around { point, reach } => Some(Rings::Around {
                        point: (share(point.0), share(point.1)),
                        reach: reach.map(share),
                    }),
                },
            })
        }
    })
}

fn outlined(stroke: Option<&Stroke>) -> Result<Outline, ToolError> {
    let Some(stroke) = stroke else {
        return Ok(Outline {
            colour: Some(OutlineColour::Hidden),
            ..Outline::default()
        });
    };
    let [head, tail] = stroke.heads.map(|h| h.map(|h| h.kind.to_owned()));
    Ok(Outline {
        colour: Some(match filled(Some(&stroke.paint))? {
            Fill::Solid(colour) => OutlineColour::Solid(colour),
            Fill::Gradient(gradient) => OutlineColour::Gradient(gradient),
            _ => OutlineColour::Hidden,
        }),
        width: Some(emu(stroke.width).max(1)),
        dash: stroke.dash.clone(),
        cap: stroke.cap,
        join: Some(stroke.join),
        head,
        tail,
        sizes: stroke.heads.map(|h| h.map(|h| h.size)),
    })
}

/// The place of a shape's frame (left, top, width, height) turned by `degrees`.
pub(super) fn framed([x, y, w, h]: [f64; 4], degrees: f64) -> Transform {
    Transform {
        x: emu(x),
        y: emu(y),
        cx: emu(w),
        cy: emu(h),
        rot: whole(degrees.rem_euclid(360.0) * DEGREE),
        ..Transform::default()
    }
}

/// The element of `shape`, without text.
pub(super) fn element(node: &Node, shape: &Shape, language: &str) -> Result<Element, ToolError> {
    let new = |frame: Transform| NewShape {
        id: node.id,
        name: &node.name,
        frame,
        language,
    };
    let made = match &shape.form {
        Form::Line(p, q) => {
            let to = |v: f64| v * super::super::EMU_PER_POINT;
            let frame = straight_frame((to(p.0), to(p.1)), (to(q.0), to(q.1)));
            connector(node.id, &node.name, &frame, None, None)
        }
        Form::Path(path) => {
            let look = if path.closed() { Look::Area } else { Look::Line };
            drawn_by(&new(path.frame()), |a| path.geometry(a), look)
        }
        Form::Preset {
            name,
            frame,
            degrees,
            corner,
            sweep,
        } => {
            let frame = framed(*frame, *degrees);
            let ends = ["adj1", "adj2"].into_iter().zip(sweep.iter().flatten());
            let named = corner.iter().map(|c| ("adj", c)).chain(ends);
            let adjustments: Vec<(String, i64)> = named.map(|(name, v)| (name.to_owned(), *v)).collect();
            let look = if sweep.is_some() { Look::Line } else { Look::Area };
            drawn_by(&new(frame), |a| preset_geometry(a, name, &adjustments), look)
        }
    };
    let line = matches!(shape.form, Form::Line(..));
    let (fill, outline) = (filled(shape.fill.as_ref())?, outlined(shape.stroke.as_ref())?);
    let mut owned = Owned::open(&made);
    let a = super::super::glued::drawingml_like(&made);
    let properties = owned
        .child("spPr")
        .ok_or_else(|| ToolError::internal("a new shape has no properties", WHERE))?;
    if !line {
        set_fill(properties, &a, &fill);
    }
    set_outline(properties, &a, &outline);
    if shape.shadow.is_some() || shape.soft_edge.is_some() {
        let shadow = shape.shadow.as_ref().map(|shadow| {
            let (dx, dy) = shadow.offset;
            Ok::<_, ToolError>(ShadowChange::Set(Shadow {
                colour: spec(&shadow.colour)?,
                // (a slide's blur radius is three deviations)
                blur: emu(shadow.deviation * 3.0),
                distance: emu(dx.hypot(dy)),
                direction: whole(dy.atan2(dx).to_degrees().rem_euclid(360.0) * DEGREE) % 21_600_000,
            }))
        });
        let change = EffectsChange {
            shadow: shadow.transpose()?,
            soft_edge: shape.soft_edge.map(emu),
        };
        // (a new shape has no effect graph)
        let _ = set_effects(properties, &a, &change, None);
    } else if line {
        // a connector's style may give it the theme's shadow
        properties.insert_ordered(Some(SHAPE_PROPERTIES), Owned::like(&a, "effectLst"));
    }
    Ok(owned.close())
}
