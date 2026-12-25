#!/usr/bin/env python3
"""Which separators, date orders and month names does PowerPoint draw a chart's numbers with:
the computer's region, the chart's ``c:lang``, or the language a format code states
(``[$-413]``)?  Production round 78: a chart drawn for a Dutch reader showed ``2.3``.

Each case is a made-up chart in the frame ``chart_rules_probe`` uses, exported by PowerPoint
started once per region (``-AppleLocale``, ``-AppleLanguages`` for that run only) through the
oracle Session; its answer is the texts of the PDF, in drawing order.

    <a python with pypdfium2, numpy and PIL> crates/ooxml-oracle/powerpoint/probes/chart_locale_probe.py
"""

from __future__ import annotations

import json
import sys
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from chart_rules_probe import DECK, axes, bar, chart, geometry, labels, numbers, variant  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

OBSERVATION = "chart-locale-powerpoint-2026-12-24"
REGIONS = (("en_US", "en-US"), ("nl_NL", "nl-NL"), ("fr_FR", "fr-FR"))
VALUES = (("Alpha", (2.3, 1234.5, -0.25, 1234567.891), None),)
#: 2026-03-04, 2026-05-17, 2026-10-09 (a Wednesday, a Sunday, a Friday).
DAYS = (46085, 46159, 46304)


def values(fmt: str) -> str:
    return chart(bar(VALUES, label="default", fmt=fmt.replace("&", "&amp;")), deleted=1, legend=False)


def days(fmt: str) -> str:
    """A line over date categories written through ``fmt``."""
    quoted = fmt.replace('"', "&quot;")
    series = ('<c:ser><c:idx val="0"/><c:order val="0"/><c:marker><c:symbol val="none"/></c:marker>'
              f'<c:cat>{numbers("Sheet1!$A$2:$A$4", DAYS, quoted)}</c:cat>'
              f'<c:val>{numbers("Sheet1!$B$2:$B$4", (1, 2, 3))}</c:val><c:smooth val="0"/></c:ser>')
    both = axes(False).replace('<c:numFmt formatCode="General" sourceLinked="1"/>',
                               f'<c:numFmt formatCode="{quoted}" sourceLinked="1"/>', 1)
    both = both.replace('<c:auto val="1"/>', '<c:auto val="0"/>')      # each category its own label
    plot = (f'<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{series}<c:marker val="1"/>'
            f'<c:axId val="501"/><c:axId val="502"/></c:lineChart>{both}')
    return chart(plot, deleted=1, legend=False)


def percents() -> str:
    shown = labels(None).replace('<c:showVal val="1"/>', '<c:showVal val="0"/>').replace(
        '<c:showPercent val="0"/>', '<c:showPercent val="1"/>').replace(
        "<c:dLbls>", '<c:dLbls><c:numFmt formatCode="0.0%" sourceLinked="0"/>')
    cats = "".join(f'<c:pt idx="{i}"><c:v>{n}</c:v></c:pt>' for i, n in enumerate(("1.5 kg", "2.5 kg")))
    plot = ('<c:pieChart><c:varyColors val="1"/><c:ser><c:idx val="0"/><c:order val="0"/>' + shown +
            f'<c:cat><c:strRef><c:f>Sheet1!$A$2:$A$3</c:f><c:strCache><c:ptCount val="2"/>{cats}</c:strCache>'
            f'</c:strRef></c:cat><c:val>{numbers("Sheet1!$B$2:$B$3", (1, 2))}</c:val></c:ser>'
            '<c:firstSliceAng val="0"/></c:pieChart>')
    return chart(plot, deleted=1)


CASES = {
    "general": values("General"),
    "one-decimal": values("0.0"),
    "thousands": values("#,##0.00"),
    "percent": values("0.0%"),
    "scientific": values("0.0E+00"),
    "scaled": values('#,##0.0,"k"'),
    "thousands-409": values("[$-409]#,##0.00"),
    "thousands-413": values("[$-413]#,##0.00"),
    "euro-413": values("[$€-413] #,##0.00"),
    "lang-nl": values("#,##0.00").replace('<c:lang val="en-US"/>', '<c:lang val="nl-NL"/>'),
    "pie-percent-text-categories": percents(),
    "date-d-mmm-yy": days("d-mmm-yy"),
    "date-m/d/yyyy": days("m/d/yyyy"),
    "date-dd/mm/yyyy": days("dd/mm/yyyy"),
    "date-dddd-d-mmmm": days("dddd d mmmm yyyy"),
    "date-409": days("[$-409]d mmmm yyyy"),
    "date-413": days("[$-413]d mmmm yyyy"),
    "date-lang-nl": days("d mmmm yyyy").replace('<c:lang val="en-US"/>', '<c:lang val="nl-NL"/>'),
}


def main() -> int:
    original = DECK.read_bytes()
    read: dict[str, dict[str, list[str]]] = {name: {} for name in CASES}
    for region, language in REGIONS:
        with oracle.session() as ppt:
            ppt.launch(region, language)
            for name, part in CASES.items():
                pdf = None
                for _ in range(3):      # a call PowerPoint did not answer is tried again, in the same region
                    if not oracle.running():
                        ppt.launch(region, language)
                    # the region in the name: the Session keeps answers by the deck's content
                    pdf = ppt.export_pdf(variant(original, part, None),
                                         name=f"chart-locale-{region}-{name.replace('/', '')}")
                    if pdf:
                        break
                if not pdf:
                    print(region, name, pdf.outcome, pdf.detail)
                    return 1
                read[name][region] = [t[0] for t in geometry(pdf.path)["texts"] if t[0].strip()]
                print(region, name, read[name][region], flush=True)
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    (OBSERVATIONS / "chart-locale-powerpoint.json").write_text(json.dumps({
        "_about": __doc__.split("\n\n")[0] + " Generated by probes/chart_locale_probe.py.",
        "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "date": str(date.today()),
        "units": "each case's texts in the PDF, in drawing order, by region", "cases": read,
    }, indent=1, ensure_ascii=False) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
