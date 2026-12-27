#!/usr/bin/env python3
"""How does PowerPoint write a chart's numbers: its data labels, its value axes and a scatter's or
a bubble chart's, as ``General`` and through format codes with commas?

Label cases are bars lying one under another, each point's label with a format of its own; axis
cases are a column chart and a scatter whose axes have the same limits and step (or automatic
ones).  The texts are read off the PDF of PowerPoint started in en_US (``--show`` captures the
window of a few of them to be read by eye).

    <a python with pypdfium2, numpy and PIL> crates/ooxml-oracle/powerpoint/probes/chart_numbers_probe.py

writes crates/ooxml-oracle/powerpoint/observations/chart-numbers.json.
"""

from __future__ import annotations

import json
import plistlib
import sys
from datetime import date
from pathlib import Path
from xml.sax.saxutils import quoteattr

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
sys.path.append(str(HERE.parents[1] / "excel" / "probes"))

import oracle  # noqa: E402
from chart_rules_probe import DECK, SHOW, chart, geometry, strings, variant  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

from number_commas_probe import CODES, GENERAL, GENERAL_MORE  # noqa: E402  (its ``oracle`` is this one: cases only)

VALUES = (0, 0.5, 1234.5678, -1234.5678, 1234567.891)
#: Codes a chart is not asked: fractions (Excel's cells were measured with those).
ASKED = tuple(code for code in CODES if "/" not in code)
ROWS = 24
#: ``GENERAL``'s values before those too long for one line through ``0,.0``.
LONGEST = 15
#: Axis limits and step (None: automatic, from the data's maximum).
STEPS = {
    "tenths": (0, 1, 0.1), "thirds": (0, 1, 1 / 3), "three-tenths": (0, 0.9, 0.3), "through-zero": (-1, 1, 0.2),
    "through-zero-fine": (-0.3, 0.3, 0.1), "long-step": (0, 6172.839, 1234.5678), "long-step-millions": (0, 3703703.673, 1234567.891),
    "long-start": (0.123456789012, 0.523456789012, 0.1), "start-millions": (1000000, 1000001, 0.25),
    "start-hundred-thousand": (100000.123456, 100000.123461, 0.000001), "small": (0, 0.0001, 0.000025), "smaller": (0, 1e-5, 2e-6),
    "e-9": (0, 1e-9, 2e-10), "e-10": (0, 1.2e-10, 3e-11), "e10": (0, 5e10, 1.25e10), "e11": (0, 2.5e11, 5e10), "e11-long": (0, 493827156048, 123456789012),
    "e15": (0, 5e15, 1e15), "e20": (0, 5e20, 1.25e20), "sevenths": (0, 1, 1 / 7), "negative-thirds": (-2, 0, 2 / 3),
    "nine-digits": (0, 750000000, 125000000), "ten-digits": (0, 5000000000, 1250000000), "negative-nine-digits": (-750000000, 0, 125000000),
    "negative-eight-digits": (-75000000.5, 0, 12500000.25), "e-7": (0, 6e-7, 1e-7), "e-7-half": (0, 1e-6, 2.5e-7), "e-8": (0, 6e-8, 1e-8),
    "long-small": (0, 0.0000617284, 0.0000123456789), "long-smaller": (0, 0.00000617284, 0.00000123456789), "long-e-4": (0, 0.0061728, 0.00123456789),
    "negative-long": (-617.28395, 0, 123.456789), "negative-small": (-0.0005, 0, 0.000123456789), "negative-e11": (-5e11, 0, 1.23456789e11),
    "negative-e-9": (-5e-9, 0, 1.23456789e-9), "e100": (0, 5e100, 1.23456789e100), "nines": (0, 2.9999999997, 0.9999999999),
    "long-e-3": (0, 0.0617283945, 0.0123456789), "near-e-4": (0, 0.0009998, 0.00033326), "negative-e-7": (-6e-7, 0, 1e-7), "negative-e-6": (-6e-6, 0, 1.5e-6),
    "short-e-5": (0, 0.0000492, 0.0000123), "short-e-6": (0, 0.00000492, 0.00000123), "ten-to-nine": (999999998, 1000000001, 1),
}
AUTOMATIC = (0.3, 0.00035, 7e-6, 12.7, 1234567, 8.8e12, 1e-12, 98765432101)
#: Dates, times and fractions, and a value a cell shows ``####`` for.
OTHERS = ((46085.5, "yyyy-mm-dd"), (46085.5, "d-mmm-yy"), (46085.5, "m/d/yyyy"), (46085.5, "h:mm"), (46085.5, "[h]:mm"), (46085.5, "mmm yyyy"),
          (-1, "yyyy-mm-dd"), (0, "yyyy-mm-dd"), (0.5, "h:mm AM/PM"), (0.5, "# ?/?"), (1234.5678, "# ?/?"), (1234567.891, "?/8"), (3e6, "yyyy-mm-dd"),
          (5, "General;;"), (-5, "0;;"), (-0.001, "0.0"), (0.001, "#"), (-0.001, "General;General"))
