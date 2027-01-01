#!/usr/bin/env python3
"""The local font profile: where this machine keeps the licensed faces Office draws with.

Measured data is read from Office's own faces, in place: ``extract_font_metrics.py`` reads
line gaps, legacy kern tables and the measured-only faces (Aptos, Cambria, ...) through
this profile.  The profile records paths and hashes, never a font, and it names one
machine, so it is gitignored (``font-profile.local.json`` beside this file).

    python3 crates/ooxml-fonts/tools/font_profile.py     # write it (once per machine)

Moved from frozen pptx2svg's ``tools/fidelity.py`` (its ``--write-profile``), unchanged
but for the file's place.
"""

from __future__ import annotations

import glob
import hashlib
import json
import os
from pathlib import Path

HERE = Path(__file__).resolve().parent

#: Where the licensed Microsoft faces live on this machine.  Office keeps its own copies
#: inside the application bundle -- that is the *point*: PowerPoint can use them and
#: nothing else can, and rendering our side without them is what made every score here a
#: measurement of font availability rather than of this library.
#:
#: Nothing is ever copied out of these directories.  :func:`write_profile` records paths and
#: hashes into :data:`PROFILE_PATH`, which is gitignored because it names a
#: particular machine, and because the fonts it points at are not ours to redistribute.
LICENSED_FONT_DIRECTORIES = (
    "/Applications/Microsoft PowerPoint.app/Contents/Resources/DFonts",
    # Office downloads some faces on demand instead of installing them: Aptos Display,
    # Lato, Raleway and Segoe UI live only here, under opaque numeric filenames.  Missing
    # this directory is why "Aptos Display" looked unavailable while PowerPoint was
    # happily embedding it in the exported PDF -- and why the two Aptos decks, the worst
    # scoring in the corpus, could not be measured at all.
    "~/Library/Group Containers/UBF8T346G9.Office/FontCache",
    "/Applications/Microsoft Word.app/Contents/Resources/DFonts",
    "/System/Library/Fonts/Supplemental",   # macOS ships Arial, Times New Roman, Courier
    "/Library/Fonts",
    "~/Library/Fonts",
    "/usr/share/fonts/truetype/msttcorefonts",
    "~/.local/share/fonts/ppviewer",        # frozen pptx2svg's tools/install-fonts-debian.sh
    "/usr/local/share/fonts",
)

PROFILE_PATH = HERE / "font-profile.local.json"


def _instance_names(font, postscript: str) -> tuple[set[str], list[str]]:
    """``(extra family names, instance PostScript names)`` for a variable font.

    Everything else in this file reads a font file as one static face, which is what
    nameID 1 and nameID 6 describe.  A variable font breaks that in both directions at
    once, and ``NotoSansJP[wght].ttf`` -- the one this project ships -- is the worst case
    of it: its default instance is **Thin**, so nameID 1 says "Noto Sans JP Thin" and
    nameID 6 says "NotoSansJP-Thin", while the file supplies the whole 100--900 family
    and every renderer here draws Regular and Bold out of it.

    Read as a static, then, the file answers to a name no deck asks for and claims a
    PostScript name no export contains, so a deck naming "Noto Sans JP" reports the face
    *missing* while it sits in ``~/Library/Fonts``, and the ``/BaseFont`` check calls
    PowerPoint's Regular a substitution.  Both are wrong, and both are wrong in the
    confident direction.

    So for a font with an ``fvar`` table:

    * nameID 16 -- the typographic family, "Noto Sans JP" -- is a name the file really
      does supply, because the axis reaches every weight of it.  This is the one place
      nameID 16 is a *fact* rather than fontdb's preference; see
      :func:`addressable_font_files` for the other, opposite one.
    * each named instance contributes the PostScript name an export will carry.  Core
      Text synthesises that as ``{nameID 6}_{instance subfamily}`` when the instance
      declares no ``postScriptNameID`` of its own, which is why PowerPoint's PDFs name
      ``NotoSansJP-Thin_Regular`` and ``NotoSansJP-Thin_Bold``.  Measured from the
      exports, not assumed: the widths in ``real-product-page.pdf`` match this file at
      ``wght=400`` and ``wght=700`` exactly and no other weight at all.
    """
    if "fvar" not in font:
        return set(), []
    names: set[str] = set()
    instances: list[str] = []
    table = font["name"]
    for record in table.names:
        if record.nameID != 16:
            continue
        try:
            value = (record.toUnicode() or "").strip()
        except Exception:
            continue
        if value:
            names.add(value)
    for instance in font["fvar"].instances:
        declared = getattr(instance, "postscriptNameID", 0xFFFF)
        if declared not in (0, 0xFFFF):
            own = table.getDebugName(declared)
            if own:
                instances.append(own.strip())
                continue
        subfamily = table.getDebugName(instance.subfamilyNameID)
        if postscript and subfamily:
            instances.append(f"{postscript}_{subfamily.strip().replace(' ', '')}")
    return names, instances


#: ``OS/2`` ``usWidthClass`` of a face neither condensed nor expanded.
NORMAL_WIDTH = 5


