"""pptx2svg 0.3.10's resolved slide model, frozen (Phase 4 R1): what the Rust inheritance resolver
(``crates/ooxml-slides-layout``) is held to, field by field.

For every deck of ``frozen/pptx2svg/decks/<set>/`` (frozen_renders.py copied them there), each
slide is resolved as pptx2svg resolves one (``resolve/view.py``: ``read_presentation``, the
slide's context, ``resolve_slide``) and written to ``frozen/pptx2svg/models/<set>/<deck>.json``:

- per slide: its number and ``sldId``, ``show_master_sp`` and its background's fill;
- per shown element, by its layer (``master``, ``layout`` or ``slide``) and its index path in its
  part's shape tree (groups' members flattened, each by its own path): the kind of the node it
  was read from (``shape``, ``connector``, ``picture``, ``group``, ``table`` or
  ``frame:<what>``), its transform, and
  - a shape's geometry, fill, outline, effects, placeholder type and idx, its placeholder chain
    (the index in the layout's and the master's shape tree of the placeholders it matched,
    ``_placeholder_match``), body properties, and per paragraph its properties, its runs' and its
    end mark's properties (the text itself is not written: laying it out is R2's);
  - a connector's geometry, outline and effects; a picture's chain, outline and effects; a
    group's child transform and effects (a table's or a frame's content is the painter's: R3).

Each value is the model's dataclass as the retired drawingml_diff.py wrote one (``{"@": class, field...}``), with what the resolver
does not hold left out: a picture's bytes (``ImageFill``, ``BlipBullet``: their class only), the
``type`` tags of fills, geometries, spacings and bullets (the class says it), and the East Asian
face of a run whose stated text (a field's cached text) has East Asian characters (which
installed face draws it is the text layout's). A
resolved colour is ``{"hex", "alpha"}``.

Pinned as frozen_renders.py pins a run: the VRT's clock, Office's and the system's faces off.

    python frozen_models.py write                    # in the reference's environment
    python frozen_models.py write --decks DIR --out OUT   # any decks (a corpus kept outside the repo)
"""

from __future__ import annotations

import argparse
import dataclasses
import json
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import frozen_reference  # noqa: E402
import frozen_renders  # noqa: E402
import frozen_streams  # noqa: E402

FROZEN = frozen_renders.FROZEN
#: Classes whose ``type`` field only repeats the class.
TAGGED = {"SolidFill", "GradientFill", "ImageFill", "PatternFill", "NoFill", "PresetGeometry",
          "CustomGeometry", "PointsSpacing", "PercentSpacing", "NoBullet", "CharBullet",
          "AutoNumBullet", "BlipBullet"}


def dumped(value):
    """A dataclass as ``{"@": class, field: value...}``, a dict as ``{"{}": [[key, value]...]}``, a
    list or tuple as a list, a non-finite float as ``{"float": repr}`` (the retired drawingml_diff.py's form)."""
    if dataclasses.is_dataclass(value) and not isinstance(value, type):
        return {"@": type(value).__name__,
                **{f.name: dumped(getattr(value, f.name)) for f in dataclasses.fields(value)}}
    if isinstance(value, dict):
        return {"{}": [[dumped(k), dumped(v)] for k, v in value.items()]}
    if isinstance(value, (list, tuple)):
        return [dumped(v) for v in value]
    if isinstance(value, float) and not math.isfinite(value):
        return {"float": repr(value)}
    return value


def plain(value):
    """``value`` (a dumped model value) as the resolver holds it (the module's notes)."""
    if isinstance(value, list):
        return [plain(v) for v in value]
    if not isinstance(value, dict):
        return value
    kind = value.get("@")
    if kind == "ResolvedColor":
        return {"hex": value["hex"], "alpha": value["alpha"]}
    if kind in ("ImageFill", "BlipBullet"):
        return {"@": kind}
    return {k: plain(v) for k, v in value.items() if not (k == "type" and kind in TAGGED)}


def dump(value):
    return plain(dumped(value))


def run_json(properties, text: str) -> dict:
    from pptx2svg.text.measure import is_cjk

    out = dump(properties)
    if any(is_cjk(ord(c)) for c in text):
        out.pop("font_family_ea", None)
    return out


def body_json(body, source) -> dict:
    """``body`` resolved from ``source`` (its runs' text as stated: a field's cached text, which
    the resolver holds, rather than the text 0.3.10 evaluates it to)."""
    return {
        "properties": dump(body.body_properties),
        "paragraphs": [
            {"properties": dump(p.properties),
             "runs": [run_json(r.properties, stated.text) for r, stated in zip(p.runs, q.runs, strict=True)],
             "end": None if p.end_para_run_properties is None else dump(p.end_para_run_properties)}
            for p, q in zip(body.paragraphs, source.paragraphs, strict=True)
        ],
    }


def node_kind(node) -> str:
    from pptx2svg.parse import source as s

    for cls, name in ((s.SourceShape, "shape"), (s.SourceConnector, "connector"), (s.SourceImage, "picture"),
                      (s.SourceGroup, "group"), (s.SourceTable, "table")):
        if isinstance(node, cls):
            return name
    return f"frame:{getattr(node, 'what', '')}"


