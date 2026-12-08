"""OOXML DrawingML preset shapes (ECMA-376 §20.1.10.56 ``prst``).

Two ways to draw a geometry live here, for two kinds of consumer:

* **pptx2svg's**, one SVG *element* per shape (:func:`preset_geometry_svg`,
  :func:`render_geometry`), which the caller splices fill and stroke onto.  Its hand-written
  generators and its choice of which presets come from the specification are pptx2svg's
  renderer policy, measured against PowerPoint, and they are unchanged by the move here.
* **Path data** (:func:`geometry_path_data`, :func:`preset_path_data`,
  :func:`spec_path_data`): every path of a geometry as an SVG ``d`` string over a box,
  with its fill mode and stroke flag, from the *complete* specification table
  (:data:`~ooxml_common.drawingml.presets.PRESETS`) -- for a consumer that paints paths
  itself, as docx2svg does.  The rest of this docstring is about the first.

Each generator turns a shape's pixel width/height and its adjustment values into a
single SVG element -- ``<rect>``, ``<ellipse>``, ``<polygon>`` or ``<path>``.  The caller
splices fill and stroke attributes into whatever element comes back, which is why every
generator returns exactly one element (or one ``<g>``).

Adjustment values arrive as OOXML 1/1000-percent integers, so ``adj=50000`` means 50%.
Each generator supplies PowerPoint's default when the shape omits an adjustment.

These are approximations, not the full ECMA-376 guide-formula geometry: a ``cloud`` is a
rounded rectangle, not nine overlapping arcs.  Shapes whose real outline matters are
usually authored as custom geometry anyway, which pptx2svg's ``parse/drawing.py`` evaluates
exactly.  An unknown preset falls back to a rectangle.
"""

from __future__ import annotations

import math
import re
from dataclasses import dataclass
from typing import Callable

from . import model as m
from .guides import arc_segments, evaluate_guides, resolve_value
from .preset_specs import PRESET_SPECS
from .preset_text_rects import PRESET_TEXT_RECTS
from .presets import PRESETS

Generator = Callable[[float, float, dict], str]


def _n(value: float) -> str:
    """Format a coordinate compactly: ``12.0`` -> ``12``, ``12.3456`` -> ``12.346``."""
    rounded = round(value, 3)
    if rounded == int(rounded):
        return str(int(rounded))
    return f"{rounded:g}"


def _factor(value: float) -> str:
    """Format a multiplier, which must not be rounded the way a coordinate can be.

    :func:`_n` rounds to three decimals because a coordinate is in px and a thousandth of
    a pixel is nothing.  A scale factor is not a length, and the same rounding destroys
    it: a custom path authored in EMU -- which is what every Google Slides export writes,
    ``<a:path w="2387010" h="161597">`` on a shape 250 px wide -- maps onto its shape by
    1.0499e-4, and three decimals make that ``scale(0, 0)``.  Every such shape drew as
    nothing.  Found on slide 1 of a Google Slides sales template, where it swallowed the
    gradient pill behind the subtitle and the logo mark next to "FORGE".

    Ten significant digits keeps the largest EMU coordinate a path can carry (about
    1e8, the widest slide PowerPoint allows) accurate to well under a thousandth of a
    pixel, so nothing is lost at the other end of the range either.
    """
    if value == int(value):
        return str(int(value))
    return f"{value:.10g}"


def _pts(*points: tuple[float, float]) -> str:
    return " ".join(f"{_n(x)},{_n(y)}" for x, y in points)


def _adj(adj: dict, name: str, default: float) -> float:
    """Adjustment value as a 0..1 ratio (OOXML stores 1/1000 of a percent)."""
    return adj.get(name, default) / 100000




# --------------------------------------------------------------------------------------
# Basic shapes
# --------------------------------------------------------------------------------------


def _rect(w, h, adj):
    return f'<rect width="{_n(w)}" height="{_n(h)}"/>'


def _ellipse(w, h, adj):
    return f'<ellipse cx="{_n(w/2)}" cy="{_n(h/2)}" rx="{_n(w/2)}" ry="{_n(h/2)}"/>'


def _round_rect(w, h, adj):
    ratio = min(0.5, max(0.0, _adj(adj, "adj", 16667)))
    r = ratio * min(w, h)
    return f'<rect width="{_n(w)}" height="{_n(h)}" rx="{_n(r)}" ry="{_n(r)}"/>'



def _rt_triangle(w, h, adj):
    return f'<polygon points="{_pts((0, 0), (w, h), (0, h))}"/>'


def _diamond(w, h, adj):
    return f'<polygon points="{_pts((w/2, 0), (w, h/2), (w/2, h), (0, h/2))}"/>'




def _up_arrow(w, h, adj):
    head_w = _adj(adj, "adj1", 50000) * w
    head_l = _adj(adj, "adj2", 50000) * h
    left = (w - head_w) / 2
    right = w - left
    return f'<polygon points="{_pts((left, head_l), (0, head_l), (w/2, 0), (w, head_l), (right, head_l), (right, h), (left, h))}"/>'



def _line(w, h, adj):
    return f'<line x1="0" y1="0" x2="{_n(w)}" y2="{_n(h)}"/>'


# --------------------------------------------------------------------------------------
# Connectors
# --------------------------------------------------------------------------------------


def _straight_connector1(w, h, adj):
    return f'<path d="M 0 0 L {_n(w)} {_n(h)}"/>'














