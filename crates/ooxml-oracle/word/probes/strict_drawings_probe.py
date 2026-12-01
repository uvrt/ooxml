#!/usr/bin/env python3
"""Measure how Word reads DrawingML coordinates and a run's text scale written as ISO/IEC 29500
Strict allows them (phase 3 PJ2c), and what Word writes for them in a Strict document.

Word -- through ``crates/ooxml-oracle/word/oracle.py``'s machine-wide lock -- opens each twin of
the strict probe (``tests/data/word-probes/make_strict_probe/{transitional,strict}.docx``, made by
``strict_probe.py``) with values rewritten, and saves it as a Word Document, which writes each
value as an integer:

* ``measures``: per case and twin, the text box's anchor (``wp:docPr`` "Text Box 3") with its
  ``wp:simplePos``, ``wp:posOffset``, ``wp:extent``, ``wp:effectExtent`` and its shape's ``a:off``
  and ``a:ext`` written as universal measures (``1in``, ``-2.3pt``); what Word saved for each
  (EMU; ``null`` where Word dropped it), or Word's outcome where it did not save the document
  (``rejected``: a repair prompt);
* ``scales``: per case and twin, runs whose ``w:w`` (text scale) is written as a percentage
  (``150%``), and what Word saved (``null`` where dropped);
* ``strict``: the transitional twin with a paragraph added -- shaded ``pct15``, a run scaled
  ``150``, a group of two shapes (one a text box) -- saved by Word as a Strict document: the
  values Word writes for each, and the qualified names (``{namespace}local``) Word gives the
  group, its shapes and the text box's content.

    python crates/ooxml-oracle/word/probes/strict_drawings_probe.py   # writes crates/ooxml-oracle/word/observations/strict-drawings-word.json

Only the facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import json
import plistlib
import re
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402
from probe_paths import ORACLE  # noqa: E402

import oracle  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "strict-drawings-word.json"
TWINS = ORACLE / "tests" / "data" / "word-probes" / "make_strict_probe"
STRICT_FORMAT = "format strict open xmldocument"
#: The drawing every measure case rewrites.
BOX = "Text Box 3"
#: Per case, the text box's values written as universal measures: ``place: {attribute: value}``,
#: a place being the element (``posOffsetH``/``posOffsetV`` for the two offsets' text).
MEASURES = [
    {"off": {"x": "1in", "y": "-2.3pt"}, "simplePos": {"x": "10.05mm", "y": "3.333cm"},
     "effectExtent": {"l": "0.5mm", "t": "1.001in", "r": "12.33pt", "b": "-0.1cm"}},
    {"off": {"x": "0.00001in", "y": "2.54cm"}, "simplePos": {"x": "-1.5pt", "y": "0.03in"},
     "effectExtent": {"l": "25.4mm", "t": "6pc", "r": "1.5pi", "b": "-0.75pc"}},
    {"off": {"x": "1mm", "y": "-1in"}, "simplePos": {"x": "0.1in", "y": "1.27cm"},
     "effectExtent": {"l": "7.2mm", "t": "-3.25mm", "r": "8.99pt", "b": "0.15in"}},
    {"extent": {"cx": "2in", "cy": "0.5in"}, "ext": {"cx": "50.8mm", "cy": "12.7mm"}},
    {"extent": {"cx": "144.33pt", "cy": "1.27cm"}, "ext": {"cx": "12pc", "cy": "3.333cm"}},
    {"posOffsetH": {"": "3.5in"}, "posOffsetV": {"": "-0.5in"}},
    {"posOffsetH": {"": "10.05mm"}, "posOffsetV": {"": "-2.3pt"}},
    {"posOffsetH": {"": "1.001in"}, "posOffsetV": {"": "-0.1cm"}},
]
#: Per case, the text scales of runs added after the body's last paragraph.
SCALES = [
    ["150%", "66%", "600%", "0%", "100%"],
    ["33.5%", "1.5%"],
    ["-50%", "700%"],
]
#: Word's own Strict: one paragraph shaded, a run scaled, a group of two shapes.
WPS = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
WPG = "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
MADE = (
    '<w:p><w:pPr><w:shd w:val="pct15" w:color="auto" w:fill="FFFFFF"/></w:pPr>'
    '<w:r><w:rPr><w:w w:val="150"/></w:rPr><w:t>Scaled 150</w:t></w:r>'
    '<w:r><w:drawing><wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" '
    'relativeHeight="251661312" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">'
    '<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH>'
    '<wp:positionV relativeFrom="paragraph"><wp:posOffset>228600</wp:posOffset></wp:positionV>'
    '<wp:extent cx="1828800" cy="914400"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapNone/>'
    '<wp:docPr id="40" name="Group 40"/><wp:cNvGraphicFramePr/>'
    f'<a:graphic xmlns:a="{A}"><a:graphicData uri="{WPG}">'
    f'<wpg:wgp xmlns:wpg="{WPG}" xmlns:wps="{WPS}"><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/>'
    '<a:ext cx="1828800" cy="914400"/><a:chOff x="0" y="0"/><a:chExt cx="1828800" cy="914400"/></a:xfrm></wpg:grpSpPr>'
    '<wps:wsp><wps:cNvPr id="41" name="Shape 41"/><wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/>'
    '<a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr>'
    '<wps:txbx><w:txbxContent><w:p><w:r><w:t>In a group.</w:t></w:r></w:p></w:txbxContent></wps:txbx>'
    '<wps:bodyPr/></wps:wsp>'
    '<wps:wsp><wps:cNvPr id="42" name="Shape 42"/><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="914400" y="457200"/>'
    '<a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom></wps:spPr>'
    '<wps:bodyPr/></wps:wsp></wpg:wgp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p>'
)


def _rewritten(data: bytes, change) -> bytes:
    source = zipfile.ZipFile(io.BytesIO(data))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target:
        for item in source.infolist():
            content = source.read(item.filename)
            if item.filename == "word/document.xml":
                content = change(content.decode("utf-8")).encode("utf-8")
            target.writestr(item, content)
    return out.getvalue()


def _box(xml: str) -> tuple[int, int]:
    """Where the text box's (first) ``wp:anchor`` starts and ends in ``xml``."""
    named = xml.index(f'name="{BOX}"')
    start = xml.rindex("<wp:anchor", 0, named)
    return start, xml.index("</wp:anchor>", named) + len("</wp:anchor>")


