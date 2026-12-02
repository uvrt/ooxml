"""pptx2svg 0.3.10's renders, frozen (Phase 4 F0): the goldens the Rust renderer is held to.

Phase 4 makes pptx2svg Rust only and deletes its Python package, its VRT snapshots and the decks
with it.  Before that, every deck of its VRT (``python/pptx2svg/tests/fixtures``) and of the
corpus the tool suites use (``python/pptx-agent/tests/fixtures``, its generated trial decks too)
is copied to ``frozen/pptx2svg/decks/<set>/`` and rendered by the frozen reference
(frozen_reference.py) into ``frozen/pptx2svg/svg/<set>/<deck>/slide-NN.svg`` and, rasterised as
pptx2svg rasterises (resvg, the pptx2svg-fonts bundle and no system face),
``.../png/<set>/<deck>/slide-NN.png``.  A
deck in both sets is kept once, in the first (``vrt``).  ``frozen/pptx2svg/renders.json`` lists
each deck's digest and slide count and the rasteriser's version.

Pinned as the VRT pins it -- the clock a date field shows (``ConvertOptions.now``) -- and as the
frozen streams pin a run (frozen_streams.pin_slide_faces: Office's and the system's faces off),
so the renders are the same on this Mac and on a Linux runner.

    python frozen_renders.py write    # in the reference's environment, at the frozen commit
    python frozen_renders.py check    # every render again, byte for byte (the gates' frozen job)
"""

from __future__ import annotations

import argparse
import contextlib
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
from datetime import datetime
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import frozen_reference  # noqa: E402
import frozen_streams  # noqa: E402

ROOT = frozen_reference.ROOT
FROZEN = frozen_streams.FROZEN / "pptx2svg"
#: The deck sets: their folder at the frozen commit.
SETS = {"vrt": "python/pptx2svg/tests/fixtures", "corpus": "python/pptx-agent/tests/fixtures"}
#: The renders a platform draws otherwise, admitted by the check: each ``{"deck", "slide", "kind",
#: "pixels_at_most", "cause"}`` (a PNG differing in at most that many pixels).
KNOWN = FROZEN / "known-differences.json"
#: The VRT's clock (pptx2svg tests/test_vrt.py, SNAPSHOT_CLOCK).
CLOCK = datetime(2026, 1, 31, 9, 0)


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def collect(out: Path) -> dict[str, list[Path]]:
    """Each set's decks at the frozen commit copied to ``out/<set>/`` (a deck in an earlier set
    left out of a later one), by set."""
    sha = frozen_reference.commit()
    seen: set[str] = set()
    found: dict[str, list[Path]] = {}
    with tempfile.TemporaryDirectory() as scratch:
        archive = Path(scratch) / "decks.tar"
        with open(archive, "wb") as handle:
            subprocess.run(["git", "archive", sha, *SETS.values()], cwd=ROOT, stdout=handle, check=True)
        with tarfile.open(archive) as tar:
            tar.extractall(scratch, filter="data")
        for name, folder in SETS.items():
            for deck in sorted((Path(scratch) / folder).rglob("*.pptx")):
                data = deck.read_bytes()
                if _sha(data) in seen:
                    continue
                seen.add(_sha(data))
                target = out / name / deck.name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(data)
                found.setdefault(name, []).append(target)
    return found


def render(deck: Path) -> tuple[list[str], list[bytes]]:
    """A deck's SVGs and PNGs, as the reference renders them (pinned: the module's notes)."""
    from pptx2svg import ConvertOptions, convert_pptx_to_png, convert_pptx_to_svg

    options = ConvertOptions(now=CLOCK, host_fonts=False)
    # the bundle's faces alone: no system face is handed to the rasteriser
    return convert_pptx_to_svg(deck, options), convert_pptx_to_png(
        deck, options, skip_system_fonts=True, font_files=bundle_files())


def bundle_files() -> list[str]:
    """The pptx2svg-fonts bundle's font files, sorted by name: handed to the rasteriser as
    ``font_files`` so that it loads them in this order.

    The reference walks the bundle's folder in the order the file system lists it, unsorted,
    as resvg's font database does (``ooxml_common.fonts.rasterdb._walk_folder``); a character
    the run's face lacks is drawn from the first loaded face that has it, so that listing order
    chose the fallback face, and two Linux runners listed the folder differently (the bullet of
    vrt/real-basic-theme slide 2).  Files load before folders, and a file met twice keeps its
    first place, so the folder walked after adds nothing; the bundle stays in use as such, with
    the generic families pointed at it."""
    from pptx2svg.fonts import font_dirs

    suffixes = {".ttf", ".ttc", ".otf", ".otc"}
    return sorted(
        (str(path) for folder in font_dirs() for path in Path(folder).rglob("*") if path.suffix.lower() in suffixes),
        key=lambda path: Path(path).name,
    )


def _rasteriser() -> str:
    import importlib.metadata

    return f"resvg-py {importlib.metadata.version('resvg-py')}"