# --------------------------------------------------------------------------------------
# Additional arrows
# --------------------------------------------------------------------------------------




def _home_plate(w, h, adj):
    offset = _adj(adj, "adj", 50000) * min(w, h)
    return f'<polygon points="{_pts((0, 0), (w - offset, 0), (w, h/2), (w - offset, h), (0, h))}"/>'





# --------------------------------------------------------------------------------------
# Flowchart
# --------------------------------------------------------------------------------------


def _flow_alternate_process(w, h, adj):
    r = min(w, h) / 6
    return f'<rect width="{_n(w)}" height="{_n(h)}" rx="{_n(r)}" ry="{_n(r)}"/>'


def _flow_decision(w, h, adj):
    return f'<polygon points="{_pts((w/2, 0), (w, h/2), (w/2, h), (0, h/2))}"/>'


def _flow_input_output(w, h, adj):
    offset = w / 5
    return f'<polygon points="{_pts((offset, 0), (w, 0), (w - offset, h), (0, h))}"/>'


def _flow_predefined_process(w, h, adj):
    d = w / 8
    return (
        f'<path d="M 0 0 L {_n(w)} 0 L {_n(w)} {_n(h)} L 0 {_n(h)} Z '
        f'M {_n(d)} 0 L {_n(d)} {_n(h)} M {_n(w-d)} 0 L {_n(w-d)} {_n(h)}"/>'
    )


def _flow_internal_storage(w, h, adj):
    dx, dy = w / 8, h / 8
    return (
        f'<path d="M 0 0 L {_n(w)} 0 L {_n(w)} {_n(h)} L 0 {_n(h)} Z '
        f'M {_n(dx)} 0 L {_n(dx)} {_n(h)} M 0 {_n(dy)} L {_n(w)} {_n(dy)}"/>'
    )





def _flow_preparation(w, h, adj):
    offset = w / 5
    return f'<polygon points="{_pts((offset, 0), (w - offset, 0), (w, h/2), (w - offset, h), (offset, h), (0, h/2))}"/>'


def _flow_manual_input(w, h, adj):
    return f'<polygon points="{_pts((0, h/5), (w, 0), (w, h), (0, h))}"/>'


def _flow_manual_operation(w, h, adj):
    offset = w / 5
    return f'<polygon points="{_pts((0, 0), (w, 0), (w - offset, h), (offset, h))}"/>'


def _flow_offpage_connector(w, h, adj):
    arrow_h = h * 0.2
    return f'<polygon points="{_pts((0, 0), (w, 0), (w, h - arrow_h), (w/2, h), (0, h - arrow_h))}"/>'


def _flow_punched_card(w, h, adj):
    cut = min(w, h) * 0.2
    return f'<polygon points="{_pts((cut, 0), (w, 0), (w, h), (0, h), (0, cut))}"/>'



def _flow_collate(w, h, adj):
    return f'<polygon points="{_pts((0, 0), (w, 0), (w/2, h/2), (w, h), (0, h), (w/2, h/2))}"/>'


def _flow_sort(w, h, adj):
    return (
        f'<path d="M {_n(w/2)} 0 L {_n(w)} {_n(h/2)} L 0 {_n(h/2)} Z '
        f'M 0 {_n(h/2)} L {_n(w)} {_n(h/2)} '
        f'M {_n(w/2)} {_n(h)} L {_n(w)} {_n(h/2)} L 0 {_n(h/2)} Z"/>'
    )


def _flow_extract(w, h, adj):
    return f'<polygon points="{_pts((w/2, 0), (w, h), (0, h))}"/>'


def _flow_merge(w, h, adj):
    return f'<polygon points="{_pts((0, 0), (w, 0), (w/2, h))}"/>'





# --------------------------------------------------------------------------------------
# Callouts
# --------------------------------------------------------------------------------------




def _wedge_ellipse_callout(w, h, adj):
    tip_x = w / 2 + _adj(adj, "adj1", -20833) * w
    tip_y = h / 2 + _adj(adj, "adj2", 62500) * h
    cx, cy = w / 2, h / 2
    rx, ry = w / 2, h / 2
    angle = math.atan2(tip_y - cy, tip_x - cx)
    wedge_angle = 0.15
    x1 = cx + rx * math.cos(angle - wedge_angle)
    y1 = cy + ry * math.sin(angle - wedge_angle)
    x2 = cx + rx * math.cos(angle + wedge_angle)
    y2 = cy + ry * math.sin(angle + wedge_angle)
    return (
        f'<path d="M {_n(x1)} {_n(y1)} L {_n(tip_x)} {_n(tip_y)} L {_n(x2)} {_n(y2)} '
        f'A {_n(rx)} {_n(ry)} 0 1 1 {_n(x1)} {_n(y1)} Z"/>'
    )



def _border_callout1(w, h, adj):
    y1 = _adj(adj, "adj1", 18750) * h
    x1 = _adj(adj, "adj2", -8333) * w
    y2 = _adj(adj, "adj3", 112500) * h
    x2 = _adj(adj, "adj4", -38333) * w
    return (
        f'<path d="M 0 0 L {_n(w)} 0 L {_n(w)} {_n(h)} L 0 {_n(h)} Z '
        f'M {_n(x1)} {_n(y1)} L {_n(x2)} {_n(y2)}"/>'
    )