def _element(anchor: str, place: str) -> re.Match | None:
    """The element ``place`` names in ``anchor``: its start tag, or for an offset its text."""
    if place in ("posOffsetH", "posOffsetV"):
        holder = "positionH" if place == "posOffsetH" else "positionV"
        return re.search(rf"<wp:{holder}\b[^>]*>\s*<wp:posOffset>([^<]*)</wp:posOffset>", anchor)
    prefix = "a" if place in ("off", "ext") else "wp"
    return re.search(rf"<{prefix}:{place}\b([^>]*)/>", anchor)


def _with_measures(case: dict) -> callable:
    def change(xml: str) -> str:
        start, end = _box(xml)
        anchor = xml[start:end]
        for place, values in case.items():
            found = _element(anchor, place)
            if found is None:
                raise SystemExit(f"{place} is not in the text box's anchor")
            if "" in values:
                replaced = found.group(0).replace(f">{found.group(1)}<", f">{values['']}<")
            else:
                replaced = found.group(0)
                for name, value in values.items():
                    replaced = re.sub(rf'\b{name}="[^"]*"', f'{name}="{value}"', replaced)
            anchor = anchor[:found.start()] + replaced + anchor[found.end():]
        return xml[:start] + anchor + xml[end:]
    return change


def _measured(xml: str, case: dict) -> dict:
    start, end = _box(xml)
    anchor = xml[start:end]
    saved = {}
    for place, values in case.items():
        found = _element(anchor, place)
        if "" in values:
            saved[place] = {"": found.group(1) if found else None}
        else:
            saved[place] = {name: (re.search(rf'\b{name}="([^"]*)"', found.group(1)).group(1)
                                   if found and re.search(rf'\b{name}="', found.group(1)) else None)
                            for name in values}
    return saved


def _with_scales(scales: list[str]) -> callable:
    added = "".join(f'<w:p><w:r><w:rPr><w:w w:val="{s}"/></w:rPr><w:t>Scale probe {k}</w:t></w:r></w:p>'
                    for k, s in enumerate(scales))

    def change(xml: str) -> str:
        at = xml.rindex("<w:sectPr")
        return xml[:at] + added + xml[at:]
    return change


def _scaled(xml: str, scales: list[str]) -> list[str | None]:
    out = []
    for k in range(len(scales)):
        run = re.search(r"<w:r(?:\s[^>]*)?>((?:(?!</w:r>).)*?)<w:t(?:\s[^>]*)?>Scale probe " + str(k) + "</w:t>",
                        xml, re.S)
        if run is None:
            raise SystemExit(f"scale {k}: its run is not in Word's document")
        value = re.search(r'<w:w w:val="([^"]*)"/>', run.group(1))
        out.append(value.group(1) if value else None)
    return out


