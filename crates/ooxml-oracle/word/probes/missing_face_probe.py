#!/usr/bin/env python3
"""Which face Word draws a run with when the face the run names is not installed (lane
p5-w4, Phase 5 F1 cause 4), and whether a list's symbol bullet in a table cell is drawn.

Each case is one made-up document: a theme (minor and major Latin faces), document defaults,
a ``Normal`` style, a font table entry for the absent face (``w:family``, ``w:pitch``, with or
without ``w:panose1`` / ``w:sig``, ``w:altName``) and a paragraph whose run names a made-up
face no machine has (``Zorvane Quill``, ``Brennol Sans``...), in the body or in a table cell,
through ``w:ascii``/``w:hAnsi``, a character style, ``w:eastAsia`` (CJK text) or ``w:cs``
(Arabic text).  Word -- through ``oracle.py``'s machine-wide lock, launched in ``en_US`` --
exports each to PDF; pdfium names the font every character is drawn with.

Then each case is written again as a twin whose run names, as an installed face, the face
Word drew it with; where Word draws the twin's characters at the same places (to 0.01 pt)
the absent face was laid out as that face, line metrics and advances alike.

    python crates/ooxml-oracle/word/probes/missing_face_probe.py [case...]
    # writes crates/ooxml-oracle/word/observations/missing-face-word.json (only the cases
    # named measured again, the others kept)
    python crates/ooxml-oracle/word/probes/missing_face_probe.py --freeze
    # writes each case Word drew as its twin, and that twin (no Word), to
    # crates/ooxml-oracle/tests/data/word-probes/missing_face_probe/, which the layout's test
    # (tests/integration/word_observed/missing_face.rs) lays out
    python crates/ooxml-oracle/word/probes/missing_face_probe.py --windows <folder>
    # writes every case, and its twins in the faces Windows Word could choose, for the
    # Windows Word probe (word-missing-face.ps1 beside them); no Word here

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from dataclasses import dataclass, field, replace
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
from make_fixtures import DECL, NS, REL, W, WML, content_types, relationships  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "missing-face-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "missing_face_probe"
#: The faces a Windows Word twin names in the absent face's place.
WINDOWS_TWINS = ("Calibri", "Cambria", "Aptos", "Arial", "Times New Roman", "Courier New", "Segoe UI", "Georgia")
SAME = 0.01
LATIN = "Hamburgefonstiv HHHH iiii WWWW 0123"
CJK = "漢字かなカナ漢字"
ARABIC = "مرحبا بالعالم"
#: Made-up faces no machine has.
ABSENT = "Zorvane Quill"
ABSENT2 = "Brennol Sans"
ABSENT3 = "Tessaly Grotesk"

PANOSE = {"script": "03000400000000000000", "roman": "02020603050405020304", "swiss": "020B0604020202020204",
          "modern": "02070309020205020404", "decorative": "04020505050A02020702", "auto": "00000000000000000000"}
SIG = ('<w:sig w:usb0="00000003" w:usb1="10000000" w:usb2="00000000" w:usb3="00000000" w:csb0="00000001" '
       'w:csb1="00000000"/>')


@dataclass
class Entry:
    """A font table entry."""
    name: str
    family: str | None = "script"
    pitch: str | None = "variable"
    panose: bool = True
    sig: bool = True
    alt: str | None = None
    charset: str | None = "00"

    def xml(self) -> str:
        inner = f'<w:altName w:val="{self.alt}"/>' if self.alt else ""
        if self.panose and self.family:
            inner += f'<w:panose1 w:val="{PANOSE[self.family]}"/>'
        if self.charset:
            inner += f'<w:charset w:val="{self.charset}"/>'
        if self.family:
            inner += f'<w:family w:val="{self.family}"/>'
        if self.pitch:
            inner += f'<w:pitch w:val="{self.pitch}"/>'
        if self.sig:
            inner += SIG
        return f'<w:font w:name="{self.name}">{inner}</w:font>'


@dataclass
class Case:
    name: str
    #: The run's rFonts (inside ``<w:rFonts .../>``), or "" for none.
    run: str = f'w:ascii="{ABSENT}" w:hAnsi="{ABSENT}"'
    text: str = LATIN
    entries: list = field(default_factory=lambda: [Entry(ABSENT)])
    #: Document defaults' rFonts attributes.
    defaults: str = 'w:asciiTheme="minorHAnsi" w:eastAsiaTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi" w:cstheme="minorBidi"'
    theme_minor: str = "Calibri"
    theme_major: str = "Calibri Light"
    theme_cs: str = ""
    theme_ea: str = ""
    normal: str = ""            # Normal style's rFonts attributes
    pstyle: str = ""            # a paragraph style "Para"'s rFonts attributes (the paragraph uses it)
    cstyle: str = ""            # a character style "Chr"'s rFonts attributes (the run uses it)
    cell: bool = False
    bold: bool = False
    italic: bool = False
    rtl: bool = False
    bullet: bool = False        # the paragraph is a Symbol-bullet list item
    note: str = ""


def theme(case: Case) -> str:
    a = "http://schemas.openxmlformats.org/drawingml/2006/main"
    colours = "".join(f'<a:{n}><a:srgbClr val="{v}"/></a:{n}>' for n, v in (
        ("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "44546A"), ("lt2", "E7E6E6"), ("accent1", "4472C4"),
        ("accent2", "ED7D31"), ("accent3", "A5A5A5"), ("accent4", "FFC000"), ("accent5", "5B9BD5"),
        ("accent6", "70AD47"), ("hlink", "0563C1"), ("folHlink", "954F72")))
    fill = '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>'
    line = '<a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>'
    effect = "<a:effectStyle><a:effectLst/></a:effectStyle>"
    return (f'{DECL}<a:theme xmlns:a="{a}" name="Probe"><a:themeElements><a:clrScheme name="Probe">{colours}'
            '</a:clrScheme><a:fontScheme name="Probe">'
            f'<a:majorFont><a:latin typeface="{case.theme_major}"/><a:ea typeface="{case.theme_ea}"/>'
            f'<a:cs typeface="{case.theme_cs}"/></a:majorFont>'
            f'<a:minorFont><a:latin typeface="{case.theme_minor}"/><a:ea typeface="{case.theme_ea}"/>'
            f'<a:cs typeface="{case.theme_cs}"/></a:minorFont></a:fontScheme>'
            f'<a:fmtScheme name="Probe"><a:fillStyleLst>{fill * 3}</a:fillStyleLst><a:lnStyleLst>{line * 3}'
            f'</a:lnStyleLst><a:effectStyleLst>{effect * 3}</a:effectStyleLst><a:bgFillStyleLst>{fill * 3}'
            '</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>')


def styles(case: Case) -> str:
    normal = f'<w:rPr><w:rFonts {case.normal}/></w:rPr>' if case.normal else ""
    para = (f'<w:style w:type="paragraph" w:styleId="Para"><w:name w:val="Para"/><w:basedOn w:val="Normal"/>'
            f'<w:rPr><w:rFonts {case.pstyle}/></w:rPr></w:style>') if case.pstyle else ""
    char = (f'<w:style w:type="character" w:styleId="Chr"><w:name w:val="Chr"/>'
            f'<w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:rFonts {case.cstyle}/></w:rPr></w:style>'
            ) if case.cstyle else ""
    return (f'{DECL}<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr>'
            f'<w:rFonts {case.defaults}/><w:sz w:val="28"/><w:szCs w:val="28"/>'
            '<w:lang w:val="en-US" w:eastAsia="ja-JP" w:bidi="ar-SA"/></w:rPr></w:rPrDefault>'
            '<w:pPrDefault><w:pPr><w:spacing w:after="200" w:line="276" w:lineRule="auto"/></w:pPr>'
            '</w:pPrDefault></w:docDefaults>'
            f'<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/>'
            f'{normal}</w:style>'
            '<w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont">'
            '<w:name w:val="Default Paragraph Font"/><w:uiPriority w:val="1"/><w:semiHidden/></w:style>'
            '<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/>'
            '<w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/>'
            '<w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/>'
            '</w:tblCellMar></w:tblPr></w:style>'
            '<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/>'
            '<w:basedOn w:val="TableNormal"/><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr>'
            '<w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/>'
            '<w:left w:val="single" w:sz="4" w:space="0" w:color="auto"/>'
            '<w:bottom w:val="single" w:sz="4" w:space="0" w:color="auto"/>'
            '<w:right w:val="single" w:sz="4" w:space="0" w:color="auto"/>'
            '<w:insideH w:val="single" w:sz="4" w:space="0" w:color="auto"/>'
            '<w:insideV w:val="single" w:sz="4" w:space="0" w:color="auto"/></w:tblBorders></w:tblPr></w:style>'
            '<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/>'
            '<w:basedOn w:val="Normal"/><w:pPr><w:ind w:left="720"/><w:contextualSpacing/></w:pPr></w:style>'
            f'{para}{char}</w:styles>')


NUMBERING = (f'{DECL}<w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="0">'
             '<w:multiLevelType w:val="hybridMultilevel"/><w:lvl w:ilvl="0"><w:start w:val="1"/>'
             '<w:numFmt w:val="bullet"/><w:lvlText w:val=""/><w:lvlJc w:val="left"/>'
             '<w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr><w:rPr>'
             '<w:rFonts w:ascii="Symbol" w:hAnsi="Symbol" w:hint="default"/></w:rPr></w:lvl></w:abstractNum>'
             '<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>')

SECTION = ('<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" '
           'w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>')


def paragraph(case: Case, run_fonts: str | None = None) -> str:
    fonts = case.run if run_fonts is None else run_fonts
    rpr = ""
    if case.cstyle:
        rpr += '<w:rStyle w:val="Chr"/>'
    if fonts:
        rpr += f"<w:rFonts {fonts}/>"
    if case.bold:
        rpr += "<w:b/><w:bCs/>"
    if case.italic:
        rpr += "<w:i/><w:iCs/>"
    if case.rtl:
        rpr += "<w:rtl/>"
    ppr = ""
    if case.pstyle:
        ppr += '<w:pStyle w:val="Para"/>'
    if case.bullet:
        ppr += '<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>'
    if case.rtl:
        ppr += "<w:bidi/>"
    mark = f"<w:rPr>{rpr}</w:rPr>" if rpr and not case.cstyle else ""
    body = (f"<w:p><w:pPr>{ppr}{mark}</w:pPr><w:r><w:rPr>{rpr}</w:rPr>"
            f'<w:t xml:space="preserve">{case.text}</w:t></w:r></w:p>')
    # a second paragraph, the same: two lines' pitch to compare
    body = body * 2
    if case.cell:
        body = ('<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/>'
                '<w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid><w:gridCol w:w="6000"/></w:tblGrid><w:tr><w:tc>'
                f'<w:tcPr><w:tcW w:w="6000" w:type="dxa"/></w:tcPr>{body}</w:tc></w:tr></w:tbl><w:p/>')
    return body


def package(case: Case, run_fonts: str | None = None) -> bytes:
    fonts = "".join(e.xml() for e in case.entries)
    parts = {
        "[Content_Types].xml": content_types({
            "word/document.xml": WML + ".document.main+xml", "word/styles.xml": WML + ".styles+xml",
            "word/settings.xml": WML + ".settings+xml", "word/fontTable.xml": WML + ".fontTable+xml",
            "word/numbering.xml": WML + ".numbering+xml",
            "word/theme/theme1.xml": "application/vnd.openxmlformats-officedocument.theme+xml"}),
        "_rels/.rels": relationships([("rId1", REL + "officeDocument", "word/document.xml", False)]),
        "word/_rels/document.xml.rels": relationships([
            ("rId1", REL + "styles", "styles.xml", False), ("rId2", REL + "settings", "settings.xml", False),
            ("rId3", REL + "fontTable", "fontTable.xml", False), ("rId4", REL + "theme", "theme/theme1.xml", False),
            ("rId5", REL + "numbering", "numbering.xml", False)]),
        "word/document.xml": f"{DECL}<w:document {NS}><w:body>{paragraph(case, run_fonts)}{SECTION}</w:body></w:document>",
        "word/styles.xml": styles(case),
        "word/settings.xml": (f'{DECL}<w:settings xmlns:w="{W}"><w:defaultTabStop w:val="708"/><w:compat>'
                              '<w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" '
                              'w:val="15"/></w:compat></w:settings>'),
        "word/fontTable.xml": f'{DECL}<w:fonts xmlns:w="{W}">{fonts}</w:fonts>',
        "word/theme/theme1.xml": theme(case),
        "word/numbering.xml": NUMBERING,
    }
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for name, data in parts.items():
            archive.writestr(zipfile.ZipInfo(name, date_time=(2026, 12, 15, 12, 0, 0)), data)
    return buffer.getvalue()


def cases() -> list[Case]:
    out: list[Case] = []
    for fam in ("script", "roman", "swiss", "modern", "decorative", "auto"):
        out.append(Case(f"family_{fam}", entries=[Entry(ABSENT, family=fam)]))
        out.append(Case(f"family_{fam}_bare", entries=[Entry(ABSENT, family=fam, panose=False, sig=False)]))
    out += [
        Case("swiss_fixed", entries=[Entry(ABSENT, family="swiss", pitch="fixed")]),
        Case("modern_fixed", entries=[Entry(ABSENT, family="modern", pitch="fixed")]),
        Case("no_entry", entries=[]),
        Case("no_entry_sans_name", run=f'w:ascii="{ABSENT2}" w:hAnsi="{ABSENT2}"', entries=[]),
        Case("no_entry_mono_name", run='w:ascii="Tessaly Mono" w:hAnsi="Tessaly Mono"', entries=[]),
        Case("roman_fixed", entries=[Entry(ABSENT, family="roman", pitch="fixed")]),
        Case("roman_defaults_georgia", entries=[Entry(ABSENT, family="roman")],
             defaults='w:ascii="Georgia" w:hAnsi="Georgia" w:eastAsia="Georgia" w:cs="Georgia"'),
        Case("symbol_charset", entries=[Entry(ABSENT, family="auto", charset="02")]),
        Case("alt_installed", entries=[Entry(ABSENT, alt="Georgia")]),
        Case("alt_absent", entries=[Entry(ABSENT, alt=ABSENT2)]),
        Case("cell", cell=True),
        Case("cell_bullet", cell=True, bullet=True),
        Case("body_bullet", bullet=True),
        Case("bold", bold=True),
        Case("italic", italic=True),
        Case("defaults_georgia", defaults='w:ascii="Georgia" w:hAnsi="Georgia" w:eastAsia="Georgia" w:cs="Georgia"'),
        Case("defaults_courier", defaults='w:ascii="Courier New" w:hAnsi="Courier New" w:eastAsia="Courier New" w:cs="Courier New"'),
        Case("theme_cambria", theme_minor="Cambria"),
        Case("theme_cambria_roman", theme_minor="Cambria", entries=[Entry(ABSENT, family="roman")]),
        Case("normal_verdana", defaults='w:ascii="Georgia" w:hAnsi="Georgia"', normal='w:ascii="Verdana" w:hAnsi="Verdana"'),
        Case("pstyle_arial", pstyle='w:ascii="Arial" w:hAnsi="Arial"'),
        Case("cstyle_absent", run="", cstyle=f'w:ascii="{ABSENT}" w:hAnsi="{ABSENT}"', pstyle='w:ascii="Arial" w:hAnsi="Arial"'),
        Case("defaults_absent", defaults=f'w:ascii="{ABSENT2}" w:hAnsi="{ABSENT2}"',
             entries=[Entry(ABSENT), Entry(ABSENT2, family="swiss")]),
        Case("defaults_absent_only", run="", defaults=f'w:ascii="{ABSENT2}" w:hAnsi="{ABSENT2}"',
             entries=[Entry(ABSENT2, family="swiss")]),
        Case("defaults_absent_roman", run="", defaults=f'w:ascii="{ABSENT2}" w:hAnsi="{ABSENT2}"',
             entries=[Entry(ABSENT2, family="roman")]),
        Case("theme_absent", run="", theme_minor=ABSENT3, entries=[Entry(ABSENT3, family="swiss")]),
        Case("theme_absent_run_absent", theme_minor=ABSENT3, entries=[Entry(ABSENT), Entry(ABSENT3, family="swiss")]),
        Case("east_asian", run=f'w:eastAsia="{ABSENT}"', text=CJK),
        Case("east_asian_defaults_gothic", run=f'w:eastAsia="{ABSENT}"', text=CJK,
             defaults='w:asciiTheme="minorHAnsi" w:eastAsia="MS Gothic" w:hAnsiTheme="minorHAnsi" w:cstheme="minorBidi"'),
        Case("east_asian_latin_text", run=f'w:ascii="{ABSENT}" w:hAnsi="{ABSENT}" w:eastAsia="{ABSENT}"', text=CJK),
        Case("complex", run=f'w:cs="{ABSENT}"', text=ARABIC, rtl=True),
        Case("complex_theme_cs", run=f'w:cs="{ABSENT}"', text=ARABIC, rtl=True, theme_cs="Arial"),
        Case("complex_defaults_tahoma", run=f'w:cs="{ABSENT}"', text=ARABIC, rtl=True,
             defaults='w:asciiTheme="minorHAnsi" w:eastAsiaTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi" w:cs="Tahoma"'),
    ]
    return out


@dataclass
class Drawn:
    chars: list  # (char, x, y, font)


def drawn(pdf: Path) -> list[tuple[str, float, float, str]]:
    import ctypes
    import pypdfium2
    import pypdfium2.raw as raw
    out = []
    document = pypdfium2.PdfDocument(str(pdf))
    try:
        for page in document:
            text = page.get_textpage()
            for i in range(text.count_chars()):
                code = raw.FPDFText_GetUnicode(text.raw, i)
                if not code or chr(code).isspace():
                    continue
                x, y = ctypes.c_double(), ctypes.c_double()
                raw.FPDFText_GetCharOrigin(text.raw, i, ctypes.byref(x), ctypes.byref(y))
                buffer = ctypes.create_string_buffer(256)
                flags = ctypes.c_int()
                raw.FPDFText_GetFontInfo(text.raw, i, buffer, 256, ctypes.byref(flags))
                out.append((chr(code), round(x.value, 3), round(y.value, 3),
                            buffer.value.decode("latin-1").split("+", 1)[-1]))
    finally:
        document.close()
    return out


def faces(chars) -> dict[str, int]:
    out: dict[str, int] = {}
    for c in chars:
        out[c[3]] = out.get(c[3], 0) + 1
    return out


def same(a, b) -> bool:
    return len(a) == len(b) and all(x[0] == y[0] and abs(x[1] - y[1]) <= SAME and abs(x[2] - y[2]) <= SAME
                                    for x, y in zip(a, b))


#: PDF font names (PostScript) to the family a twin names.
FAMILIES = {"Calibri": "Calibri", "Calibri-Bold": "Calibri", "Calibri-Italic": "Calibri",
            "TimesNewRomanPSMT": "Times New Roman", "ArialMT": "Arial", "Georgia": "Georgia",
            "CourierNewPSMT": "Courier New", "Cambria": "Cambria", "Verdana": "Verdana",
            "Calibri-Light": "Calibri Light", "Helvetica": "Helvetica", "Tahoma": "Tahoma"}


def twin_fonts(case: Case, family: str) -> str:
    """The case's run fonts with the absent face replaced by ``family``."""
    return case.run.replace(ABSENT, family)