def _border_callout2(w, h, adj):
    y1 = _adj(adj, "adj1", 18750) * h
    x1 = _adj(adj, "adj2", -8333) * w
    y2 = _adj(adj, "adj3", 18750) * h
    x2 = _adj(adj, "adj4", -16667) * w
    y3 = _adj(adj, "adj5", 112500) * h
    x3 = _adj(adj, "adj6", -46667) * w
    return (
        f'<path d="M 0 0 L {_n(w)} 0 L {_n(w)} {_n(h)} L 0 {_n(h)} Z '
        f'M {_n(x1)} {_n(y1)} L {_n(x2)} {_n(y2)} L {_n(x3)} {_n(y3)}"/>'
    )



# --------------------------------------------------------------------------------------
# Arcs
# --------------------------------------------------------------------------------------





# --------------------------------------------------------------------------------------
# Math
# --------------------------------------------------------------------------------------



# --------------------------------------------------------------------------------------
# Misc
# --------------------------------------------------------------------------------------








def _round1_rect(w, h, adj):
    r = min(0.5, max(0.0, _adj(adj, "adj", 16667))) * min(w, h)
    return (
        f'<path d="M 0 0 L {_n(w-r)} 0 A {_n(r)} {_n(r)} 0 0 1 {_n(w)} {_n(r)} '
        f'L {_n(w)} {_n(h)} L 0 {_n(h)} Z"/>'
    )


def _round2_same_rect(w, h, adj):
    r1 = min(0.5, max(0.0, _adj(adj, "adj1", 16667))) * min(w, h)
    r2 = min(0.5, max(0.0, _adj(adj, "adj2", 0))) * min(w, h)
    return (
        f'<path d="M {_n(r1)} 0 L {_n(w-r1)} 0 A {_n(r1)} {_n(r1)} 0 0 1 {_n(w)} {_n(r1)} '
        f'L {_n(w)} {_n(h-r2)} A {_n(r2)} {_n(r2)} 0 0 1 {_n(w-r2)} {_n(h)} L {_n(r2)} {_n(h)} '
        f'A {_n(r2)} {_n(r2)} 0 0 1 0 {_n(h-r2)} L 0 {_n(r1)} A {_n(r1)} {_n(r1)} 0 0 1 {_n(r1)} 0 Z"/>'
    )



def _left_brace(w, h, adj):
    r = _adj(adj, "adj1", 8333) * h
    mid = _adj(adj, "adj2", 50000) * h
    return (
        f'<path d="M {_n(w)} 0 A {_n(w/2)} {_n(r)} 0 0 0 {_n(w/2)} {_n(r)} L {_n(w/2)} {_n(mid-r)} '
        f'A {_n(w/2)} {_n(r)} 0 0 1 0 {_n(mid)} A {_n(w/2)} {_n(r)} 0 0 1 {_n(w/2)} {_n(mid+r)} '
        f'L {_n(w/2)} {_n(h-r)} A {_n(w/2)} {_n(r)} 0 0 0 {_n(w)} {_n(h)}"/>'
    )


def _right_brace(w, h, adj):
    r = _adj(adj, "adj1", 8333) * h
    mid = _adj(adj, "adj2", 50000) * h
    return (
        f'<path d="M 0 0 A {_n(w/2)} {_n(r)} 0 0 1 {_n(w/2)} {_n(r)} L {_n(w/2)} {_n(mid-r)} '
        f'A {_n(w/2)} {_n(r)} 0 0 0 {_n(w)} {_n(mid)} A {_n(w/2)} {_n(r)} 0 0 0 {_n(w/2)} {_n(mid+r)} '
        f'L {_n(w/2)} {_n(h-r)} A {_n(w/2)} {_n(r)} 0 0 1 0 {_n(h)}"/>'
    )







# --------------------------------------------------------------------------------------
# Presets taken verbatim from the specification
#
# The generators above are hand-written approximations, which is the right trade for a
# shape whose outline is a rounded rectangle or an ellipse.  It is the wrong trade for a
# callout with nineteen guides and eleven vertices, or an action button whose symbol is a
# dozen line segments: approximating those by eye produces something recognisably not the
# shape PowerPoint draws, and offers no way to check it short of looking at a render.
#
# So these presets carry their ECMA-376 Appendix D definition as data -- the same
# ``avLst`` / ``gdLst`` / ``pathLst`` the specification publishes -- and evaluate it with
# :mod:`ooxml_common.drawingml.guides`, the evaluator ``a:custGeom`` already uses.  The geometry is then
# exact by construction rather than by judgement, and adding a preset becomes a
# transcription that can be diffed against the spec instead of a drawing exercise.
#
# Evaluation happens in pixels, so ``precise=True`` keeps the fractional part of every
# guide.  The spec's integer rounding assumes Office's EMU-sized coordinate space, where
# it is invisible; at pixel scale it would be a visible half-pixel error per vertex.
# --------------------------------------------------------------------------------------

#: Path-level fill modes (ECMA-376 §20.1.10.36) that shade the *shape's own* fill rather
#: than naming a colour: the underside of a curved arrow, the curl of a scroll, the bevel
#: of an action button.  Nothing at this layer knows what that fill is -- a generator sees
#: only width, height and adjustments -- so the shading is a neutral overlay of comparable
#: strength, which reads correctly over any base colour.
#:
#: The overlay is painted *over a copy of the path in the shape's own colour*, not over
#: whatever happens to be behind.  That distinction is the whole game: an action button's
#: bevel lies on top of the already-filled button, so shading alone would look right, but
#: a curved arrow's shaded underside is a region **no other path covers** -- shading the
#: slide background there gives a washed-out grey wedge instead of a darker arrow.
_SHADE_OVERLAYS = {
    "lighten": 'fill="#ffffff" fill-opacity="0.4"',
    "lightenLess": 'fill="#ffffff" fill-opacity="0.2"',
    "darken": 'fill="#000000" fill-opacity="0.4"',
    "darkenLess": 'fill="#000000" fill-opacity="0.2"',
}


