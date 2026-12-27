#!/usr/bin/env python3
"""How does PowerPoint draw a dot chart that lies down, as `ooxml_chart::dots` writes it (round 80, lane hdot-b):
a hidden lying bar series that carries the categories, a scatter series a series of dots at each category's place,
the line to a dot as error bars, the places and the lines' ends as formulas beside the table in its workbook?

Every case (``SPECS``) is made-up data, six charts to a slide; each slide's window is captured at 100 % (the
reference), and the deck is saved by PowerPoint, to read which parts it keeps.

    python crates/ooxml-oracle/powerpoint/probes/chart_lying_dots_probe.py
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from datetime import date
from xml.sax.saxutils import escape

import chart_point_markers_probe as p
from chart_point_markers_probe import A, C, HEAD, NO_LINE, R, fill, line, marker, shape

NAME = "chart-lying-dots"
OBSERVATION = "chart-lying-dots-2026-12-27"
COL = "ABCDEFGHIJ"; ACC = ("4472C4", "ED7D31", "A5A5A5")
def sref(f, vals): return f'<c:strRef><c:f>{f}</c:f><c:strCache><c:ptCount val="{len(vals)}"/>' + "".join(f'<c:pt idx="{i}"><c:v>{escape(v)}</c:v></c:pt>' for i, v in enumerate(vals)) + '</c:strCache></c:strRef>'
def nref(f, vals): return f'<c:numRef><c:f>{f}</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{len(vals)}"/>' + "".join(f'<c:pt idx="{i}"><c:v>{v!r}</c:v></c:pt>' for i, v in enumerate(vals) if v is not None) + '</c:numCache></c:numRef>'
def tx(size=1000): return f'<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="{size}"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>'
def ax(tag, own, other, side, way="minMax", limits="", shown=True, crosses="autoZero", grid=False, tail="", ln=None, title=""):
    return (f'<c:{tag}><c:axId val="{own}"/><c:scaling><c:orientation val="{way}"/>{limits}</c:scaling><c:delete val="0"/><c:axPos val="{side}"/>'
            + (f'<c:majorGridlines>{shape(line("D9D9D9", 9525))}</c:majorGridlines>' if grid else "")
            + (f'<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" sz="1000"/><a:t>{title}</a:t></a:r></a:p></c:rich>'
               '</c:tx><c:overlay val="0"/></c:title>' if title else "")
            + f'<c:numFmt formatCode="General" sourceLinked="0"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="{"nextTo" if shown else "none"}"/>'
            f'{shape(ln or NO_LINE)}{tx()}<c:crossAx val="{other}"/><c:crosses val="{crosses}"/>{tail}</c:{tag}>')
def bars(way, plus=None, minus=None):
    body = '<c:errValType val="percentage"/><c:noEndCap val="1"/><c:val val="100"/>' if way == "minus" else f'<c:errValType val="cust"/><c:noEndCap val="1"/><c:plus>{plus}</c:plus>'
    return f'<c:errBars><c:errDir val="x"/><c:errBarType val="{way}"/>{body}{shape(line("A6A6A6", 19050))}</c:errBars>'
LAB = '<c:dLbls><c:numFmt formatCode="0.0" sourceLinked="0"/><c:spPr><a:noFill/></c:spPr>' + tx(900) + '<c:dLblPos val="r"/>' + "".join(f'<c:show{n} val="{int(n == "CatName")}"/>' for n in ("LegendKey", "Val", "CatName", "SerName", "Percent", "BubbleSize")) + '</c:dLbls>'
def build(names, data, connector=None, top=True, legend=True, labels=False, points="",
          titles=("", "")):
    n, k = len(names), len(data); last = n + 1
    rng = lambda c: f"Sheet1!${c}$2:${c}${last}"
    pos = [(i + .5) / n for i in range(n)]
    base = k + 2                                           # one empty column between
    P, L, W = COL[base], COL[base + 1], COL[base + 2]
    least = min((v for d in data for v in d if v is not None), default=0)
    lows = [min([d[i] for d in data if d[i] is not None], default=least) for i in range(n)]
    wide = [max([d[i] for d in data if d[i] is not None], default=lows[i]) - lows[i] for i in range(n)]
    cat = f'<c:cat>{sref(rng("A"), names)}</c:cat>'
    helper = 1 if connector == "range" else 0
    bar = (f'<c:barChart><c:barDir val="bar"/><c:grouping val="clustered"/><c:varyColors val="0"/><c:ser><c:idx val="100"/><c:order val="0"/><c:tx>{sref(f"Sheet1!${P}$1", ["Dot position"])}</c:tx>'
           f'{shape("<a:noFill/>", NO_LINE)}<c:invertIfNegative val="0"/>{cat}<c:val>{nref(rng(P), pos)}</c:val></c:ser><c:gapWidth val="100"/><c:axId val="1"/><c:axId val="2"/></c:barChart>')
    ys = f'<c:yVal>{nref(rng(P), pos)}</c:yVal><c:smooth val="0"/>'
    sc = '<c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/>'
    if helper:
        sc += (f'<c:ser><c:idx val="101"/><c:order val="1"/><c:tx>{sref(f"Sheet1!${L}$1", ["Line from"])}</c:tx>{shape(NO_LINE)}{marker("none")}'
               f'{bars("plus", nref(rng(W), wide))}<c:xVal>{nref(rng(L), lows)}</c:xVal>{ys}</c:ser>')
    for i, d in enumerate(data):
        c = COL[i + 1]
        sc += (f'<c:ser><c:idx val="{i}"/><c:order val="{i + 2}"/><c:tx>{sref(f"Sheet1!${c}$1", [f"Year {i + 1}"])}</c:tx>{shape(NO_LINE)}{marker("circle", 9, fill(ACC[i]), NO_LINE)}{points if i == 0 else ""}'
               f'{LAB if labels else ""}{bars("minus") if connector == "axis" else ""}<c:xVal>{nref(rng(c), d)}</c:xVal>{ys}</c:ser>')
    sc += '<c:axId val="3"/><c:axId val="4"/></c:scatterChart>'
    way = "maxMin" if top else "minMax"; far = "max" if top else "autoZero"
    axes = (ax("catAx", 1, 2, "l", way, crosses="min", ln=line("BFBFBF", 9525), title=titles[0]) + ax("valAx", 2, 1, "t", shown=False, tail='<c:crossBetween val="between"/>')
            + ax("valAx", 3, 4, "b", crosses=far, grid=True, title=titles[1], tail='<c:crossBetween val="midCat"/>')
            + ax("valAx", 4, 3, "r", way, '<c:max val="1"/><c:min val="0"/>', shown=False, crosses="max", tail='<c:crossBetween val="midCat"/>'))
    gone = "".join(f'<c:legendEntry><c:idx val="{i}"/><c:delete val="1"/></c:legendEntry>' for i in range(1 + helper))
    key = f'<c:legend><c:legendPos val="b"/>{gone}<c:overlay val="0"/>{tx()}</c:legend>' if legend else ""
    xml = (f'{HEAD}<c:chartSpace xmlns:c="{C}" xmlns:a="{A}" xmlns:r="{R}"><c:roundedCorners val="0"/><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/>{bar}{sc}{axes}</c:plotArea>{key}'
           f'<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart>{shape(fill("FFFFFF"))}<c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>')
    rows = [{0: None, **{i + 1: f"Year {i + 1}" for i in range(k)}, base: "Dot position", **({base + 1: "Line from", base + 2: "Line length"} if helper else {})}]
    for i in range(n):
        r, end = i + 2, COL[k]
        row = {0: names[i], **{j + 1: d[i] for j, d in enumerate(data)}, base: (f"(ROW()-ROW($A$2)+0.5)/ROWS($A$2:$A${last})", pos[i])}
        if helper: row |= {base + 1: (f"IF(COUNT(B{r}:{end}{r})=0,MIN($B$2:${end}${last}),MIN(B{r}:{end}{r}))", lows[i]), base + 2: (f"MAX(B{r}:{end}{r})-MIN(B{r}:{end}{r})", wide[i])}
        rows.append(row)
    return xml, book(rows)
def upright(connector: str, look: str = "A6A6A6"):
    """The same dots standing: a line plot of markers, its error bars or its high-low lines the connector."""
    data = D3[:2] if connector == "range" else D3[:1]
    own = "" if connector == "range" else bars("minus").replace('<c:errDir val="x"/>', "")
    sers = "".join(
        f'<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:v>Year {i + 1}</c:v></c:tx>{shape(NO_LINE)}'
        f'{marker("circle", 9, fill(ACC[i]), NO_LINE)}{own}<c:cat>{p.literal("strLit", T3)}</c:cat>'
        f'<c:val>{p.literal("numLit", d)}</c:val><c:smooth val="0"/></c:ser>' for i, d in enumerate(data))
    lines = f'<c:hiLowLines>{shape(line(look, 19050))}</c:hiLowLines>' if connector == "range" else ""
    axes = ax("catAx", 1, 2, "b", ln=line("BFBFBF", 9525)) + ax("valAx", 2, 1, "l", grid=True)
    return (f'{HEAD}<c:chartSpace xmlns:c="{C}" xmlns:a="{A}" xmlns:r="{R}"><c:roundedCorners val="0"/><c:chart>'
            f'<c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:lineChart><c:grouping val="standard"/>'
            f'<c:varyColors val="0"/>{sers}{lines}<c:marker val="1"/><c:axId val="1"/><c:axId val="2"/></c:lineChart>'
            f'{axes}</c:plotArea><c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart>{shape(fill("FFFFFF"))}'
            "</c:chartSpace>"), None


def book(rows):
    S = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"; body = ""
    for r, row in enumerate(rows, 1):
        body += f'<row r="{r}">'
        for c, v in sorted(row.items()):
            if v is None: continue
            at = f"{COL[c]}{r}"
            body += (f'<c r="{at}" t="inlineStr"><is><t>{escape(v)}</t></is></c>' if isinstance(v, str) else f'<c r="{at}"><f>{v[0]}</f><v>{v[1]!r}</v></c>' if isinstance(v, tuple) else f'<c r="{at}"><v>{v!r}</v></c>')
        body += "</row>"
    o = io.BytesIO(); T = "application/vnd.openxmlformats-officedocument.spreadsheetml"; PR = "http://schemas.openxmlformats.org/package/2006"
    with zipfile.ZipFile(o, "w", zipfile.ZIP_DEFLATED) as z:
        for name, data in {
            "[Content_Types].xml": f'<Types xmlns="{PR}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="{T}.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="{T}.worksheet+xml"/></Types>',
            "_rels/.rels": f'<Relationships xmlns="{PR}/relationships"><Relationship Id="rId1" Type="{R}/officeDocument" Target="xl/workbook.xml"/></Relationships>',
            "xl/workbook.xml": f'<workbook xmlns="{S}" xmlns:r="{R}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>',
            "xl/_rels/workbook.xml.rels": f'<Relationships xmlns="{PR}/relationships"><Relationship Id="rId1" Type="{R}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
            "xl/worksheets/sheet1.xml": f'<worksheet xmlns="{S}"><sheetData>{body}</sheetData></worksheet>'}.items():
            z.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), HEAD + data)
    return o.getvalue()
def deck():
    made = {k: upright(**v) if k.startswith("upright") else build(**v) for k, v in SPECS.items()}
    p.CASES = {k: v[0] for k, v in made.items()}
    with zipfile.ZipFile(io.BytesIO(p.deck())) as z: parts = {n: z.read(n) for n in z.namelist()}
    for i, (_, wb) in enumerate(made.values(), 1):
        if wb is None:
            continue
        parts[f"ppt/embeddings/book{i}.xlsx"] = wb
        parts[f"ppt/charts/_rels/chart{i}.xml.rels"] = f'{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/package" Target="../embeddings/book{i}.xlsx"/></Relationships>'.encode()
    t = parts["[Content_Types].xml"].decode()
    if 'Extension="xlsx"' not in t: t = re.sub(r"(<Types[^>]*>)", r'\1<Default Extension="xlsx" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"/>', t, count=1)
    parts["[Content_Types].xml"] = t.encode(); o = io.BytesIO()
    with zipfile.ZipFile(o, "w", zipfile.ZIP_DEFLATED) as z:
        for n, d in parts.items(): z.writestr(zipfile.ZipInfo(n, (2026, 1, 1, 0, 0, 0)), d)
    return o.getvalue()
T3 = ["North", "South", "West"]; T12 = [f"Region {i + 1}" for i in range(12)]
LONG = ["Customer satisfaction with service", "Net promoter score", "Employee engagement in the northern offices", "Cost", "Delivery on time"]
D3 = [[12.5, 9.0, 4.0], [8.0, 11.0, 6.5], [10.0, 7.5, 5.0]]
D12 = [[float((i * 7 + s * 3) % 11 + 2) for i in range(12)] for s in range(3)]
SPECS = {
 "one-axis": dict(names=T3, data=D3[:1], connector="axis"), "three-range": dict(names=T3, data=D3, connector="range"), "three-axis": dict(names=T3, data=D3, connector="axis"),
 "twelve-one": dict(names=T12, data=D12[:1]), "twelve-range": dict(names=T12, data=D12, connector="range"), "twelve-axis": dict(names=T12, data=D12[:1], connector="axis", labels=True),
 "negative-axis": dict(names=LONG[3:] + T3, data=[[5.0, 3.0, -2.0, -4.0, 1.0]], connector="axis"), "missing-range": dict(names=T3 + ["East"], data=[[None, 9.0, 4.0, None], [8.0, None, -3.0, None], [10.0, 7.5, 5.0, None]], connector="range"),
 "bottom-up": dict(names=T3, data=D3, connector="range", top=False), "long-range": dict(names=LONG, data=[[9.0, 7.0, 5.5, 3.0, 1.0], [6.0, 8.0, 2.5, 5.0, 4.0]], connector="range"),
 "one-coloured": dict(names=T3, data=D3[:1], points=p.point(1, marker("circle", 9, fill("DA291C"), NO_LINE)) ), "no-legend": dict(names=T3, data=D3[:1], legend=False, labels=True, connector="axis"),
 "one-category": dict(names=T3[:1], data=[[4.0], [9.0]], connector="range"), "blank-category": dict(names=T3, data=[[92.0, None, 95.0], [97.0, None, 91.0]], connector="range"),
 "blank-series": dict(names=T3, data=[[None] * 3, [3.0, 5.0, 2.0]], connector="axis"), "all-blank": dict(names=T3, data=[[None] * 3], connector="axis"),
 "upright-axis": dict(connector="axis"), "upright-range": dict(connector="range"),
 "titled": dict(names=T3, data=D3[:2], connector="range", titles=("Region", "Points")),
}

ANSWER = {
    "legend": "its entries count the bars first, then the scatter's series in their order: with entries 0 (the carrier) "
              "and 1 (the range line's) deleted, only the dots' series show",
    "places": "a dot stands in the middle of its category's band, either way the categories run",
    "values_axis": "the scatter's own x axis, below: its scale is the dots' and the lines'; the bars' own, hidden, counts "
                   "for nothing",
    "names": "at the left whatever the values, the category axis crossing at min",
    "blank": "no dot and no line; the range line runs between the dots there are",
    "all_blank": "a category without values, one category, and a chart without values are drawn",
    "titles": "the shown axes' titles: beside the names, turned, and under the numbers, over the legend",
    "upright": "error bars from the axis, or high-low lines, under the markers",
    "edit_data": "a value changed in the workbook Edit Data opens moves its line and the axis on the slide within 20 s, "
                 "the workbook still open; the deck saved holds the new numbers (one chart, 2026-12-27, the change made by "
                 "a script in Excel; a column chart beside it the same)",
    "saved": "PowerPoint keeps every part, formula and name",
}


def main() -> int:
    data, shots = deck(), []
    with p.oracle.session() as ppt:
        ppt.launch()
        for number in range(1, len(p.slides()) + 1):
            shot = ppt.capture_window(p.SHOW, data, name=NAME, args=[str(number)])
            if not shot:
                print(number, shot.outcome, shot.detail)
                return 1
            shots.append(shot.path)
            print(number, shot.path, flush=True)
        saved = ppt.save_as(data, name=NAME)
        if not saved:
            print(saved.outcome, saved.detail)
            return 1
    with zipfile.ZipFile(saved.path) as kept:
        charts = [kept.read(n).decode() for n in kept.namelist() if re.match(r"ppt/charts/chart[^/]*\.xml$", n)]
    version = __import__("plistlib").loads(p.APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": " ".join(__doc__.split("\n\n")[0].split()) + " Generated by probes/chart_lying_dots_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "date": date.today().isoformat(),
           "answer": ANSWER, "cases": list(SPECS), "captures": [s.name for s in shots],
           "saved": {"charts": len(charts), "carriers": sum(">Dot position<" in c for c in charts),
                     "lines": sum(">Line from<" in c for c in charts)}}
    where = sys.argv[1] if len(sys.argv) > 1 else p.OBSERVATIONS / f"{NAME}.json"
    with open(where, "w", encoding="utf-8") as made:
        made.write(json.dumps(out, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