#: What a cell pads, fills or colours, conditions, languages and text sections.
ACCOUNTING = '_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)'
DRESSED = (*((v, ACCOUNTING) for v in (1234.5, -1234.5, 0)), (1234.5, "0.0_)"), (12, "0* "), (12, "$* 0"), (12, '"a"* "b"0'), (12, "*-0"), (12, "0*x"),
           (12, "[Red]0.0;[Blue]-0.0"), (-12, "[Red]0.0;[Blue]-0.0"), (12, "[Color10]0"), (12, "[>=100]0;0.0"), (150, "[>=100]0;0.0"),
           (-150, "[<0]0.0;0"), (12, '0;-0;0;"t:"@'), (12, '"t:"@'), (12, "@@"), (1234.5, "[$\u20ac-413] #,##0.00"), (1234.5, "[$-409]#,##0.0"),
           (1234.5, "[$USD] 0.0"), (-1234.5, ACCOUNTING.replace("$", "")), (12, "0\\ x"), (12, "?0.0?"))
#: Axis codes of a chart stacked to 100 %, and whether they follow the values' code.
SHARES = (("General", 0), ("General", 1), ("0%", 0), ("0%", 1), ("0.0%", 0), ("0.0", 0), ("0,.0", 0), ("#,##0", 1))
#: A logarithmic axis' ends and codes.
LOGS = {"small": (1e-6, 1e3, "General"), "large": (1, 1e13, "General"), "tiny": (1e-11, 1e-7, "General"), "commas": (1, 1e7, "#,##0,.0"),
        "thousands": (1, 1e5, "#,##0")}
#: Codes of an axis from 0 to 5000 in steps of 1250.
AXIS_CODES = ("0,.0", '#,##0,.0"k"', "0,.00", "#,##0,", "0.0,", "0,.", "0%,", '0"k",', "0,.0E+00", "0,.0;(0,.0)", "#,.#", "General", "@", "General\"k\"",
              "0.0000000000", "General;-General", "yyyy-mm-dd", "h:mm", "# ?/?")
#: Formats of a bar chart's numbers as its names, a point each.
NAME_CODES = ("0,.0", '#,##0,.0"k"', "0,,.00", "0.0,", "0%,", "0,E+00", "0\"k\",.0", "#,.#", "@", "General\"k\"", "0,\"k\".0", "0.00")
SCATTER_X = (0.1 + 0.2, 1 / 3, 1234.5678, 1234567.891, 123456789012, 0.00001234, -98765.4321, 1e-10)
SCATTER_Y = (1.23456789012, 2.3333333333333335, 3.00000000001, 4.5, 5.1, 6.000001, 7.123456, 8.987654321)


def numbers(values, code: str = "General") -> str:
    given = "".join(f'<c:pt idx="{i}"><c:v>{v!r}</c:v></c:pt>' for i, v in enumerate(values))
    return f'<c:numLit><c:formatCode>{quoteattr(code)[1:-1]}</c:formatCode><c:ptCount val="{len(values)}"/>{given}</c:numLit>'


def text(size: int = 700) -> str:
    return (f'<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="{size}"/></a:pPr><a:endParaRPr lang="en-US"/>'
            "</a:p></c:txPr>")