class _P:
    """One ``a:path`` of a preset definition: its commands, and how it is painted."""

    __slots__ = ("commands", "fill", "stroke", "space")

    def __init__(
        self,
        *commands,
        fill: str = "norm",
        stroke: bool = True,
        space: "tuple[float, float] | None" = None,
    ):
        self.commands = commands
        self.fill = fill
        self.stroke = stroke
        #: ``a:path@w``/``@h``.  A path may be authored in its own coordinate space and
        #: scaled onto the shape -- the chart markers are drawn on a 10x10 grid, and
        #: ``flowChartOfflineStorage`` on a 2x4 one.  Without this they render as a
        #: few-pixel smudge in the corner of whatever box they are given.
        self.space = space

    def attributes(self) -> str:
        """Presentation attributes that override what the caller splices onto the
        wrapping ``<g>``.  A normally-painted path overrides nothing and inherits both."""
        parts = []
        if self.fill == "none":
            parts.append('fill="none"')
        if not self.stroke:
            parts.append('stroke="none"')
        return " ".join(parts)

    @property
    def overlay(self) -> str:
        """The shading pass for this path, if it has one; see :data:`_SHADE_OVERLAYS`."""
        return _SHADE_OVERLAYS.get(self.fill, "")


class _Spec:
    """A preset's specification: adjustment defaults, guides, and paths."""

    __slots__ = ("adjustments", "guides", "paths")

    def __init__(self, *, adjustments=(), guides=(), paths=()):
        self.adjustments = adjustments
        self.guides = guides
        self.paths = paths


def _spec_geometry(spec: "_Spec", w: float, h: float, adj: dict) -> str:
    """Evaluate one spec-defined preset into SVG.

    A shape's own ``a:avLst`` overrides the specification's defaults by name, and the
    values pass through raw: the guides consume them in the spec's own 1/1000-percent
    units (``*/ h adj1 100000``), so scaling them here would apply the division twice.
    """
    adjustments = [
        (name, f"val {adj.get(name, default)}") for name, default in spec.adjustments
    ]
    variables = evaluate_guides([adjustments, list(spec.guides)], w, h, precise=True)

    rendered = []
    for path in spec.paths:
        data = _spec_path_data(path.commands, variables, scale=_path_scale(path, w, h))
        if not data:
            continue
        attributes = path.attributes()
        rendered.append(f'<path d="{data}"' + (f" {attributes}" if attributes else "") + "/>")
        # A shaded path is drawn twice: once inheriting the shape's fill, then again
        # with the overlay on top.  See _SHADE_OVERLAYS for why the first pass matters.
        if path.overlay:
            rendered.append(f'<path d="{data}" {path.overlay} stroke="none"/>')

    if not rendered:
        return f'<rect width="{_n(w)}" height="{_n(h)}"/>'
    if len(rendered) == 1 and not spec.paths[0].attributes():
        return rendered[0]
    # More than one path, or one painted differently from the shape: wrap them so the
    # caller still has a single element to splice fill and stroke onto, and let the
    # children inherit it or override it.
    return f"<g>{''.join(rendered)}</g>"


def _path_scale(path: "_P", w: float, h: float) -> tuple[float, float]:
    """How a path's own coordinate space maps onto the shape box.

    Most preset paths are authored directly in shape coordinates and need no scaling.
    A few declare ``a:path@w``/``@h`` and are authored in a space of that size instead:
    the chart markers on a 10x10 grid, ``flowChartOfflineStorage`` on a 2x2 one.

    The scale is applied to the coordinates rather than emitted as an SVG ``transform``,
    because a transform would scale the *stroke width* with them -- an outline authored
    2 units wide becomes a 160-pixel slab once the path is blown up to fill a shape.
    Scaling the numbers keeps the stroke in shape units, where the caller set it.
    """
    if not path.space:
        return 1.0, 1.0
    space_width, space_height = path.space
    return (
        w / space_width if space_width else 1.0,
        h / space_height if space_height else 1.0,
    )