def freeze() -> int:
    """Each case Word drew as a twin, and the twin, as the layout's test reads them."""
    observed = json.loads(OBSERVATIONS.read_text())["cases"]
    FROZEN.mkdir(parents=True, exist_ok=True)
    for case in cases():
        row = observed.get(case.name, {})
        twin = row.get("twin")
        if case.bullet:
            (FROZEN / f"{case.name}-absent.docx").write_bytes(package(case))
        if not twin or not twin.get("same"):
            continue
        (FROZEN / f"{case.name}-absent.docx").write_bytes(package(case))
        (FROZEN / f"{case.name}-twin.docx").write_bytes(package(case, twin_fonts(case, twin["family"])))
    print("froze", FROZEN)
    return 0


def windows(folder: Path) -> int:
    """Every case, and where its run names the absent face a twin per face of
    :data:`WINDOWS_TWINS`, for the Windows Word probe."""
    folder.mkdir(parents=True, exist_ok=True)
    for case in cases():
        (folder / f"{case.name}.docx").write_bytes(package(case))
        if ABSENT in case.run:
            for face in WINDOWS_TWINS:
                key = face.replace(" ", "")
                (folder / f"{case.name}--twin-{key}.docx").write_bytes(package(case, twin_fonts(case, face)))
    print("wrote", folder)
    return 0


