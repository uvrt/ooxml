#!/usr/bin/env python3
"""What PowerPoint shows for a picture too large to decode whole (Phase 4 R3, item 1, decode
budgets, decision picture-budgets-2026-12-04): ooxml-raster charges each picture against a
budget read from its header (64 Mpx a picture, 128 Mpx a slide; a side over 65,535 or over
1 Gpx refused) and draws one over budget from fewer pixels, or leaves one refused out (its
outline kept). Does PowerPoint draw these pictures, a placeholder, or nothing?

One deck a case, each one slide with one picture (a red 6 pt outline, 480 x 270 pt at 240,
135 pt) whose pixels are one colour the case owns, so the screen says whether its pixels were
drawn:

* ``png-1gpx``: a solid PNG of 33,000 x 33,000 (1.089 Gpx; a few MB compressed);
* ``png-side``: a PNG of 70,000 x 100 (a side over 65,535);
* ``jpeg-96mpx``: a baseline JPEG of 12,000 x 8,000;
* ``jpeg-96mpx-progressive``: the same, progressive;
* ``gif-72mpx``: a GIF of 9,000 x 8,000;
* ``webp-72mpx``: a WebP of 9,000 x 8,000;
* ``png-bomb``: a PNG whose header says 65,535 x 65,535, its body cut off after a few bytes;
* ``png-corrupt``: a PNG whose header says 400 x 300, its body cut off the same way (bad data,
  not a large picture);
* ``absent``: the picture's relationship names a media part the package does not hold.

``--write DIR`` only writes the case decks to ``DIR`` (``picture-budgets-<case>.pptx``), for the
Windows check (``windows/picture_budgets_probe.ps1``). ``--locale en_US`` starts PowerPoint in that region and language for the run (the placeholder's
text is PowerPoint's own words), its cases kept apart (``<case>@en_US``).

Each deck is opened in a PowerPoint of its own (the session quits it after each case, so a
case's memory is its own), shown at 100 % (``capture_window``, within 120 s) and exported to
PDF. Readings per case: whether it opened, the share of the picture's frame (inset 12 px, inside
the outline) that is the case's colour on screen and in the PDF, the outline's red seen, and
PowerPoint's peak resident memory (``ps``, sampled every 0.5 s). The captures are kept in the
oracle's folder (``capture``); what a placeholder looks like is written by hand under
``looks`` after viewing them. Writes ``observations/picture-budgets.json``.

    python crates/ooxml-oracle/powerpoint/probes/picture_budgets_probe.py [CASE...]

Needs Pillow, NumPy and pypdfium2 in the Python running it.
"""

from __future__ import annotations

import io
import json
import struct
import subprocess
import sys
import threading
import time
import zlib
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
import text_probe as tp  # noqa: E402
from placeholder_probe import APP, NS, OBSERVATIONS, SAMPLE, tree  # noqa: E402

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

EMU = 12700
#: The decision this probe answers.
DECISION = "picture-budgets-2026-12-04"
#: The picture's frame on the slide, in points: left, top, width, height.
FRAME = (240, 135, 480, 270)
#: Case -> (media extension, content type, colour).
CASES = {
    "png-1gpx": ("png", "image/png", (0, 160, 0)),
    "png-side": ("png", "image/png", (0, 0, 200)),
    "jpeg-96mpx": ("jpeg", "image/jpeg", (230, 140, 0)),
    "jpeg-96mpx-progressive": ("jpeg", "image/jpeg", (150, 0, 150)),
    "gif-72mpx": ("gif", "image/gif", (0, 150, 150)),
    "webp-72mpx": ("webp", "image/webp", (120, 80, 20)),
    "png-bomb": ("png", "image/png", (0, 160, 0)),
    "png-corrupt": ("png", "image/png", (0, 160, 0)),
    "absent": ("png", "image/png", (0, 160, 0)),
}


def chunk(kind: bytes, data: bytes) -> bytes:
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def solid_png(width: int, height: int, colour: tuple[int, int, int]) -> bytes:
    """An RGB PNG of one colour, its rows streamed through zlib (never held whole)."""
    head = chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
    row = b"\0" + bytes(colour) * width
    packer = zlib.compressobj(9)
    parts = [packer.compress(row) for _ in range(height)]
    parts.append(packer.flush())
    return b"\x89PNG\r\n\x1a\n" + head + chunk(b"IDAT", b"".join(parts)) + chunk(b"IEND", b"")