def number_format(code: str, linked: int = 0) -> str:
    return f'<c:numFmt formatCode={quoteattr(code)} sourceLinked="{linked}"/>'


def shown(*what: str) -> str:
    return "".join(f'<c:show{n} val="{int(n in what)}"/>'
                   for n in ("LegendKey", "Val", "CatName", "SerName", "Percent", "BubbleSize"))


def axis(kind: str, own: int, other: int, side: str, limits=None, code: str = "General", delete: int = 0,
         linked: int = 0, way: str = "minMax") -> str:
    low, high, step = limits or (None, None, None)
    ends = (f'<c:max val="{high!r}"/>' if high is not None else "") + (f'<c:min val="{low!r}"/>' if low is not None else "")
    return (f'<c:{kind}><c:axId val="{own}"/><c:scaling><c:orientation val="{way}"/>{ends}</c:scaling>'
            f'<c:delete val="{delete}"/><c:axPos val="{side}"/>{number_format(code, linked)}<c:majorTickMark val="out"/>'
            f'<c:minorTickMark val="none"/><c:tickLblPos val="low"/>{text()}<c:crossAx val="{other}"/>'
            f'<c:crosses val="autoZero"/>{f"""<c:majorUnit val="{step!r}"/>""" if step else ""}</c:{kind}>')


def labelled(rows: list[tuple[float, str]], one: str | None = None, linked: bool = False) -> str:
    """Bars lying, a row each: the point's value through its own code (``one``: the series')."""
    values = [v for v, _ in rows]
    own = "" if one else "".join(
        f'<c:dLbl><c:idx val="{i}"/>{number_format(code)}<c:dLblPos val="inBase"/>{shown("Val")}</c:dLbl>'
        for i, (_, code) in enumerate(rows))
    wide = number_format(one or "General", int(linked))
    series = (f'<c:ser><c:idx val="0"/><c:order val="0"/><c:dLbls>{own}{wide}{text()}<c:dLblPos val="inBase"/>{shown("Val")}</c:dLbls>'
              f'<c:cat>{strings("Sheet1!$A$2", [f"r{i:02}" for i in range(len(rows))])}</c:cat>'
              f'<c:val>{numbers(values, one if linked and one else "General")}</c:val></c:ser>')
    return chart(f'<c:barChart><c:barDir val="bar"/><c:grouping val="clustered"/><c:varyColors val="0"/>{series}'
                 '<c:gapWidth val="50"/><c:axId val="501"/><c:axId val="502"/></c:barChart>'
                 + axis("catAx", 501, 502, "l", way="maxMin") + axis("valAx", 502, 501, "b", delete=1),
                 deleted=1, legend=False)


def named(rows: list[tuple[float, str]]) -> str:
    """Bars lying whose names are numbers, each through its own code; their labels are the names."""
    given = "".join(f'<c:pt idx="{i}" formatCode={quoteattr(code)}><c:v>{v!r}</c:v></c:pt>' for i, (v, code) in enumerate(rows))
    names = (f'<c:numRef><c:f>Sheet1!$A$2:$A${len(rows) + 1}</c:f><c:numCache><c:formatCode>General</c:formatCode>'
             f'<c:ptCount val="{len(rows)}"/>{given}</c:numCache></c:numRef>')
    series = (f'<c:ser><c:idx val="0"/><c:order val="0"/><c:dLbls>{text()}<c:dLblPos val="inBase"/>{shown("CatName")}</c:dLbls>'
              f"<c:cat>{names}</c:cat><c:val>{numbers([1] * len(rows))}</c:val></c:ser>")
    return chart(f'<c:barChart><c:barDir val="bar"/><c:grouping val="clustered"/><c:varyColors val="0"/>{series}'
                 '<c:gapWidth val="50"/><c:axId val="501"/><c:axId val="502"/></c:barChart>'
                 + axis("catAx", 501, 502, "l", way="maxMin", linked=1).replace("</c:catAx>", '<c:auto val="0"/></c:catAx>')
                 + axis("valAx", 502, 501, "b", delete=1), deleted=1, legend=False)


