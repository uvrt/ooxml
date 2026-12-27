#!/usr/bin/env python3
"""Does Word write the names along a chart's axis as PowerPoint does where they do not fit
(``powerpoint/observations/chart-crowded-names.json``)?

``CASES`` are charts of ``powerpoint/probes/chart_crowded_names_probe.py``, each alone on a page of
a made-up document, six pages a document. Word exports each document as PDF, read as that probe
reads PowerPoint's; the first page was captured on screen and agrees with it.
``crates/ooxml-chart/src/layout/names_tests.rs`` lays every case out and compares.

    python crates/ooxml-oracle/word/probes/word_crowded_names_probe.py
    # writes crates/ooxml-oracle/word/observations/chart-crowded-names-word.json
"""

from __future__ import annotations

import io
import json
import plistlib
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402
from probe_paths import ROOT  # noqa: E402

import oracle  # noqa: E402  (Word's)
from word_combined_charts_probe import WP, A, C, R, W  # noqa: E402
from word_contrast_probe import SHOW  # noqa: E402

NAME = "chart-crowded-names-word"
CASES = ("Aptos-12", "Arial-12", "Arial-30", "team-300-160", "cutw90-180", "sidel-250",
         "skip-16-100", "Arial-9", "cutw45-180", "Arial-long", "tall-420-100", "rl-90",
         "rl0", "teamb-300-160", "n7-9", "n7-5", "line-on-long", "Arial-6",
         "negative-side", "legendr-side", "shown-a", "numbers-180", "over-long", "value-rot-45")
MARGIN, A_PAGE = 36, 6
#: The cases ``ooxml-chart`` puts elsewhere than Word: its names are the same.
STANDS_OFF = {"negative-side": "Word stands lying bars' names at the axis, as PowerPoint does; ours at the plot's left"}


def powerpoints():
    """PowerPoint's probe of these charts (it reads PDFs, which a machine without Office cannot)."""
    if "chart_crowded_names_probe" not in sys.modules:
        sys.path.append(str(ROOT / "crates/ooxml-oracle/powerpoint/probes"))
        word = sys.modules.pop("oracle")
        import chart_crowded_names_probe  # noqa: F401  (imports PowerPoint's own ``oracle``)

        sys.modules["oracle"] = word
    return sys.modules["chart_crowded_names_probe"]


def document(charts: list[dict]) -> bytes:
    """``charts.docx`` with a page for each of ``charts``, six at most."""
    names, out = powerpoints(), io.BytesIO()
    with (zipfile.ZipFile(ROOT / "crates/ooxml-oracle/fixtures/generated/charts/charts.docx") as source,
          zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target):
        rels, body, parts = source.read("word/_rels/document.xml.rels").decode(), "", {}
        for k, case in enumerate(charts, 1):
            spec = names.SPEC | case
            link = next(r for r in re.findall(r"<Relationship [^>]*>", rels) if f"charts/chart{k}.xml" in r)
            rid = re.search(r'\bId="([^"]*)"', link).group(1)
            page = "<w:pageBreakBefore/>" if k > 1 else ""
            body += (f'<w:p><w:pPr>{page}<w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/></w:pPr>'
                     f'<w:r><w:drawing><wp:inline xmlns:wp="{WP}"><wp:extent cx="{round(spec["w"] * 12700)}" '
                     f'cy="{round(spec["h"] * 12700)}"/><wp:docPr id="{k}" name="Chart {k}"/><a:graphic xmlns:a="{A}">'
                     f'<a:graphicData uri="{C}"><c:chart xmlns:c="{C}" xmlns:r="{R}" r:id="{rid}"/></a:graphicData>'
                     "</a:graphic></wp:inline></w:drawing></w:r></w:p>")
            parts[f"word/charts/chart{k}.xml"] = names.chart(case)
        parts["word/document.xml"] = (
            f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}"><w:body>{body}'
            f'<w:sectPr><w:pgSz w:w="12000" w:h="10800"/><w:pgMar w:top="{MARGIN * 20}" w:right="{MARGIN * 20}" '
            f'w:bottom="{MARGIN * 20}" w:left="{MARGIN * 20}" w:header="360" w:footer="360" w:gutter="0"/></w:sectPr>'
            "</w:body></w:document>")
        for item in source.infolist():
            target.writestr(item.filename, parts.get(item.filename) or source.read(item.filename))
    return out.getvalue()


def main() -> int:
    names = powerpoints()
    every = names.cases()
    found: dict[str, dict] = {}
    captured = None
    with oracle.session() as word:
        for start in range(0, len(CASES), A_PAGE):
            group = CASES[start:start + A_PAGE]
            data = document([every[name] for name in group])
            made = word.export_pdf(data, name=f"{NAME}-{start}")
            if not made:
                print(start, made.outcome, made.detail)
                return 1
            for page, name in enumerate(group):
                spec = names.SPEC | every[name]
                found |= names.read(made.path, [(name, MARGIN, MARGIN, spec["w"], spec["h"])], every, page)
            if captured is None:
                captured = word.capture_window(SHOW, data, name=NAME)
                print(captured.outcome, captured.detail, captured.path)
    version = plistlib.loads(Path("/Applications/Microsoft Word.app/Contents/Info.plist").read_bytes())
    head = {"_about": " ".join(__doc__.split("\n\n")[0].split()) + f" Generated by probes/{Path(__file__).name}.",
            "observation": names.OBSERVATION, "word": version["CFBundleShortVersionString"], "platform": "macOS",
            "date": date.today().isoformat(), "capture": captured.path.name if captured else None, "spec": names.SPEC, "stands_off": STANDS_OFF}
    (probe_paths.OBSERVATIONS / f"{NAME}.json").write_text(names.written(head, found))
    print(len(found), "cases")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
