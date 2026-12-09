"""The font files a resvg rasterisation of one SVG needs, out of all it is handed.

resvg-py builds a new font database on every call: it opens and parses every file of
every folder it is handed (``font_dirs``) and every file named (``font_files``), only to
draw a slide that names two families.  With an application's font folder of 57 Office
faces, a bundle and two passes per slide that was most of a rasterisation where opening a
file is slow (production measured about half a second per call), and it is work whatever
the file system.  resvg-py 0.5 keeps no database between calls but the system's, so the
way to load less is to hand it less: :func:`needed_font_files` names the files of the
folders and file list that can take part in drawing this SVG, in the order resvg would
have loaded them, and the caller hands those over as ``font_files`` and no folders.

**The answer draws the same pixels**, by how resvg's font database (fontdb 0.24, behind
resvg 0.48 in resvg-py 0.5) chooses a face -- read from its source, not assumed:

* **A run's face** is the best style match among *all* loaded faces filed under the first
  family of its stack that any face is filed under (the stack, then the ``serif``
  family, which resvg appends to every stack); ties go to the first loaded.  So every
  face filed under any name a stack can resolve to is kept -- the stacks' names, the
  generic families' targets, the default family -- and the choice among them, ties
  included, is unchanged: what is kept is kept in the order it was loaded.
* **A character its face lacks** is drawn by the first loaded face (other than the ones
  already tried) that maps it.  So every face that maps a character some candidate face
  of its run may lack is kept, and the first of them is the same face.

Everything else -- a face no name reaches and no missing character needs -- is never
looked at by resvg, and leaving it out changes nothing.  Names are compared without case
(resvg compares them exactly, so this keeps more, never less); a face whose names or
character map this module cannot read is kept; the system's fonts, which resvg-py loads
once per process, are never left out, only read to know which characters their faces
lack.  Where the SVG could name a family some other way -- CSS (a ``<style>`` sheet or a
``style`` attribute naming a font), ``<use>`` (whose copies inherit where they are used),
a picture referenced by path -- or the platform's system fonts are not listed here
(Linux reads fontconfig's), the answer is ``None``: hand over everything, as before.

Header tables only (``name``, ``cmap``); no outline is read and nothing is written.
"""

from __future__ import annotations

import os
import sys
import threading
from typing import Mapping, Sequence


__all__ = ["RESVG_DEFAULT_FAMILIES", "file_stamps", "forget", "load_order", "resvg_system_dirs"]

#: The extensions resvg's font database loads from a folder (fontdb's
#: ``load_fonts_dir``), exactly: no other case is.
_FOLDER_SUFFIXES = frozenset({"ttf", "ttc", "TTF", "TTC", "otf", "otc", "OTF", "OTC"})

#: resvg-py 0.5's defaults for the default family and the generic families, by platform
#: (``svg_to_bytes``'s ``font_family``, ``serif_family``...), where the caller sets none.
RESVG_DEFAULT_FAMILIES: Mapping[str, Mapping[str, str]] = {
    "mac-win": {"font_family": "Times New Roman", "serif_family": "Times New Roman",
                "sans_serif_family": "Arial", "cursive_family": "Comic Sans MS",
                "fantasy_family": "Impact", "monospace_family": "Courier New"},
    "linux": {"font_family": "Liberation Serif", "serif_family": "Liberation Serif",
              "sans_serif_family": "Liberation Sans", "cursive_family": "Comic Neue",
              "fantasy_family": "Anton", "monospace_family": "Liberation Mono"},
    "other": {"font_family": "serif", "serif_family": "serif",
              "sans_serif_family": "sans-serif", "cursive_family": "cursive",
              "fantasy_family": "fantasy", "monospace_family": "monospace"},
}
# --------------------------------------------------------------------------------------
# What the SVG asks for
# --------------------------------------------------------------------------------------

# --------------------------------------------------------------------------------------
# What the files hold, read once per process
# --------------------------------------------------------------------------------------

def _stat(path: str) -> "tuple[str, int, int] | None":
    try:
        stat = os.stat(path)
    except OSError:
        return None                          # nothing there: resvg loads nothing either
    return path, stat.st_mtime_ns, stat.st_size


# --------------------------------------------------------------------------------------
# The order resvg loads files in
# --------------------------------------------------------------------------------------