def columns(limits, code: str = "General", top: float = 1.0) -> str:
    series = (f'<c:ser><c:idx val="0"/><c:order val="0"/><c:cat>{strings("Sheet1!$A$2", ("a", "b"))}</c:cat>'
              f'<c:val>{numbers((top, top / 2))}</c:val></c:ser>')
    return chart(f'<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>{series}'
                 '<c:axId val="501"/><c:axId val="502"/></c:barChart>' + axis("catAx", 501, 502, "b", delete=1)
                 + axis("valAx", 502, 501, "l", limits, code), deleted=1, legend=False)


def scattered(limits, code: str = "General", top: float = 1.0) -> str:
    series = (f'<c:ser><c:idx val="0"/><c:order val="0"/><c:xVal>{numbers((top, top / 2))}</c:xVal>'
              f'<c:yVal>{numbers((top / 2, top))}</c:yVal><c:smooth val="0"/></c:ser>')
    return chart('<c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/>' + series
                 + '<c:axId val="501"/><c:axId val="502"/></c:scatterChart>' + axis("valAx", 501, 502, "b", limits, code)
                 + axis("valAx", 502, 501, "l", limits, code), deleted=1, legend=False)


def shares(code: str, linked: int, values: str = "General") -> str:
    """Columns stacked to 100 %."""
    made = "".join(f'<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:cat>{strings("Sheet1!$A$2", ("a", "b"))}</c:cat>'
                   f'<c:val>{numbers(v, values)}</c:val></c:ser>' for i, v in enumerate(((1, 2), (3, 1))))
    return chart('<c:barChart><c:barDir val="col"/><c:grouping val="percentStacked"/><c:varyColors val="0"/>' + made
                 + '<c:overlap val="100"/><c:axId val="501"/><c:axId val="502"/></c:barChart>' + axis("catAx", 501, 502, "b", delete=1)
                 + axis("valAx", 502, 501, "l", None, code, linked=linked), deleted=1, legend=False)


def logarithmic(low: float, high: float, code: str) -> str:
    return columns((low, high, None), code, high).replace("<c:scaling>", '<c:scaling><c:logBase val="10"/>', 2).replace(
        '<c:scaling><c:logBase val="10"/>', "<c:scaling>", 1).replace("<c:crosses val=\"autoZero\"/>", '<c:crosses val="min"/>')


def radar(limits, code: str) -> str:
    series = (f'<c:ser><c:idx val="0"/><c:order val="0"/><c:cat>{strings("Sheet1!$A$2", ("a", "b", "c"))}</c:cat>'
              f'<c:val>{numbers([limits[1]] * 3)}</c:val></c:ser>')
    return chart(f'<c:radarChart><c:radarStyle val="marker"/><c:varyColors val="0"/>{series}<c:axId val="501"/><c:axId val="502"/>'
                 "</c:radarChart>" + axis("catAx", 501, 502, "b", delete=1)
                 + axis("valAx", 502, 501, "l", limits, code).replace('tickLblPos val="low"', 'tickLblPos val="nextTo"'), deleted=1, legend=False)


def points(kind: str, code: str) -> str:
    """A scatter's or a bubble chart's labels: x and y, or the size."""
    bubble = kind == "bubble"
    x, y = ((1, 2, 3, 4, 5, 6, 7, 8), tuple(range(1, 9))) if bubble else (SCATTER_X, SCATTER_Y)
    sizes = f"<c:bubbleSize>{numbers([abs(v) for v in SCATTER_X])}</c:bubbleSize>" if bubble else "<c:smooth val=\"0\"/>"
    labels = (f'<c:dLbls>{number_format(code)}{text()}<c:dLblPos val="r"/>'
              f'{shown("BubbleSize") if bubble else shown("Val", "CatName")}<c:separator>|</c:separator></c:dLbls>')
    series = (f'<c:ser><c:idx val="0"/><c:order val="0"/>{labels}<c:xVal>{numbers(x)}</c:xVal><c:yVal>{numbers(y)}</c:yVal>'
              f'{sizes}</c:ser>')
    head = "" if bubble else '<c:scatterStyle val="lineMarker"/>'
    return chart(f'<c:{kind}Chart>{head}<c:varyColors val="0"/>{series}<c:axId val="501"/><c:axId val="502"/></c:{kind}Chart>'
                 + axis("valAx", 501, 502, "b", delete=1) + axis("valAx", 502, 501, "l", (0, 9, 1), delete=1),
                 deleted=1, legend=False)