def main() -> int:
    if sys.argv[1:2] == ["--freeze"]:
        return freeze()
    if sys.argv[1:2] == ["--windows"]:
        return windows(Path(sys.argv[2]))
    previous = json.loads(OBSERVATIONS.read_text()) if OBSERVATIONS.exists() else {}
    result: dict = {"probe": "missing_face_probe.py", "absent": [ABSENT, ABSENT2, ABSENT3], "cases": {}}
    every = cases()
    only = set(sys.argv[1:])
    with oracle.session("en_US") as word:
        for case in every:
            if only and case.name not in only:
                if case.name in previous.get("cases", {}):
                    result["cases"][case.name] = previous["cases"][case.name]
                continue
            pdf = word.export_pdf(package(case), name=f"missing-face-{case.name}")
            if not pdf:
                result["cases"][case.name] = {"outcome": pdf.outcome, "detail": pdf.detail}
                print(case.name, pdf.outcome, pdf.detail, flush=True)
                continue
            chars = drawn(pdf.path)
            row = {"faces": faces(chars), "note": case.note}
            # the twin: the run names the face Word drew its text with
            text_faces = [c[3] for c in chars if c[0] in case.text and c[0] != ""]
            main_face = max(set(text_faces), key=text_faces.count) if text_faces else None
            family = FAMILIES.get(main_face or "")
            if family and ABSENT in case.run:
                twin = word.export_pdf(package(case, twin_fonts(case, family)), name=f"missing-face-{case.name}-twin")
                if twin:
                    row["twin"] = {"family": family, "same": same(chars, drawn(twin.path))}
            ys = sorted({c[2] for c in chars}, reverse=True)
            row["baselines"] = ys[:4]
            result["cases"][case.name] = row
            print(case.name, row, flush=True)
    OBSERVATIONS.write_text(json.dumps(result, indent=1, ensure_ascii=False) + "\n")
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