def bomb_png(width: int = 65_535, height: int = 65_535) -> bytes:
    """A PNG whose header says ``width`` x ``height`` RGBA and whose body is cut off."""
    head = chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
    return b"\x89PNG\r\n\x1a\n" + head + struct.pack(">I", 1 << 20) + b"IDAT" + zlib.compress(b"\0" * 4096)[:40]


def pillow(fmt: str, size: tuple[int, int], colour: tuple[int, int, int], **options) -> bytes:
    out = io.BytesIO()
    Image.new("RGB", size, colour).save(out, fmt, **options)
    return out.getvalue()


def media(case: str) -> bytes:
    colour = CASES[case][2]
    if case == "png-1gpx":
        return solid_png(33_000, 33_000, colour)
    if case == "png-side":
        return solid_png(70_000, 100, colour)
    if case == "png-bomb":
        return bomb_png()
    if case in ("png-corrupt", "absent"):
        return bomb_png(400, 300)
    if case.startswith("jpeg"):
        return pillow("JPEG", (12_000, 8_000), colour, quality=85, progressive=case.endswith("progressive"))
    if case.startswith("gif"):
        return pillow("GIF", (9_000, 8_000), colour)
    return pillow("WEBP", (9_000, 8_000), colour, quality=60)


def deck(case: str, data: bytes) -> bytes:
    ext, content_type, _ = CASES[case]
    x, y, w, h = FRAME
    shape = (f'<p:pic><p:nvPicPr><p:cNvPr id="2" name="{case}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/>'
             '</p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/>'
             f'</a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="{x * EMU}" y="{y * EMU}"/>'
             f'<a:ext cx="{w * EMU}" cy="{h * EMU}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>'
             '<a:ln w="76200"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln></p:spPr></p:pic>')
    slide = (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld>{tree(shape)}</p:cSld>"
             '<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')
    rels = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
            'slideLayout" Target="../slideLayouts/slideLayout2.xml"/>'
            '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
            f'image" Target="../media/{case}.{ext}"/></Relationships>')
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            body = src.read(item.filename)
            if item.filename == "[Content_Types].xml" and f'Extension="{ext}"'.encode() not in body:
                body = body.replace(b"<Default ", f'<Default Extension="{ext}" ContentType="{content_type}"/>'
                                    f'<Default '.encode(), 1)
            body = {"ppt/slides/slide1.xml": slide.encode(),
                    "ppt/slides/_rels/slide1.xml.rels": rels.encode()}.get(item.filename, body)
            dst.writestr(item, body)
        if case == "absent":
            return out_of(dst, out)
        dst.writestr(f"ppt/media/{case}.{ext}", data, zipfile.ZIP_STORED if ext in ("jpeg", "webp", "gif")
                     else zipfile.ZIP_DEFLATED)
    return out.getvalue()


def out_of(dst: zipfile.ZipFile, out: io.BytesIO) -> bytes:
    dst.close()
    return out.getvalue()


class PeakMemory:
    """PowerPoint's largest resident size while it runs, read with ``ps`` every 0.5 s."""

    def __init__(self) -> None:
        self.peak_kib = 0
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._watch, daemon=True)

    def _watch(self) -> None:
        while not self._stop.wait(0.5):
            found = subprocess.run(["pgrep", "-x", "Microsoft PowerPoint"], capture_output=True, text=True)
            for pid in found.stdout.split():
                rss = subprocess.run(["ps", "-o", "rss=", "-p", pid], capture_output=True, text=True).stdout
                if rss.strip().isdigit():
                    self.peak_kib = max(self.peak_kib, int(rss))

    def __enter__(self) -> "PeakMemory":
        self._thread.start()
        return self

    def __exit__(self, *_exc) -> None:
        self._stop.set()
        self._thread.join()


def shares(image: np.ndarray, box: tuple[int, int, int, int], colour: tuple[int, int, int]) -> dict:
    """Within ``box`` (pixels: left, top, right, bottom) the share of pixels near ``colour``,
    white, and anything else."""
    left, top, right, bottom = box
    cut = image[top:bottom, left:right, :3].astype(np.int32)
    # the screen's colour management moves a colour by up to about 60 a channel
    near = lambda c: (np.abs(cut - np.array(c)).max(axis=2) <= 64)  # noqa: E731
    total = cut.shape[0] * cut.shape[1] or 1
    picture, white = float(near(colour).sum()) / total, float(near((255, 255, 255)).sum()) / total
    return {"picture": round(picture, 3), "white": round(white, 3), "other": round(1 - picture - white, 3)}