def label_cases() -> list[tuple[float, str]]:
    return [(v, "General") for v in GENERAL] + [(v, c) for c in ASKED for v in VALUES] + [(v, "General") for v in GENERAL_MORE] + list(OTHERS) + list(DRESSED)


def charts() -> dict[str, str]:
    rows = label_cases()
    out = {f"labels-{n}": labelled(rows[n:n + ROWS]) for n in range(0, len(rows), ROWS)}
    some = [(v, "") for v in GENERAL[:LONGEST]]
    out["series-General"] = labelled(some, "General")
    out["series-linked-General"] = labelled(some, "General", linked=True)
    out["series-0,.0"] = labelled(some, "0,.0")
    out["series-linked-0,.0"] = labelled(some, "0,.0", linked=True)
    out["names-General"] = named([(v, "General") for v in GENERAL[:ROWS]])
    out["names-General-rest"] = named([(v, "General") for v in GENERAL[ROWS:]])
    out["names-codes"] = named([(v, code) for code in NAME_CODES for v in (1234.5678, -1234567.891)])
    for size in (500, 1600):
        for name in ("sevenths", "e11-long"):
            out[f"size-{size}-{name}"] = columns(STEPS[name], top=STEPS[name][1]).replace('sz="700"', f'sz="{size}"')
    for kind, made in (("columns", columns), ("scatter", scattered)):
        out |= {f"{kind}-{name}": made(limits, top=limits[1] or limits[1] - limits[0]) for name, limits in STEPS.items()}
        out |= {f"{kind}-automatic-{top!r}": made(None, top=top) for top in AUTOMATIC}
        out |= {f"{kind}-code-{code}": made((0, 5000, 1250), code, 5000) for code in AXIS_CODES}
    out |= {f"shares-{code}-{linked}": shares(code, linked) for code, linked in SHARES}
    out |= {f"shares-values-{code}": shares("General", 1, code) for code in ("0%", "0.00", "#,##0")}
    out |= {f"log-{name}": logarithmic(*asked) for name, asked in LOGS.items()}
    out |= {f"radar-{name}": radar(STEPS[name], "General") for name in ("sevenths", "ten-digits")}
    out["radar-code-0,.0"] = radar((0, 5000, 1250), "0,.0")
    for kind in ("scatter", "bubble"):
        out |= {f"{kind}-labels-{code}": points(kind, code) for code in ("General", "0,.0", "#,##0,.00")}
    return out


def texts(pdf: Path) -> list[list]:
    """The chart's texts, the objects of one text joined: [text, left, middle]."""
    found = [t for t in geometry(pdf)["texts"] if t[0].strip() and "CONTRACT" not in t[0] and "LAYOUT" not in t[0]]
    rows: list[list] = []
    for t in sorted(found, key=lambda t: t[3]):
        _, _, _, x, y, w, h = t
        middle = y + h / 2
        for row in rows:
            if abs(row[2] - middle) < 4.5 and -1.5 < x - row[3] < 2.6:
                row[0] += t[0].strip("\r\n")
                row[3] = max(row[3], x + w)
                row[2] = row[2] if h < 3 else middle
                break
        else:
            rows.append([t[0].strip("\r\n"), x, middle, x + w])
    return [[r[0].strip(), round(r[1], 1), round(r[2], 1)] for r in rows]


def below(found: list[list]) -> list[str]:
    """Texts by where they stand, from the slide's bottom up."""
    return [t for t, _, _ in sorted(found, key=lambda t: -t[2])]