def node_at(shapes, path: list[int]):
    node = None
    for step in path:
        node = shapes[step]
        shapes = getattr(node, "children", [])
    return node


def chain_of(context, node) -> list:
    from pptx2svg.resolve import view

    layout_node, master_node = view._placeholder_match(context, node)

    def index(found, owner):
        if found is None or owner is None:
            return None
        return next(i for i, n in enumerate(owner.shapes) if n is found)

    return [index(layout_node, context.layout), index(master_node, context.master)]


def element_json(context, element, node) -> dict:
    from pptx2svg import model as m

    kind = node_kind(node)
    out = {"kind": kind, "transform": dump(element.transform)}
    if kind == "group" and isinstance(element, m.GroupElement):
        out.update(child_transform=dump(element.child_transform), effects=dump(element.effects))
    elif kind == "shape" and isinstance(element, m.ShapeElement):
        out.update(
            geometry=dump(element.geometry), fill=dump(element.fill), outline=dump(element.outline),
            effects=dump(element.effects), placeholder=[element.placeholder_type, element.placeholder_idx],
            chain=chain_of(context, node),
            text=None if element.text_body is None else body_json(element.text_body, node.text_body),
        )
    elif kind == "connector" and isinstance(element, m.ConnectorElement):
        out.update(geometry=dump(element.geometry), outline=dump(element.outline), effects=dump(element.effects))
    elif kind == "picture":
        out["chain"] = chain_of(context, node)
        if isinstance(element, m.ImageElement):
            out.update(outline=dump(element.outline), effects=dump(element.effects))
        else:
            # a metafile pictured without a preview: a grey box in its frame
            out["drawn_as"] = type(element).__name__
    return out


def elements_json(context, elements, out: dict) -> None:
    from pptx2svg import model as m

    sources = {"mst:": ("master", context.master), "lay:": ("layout", context.layout)}
    for element in elements:
        prefix = (element.element_id or "")[:4]
        layer, owner = sources.get(prefix, ("slide", context.slide))
        path = [int(step) for step in (element.element_path or "").split("-") if step]
        node = node_at(owner.shapes, path)
        out[f"{layer}/{'-'.join(map(str, path))}"] = element_json(context, element, node)
        # a diagram is drawn as a group of its drawing's shapes: those are the painter's (R3)
        if isinstance(element, m.GroupElement) and node_kind(node) == "group":
            elements_json(context, element.children, out)


def deck_json(path: Path) -> dict:
    from pptx2svg import _open_package
    from pptx2svg.parse.parts import read_presentation
    from pptx2svg.resolve import view
    from pptx2svg.resolve.east_asian import EastAsianFaces

    package = _open_package(path)
    presentation = read_presentation(package)
    slides = []
    for source in presentation.slides:
        context = view._build_context(package, presentation, source)
        context.east_asian = EastAsianFaces(host=False)
        context.now = frozen_renders.CLOCK
        slide = view.resolve_slide(context)
        elements: dict = {}
        elements_json(context, slide.elements, elements)
        slides.append({"number": source.slide_number, "id": source.slide_id,
                       "show_master_sp": slide.show_master_sp,
                       "background": None if slide.background is None else dump(slide.background.fill),
                       "elements": elements})
    return {"slides": slides}


def write_all(decks: list[tuple[str, Path]], out: Path) -> int:
    """Each ``(name, deck)`` resolved into ``out/<name>.json``; a deck the reference cannot resolve
    is written as ``{"error": ...}`` (counted, not fatal)."""
    failed = 0
    for name, deck in decks:
        target = out / f"{name}.json"
        target.parent.mkdir(parents=True, exist_ok=True)
        try:
            record = deck_json(deck)
        except Exception as error:  # noqa: BLE001 -- the reference's failure is the record
            record = {"error": f"{type(error).__name__}: {error}"}
            failed += 1
        target.write_text(json.dumps(record, indent=1, sort_keys=True) + "\n", encoding="utf-8")
        print(f"{name}: {record.get('error') or str(len(record['slides'])) + ' slide(s)'}")
    return failed


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    put = sub.add_parser("write", help="resolve the frozen decks (or --decks) into frozen/pptx2svg/models (or --out)")
    put.add_argument("--decks", type=Path, help="every .pptx below this folder instead of the frozen decks")
    put.add_argument("--out", type=Path, help="where to write (with --decks)")
    args = parser.parse_args(argv)
    frozen_reference.check()
    frozen_streams.pin_slide_faces()
    if args.decks is not None:
        if args.out is None:
            parser.error("--decks needs --out")
        decks = [(str(p.relative_to(args.decks).with_suffix("")), p) for p in sorted(args.decks.rglob("*.pptx"))]
        write_all(decks, args.out)
        return 0
    root = FROZEN / "decks"
    decks = [(str(p.relative_to(root).with_suffix("")), p) for p in sorted(root.rglob("*.pptx"))]
    return 1 if write_all(decks, FROZEN / "models") else 0


if __name__ == "__main__":
    raise SystemExit(main())
