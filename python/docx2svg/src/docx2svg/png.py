"""SVG to PNG, drawn by the Rust core (``ooxml_core.PageRaster``: resvg, in process), and an
SVG's text as glyph outlines (:func:`outline_svg`).

**Fonts.**  The SVG names its faces and embeds none.  Word lays a document out with
Microsoft's faces, so a raster is only faithful where the rasteriser draws with the same
files: the host's installed fonts, plus any ``font_dirs`` / ``font_files`` given (a
document's embedded faces among them).  A face the host lacks is reported by the layout,
not here.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Sequence

from ooxml_common.raster import RasterizerNotAvailable  # noqa: F401  (this module's public name, kept)

from . import rust

#: The rasterisers :func:`svg_to_png` takes: the Rust core's resvg.
BACKENDS = ("auto", "resvg")


def available_backends() -> list[str]:
    """The rasterisers installed: the Rust core's resvg, always (``ooxml_core`` is a
    dependency)."""
    return ["resvg"]


def svg_to_png(
    svg: str,
    *,
    width: int | None = None,
    height: int | None = None,
    scale: float | None = None,
    background: str | None = None,
    backend: str = "auto",
    font_dirs: Sequence[str] | None = None,
    font_files: Sequence[str] | None = None,
    skip_system_fonts: bool = False,
    sans_serif_family: str | None = None,
) -> bytes:
    """Rasterise one SVG document to PNG bytes (``ooxml_core.PageRaster``).

    ``width``/``height`` set the output size in pixels (give one and the aspect ratio is
    kept); ``scale`` multiplies the SVG's own size instead.  ``font_files`` and the files
    under ``font_dirs`` are handed over after the host's fonts, which ``skip_system_fonts``
    leaves out; ``sans_serif_family`` names the face the generic ``sans-serif`` means (the
    placeholders' labels use it).  ``font_dirs`` left out reads ``OOXML_FONT_DIRS``
    (``os.pathsep``-separated); an empty list means none.  ``backend``: ``"auto"`` or
    ``"resvg"``; another is refused."""
    if backend not in BACKENDS:
        raise ValueError(f"backend {backend!r}: SVG is drawn by the Rust core's resvg; give backend='auto' "
                         "(or 'resvg')")
    dirs = rust.core().user_font_dirs(font_dirs)
    files = [str(path) for path in font_files or ()]
    raster = rust.page_raster(files, dirs, skip_system_fonts=skip_system_fonts,
                              sans_serif_family=sans_serif_family)
    return raster.png(svg, width=width, height=height, scale=scale, background=background)


@dataclass(frozen=True)
class DrawingPlan:
    """How an SVG whose text asks for two faces the rasteriser files under one name is
    drawn (``ooxml_core.drawing_plan``): in passes, each over the last.  ``stacks`` gives each
    ``font-family`` value drawn after the first pass its pass; ``withheld`` per pass, the
    files left out of it."""

    stacks: dict
    withheld: list

    @property
    def passes(self) -> int:
        return len(self.withheld)


def drawing_plan(svg: str, font_files: Sequence[str] = (), font_dirs: Sequence[str] = ()) -> DrawingPlan | None:
    """The passes ``svg`` is drawn in with ``font_files`` and the files under ``font_dirs``
    (``ooxml_core.drawing_plan``), or ``None``: one pass draws every text in its own face."""
    found = rust.core().drawing_plan(svg, list(font_files), list(font_dirs))
    if found is None:
        return None
    stacks, withheld = found
    return DrawingPlan(dict(stacks), [set(files) for files in withheld])


@dataclass(frozen=True)
class KeptText:
    """A text left as text by :func:`outline_svg`: why (``reason``), the face or family it
    names and up to eight of its characters; ``message`` says it as a warning does."""

    reason: str
    family: str
    sample: str
    message: str


@dataclass(frozen=True)
class Outlined:
    """An SVG with its text as outlines (:func:`outline_svg`): the document, the texts left
    as text, and the ids of the glyph definitions it uses in the order of their first use."""

    svg: str
    kept: list
    glyphs: list


def outline_svg(svg: str, *, font_dirs: Sequence[str] | None = None, font_files: Sequence[str] | None = None,
                skip_system_fonts: bool = False, sans_serif_family: str | None = None, selectable: bool = False,
                glyphs: dict | None = None) -> Outlined:
    """``svg`` with its text drawn as glyph outlines: the faces, fallbacks, shaping and
    positions resvg draws it with when :func:`svg_to_png` is given the same arguments (the
    Rust core's ``PageRaster.outline``, from resvg's own layout), so the SVG needs no font to
    be viewed.  ``selectable`` keeps each text, transparent, over its outlines (a text
    holding a link always is, so the link stays clickable); ``glyphs``, a dict shared by a
    document's pages, takes the glyph definitions in place of the SVG's own ``<defs>``.
    ``font_dirs`` left out reads ``OOXML_FONT_DIRS``."""
    dirs = rust.core().user_font_dirs(font_dirs)
    files = [str(path) for path in font_files or ()]
    raster = rust.page_raster(files, dirs, skip_system_fonts=skip_system_fonts,
                              sans_serif_family=sans_serif_family)
    out, kept, used = raster.outline(svg, selectable=selectable, glyphs=glyphs)
    return Outlined(out, [KeptText(*row) for row in kept], list(used))