def answer(name: str, found: list[list]) -> dict:
    """A chart's numbers in the order of its values: ``shown``, and ``across`` where a scatter's x axis has
    others than its y axis, ``labels`` where a chart's labels name its bars otherwise than its axis."""
    if name.startswith(("labels-", "series-")):
        rows = sorted((t for t in found if t[1] < 100 and t[0].startswith("r")), key=lambda t: t[2])
        rest = [t for t in found if t not in rows]
        return {"shown": [" ".join(t for t, x, y in sorted(rest, key=lambda t: t[1]) if abs(y - row[2]) < 5) for row in rows]}
    if name.startswith("names-"):
        rows: dict[int, list] = {}
        for t in sorted(found, key=lambda t: t[2]):
            near = next((y for y in rows if abs(y - t[2]) < 5), None)
            rows.setdefault(t[2] if near is None else near, []).append(t)
        pairs = [[t for t, _, _ in sorted(row, key=lambda t: t[1])] for row in rows.values()]
        names, labels = [p[0] for p in pairs], [p[-1] for p in pairs]
        return {"shown": names} if names == labels else {"shown": names, "labels": labels}
    if name.startswith("bubble-labels"):
        return {"shown": below(found)}
    if name.startswith("scatter-") and not name.startswith("scatter-labels"):
        last = max(t[2] for t in found)
        across = [t for t, _, _ in sorted((t for t in found if last - t[2] < 3), key=lambda t: t[1])]
        up = below([t for t in found if last - t[2] >= 3])
        return {"shown": up} if across == up else {"shown": up, "across": across}
    return {"shown": below(found)}


def stated(name: str) -> dict:
    """What a chart asks: a label case's values and codes, an axis' limits and code."""
    rows, kind = label_cases(), name.split("-")[0]
    rest = name[len(kind) + 1:]
    if kind == "labels":
        return {"rows": rows[int(rest):int(rest) + ROWS]}
    if kind == "series":
        return {"rows": [(v, rest.removeprefix("linked-")) for v in GENERAL[:LONGEST]]}
    if kind == "names":
        return {"rows": {"General": [(v, "General") for v in GENERAL[:ROWS]], "General-rest": [(v, "General") for v in GENERAL[ROWS:]],
                         "codes": [(v, code) for code in NAME_CODES for v in (1234.5678, -1234567.891)]}[rest]}
    if kind == "shares":
        return {"code": "General", "linked": 1, "values": rest.removeprefix("values-")} if rest.startswith("values-") else {
            "code": rest[:-2], "linked": int(rest[-1])}
    if kind == "log":
        return {"limits": LOGS[rest][:2], "code": LOGS[rest][2]}
    if rest.startswith("labels-"):
        return {"code": rest.removeprefix("labels-"), "points": SCATTER_X if kind == "bubble" else list(zip(SCATTER_X, SCATTER_Y))}
    if rest.startswith("automatic-"):
        return {"code": "General", "largest": float(rest.removeprefix("automatic-"))}
    if rest.startswith("code-"):
        return {"code": rest.removeprefix("code-"), "limits": (0, 5000, 1250)}
    return {"code": "General", "limits": STEPS[rest.split("-", 1)[1] if kind == "size" else rest]}


def main(argv: list[str]) -> int:
    original = DECK.read_bytes()
    made = charts()
    read: dict[str, dict] = {}
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        if "--show" in argv:
            for name in ("labels-0", "labels-24", "columns-through-zero", "scatter-thirds", "columns-negative-long", "columns-e11-long"):
                print(name, ppt.capture_window(SHOW, variant(original, made[name], None), name=f"chart-numbers-{name}").path)
            return 0
        for name, part in made.items():
            pdf = None
            for _ in range(3):
                if not oracle.running():
                    ppt.launch("en_US", "en-US")
                pdf = ppt.export_pdf(variant(original, part, None), name="chart-numbers")
                if pdf:
                    break
            if not pdf:
                print(name, pdf.outcome, pdf.detail)
                return 1
            read[name] = stated(name) | answer(name, texts(pdf.path))
            print(name, read[name]["shown"], flush=True)
    version = plistlib.loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": " ".join(__doc__.split("\n\n")[0].split()) + f" Generated by probes/{Path(__file__).name}.",
           "observation": f"chart-numbers-{date.today()}", "powerpoint": version, "platform": "macOS",
           "date": str(date.today()), "locale": "en_US", "charts": read}
    text = json.dumps(out, ensure_ascii=False).replace('"charts": {', '"charts": {\n ').replace("}, \"", "},\n \"")
    (OBSERVATIONS / "chart-numbers.json").write_text(text + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