_LOCK = threading.Lock()
#: folder -> (((folder, st_mtime_ns), ...) of every folder walked,
#: ((file, st_mtime_ns, st_size), ...) in order)
_WALKS: dict[str, tuple[tuple[tuple[str, int], ...], tuple[tuple[str, int, int], ...]]] = {}


def _walk_folder(root: str) -> "tuple[tuple[str, int, int], ...]":
    """The font files resvg's database loads from ``root``, in its order, with their
    modification times and sizes: each folder's entries as the system lists them (no
    sorting), a subfolder walked where it is met, links followed (to their target's
    path), a folder once.  Kept while no folder of it changes its modification time: one
    stat per folder per call, none per file -- on a slow mount a stat is not free."""
    with _LOCK:
        cached = _WALKS.get(root)
    if cached is not None:
        try:
            if all(os.stat(folder).st_mtime_ns == stamp for folder, stamp in cached[0]):
                return cached[1]
        except OSError:
            pass
    stamps: list[tuple[str, int]] = []
    files: list[tuple[str, int, int]] = []
    seen: set[str] = set()

    def visit(folder: str) -> None:
        try:
            stamps.append((folder, os.stat(folder).st_mtime_ns))
            entries = list(os.scandir(folder))
        except OSError:
            return
        for entry in entries:
            try:
                path = entry.path
                if entry.is_symlink():
                    target = os.path.realpath(path)
                    if target in seen or not os.path.exists(target):
                        continue
                    seen.add(target)
                    path = target
                is_dir = os.path.isdir(path) if entry.is_symlink() else entry.is_dir()
                if is_dir:
                    visit(path)
                elif path.rpartition(".")[2] in _FOLDER_SUFFIXES and "." in os.path.basename(path)[1:]:
                    found = _stat(path)
                    if found is not None:
                        files.append(found)
            except OSError:
                continue

    visit(root)
    result = tuple(files)
    with _LOCK:
        _WALKS[root] = (tuple(stamps), result)
    return result


def forget() -> None:
    """Forget every folder walk (:func:`ooxml_common.fonts.office.refresh_font_dirs` calls
    this)."""
    with _LOCK:
        _WALKS.clear()


def load_order(font_files: Sequence[str] = (), font_dirs: Sequence[str] = ()) -> list[str]:
    """Every file resvg loads for ``font_files`` and ``font_dirs`` (after the system's,
    when it reads them), in its order: the files as named, then each folder walked."""
    return [entry[0] for entry in _entries(font_files, font_dirs)]


def file_stamps(font_files: Sequence[str] = (), font_dirs: Sequence[str] = ()
                ) -> "list[tuple[str, int, int]]":
    """:func:`load_order` with each file's modification time (ns) and size:
    ``(path, mtime, size)``, what a cache of rasterisations keys on so that a font file
    changed, added or removed is a new key.  Folders are walked as :func:`load_order`
    walks them (cached while no folder changes)."""
    return _entries(font_files, font_dirs)


def _entries(font_files: Sequence[str], font_dirs: Sequence[str]) -> "list[tuple[str, int, int]]":
    out = [found for found in map(_stat, map(str, font_files)) if found is not None]
    for folder in font_dirs:
        out.extend(_walk_folder(str(folder)))
    return out


def resvg_system_dirs() -> "list[str] | None":
    """The folders resvg's database reads "the system's fonts" from (fontdb's
    ``load_system_fonts``) on this platform, or ``None`` where it asks fontconfig."""
    if sys.platform == "darwin":
        out = ["/Library/Fonts", "/System/Library/Fonts"]
        try:
            out.extend(entry.path for entry in os.scandir("/System/Library/AssetsV2")
                       if entry.name.startswith("com_apple_MobileAsset_Font"))
        except OSError:
            pass
        out.append("/Network/Library/Fonts")
        if os.environ.get("HOME"):
            out.append(os.path.join(os.environ["HOME"], "Library/Fonts"))
        return out
    if sys.platform == "win32":
        root = os.environ.get("SYSTEMROOT")
        out = [os.path.join(root, "Fonts") if root else "C:\\Windows\\Fonts\\"]
        home = os.environ.get("USERPROFILE")
        if home:
            out.append(os.path.join(home, "AppData\\Local\\Microsoft\\Windows\\Fonts"))
            out.append(os.path.join(home, "AppData\\Roaming\\Microsoft\\Windows\\Fonts"))
        return out
    return None


# --------------------------------------------------------------------------------------
# The answer
# --------------------------------------------------------------------------------------