def _faces_in(path: str) -> list[tuple[set[str], str, int, int, str, list[str]]]:
    """``(family names, style, weight, width class, PostScript name, instance names)`` per face.

    Style is one of ``regular``/``bold``/``italic``/``bolditalic``, taken from the OS/2
    selection flags rather than the subfamily string, which is localised and creative
    ("Negrita", "Fett", "Semibold" where the file is really the bold cut).

    Filenames lie -- ``calibril.ttf`` is "Calibri Light", ``YuGothR.ttc`` is "Yu Gothic"
    -- and matching a deck's ``typeface="Calibri Light"`` against a filename stem is how
    the old profile decided Calibri Light was missing while it sat right there.

    A variable font is a family in one file rather than a face, so it contributes more
    names than its nameID 1 and more PostScript names than its nameID 6 -- see
    :func:`_instance_names`, which is empty for every static.
    """
    from fontTools.ttLib import TTCollection, TTFont

    try:
        fonts = (
            TTCollection(path, lazy=True).fonts
            if path.lower().endswith((".ttc", ".otc"))
            else [TTFont(path, lazy=True, fontNumber=0)]
        )
    except Exception:  # unreadable, bitmap-only, or a format fontTools declines
        return []

    result: list[tuple[set[str], str, int, int, str, list[str]]] = []
    for font in fonts:
        try:
            table = font["name"]
        except Exception:
            continue
        names: set[str] = set()
        postscript = ""
        # Every language record, not just the English one.  A Japanese deck asks for
        # "游ゴシック"; the file calls itself "Yu Gothic" in English and
        # "游ゴシック" in Japanese, and only reading both makes the two meet.
        # getDebugName() returns the English record alone, which is why the profile used
        # to report every Japanese face as missing while it sat in DFonts.
        # nameID 1 (the legacy family) only, deliberately.  nameID 16 -- the
        # typographic family -- groups every weight of a superfamily under one name, so
        # Aptos-Light.ttf and Aptos-Black.ttf both answer to "Aptos" there and the first
        # one scanned would become "Aptos regular".  nameID 1 keeps them apart as
        # "Aptos Light" and "Aptos Black", so it is the name a deck is actually asking
        # for.
        #
        # This used to add "and that is how fontdb matches a font-family string too".
        # That is false, and it cost `table-test` the gate: fontdb indexes a face under
        # nameID 16 *whenever the face has one*, and never under nameID 1.  Measured with
        # only Aptos-Light.ttf loaded, resvg draws nothing for font-family="Aptos Light"
        # and draws the Light face for font-family="Aptos".  So the name a deck asks for
        # and the name our rasteriser answers to are two different questions, and
        # :func:`addressable_font_files` is what reconciles them.
        for record in table.names:
            if record.nameID not in (1, 6):
                continue
            try:
                value = record.toUnicode()
            except Exception:
                continue
            if not value:
                continue
            if record.nameID == 6:
                # nameID 6 is what a PDF writes in /BaseFont, so it is the only name that
                # can be matched against an exported PDF without guessing.  It is also
                # what tells MS PGothic apart from MS Gothic, which share a file and
                # therefore share everything the path can say about them.
                postscript = postscript or value.strip()
            else:
                names.add(value.strip())
        extra, instances = _instance_names(font, postscript)
        names |= extra
        if not names:
            continue
        try:
            os2 = font["OS/2"]
            selection, weight, width = os2.fsSelection, os2.usWeightClass, os2.usWidthClass
        except Exception:
            selection, weight, width = 0x40, 400, NORMAL_WIDTH
        bold = bool(selection & 0x20)
        italic = bool(selection & 0x01)
        style = ("bold" if bold else "") + ("italic" if italic else "") or "regular"
        result.append((names, style, weight, width, postscript, instances))
    return result


def scan_licensed_fonts() -> dict[str, dict]:
    """Family name -> ``{style: {path, sha256}}`` for every licensed face this machine has.

    Styles are kept apart because ``extract_font_metrics.py`` needs the *bold* file
    of a measured-only face (Aptos, Cambria), and because a family whose bold cut is
    missing is a different thing from one that is fully present.

    The full file is hashed, not just its head: the baseline's whole purpose is to refuse
    a comparison across a font change, and a 64 kB prefix would miss a hinting update
    that moves glyphs.
    """
    found: dict[str, dict] = {}
    ranks: dict[tuple[str, str], tuple[int, int]] = {}
    for directory in LICENSED_FONT_DIRECTORIES:
        base = os.path.expanduser(directory)
        if not os.path.isdir(base):
            continue
        for path in sorted(glob.glob(os.path.join(base, "**", "*"), recursive=True)):
            if not path.lower().endswith((".ttf", ".otf", ".ttc", ".otc")):
                continue
            faces = _faces_in(path)
            if not faces:
                continue
            digest = hashlib.sha256()
            with open(path, "rb") as handle:
                digest.update(handle.read())
            for families, style, weight, width, postscript, instances in faces:
                entry = {
                    "path": path,
                    "sha256": digest.hexdigest()[:16],
                    "weight": weight,
                    "postscript": postscript,
                    "instances": instances,
                }
                for family in families:
                    styles = found.setdefault(family, {})
                    # First directory wins -- PowerPoint's own DFonts are listed first,
                    # because they are the copies PowerPoint actually draws with -- but
                    # within a directory prefer the canonical weight, so a family that
                    # also ships Light and Black cuts does not hand us one of those as
                    # its "regular"; of two cuts of one weight, the one of normal width
                    # (Papyrus.ttc's first font is its Condensed, of the same names and weight).
                    target = 700 if "bold" in style else 400
                    rank = (abs(weight - target), abs(width - NORMAL_WIDTH))
                    if style not in styles or rank < ranks[family, style]:
                        styles[style], ranks[family, style] = entry, rank
    return found


