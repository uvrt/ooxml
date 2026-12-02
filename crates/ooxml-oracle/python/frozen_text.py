"""pptx2svg 0.3.10's text layout, frozen (Phase 4 R2): what the Rust slide text layout
(``ooxml_drawingml::layout`` through ``ooxml-slides-layout``'s fit) is held to, field by field.

For every deck of ``frozen/pptx2svg/decks/<set>/``, each slide is rendered as frozen_renders.py
renders it (``ConvertOptions(now=CLOCK, host_fonts=False)``, the faces pinned), and every text
body a shape draws is recorded as the reference lays it out, into
``frozen/pptx2svg/text/<set>/<deck>.json``: per slide, per shape (by layer and index path, as
frozen_models.py keys an element), per column:

- ``y``: the first baseline below the text box's top; ``box``: the box turned for vertical text
  and its insets (``[width, height, left, right, top, bottom]``); ``text_height``: the height the
  lines and the spacing between paragraphs take (which, against the box, is the overflow);
  ``size`` and ``scale``: the size a run without one takes and the scale every size was
  multiplied by;
- per line: its paragraph, anchor point ``x`` and ``anchor``, ``dy`` as written, ``baseline``
  below the first, and, for a line with text, its runs ``[run index, text, size after
  autofit]`` and the bullet that leads it (``text``, ``x``, ``size``: the text size its own is a
  share of); per picture bullet its paragraph, ``x``, ``baseline`` and ``size``.

The reference is frozen, so the record is taken from inside it: a shape's drawing
(``elements.render_shape``), the body it lays out (``textbody._stored_autofit``), each column
(``textbody._render_column``: its ``y`` read from the ``text`` element it returns), each line's
advance (``_compute_dy``, with the column's locals at that moment), each line's text
(``_render_line``) and each bullet (``_bullet_drawn``, ``_BulletImage``) are wrapped while the
deck renders. Per table, its rows' heights as drawn (``shape._row_heights``: each row grown to
its tallest single-row cell's text), EMU, under the slide's ``tables``. A table's cells' own
lines, a SmartArt shape's text box (R3) and a chart's labels (the chart engine's: they have no
element path) are left out.

    python frozen_text.py write                         # in the reference's environment
    python frozen_text.py write --decks DIR --out OUT   # any decks (a corpus kept outside the repo)
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import frozen_reference  # noqa: E402
import frozen_renders  # noqa: E402
import frozen_streams  # noqa: E402

FROZEN = frozen_renders.FROZEN
TEXT_Y = re.compile(r'<text x="0" y="([^"]+)" xml:space="preserve">')


class Recorder:
    """The wrappers, and what they record for the slide being drawn."""

    def __init__(self) -> None:
        self.slide: dict = {}
        self.tables: dict = {}
        self.table: str | None = None
        self.shape: dict | None = None
        self.column: dict | None = None

    def install(self) -> None:
        from ooxml_common.drawingml import elements, textbody

        recorder = self
        render_shape = elements.render_shape

        def shape(element, context):
            # a chart's lowered labels have no path (the chart engine's), a SmartArt text box is R3's
            if element.text_body is None or element.text_transform is not None or not element.element_path:
                return render_shape(element, context)
            layer = {"mst:": "master", "lay:": "layout"}.get((element.element_id or "")[:4], "slide")
            path = "-".join(step for step in (element.element_path or "").split("-") if step)
            recorder.shape = {"columns": []}
            try:
                return render_shape(element, context)
            finally:
                if recorder.shape["columns"]:
                    recorder.slide[f"{layer}/{path}"] = {"columns": recorder.shape["columns"]}
                recorder.shape = None

        elements.render_shape = shape

        from ooxml_common.drawingml import shape as shapes

        render_table = elements.render_table
        row_heights = shapes._row_heights

        def table(element, context):
            if not element.element_path:
                return render_table(element, context)
            layer = {"mst:": "master", "lay:": "layout"}.get((element.element_id or "")[:4], "slide")
            path = "-".join(step for step in (element.element_path or "").split("-") if step)
            recorder.table = f"{layer}/{path}"
            try:
                return render_table(element, context)
            finally:
                recorder.table = None

        def heights(data, context):
            found = row_heights(data, context)
            if recorder.table is not None:
                recorder.tables[recorder.table] = list(found)
            return found

        elements.render_table = table
        shapes._row_heights = heights

        stored_autofit = textbody._stored_autofit

        def stored(text_body, rules):
            body = stored_autofit(text_body, rules)
            if recorder.shape is not None:
                recorder.shape["body"] = body
            return body

        textbody._stored_autofit = stored

        render_column = textbody._render_column

        def column(text_body, transform, context, counters=None):
            if recorder.shape is None or "body" not in recorder.shape:
                return render_column(text_body, transform, context, counters)
            recorder.column = {"lines": [], "pictures": []}
            try:
                drawn = render_column(text_body, transform, context, counters)
            finally:
                record, recorder.column = recorder.column, None
            found = TEXT_Y.search(drawn or "")
            if found:
                record["y"] = float(found.group(1))
                recorder.shape["columns"].append(record)
            return drawn

        textbody._render_column = column

        resolve_dimensions = textbody._resolve_dimensions

        def dimensions(body, width, height):
            dims = resolve_dimensions(body, width, height)
            if recorder.column is not None and "box" not in recorder.column:
                recorder.column["box"] = [dims.width, dims.height, dims.margin_left, dims.margin_right,
                                          dims.margin_top, dims.margin_bottom]
            return dims

        textbody._resolve_dimensions = dimensions

        estimate = textbody._estimate_text_height

        def estimated(*args, **kwargs):
            height = estimate(*args, **kwargs)
            if recorder.column is not None:
                recorder.column["text_height"] = height
            return height

        textbody._estimate_text_height = estimated

        compute_dy = textbody._compute_dy

        def dy(is_first_line, line_height, gap):
            written = compute_dy(is_first_line, line_height, gap)
            if recorder.column is not None:
                caller = sys._getframe(1).f_locals
                recorder.column["size"] = caller["default_font_size"]
                recorder.column["scale"] = caller["font_scale"]
                recorder.column["lines"].append({
                    "paragraph": recorder.paragraph(caller["paragraph"]),
                    "x": caller["x_pos"], "anchor": caller["anchor"], "dy": written,
                    "baseline": caller["baseline"] + float(written), "runs": None, "bullet": None})
            return written

        textbody._compute_dy = dy

        render_line = textbody._render_line

        def line(segments, x_pos, anchor, dy_, origin, properties, default_tab_size, default_font_size,
                 font_scale, context, baseline=0.0, obliques=None):
            if recorder.column is not None and recorder.column["lines"]:
                paragraph = sys._getframe(1).f_locals["paragraph"]
                recorder.column["lines"][-1]["runs"] = recorder.runs(paragraph, segments, default_font_size,
                                                                     font_scale)
            return render_line(segments, x_pos, anchor, dy_, origin, properties, default_tab_size,
                               default_font_size, font_scale, context, baseline, obliques)

        textbody._render_line = line

        bullet_drawn = textbody._bullet_drawn

        def bullet(properties, first_segment, text, context):
            if recorder.column is not None and recorder.column["lines"]:
                caller = sys._getframe(1).f_locals
                size = caller.get("line_font_size", caller.get("size"))
                recorder.column["lines"][-1]["bullet"] = {"text": text, "x": caller["bullet_x"], "size": size}
            return bullet_drawn(properties, first_segment, text, context)

        textbody._bullet_drawn = bullet

        image = textbody._BulletImage

        class Picture(image):
            def __init__(self, *args, **kwargs):
                super().__init__(*args, **kwargs)
                if recorder.column is not None:
                    caller = sys._getframe(1).f_locals
                    recorder.column["pictures"].append({
                        "paragraph": recorder.paragraph(caller["paragraph"]), "x": self.x,
                        "baseline": self.baseline, "size": self.size})

        textbody._BulletImage = Picture

    def paragraph(self, paragraph) -> int:
        return next(i for i, p in enumerate(self.shape["body"].paragraphs) if p is paragraph)

    @staticmethod
    def runs(paragraph, segments, default_font_size: float, font_scale: float) -> list:
        """Each segment as ``[run index, text, size]``: its run told by its properties' identity,
        as the reference's wrap tells runs apart, in order."""
        out, at = [], 0
        for segment in segments:
            while at < len(paragraph.runs) and paragraph.runs[at].properties is not segment.properties:
                at += 1
            index = at if at < len(paragraph.runs) else None
            size = segment.properties.font_size or default_font_size
            out.append([index, segment.text, size * font_scale])
        return out