def _spec_path_data(
    commands,
    variables: dict,
    scale: tuple[float, float] = (1.0, 1.0),
    offset: tuple[float, float] = (0.0, 0.0),
) -> str:
    """Build an SVG ``d`` string, tracking the pen so ``arcTo`` can be converted.

    DrawingML's ``arcTo`` is relative to wherever the pen already is -- it names a sweep,
    not an end point -- so the conversion needs the position the preceding command left.

    ``scale`` maps a path-local coordinate space onto the shape; see :func:`_path_scale`.
    The pen is tracked in the path's *own* coordinates and only scaled on the way out,
    which matters for arcs: ``stAng`` is a geometric angle measured in the space the path
    was authored in, so converting it to the ellipse's parametric angle has to use the
    unscaled radii.  Scaling them first silently rotates every arc that does not start on
    an axis -- invisible in a square box, where the two radii scale equally, and worth
    0.19 of silhouette overlap against PowerPoint on a stretched `cloud`.

    Scaling afterwards is exact: the scale is axis-aligned and so are the ellipse axes,
    DrawingML having no rotated ``arcTo``.

    ``offset`` moves every point (not a radius) after scaling, for a caller that draws in
    its page's coordinates rather than inside a translated group.  Adding the default
    ``0.0`` leaves every value, and so every byte, as it was.
    """
    scale_x, scale_y = scale
    offset_x, offset_y = offset

    def value(token) -> float:
        return resolve_value(token, variables)

    parts: list[str] = []
    x = y = start_x = start_y = 0.0

    for command in commands:
        kind = command[0]
        if kind in ("M", "L"):
            x, y = value(command[1]), value(command[2])
            parts.append(f"{kind} {_n(x * scale_x + offset_x)} {_n(y * scale_y + offset_y)}")
            if kind == "M":
                start_x, start_y = x, y
        elif kind == "Z":
            parts.append("Z")
            x, y = start_x, start_y
        elif kind == "A":
            width_radius, height_radius = value(command[1]), value(command[2])
            start_angle, sweep_angle = value(command[3]), value(command[4])
            if sweep_angle == 0 or (width_radius == 0 and height_radius == 0):
                continue
            for x, y, large, sweep in arc_segments(
                x, y, width_radius, height_radius, start_angle, sweep_angle
            ):
                parts.append(
                    f"A {_n(width_radius * scale_x)} {_n(height_radius * scale_y)} 0 "
                    f"{large} {sweep} {_n(x * scale_x + offset_x)} {_n(y * scale_y + offset_y)}"
                )
        elif kind in ("Q", "C"):
            points = [
                (value(command[i]), value(command[i + 1]))
                for i in range(1, len(command), 2)
            ]
            parts.append(
                f"{kind} "
                + ", ".join(
                    f"{_n(px * scale_x + offset_x)} {_n(py * scale_y + offset_y)}"
                    for px, py in points
                )
            )
            x, y = points[-1]

    return " ".join(parts)


def _spec_generator(name: str) -> Generator:
    """Adapt a spec entry to the ``(w, h, adj) -> str`` shape of every other generator."""

    def generate(w: float, h: float, adj: dict) -> str:
        return _spec_geometry(SPEC_PRESETS[name], w, h, adj)

    return generate


#: The specification's definitions, inflated into the objects :func:`_spec_geometry`
#: draws from.  The data itself is generated -- see :mod:`ooxml_common.drawingml.preset_specs`
#: and ``crates/ooxml-drawingml/tools/derive_preset_geometry.py`` -- so a shape that looks wrong is diffed
#: against ECMA-376 rather than argued about.
SPEC_PRESETS: dict[str, "_Spec"] = {
    name: _Spec(
        adjustments=adjustments,
        guides=guides,
        paths=tuple(
            _P(*commands, fill=fill, stroke=stroke, space=space)
            for fill, stroke, space, commands in paths
        ),
    )
    for name, (adjustments, guides, paths) in PRESET_SPECS.items()
}


PRESET_GEOMETRIES: dict[str, Generator] = {
    # Basic
    "rect": _rect,
    "ellipse": _ellipse,
    "roundRect": _round_rect,
    "rtTriangle": _rt_triangle,
    "diamond": _diamond,
    "line": _line,
    # Stars and seals
    # Arrows
    "upArrow": _up_arrow,
    "homePlate": _home_plate,
    # Connectors
    "straightConnector1": _straight_connector1,
    # Flowchart
    "flowChartProcess": _rect,
    "flowChartAlternateProcess": _flow_alternate_process,
    "flowChartDecision": _flow_decision,
    "flowChartInputOutput": _flow_input_output,
    "flowChartPredefinedProcess": _flow_predefined_process,
    "flowChartInternalStorage": _flow_internal_storage,
    "flowChartPreparation": _flow_preparation,
    "flowChartManualInput": _flow_manual_input,
    "flowChartManualOperation": _flow_manual_operation,
    "flowChartConnector": _ellipse,
    "flowChartOffpageConnector": _flow_offpage_connector,
    "flowChartPunchedCard": _flow_punched_card,
    "flowChartCollate": _flow_collate,
    "flowChartSort": _flow_sort,
    "flowChartExtract": _flow_extract,
    "flowChartMerge": _flow_merge,
    # Callouts
    "wedgeEllipseCallout": _wedge_ellipse_callout,
    "borderCallout1": _border_callout1,
    "borderCallout2": _border_callout2,
    # Arcs
    # Math
    # Misc
    "round1Rect": _round1_rect,
    "round2SameRect": _round2_same_rect,
    "leftBrace": _left_brace,
    "rightBrace": _right_brace,
}


# Specification-derived presets are registered last so that, if a name ever appears in
# both tables, the exact geometry wins over the hand-written approximation.
PRESET_GEOMETRIES.update({name: _spec_generator(name) for name in SPEC_PRESETS})

#: Misspellings that appear in real files, pointed at the shape they meant.  Resolving
#: them here rather than giving them their own entry means an alias cannot drift away
#: from the geometry it aliases -- which it did: promoting `bentUpArrow` to the
#: specification left `bendUpArrow` still drawing the old approximation.
PRESET_ALIASES = {"bendUpArrow": "bentUpArrow"}
PRESET_GEOMETRIES.update(
    {alias: PRESET_GEOMETRIES[target] for alias, target in PRESET_ALIASES.items()}
)