def slide_box(image: np.ndarray) -> tuple[int, int, float] | None:
    """The slide on screen, found by the red outline: its left, top and pixels a point."""
    red = (image[..., 0] > 200) & (image[..., 1] < 60) & (image[..., 2] < 60)
    red[:, : image.shape[1] * 3 // 10] = False  # the slide pane's thumbnails
    ys, xs = np.nonzero(red)
    if len(xs) == 0:
        return None
    # the outline is 6 pt wide, centred on the frame's edge
    scale = (xs.max() - xs.min()) / (FRAME[2] + 6)
    return int(xs.min() + 3 * scale - FRAME[0] * scale), int(ys.min() + 3 * scale - FRAME[1] * scale), scale


def inside(left: int, top: int, scale: float, inset: float = 12) -> tuple[int, int, int, int]:
    x, y, w, h = FRAME
    return (round(left + (x * scale) + inset), round(top + (y * scale) + inset),
            round(left + (x + w) * scale - inset), round(top + (y + h) * scale - inset))


def pdf_page(path: Path) -> np.ndarray:
    import pypdfium2 as pdfium

    page = pdfium.PdfDocument(str(path))[0]
    return np.asarray(page.render(scale=1).to_pil().convert("RGB"))


#: The repository's root (``crates/ooxml-oracle/powerpoint/probes`` is four folders down).
ROOT = HERE.parents[3]


def told(detail: str | None) -> str:
    """An outcome's detail as recorded: paths in the repository relative to its root, any other
    path under the home folder from ``~``, cut to 300 characters (no machine's paths kept)."""
    text = (detail or "").replace(f"{ROOT}/", "").replace(str(Path.home()), "~")
    return text[:300]


def run(case: str, locale: str | None) -> dict:
    data = media(case)
    pptx = deck(case, data)
    tag = f"{case}@{locale}" if locale else case
    row: dict = {"media_bytes": len(data), "colour": list(CASES[case][2])}
    started = time.monotonic()
    with PeakMemory() as memory, oracle.session() as ppt:
        if locale:
            ppt.launch(locale, locale.replace("_", "-"))
        shot = ppt.capture_window(tp.SHOW, pptx, name=f"picture-budgets-{tag}", timeout=120)
        row["shown"] = {"outcome": shot.outcome, "seconds": round(shot.seconds or 0, 1),
                        "detail": told(shot.detail)}
        pdf = ppt.export_pdf(pptx, name=f"picture-budgets-{tag}", timeout=120) if shot else None
        if pdf is not None:
            row["pdf"] = {"outcome": pdf.outcome, "seconds": round(pdf.seconds or 0, 1),
                          "detail": told(pdf.detail)}
    row["seconds"] = round(time.monotonic() - started, 1)
    row["peak_rss_mib"] = round(memory.peak_kib / 1024)
    if shot:
        row["capture"] = shot.path.name
        screen = np.asarray(Image.open(shot.path).convert("RGB"))
        found = slide_box(screen)
        row["outline_seen"] = found is not None
        if found:
            row["screen"] = shares(screen, inside(*found), CASES[case][2])
    if pdf:
        page = pdf_page(pdf.path)
        row["pdf_file"] = pdf.path.name
        row["pdf_frame"] = shares(page, inside(0, 0, page.shape[1] / 960), CASES[case][2])
    return row


def main() -> int:
    args = sys.argv[1:]
    locale = args[args.index("--locale") + 1] if "--locale" in args else None
    asked = [a for a in args if a in CASES] or list(CASES)
    if "--write" in args:
        folder = Path(args[args.index("--write") + 1])
        folder.mkdir(parents=True, exist_ok=True)
        for case in asked:
            (folder / f"picture-budgets-{case}.pptx").write_bytes(deck(case, media(case)))
        return 0
    path = OBSERVATIONS / "picture-budgets.json"
    record = json.loads(path.read_text()) if path.exists() else {}
    cases = record.get("cases", {})
    for case in asked:
        for _ in range(40):  # another job's PowerPoint work: wait for the lock, up to 10 minutes
            try:
                tag = f"{case}@{locale}" if locale else case
                cases[tag] = cases.get(tag, {}) | run(case, locale)
                break
            except oracle.PowerPointBusy:
                time.sleep(15)
        else:
            raise oracle.PowerPointBusy("the PowerPoint lock stayed held for 10 minutes")
        print(case, locale or "", json.dumps(cases[f"{case}@{locale}" if locale else case]))
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    record = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/picture_budgets_probe.py.",
              "decision": DECISION, "powerpoint": version, "platform": "macOS",
              "date": date.today().isoformat()} | {k: v for k, v in record.items()
                                                   if k not in ("_about", "decision", "powerpoint", "date")}
    record["cases"] = cases
    path.write_text(json.dumps(record, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