def deck_json(path: Path, recorder: Recorder) -> dict:
    import pptx2svg
    from pptx2svg import ConvertOptions, convert_pptx_to_svg

    slides: list[dict] = []
    render_slide = pptx2svg.render_slide_to_svg

    def slide(*args, **kwargs):
        recorder.slide = {}
        recorder.tables = {}
        drawn = render_slide(*args, **kwargs)
        slides.append((recorder.slide, recorder.tables))
        return drawn

    pptx2svg.render_slide_to_svg = slide
    try:
        convert_pptx_to_svg(path, ConvertOptions(now=frozen_renders.CLOCK, host_fonts=False))
    finally:
        pptx2svg.render_slide_to_svg = render_slide
    return {"slides": [{"number": index + 1, "bodies": bodies, **({"tables": tables} if tables else {})}
                       for index, (bodies, tables) in enumerate(slides)]}


def write_all(decks: list[tuple[str, Path]], out: Path) -> int:
    """Each ``(name, deck)`` laid out into ``out/<name>.json``; a deck the reference cannot draw is
    written as ``{"error": ...}`` (counted, not fatal)."""
    recorder = Recorder()
    recorder.install()
    failed = 0
    for name, deck in decks:
        target = out / f"{name}.json"
        target.parent.mkdir(parents=True, exist_ok=True)
        try:
            record = deck_json(deck, recorder)
        except Exception as error:  # noqa: BLE001 -- the reference's failure is the record
            record = {"error": f"{type(error).__name__}: {error}"}
            failed += 1
        target.write_text(json.dumps(record, indent=1, sort_keys=True, ensure_ascii=False) + "\n",
                          encoding="utf-8")
        print(f"{name}: {record.get('error') or str(len(record['slides'])) + ' slide(s)'}")
    return failed


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    put = sub.add_parser("write", help="lay out the frozen decks (or --decks) into frozen/pptx2svg/text (or --out)")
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
    return 1 if write_all(decks, FROZEN / "text") else 0


if __name__ == "__main__":
    raise SystemExit(main())