def _qualified(xml: str) -> dict:
    """In Word's Strict document: the added paragraph's shading and scale, the group's
    coordinates and the qualified names of its parts."""
    root = ElementTree.fromstring(xml)
    for paragraph in root.iter():
        if paragraph.tag.endswith("}p") and any(t.text == "Scaled 150" for t in paragraph.iter() if t.tag.endswith("}t")):
            break
    else:
        raise SystemExit("the added paragraph is not in Word's Strict document")
    found: dict = {"names": {}, "values": {}}
    for element in paragraph.iter():
        local = element.tag.rsplit("}", 1)[-1]
        if local in ("wgp", "grpSpPr", "wsp", "spPr", "txbx", "txbxContent", "bodyPr", "anchor", "posOffset",
                     "shd", "w", "off", "ext", "chOff", "chExt"):
            found["names"].setdefault(local, sorted({*found["names"].get(local, []), element.tag}))
        if local == "shd":
            found["values"]["shd"] = {k.rsplit("}", 1)[-1]: v for k, v in element.attrib.items()}
        if local == "w" and element.tag.endswith("main}w"):
            found["values"]["w"] = {k.rsplit("}", 1)[-1]: v for k, v in element.attrib.items()}
        if local in ("off", "ext", "chOff", "chExt"):
            found["values"].setdefault(local, []).append(dict(element.attrib))
        if local == "posOffset":
            found["values"].setdefault("posOffset", []).append(element.text)
    return found


def main() -> None:
    twins = {name: (TWINS / name).read_bytes() for name in ("transitional.docx", "strict.docx")}
    found: dict = {"measures": [], "scales": [], "strict": {}}
    strict = oracle.word_script([f"save as d file name outputPath file format {STRICT_FORMAT}",
                                 "close d saving no", "quit saving no", "return"])
    with oracle.session() as word:
        for k, case in enumerate(MEASURES):
            entry: dict = {"written": case}
            for name, twin in twins.items():
                saved = word.resave(_rewritten(twin, _with_measures(case)), name=f"strict-drawings-{k}")
                if not saved:
                    entry[name] = {"outcome": saved.outcome}
                    continue
                xml = zipfile.ZipFile(saved.path).read("word/document.xml").decode("utf-8")
                entry[name] = _measured(xml, case)
            found["measures"].append(entry)
        for k, scales in enumerate(SCALES):
            entry = {"written": scales}
            for name, twin in twins.items():
                saved = word.resave(_rewritten(twin, _with_scales(scales)), name=f"strict-scales-{k}")
                if not saved:
                    entry[name] = {"outcome": saved.outcome}
                    continue
                xml = zipfile.ZipFile(saved.path).read("word/document.xml").decode("utf-8")
                entry[name] = _scaled(xml, scales)
            found["scales"].append(entry)

        def made(xml: str) -> str:
            at = xml.rindex("<w:sectPr")
            return xml[:at] + MADE + xml[at:]
        probe = _rewritten(twins["transitional.docx"], made)
        resaved = word.resave(probe, name="strict-drawings-made")
        saved = word.run_script(strict, probe, name="strict-drawings-made", tag="strict")
        found["strict"]["resaved"] = resaved.outcome
        if not saved:
            found["strict"]["outcome"] = saved.outcome
        else:
            found["strict"].update(_qualified(zipfile.ZipFile(saved.path).read("word/document.xml").decode("utf-8")))
    info = plistlib.loads((oracle.WORD_APP / "Contents" / "Info.plist").read_bytes())
    observed = {
        "_about": "DrawingML coordinates (a:off, a:ext, wp:extent, wp:effectExtent, wp:simplePos, wp:posOffset) "
                  "and a run's w:w written as universal measures and percentages in each strict-probe twin, and "
                  "what Word saved for each (EMU; a scale as a number; null where dropped); and what Word writes "
                  "for a shading, a scale and a group of shapes in a Strict document. Regenerate with "
                  "crates/ooxml-oracle/word/probes/strict_drawings_probe.py.",
        "word": f"Word {info.get('CFBundleShortVersionString')}",
        **found,
    }
    OBSERVATIONS.write_text(json.dumps(observed, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(OBSERVATIONS)


if __name__ == "__main__":
    main()