def preset_geometry_svg(preset: str, width: float, height: float, adjust: dict) -> str:
    """One SVG element for a preset shape; unknown presets fall back to a rectangle."""
    generator = PRESET_GEOMETRIES.get(preset)
    if generator is not None:
        return generator(width, height, adjust)
    return f'<rect width="{_n(width)}" height="{_n(height)}"/>'


def render_geometry(
    geometry: m.Geometry, width: float, height: float, *, scale_paths: bool = False
) -> str:
    """``scale_paths`` scales a custom path's coordinates onto the shape rather than
    scaling the path by a transform, which would scale the outline stroked on it too
    (:attr:`~ooxml_common.drawingml.rules.DrawingRules.custom_path_strokes`)."""
    if isinstance(geometry, m.PresetGeometry):
        return preset_geometry_svg(geometry.preset, width, height, geometry.adjust_values)
    if isinstance(geometry, m.CustomGeometry) and geometry.paths:
        return _render_custom_geometry(geometry.paths, width, height, scale_paths)
    return f'<rect width="{_n(width)}" height="{_n(height)}"/>'


def _render_custom_geometry(
    paths: list[m.CustomGeometryPath], shape_width: float, shape_height: float,
    scale_paths: bool = False,
) -> str:
    if len(paths) == 1:
        return _render_custom_path(paths[0], shape_width, shape_height, scale_paths)
    inner = "".join(
        _render_custom_path(path, shape_width, shape_height, scale_paths) for path in paths
    )
    return f"<g>{inner}</g>"


def _render_custom_path(
    path: m.CustomGeometryPath, shape_width: float, shape_height: float,
    scale_paths: bool = False,
) -> str:
    """Custom paths are authored in their own coordinate space; scale it onto the shape."""
    scale_x = shape_width / path.width if path.width > 0 else 1.0
    scale_y = shape_height / path.height if path.height > 0 else 1.0
    if scale_paths:
        return f'<path d="{scaled_path_data(path.commands, scale_x, scale_y)}"/>'
    return (
        f'<path d="{path.commands}" '
        f'transform="scale({_factor(scale_x)}, {_factor(scale_y)})"/>'
    )


_PATH_TOKEN = re.compile(r"[A-Za-z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")
#: Which of each command's arguments is an x (``x``), a y (``y``), or left as it is (``-``):
#: an arc's radii scale with their axes, its rotation and flags do not.
_ARGUMENT_AXES = {
    "M": "xy", "L": "xy", "T": "xy", "H": "x", "V": "y", "C": "xyxyxy", "S": "xyxy",
    "Q": "xyxy", "A": "xy---xy", "Z": "",
}


def scaled_path_data(commands: str, scale_x: float, scale_y: float) -> str:
    """SVG path data with every coordinate multiplied by ``scale_x`` / ``scale_y``, written
    as a coordinate is (three decimals), relative and absolute commands alike."""
    out: list[str] = []
    command = ""
    index = 0
    for token in _PATH_TOKEN.findall(commands):
        if token.isalpha():
            command = token
            index = 0
            out.append(token)
            continue
        axes = _ARGUMENT_AXES.get(command.upper(), "")
        value = float(token)
        if axes:
            axis = axes[index % len(axes)]
            if axis == "x":
                value *= scale_x
            elif axis == "y":
                value *= scale_y
            index += 1
        out.append(_n(value))
    return " ".join(out)


# --------------------------------------------------------------------------------------
# Geometry as path data
#
# Everything above draws a shape as one SVG element for pptx2svg to splice attributes
# onto, and chooses per preset between a hand-written approximation and the
# specification.  A consumer that paints paths itself wants neither choice made for it:
# it wants each ``a:path`` of the geometry as path data over its box, with the path's own
# fill mode and stroke flag, and the specification's geometry for every name.  That is
# what these give, from the complete table -- ``rect`` included, which docx2svg had to
# write itself while the table carried only pptx2svg's specification-driven presets.
#
# Coordinates go through the same evaluator (``precise=True``) and the same path builder
# as pptx2svg's specification-driven presets, so a preset both draw comes out the same.
# --------------------------------------------------------------------------------------


@dataclass(frozen=True)
class GeometryPath:
    """One ``a:path`` of a geometry, as SVG path data in the box's coordinates.

    ``fill`` is the path's ``@fill`` mode -- ``norm``, ``none``, or one of the shading
    modes ``lighten``, ``lightenLess``, ``darken``, ``darkenLess``, which shade the
    shape's own fill (see :data:`_SHADE_OVERLAYS` for how pptx2svg paints them) -- and
    ``stroke`` is its ``@stroke``.
    """

    d: str
    fill: str = "norm"
    stroke: bool = True


def spec_path_data(
    spec,
    width: float,
    height: float,
    adjust: dict | None = None,
    *,
    x: float = 0.0,
    y: float = 0.0,
) -> list[GeometryPath]:
    """A geometry in the preset table's form -- ``(adjustments, guides, paths)`` -- as path
    data over the box ``x, y, width, height``.

    That form holds a custom geometry (``a:custGeom``) as well as a preset: its ``a:avLst``
    as the adjustments, its ``a:gdLst`` as the guides and its ``a:pathLst`` as the paths,
    each command an SVG-style letter with its operands as guide names or literals.
    ``adjust`` overrides adjustments by name, each a number in the raw OOXML units the
    guides expect, or a formula string (``"val 25000"``) as ``a:avLst`` states it.  A path
    with its own ``@w`` / ``@h`` is scaled onto the box.  A path that draws nothing is
    left out.
    """
    adjustments, guides, paths = spec
    adjust = adjust or {}
    evaluated = [
        (name, _adjustment(adjust.get(name, default))) for name, default in adjustments
    ]
    variables = evaluate_guides([evaluated, list(guides)], width, height, precise=True)
    out = []
    for fill, stroke, space, commands in paths:
        scale = (1.0, 1.0)
        if space:
            scale = (
                width / space[0] if space[0] else 1.0,
                height / space[1] if space[1] else 1.0,
            )
        data = _spec_path_data(commands, variables, scale=scale, offset=(x, y))
        if data:
            out.append(GeometryPath(data, fill, stroke))
    return out