#: Every field :func:`scan_licensed_fonts` puts in a face entry, and the top-level keys
#: :func:`write_profile` writes.  Both are hashed into :data:`PROFILE_SCHEMA`.
#:
#: This exists because a profile that is merely *old* is far more dangerous than one that
#: is missing.  ``postscript`` was added to the face entry when the coverage-based skip
#: rule landed, and the ``/BaseFont`` comparison needs it to notice that PowerPoint drew
#: a face other than the one the deck named.  A profile written before that change has
#: the field nowhere, so the check could not fire -- and the harness scored two decks it
#: cannot measure as though they were fine, one of them at a passing 0.9674.  Same
#: commit, same decks, same PDFs, opposite verdicts, no error anywhere.  A wrong answer
#: in the direction of confidence is the worst kind, so this one is fatal, not a warning.
#:
#: ``instances`` was added the same way and for the same reason, when the bundled Noto
#: Sans JP was installed to make three Japanese decks measurable: a variable font's
#: nameID 6 is its *default* instance, PowerPoint's export names the instance it drew,
#: and a profile without this field makes every such export look like a substitution.
#:
#: Declared rather than derived from a sample so that the writer can *assert* against it:
#: add a field to a face entry without listing it here and :func:`write_profile` fails on
#: the spot, which is the moment the schema really changed.  Listing it then changes the
#: hash, which retires every profile written under the old shape.
_FACE_FIELDS = ("instances", "path", "postscript", "sha256", "weight")
_PROFILE_FIELDS = ("directories", "faces", "schema")

#: Fingerprint of the shape above.  Stamped into every profile and refused on mismatch.
PROFILE_SCHEMA = hashlib.sha256(
    ("|".join(_FACE_FIELDS) + "//" + "|".join(_PROFILE_FIELDS)).encode()
).hexdigest()[:12]


class StaleProfile(Exception):
    """A profile on disk that was written under a different schema."""


def write_profile() -> dict:
    faces = scan_licensed_fonts()
    for family, styles in faces.items():
        for style, entry in styles.items():
            if tuple(sorted(entry)) != tuple(sorted(_FACE_FIELDS)):
                raise AssertionError(
                    f"face entry for {family} {style} has fields {sorted(entry)}, but "
                    f"_FACE_FIELDS says {sorted(_FACE_FIELDS)}.  Update _FACE_FIELDS -- "
                    "that is what retires profiles written under the old shape."
                )
    profile = {
        "schema": PROFILE_SCHEMA,
        # resvg is pointed at whole directories rather than individual files: a face is
        # four files (regular, bold, italic, bold-italic) and the deck decides at render
        # time which it needs, so naming only the upright would silently drop bold.
        "directories": sorted(
            {
                os.path.dirname(entry["path"])
                for styles in faces.values()
                for entry in styles.values()
            }
        ),
        "faces": faces,
    }
    PROFILE_PATH.write_text(
        json.dumps(profile, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    return profile


def load_profile() -> dict | None:
    """The profile on disk, or ``None`` if there is none.

    Raises :class:`StaleProfile` for one written under a different schema rather than
    using it -- see :data:`PROFILE_SCHEMA` for what that silently cost.
    """
    if not PROFILE_PATH.exists():
        return None
    profile = json.loads(PROFILE_PATH.read_text(encoding="utf-8"))
    found = profile.get("schema")
    if found != PROFILE_SCHEMA:
        raise StaleProfile(
            f"{PROFILE_PATH.name} was written under schema {found or 'none'}, but this "
            f"checkout expects {PROFILE_SCHEMA}.\n"
            "The profile records one fact per face and the skip rules read all of them; "
            "an older one is missing\nfields those rules need, and the harness then "
            "scores decks it cannot measure as though they were fine.\n"
            "Regenerate it:\n"
            "    python3 crates/ooxml-fonts/tools/font_profile.py"
        )
    return profile


def main() -> int:
    profile = write_profile()
    print(f"wrote {PROFILE_PATH}: {len(profile['faces'])} families across "
          f"{len(profile['directories'])} directories")
    for face in ("Calibri", "Calibri Light", "Cambria", "Aptos", "Arial", "Times New Roman", "Courier New"):
        print(f"  {face:18} {'yes' if face in profile['faces'] else 'NO'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
