"""The made-up documents of lane ph4-wf's Word probes (contrast C1, overflow F1, alignment A1:
``probes/word_{contrast,overflow,alignment}_probe.py``): a package of the given body on an A4
page with 72 pt margins, Normal's styles (docx-agent's ``tools/make_fixtures.py``), and the
pieces the probes put in it -- paragraphs, tables, text boxes and floating rectangles.

Must not: import pytest or docx-agent's library (it only writes package bytes).
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[4] / "python" / "docx-agent" / "tools"))

from make_fixtures import DECL, NS, REL, W, WML, content_types, relationships, styles  # noqa: E402

#: The drawing namespaces the text boxes and rectangles use, beside ``make_fixtures.NS``.
DRAWING_NS = ('xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" '
              'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
              'xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" '
              'xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"')
WPS_URI = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
#: The page: A4, 72 pt margins (the text column is 451.3 pt wide, from x 72 pt).
SECTION = ('<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" '
           'w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>')
EMU = 12700
#: The text column's width in pt (A4 less two 72 pt margins): a shaded paragraph's width.
COLUMN = 451.3


def package(body: str, *, background: str | None = None, display_background: bool = False, mode: int = 15) -> bytes:
    """The document of ``body``; ``background`` (RRGGBB) the page colour (``w:background``),
    ``display_background`` writing ``w:displayBackgroundShape`` in the settings as Word does
    when a page colour is set through its menu; ``mode`` the compatibility mode."""
    shown = "<w:displayBackgroundShape/>" if display_background else ""
    settings = (f'{DECL}<w:settings xmlns:w="{W}">{shown}<w:defaultTabStop w:val="708"/><w:compat>'
                '<w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" '
                f'w:val="{mode}"/></w:compat></w:settings>')
    page = f'<w:background w:color="{background}"/>' if background else ""
    parts = {
        "[Content_Types].xml": content_types({"word/document.xml": WML + ".document.main+xml",
                                              "word/styles.xml": WML + ".styles+xml",
                                              "word/settings.xml": WML + ".settings+xml"}),
        "_rels/.rels": relationships([("rId1", REL + "officeDocument", "word/document.xml", False)]),
        "word/_rels/document.xml.rels": relationships([("rId1", REL + "styles", "styles.xml", False),
                                                       ("rId2", REL + "settings", "settings.xml", False)]),
        "word/document.xml": (f"{DECL}<w:document {NS} {DRAWING_NS}>{page}<w:body>{body}{SECTION}"
                              "</w:body></w:document>"),
        "word/styles.xml": styles(),
        "word/settings.xml": settings,
    }
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for name, data in parts.items():
            archive.writestr(zipfile.ZipInfo(name, date_time=(2026, 12, 6, 12, 0, 0)), data)
    return buffer.getvalue()


def para(text: str, ppr: str = "", rpr: str = "") -> str:
    """A paragraph of one run."""
    run = f'<w:r><w:rPr>{rpr}</w:rPr><w:t xml:space="preserve">{text}</w:t></w:r>' if text else ""
    return f"<w:p><w:pPr>{ppr}</w:pPr>{run}</w:p>"


def shd(fill: str) -> str:
    """Clear shading of ``fill`` (RRGGBB), as Word writes it."""
    return f'<w:shd w:val="clear" w:color="auto" w:fill="{fill}"/>'


def table(rows: list[list[str]], widths: list[int], *, tblpr: str = "", trpr: str = "",
          tcpr: str = "") -> str:
    """A table of ``rows`` (each cell's body XML), columns ``widths`` twips wide."""
    grid = "".join(f'<w:gridCol w:w="{w}"/>' for w in widths)
    body = "".join(
        f"<w:tr><w:trPr>{trpr}</w:trPr>" + "".join(
            f'<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/>{tcpr}</w:tcPr>{cell}</w:tc>'
            for w, cell in zip(widths, row)) + "</w:tr>"
        for row in rows)
    return (f'<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/>{tblpr}'
            f'<w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{body}</w:tbl>')


def shape(number: int, width: float, height: float, *, fill: str | None = None, text: str = "",
          autofit: bool = False, inset: float = 7.2, anchor: str | None = None) -> str:
    """A rectangle (a text box when ``text``, the XML of its paragraphs) ``width`` x ``height``
    pt, filled ``fill`` or not; ``autofit`` growing it to its text (``a:spAutoFit``).  Inline,
    or floating in front of the text at ``anchor`` = ``(x, y)`` pt from the page's margins."""
    cx, cy, ins = round(width * EMU), round(height * EMU), round(inset * EMU)
    paint = f'<a:solidFill><a:srgbClr val="{fill}"/></a:solidFill>' if fill else "<a:noFill/>"
    story = f"<wps:txbx><w:txbxContent>{text}</w:txbxContent></wps:txbx>" if text else ""
    fit = "<a:spAutoFit/>" if autofit else "<a:noAutofit/>"
    graphic = (
        f'<a:graphic><a:graphicData uri="{WPS_URI}"><wps:wsp><wps:cNvSpPr/><wps:spPr>'
        f'<a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>'
        f'<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{paint}<a:ln><a:noFill/></a:ln></wps:spPr>{story}'
        f'<wps:bodyPr rot="0" vert="horz" wrap="square" lIns="{ins}" tIns="{ins}" rIns="{ins}" bIns="{ins}" '
        f'anchor="t" anchorCtr="0" upright="1">{fit}</wps:bodyPr></wps:wsp></a:graphicData></a:graphic>')
    name = f'<wp:docPr id="{number}" name="Shape {number}"/>'
    if anchor is None:
        frame = (f'<wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/>'
                 f'<wp:effectExtent l="0" t="0" r="0" b="0"/>{name}<wp:cNvGraphicFramePr/>{graphic}</wp:inline>')
    else:
        x, y = (round(v * EMU) for v in anchor)
        frame = (f'<wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="{number + 10}" '
                 f'behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/>'
                 f'<wp:positionH relativeFrom="margin"><wp:posOffset>{x}</wp:posOffset></wp:positionH>'
                 f'<wp:positionV relativeFrom="margin"><wp:posOffset>{y}</wp:posOffset></wp:positionV>'
                 f'<wp:extent cx="{cx}" cy="{cy}"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapNone/>'
                 f'{name}<wp:cNvGraphicFramePr/>{graphic}</wp:anchor>')
    return f"<w:r><w:drawing>{frame}</w:drawing></w:r>"


def vml_box(width: float, height: float, text: str, *, fit: bool) -> str:
    """A VML text box ``width`` x ``height`` pt (Word 2003's), ``fit`` its
    ``mso-fit-shape-to-text``."""
    grow = ";mso-fit-shape-to-text:t" if fit else ""
    return (f'<w:r><w:pict><v:rect style="width:{width}pt;height:{height}pt{grow}" filled="f" stroked="t">'
            f'<v:textbox><w:txbxContent>{text}</w:txbxContent></v:textbox></v:rect></w:pict></w:r>')


def compact_json(value, indent: str = "") -> str:
    """``value`` as JSON, keys sorted, each value of up to 150 characters on one line (a case's
    reading, a list of edges): the observations stay short to read and to review."""
    flat = json.dumps(value, sort_keys=True)
    if len(flat) <= 150 or not isinstance(value, (dict, list)) or not value:
        return flat
    inner = indent + " "
    if isinstance(value, dict):
        items = [f"{inner}{json.dumps(k)}: {compact_json(v, inner)}" for k, v in sorted(value.items())]
        return "{\n" + ",\n".join(items) + "\n" + indent + "}"
    return "[\n" + ",\n".join(inner + compact_json(v, inner) for v in value) + "\n" + indent + "]"