def write() -> int:
    """Every deck copied and rendered into :data:`FROZEN` (what was there before replaced)."""
    frozen_reference.check()
    frozen_streams.pin_slide_faces()
    for folder in ("decks", "svg", "png"):
        shutil.rmtree(FROZEN / folder, ignore_errors=True)
    listing: dict = {"rasteriser": _rasteriser(), "clock": CLOCK.isoformat(), "decks": {}}
    for name, decks in collect(FROZEN / "decks").items():
        for deck in decks:
            svgs, pngs = render(deck)
            for number, (svg, png) in enumerate(zip(svgs, pngs, strict=True), 1):
                for kind, data in (("svg", svg.encode("utf-8")), ("png", png)):
                    path = FROZEN / kind / name / deck.stem / f"slide-{number:02d}.{kind}"
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(data)
            listing["decks"][f"{name}/{deck.name}"] = {"sha256": _sha(deck.read_bytes()), "slides": len(svgs)}
            print(f"{name}/{deck.name}: {len(svgs)} slide(s)")
    (FROZEN / "renders.json").write_text(json.dumps(listing, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    return 0


def pixel_difference(frozen: bytes, made: bytes) -> dict:
    """How two PNGs of a slide differ, pixel by pixel (Pillow): the size of each, the pixels
    that differ, and the largest difference of one channel."""
    import io

    from PIL import Image, ImageChops

    a, b = (Image.open(io.BytesIO(data)).convert("RGBA") for data in (frozen, made))
    if a.size != b.size:
        return {"sizes": [list(a.size), list(b.size)]}
    delta = ImageChops.difference(a, b)
    pixels = sum(1 for value in delta.get_flattened_data() if any(value)) if hasattr(delta, "get_flattened_data") \
        else sum(1 for value in delta.getdata() if any(value))
    return {"pixels": pixels, "of": a.size[0] * a.size[1], "largest": max(band[1] for band in delta.getextrema())}


class _Listing(list):
    """A folder's entries, listed as ``os.scandir`` lists them (iterable, a context manager)."""

    def __enter__(self) -> "_Listing":
        return self

    def __exit__(self, *exc: object) -> None:
        return None

    def close(self) -> None:
        return None


@contextlib.contextmanager
def _bundle_listed_in_reverse():
    """The bundle's folders listed in reverse order of name while the block runs: the other
    order a file system may list them in (a Linux runner did, its frozen PNGs drawn with other
    fallback faces), for the check that the renders do not depend on it.  The reference's
    cached folder walks are dropped on the way in and out."""
    from ooxml_common.fonts import rasterdb
    from pptx2svg.fonts import font_dirs

    folders = {os.path.realpath(folder) for folder in font_dirs()}
    listed = os.scandir

    def scandir(path="."):
        if isinstance(path, (str, os.PathLike)) and os.path.realpath(path) in folders:
            with listed(path) as entries:
                return _Listing(sorted(entries, key=lambda entry: entry.name, reverse=True))
        return listed(path)

    rasterdb.forget()
    os.scandir = scandir
    try:
        yield
    finally:
        os.scandir = listed
        rasterdb.forget()


def check(out: Path | None = None) -> int:
    """Every frozen deck rendered again and compared, byte for byte; the slides that differ (a
    PNG's pixel difference with it, and with ``out`` its render written there).  Each deck's PNGs
    are drawn twice, the second time with the bundle's folder listed in reverse
    (:func:`_bundle_listed_in_reverse`), and must not differ: the frozen PNGs are the same on
    every runner."""
    frozen_reference.check()
    frozen_streams.pin_slide_faces()
    listing = json.loads((FROZEN / "renders.json").read_text(encoding="utf-8"))
    rasteriser = _rasteriser()
    compare_png = rasteriser == listing["rasteriser"]
    if not compare_png:
        print(f"PNGs not compared: frozen with {listing['rasteriser']}, this run has {rasteriser}")
    known = {(k["deck"], k["slide"], k["kind"]): k for k in json.loads(KNOWN.read_text(encoding="utf-8"))} \
        if KNOWN.exists() else {}
    differ = slides = admitted = 0
    for key, entry in sorted(listing["decks"].items()):
        name, file = key.split("/", 1)
        deck = FROZEN / "decks" / name / file
        if _sha(deck.read_bytes()) != entry["sha256"]:
            print(f"{key}: not the deck frozen")
            differ += 1
            continue
        svgs, pngs = render(deck)
        if compare_png:
            with _bundle_listed_in_reverse():
                _, again = render(deck)
            for number, (png, other) in enumerate(zip(pngs, again, strict=True), 1):
                if png != other:
                    print(f"{key} slide {number}: the png depends on the order the bundle's folder is listed in: "
                          f"{pixel_difference(png, other)}")
                    differ += 1
        if len(svgs) != entry["slides"]:
            print(f"{key}: {len(svgs)} slide(s), frozen {entry['slides']}")
            differ += 1
            continue
        for number, (svg, png) in enumerate(zip(svgs, pngs, strict=True), 1):
            slides += 1
            stem = Path(name) / Path(file).stem / f"slide-{number:02d}"
            kinds = [("svg", svg.encode("utf-8"))] + ([("png", png)] if compare_png else [])
            for kind, data in kinds:
                frozen = (FROZEN / kind / stem).with_suffix(f".{kind}").read_bytes()
                if frozen != data:
                    pixels = pixel_difference(frozen, data) if kind == "png" else None
                    entry_known = known.get((key, number, kind))
                    if entry_known and pixels and pixels.get("pixels", 10 ** 9) <= entry_known["pixels_at_most"]:
                        print(f"{key} slide {number}: the {kind} differs as known ({pixels}): {entry_known['cause']}")
                        admitted += 1
                        continue
                    print(f"{key} slide {number}: the {kind} differs" + (f": {pixels}" if pixels else ""))
                    differ += 1
                    if out is not None:
                        made = (out / kind / stem).with_suffix(f".{kind}")
                        made.parent.mkdir(parents=True, exist_ok=True)
                        made.write_bytes(data)
    print(f"pptx2svg renders: {slides} slide(s) of {len(listing['decks'])} deck(s); {differ} difference(s), "
          f"{admitted} known")
    return 1 if differ else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("command", choices=("write", "check"))
    parser.add_argument("--out", type=Path, help="check: write each render that differs here")
    args = parser.parse_args(argv)
    return write() if args.command == "write" else check(args.out)


if __name__ == "__main__":
    sys.exit(main())