def text_rect(
    geometry: tuple | None,
    width: float,
    height: float,
    *,
    x: float = 0.0,
    y: float = 0.0,
    rect: tuple | None = None,
) -> tuple[float, float, float, float]:
    """The rectangle a geometry lays its text out in -- its ``a:rect`` -- as ``(left, top,
    right, bottom)`` over the box ``x, y, width, height``.

    ``geometry`` is what :func:`~ooxml_common.drawingml.read.parse_geometry_spec` returns:
    a preset's rectangle comes from the specification
    (:data:`~ooxml_common.drawingml.preset_text_rects.PRESET_TEXT_RECTS`), evaluated with
    its guides and the shape's adjustments; a custom geometry's is ``rect``, its four guide
    names or literals as :func:`~ooxml_common.drawingml.read.parse_text_rect` reads them,
    evaluated with its own guides.  No geometry, an unknown preset or a custom geometry
    without an ``a:rect`` is the whole box.
    """
    names = None
    variables = None
    if geometry is not None and geometry[0] == "preset":
        name = PRESET_ALIASES.get(geometry[1], geometry[1])
        spec, names = PRESETS.get(name), PRESET_TEXT_RECTS.get(name)
        if spec is not None and names is not None:
            adjust = geometry[2] or {}
            adjustments = [
                (key, _adjustment(adjust.get(key, default))) for key, default in spec[0]
            ]
            variables = evaluate_guides([adjustments, list(spec[1])], width, height, precise=True)
    elif geometry is not None and geometry[0] == "custom" and rect is not None:
        adjustments, guides, _ = geometry[1]
        names = rect
        variables = evaluate_guides([list(adjustments), list(guides)], width, height, precise=True)
    if names is None or variables is None:
        return (x, y, x + width, y + height)
    left, top, right, bottom = (resolve_value(token, variables) for token in names)
    return (x + left, y + top, x + right, y + bottom)


def text_area(
    geometry: tuple | None,
    width: float,
    height: float,
    *,
    x: float = 0.0,
    y: float = 0.0,
    rect: tuple | None = None,
    outline_width: float = 0.0,
    rules=None,
) -> tuple[float, float, float, float]:
    """Where a shape lays its text out, before its own insets: its geometry's text
    rectangle (:func:`text_rect`) drawn in on every side by ``rules.text_outline_inset``
    of ``outline_width`` (:class:`~.rules.DrawingRules`: half of it for Word, none of it
    for PowerPoint).  ``rules`` defaults to PowerPoint's.  Same units as the box, and
    ``(left, top, right, bottom)`` like :func:`text_rect`; the caller rounds as its
    application does (Word holds the half outline to whole EMU: docx2svg's F.14)."""
    from .rules import POWERPOINT

    left, top, right, bottom = text_rect(geometry, width, height, x=x, y=y, rect=rect)
    inset = (rules or POWERPOINT).text_outline_inset * (outline_width or 0.0)
    if not inset:
        return (left, top, right, bottom)
    return (left + inset, top + inset, right - inset, bottom - inset)


def _adjustment(value) -> str:
    return value if isinstance(value, str) else f"val {value}"


def preset_path_data(
    preset: str,
    width: float,
    height: float,
    adjust: dict | None = None,
    *,
    x: float = 0.0,
    y: float = 0.0,
) -> list[GeometryPath] | None:
    """A preset's paths from the complete specification table, or ``None`` for a name
    ``ST_ShapeType`` does not have (after :data:`PRESET_ALIASES`)."""
    spec = PRESETS.get(PRESET_ALIASES.get(preset, preset))
    if spec is None:
        return None
    return spec_path_data(spec, width, height, adjust, x=x, y=y)


def geometry_path_data(
    geometry: m.Geometry,
    width: float,
    height: float,
    *,
    x: float = 0.0,
    y: float = 0.0,
) -> list[GeometryPath] | None:
    """A model geometry's paths over the box: a :class:`~.model.PresetGeometry` from the
    complete table (``None`` for an unknown name), a :class:`~.model.CustomGeometry`'s
    already-evaluated paths scaled from their own ``@w`` / ``@h`` onto the box.

    The model's custom paths carry no ``@fill`` / ``@stroke`` (pptx2svg's parser does not
    keep them), so each comes back ``norm`` and stroked.  A consumer that keeps them passes
    its geometry to :func:`spec_path_data` instead.
    """
    if isinstance(geometry, m.PresetGeometry):
        return preset_path_data(
            geometry.preset, width, height, geometry.adjust_values, x=x, y=y
        )
    if isinstance(geometry, m.CustomGeometry):
        out = []
        for path in geometry.paths:
            scale_x = width / path.width if path.width > 0 else 1.0
            scale_y = height / path.height if path.height > 0 else 1.0
            data = _scale_path_data(path.commands, scale_x, scale_y, x, y)
            if data:
                out.append(GeometryPath(data))
        return out
    return None


_PATH_TOKEN = re.compile(r"[MLQCAZ]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")

#: How many operands each command letter takes, and which are x and y coordinates.  An
#: arc's radii scale but do not move; its rotation and flags do neither.
_OPERAND_ROLES = {
    "M": "xy", "L": "xy", "Q": "xyxy", "C": "xyxyxy", "A": "rr---xy", "Z": "",
}


def _scale_path_data(commands: str, scale_x: float, scale_y: float, x: float, y: float) -> str:
    """Absolute SVG path data -- the ``M L Q C A Z`` pptx2svg's custom geometry is written
    in -- scaled about the origin and moved by ``x, y``.  Exact for the arcs too: they are
    axis-aligned (rotation 0), so an axis-aligned scale maps each onto an axis-aligned arc
    with scaled radii."""
    tokens = _PATH_TOKEN.findall(commands)
    parts: list[str] = []
    index = 0
    while index < len(tokens):
        letter = tokens[index]
        index += 1
        roles = _OPERAND_ROLES.get(letter)
        if roles is None:
            continue
        operands = tokens[index:index + len(roles)]
        index += len(roles)
        if len(operands) < len(roles):
            break
        values = []
        for role, token in zip(roles, operands):
            value = float(token)
            if role == "x":
                values.append(_n(value * scale_x + x))
            elif role == "y":
                values.append(_n(value * scale_y + y))
            elif role == "r":
                values.append(_n(value * (scale_x if len(values) == 0 else scale_y)))
            else:
                values.append(token)
        parts.append(" ".join([letter, *values]))
    return " ".join(parts)


# --------------------------------------------------------------------------------------
# A path's open ends, for arrowheads
# --------------------------------------------------------------------------------------


def _commands(data: str) -> list[list]:
    """Path data in this module's form (absolute ``M L Q C A Z``) as ``[letter, *numbers]``."""
    tokens = _PATH_TOKEN.findall(data)
    out: list[list] = []
    index = 0
    while index < len(tokens):
        letter = tokens[index]
        index += 1
        roles = _OPERAND_ROLES.get(letter)
        if roles is None:
            continue
        operands = tokens[index:index + len(roles)]
        index += len(roles)
        if len(operands) < len(roles):
            break
        out.append([letter, *(float(token) for token in operands)])
    return out


def _format(commands: list[list]) -> str:
    parts = []
    for command in commands:
        letter, values = command[0], command[1:]
        if letter == "A":
            text = [_n(values[0]), _n(values[1]), _n(values[2]), str(int(values[3])), str(int(values[4])),
                    _n(values[5]), _n(values[6])]
        else:
            text = [_n(value) for value in values]
        parts.append(" ".join([letter, *text]))
    return " ".join(parts)


def _unit(dx: float, dy: float) -> tuple[float, float] | None:
    length = math.hypot(dx, dy)
    return (dx / length, dy / length) if length > 1e-9 else None


def path_ends(data: str) -> tuple[tuple[float, float, float, float], tuple[float, float, float, float]] | None:
    """An open path's first and last points, each with the unit direction pointing out of
    the path there -- what :func:`~ooxml_common.drawingml.fill.render_arrowheads` places
    heads by -- or ``None`` for a closed or degenerate path.  A curve's end points along
    its last control leg; an arc's along its chord (an approximation)."""
    commands = _commands(data)
    if not commands or commands[0][0] != "M" or any(command[0] == "Z" for command in commands):
        return None
    if len(commands) < 2 or any(command[0] == "M" for command in commands[1:]):
        return None
    start = (commands[0][1], commands[0][2])
    first = commands[1]
    toward = (first[1], first[2]) if first[0] in ("L", "Q", "C") else (first[-2], first[-1])
    out_start = _unit(start[0] - toward[0], start[1] - toward[1])
    last = commands[-1]
    end = (last[-2], last[-1])
    before = commands[-2]
    previous = (before[-2], before[-1])
    if last[0] in ("Q", "C"):
        previous = (last[-4], last[-3])
    out_end = _unit(end[0] - previous[0], end[1] - previous[1])
    if out_start is None or out_end is None:
        return None
    return (start[0], start[1], *out_start), (end[0], end[1], *out_end)


def trim_path(data: str, start: float, end: float) -> str:
    """The open path cut back by ``start`` at its first point and ``end`` at its last,
    along its end segments (a straight segment exactly; a curve's end point moved along
    its tangent, and never past the segment's other end)."""
    if not start and not end:
        return data
    commands = _commands(data)
    if len(commands) < 2:
        return data
    if start:
        first = commands[1]
        sx, sy = commands[0][1], commands[0][2]
        tx, ty = (first[1], first[2]) if first[0] in ("L", "Q", "C") else (first[-2], first[-1])
        length = math.hypot(tx - sx, ty - sy)
        if length > 1e-9:
            t = min(start, length * 0.999) / length
            commands[0][1], commands[0][2] = sx + (tx - sx) * t, sy + (ty - sy) * t
    if end:
        last = commands[-1]
        ex, ey = last[-2], last[-1]
        before = commands[-2]
        px, py = (last[-4], last[-3]) if last[0] in ("Q", "C") else (before[-2], before[-1])
        length = math.hypot(ex - px, ey - py)
        if length > 1e-9:
            t = min(end, length * 0.999) / length
            last[-2], last[-1] = ex + (px - ex) * t, ey + (py - ey) * t
    return _format(commands)
