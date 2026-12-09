"""The shared Office font lookup: the locations, Word's measured order, and the legacy
``kern`` table reader.

Office is not needed: the OFL faces of the ``ooxml-fonts`` bundle stand in for an
application's bundle, macOS's folders and the cloud cache, linked into temporary folders
(new links, read in place), and the tests that need them skip without the bundle.
"""

from __future__ import annotations

import shutil
import struct
from pathlib import Path

import pytest

from ooxml_common.fonts import bundle_dir, office

BUNDLE = bundle_dir()
needs_bundle = pytest.mark.skipif(BUNDLE is None, reason="the ooxml-fonts bundle is not installed")


def _link(link: Path, target: Path) -> None:
    """A new link to an OFL face in a temporary folder; a copy where the platform will
    not make links (Windows without the privilege)."""
    try:
        link.symlink_to(target)
    except OSError:
        shutil.copyfile(target, link)


@pytest.fixture
def places(monkeypatch, tmp_path):
    """Three empty locations: an application bundle, the system's folders, the cloud cache."""
    roots = {name: tmp_path / name for name in ("bundle", "system", "cloud")}
    for root in roots.values():
        root.mkdir()
    monkeypatch.setattr(office, "OFFICE_CLOUD_FONTS", roots["cloud"])
    monkeypatch.setattr(office, "system_font_dirs", lambda: (roots["system"],))
    monkeypatch.delenv(office.FONT_DIRS_ENV, raising=False)
    return roots


def _app(template: office.Application, bundle: Path) -> office.Application:
    return office.Application(template.name, bundle, template.layout, template.drawing, template.prefer_bundle)


# -- Locations and orders ---------------------------------------------------------------


def test_the_cloud_cache_is_one_folder_per_family(tmp_path):
    assert office.cloud_font_dirs(tmp_path / "missing") == ()
    (tmp_path / "Aptos Display").mkdir()
    (tmp_path / "stray.txt").write_text("")
    assert office.cloud_font_dirs(tmp_path) == (tmp_path / "Aptos Display",)


def test_words_flat_folder_list(monkeypatch, tmp_path):
    """docx2svg's ``FONT_DIRS``: macOS's four, Word's bundle, then the cache's families;
    the drawing order puts the bundle first."""
    (tmp_path / "Lato").mkdir()
    monkeypatch.setattr(office, "OFFICE_CLOUD_FONTS", tmp_path)
    assert office.font_dirs(office.WORD) == office.MACOS_FONT_DIRS + (office.WORD_FONTS, tmp_path / "Lato")
    assert office.font_dirs(office.WORD, "drawing") == (office.WORD_FONTS,) + office.MACOS_FONT_DIRS + (
        tmp_path / "Lato",)




# -- Finding a face ---------------------------------------------------------------------










# -- Reading a face ---------------------------------------------------------------------


def _kern_table(pairs: dict[tuple[int, int], int]) -> bytes:
    """A legacy ``kern`` table, version 0, one horizontal format 0 subtable."""
    body = b"".join(struct.pack(">HHh", left, right, value) for (left, right), value in sorted(pairs.items()))
    count = len(pairs)
    subtable = struct.pack(">HHHHHHH", 0, 14 + len(body), 0x0001, count, 0, 0, 0) + body
    return struct.pack(">HH", 0, 1) + subtable


def test_the_legacy_table_is_read_first_subtable_first():
    table = _kern_table({(36, 57): -80, (55, 82): -40})
    assert office.read_legacy_kern(table) == {(36, 57): -80, (55, 82): -40}
    second = struct.pack(">HHHHHHH", 0, 20, 0x0001, 1, 0, 0, 0) + struct.pack(">HHh", 36, 57, -10)
    two = struct.pack(">HH", 0, 2) + table[4:] + second
    assert office.read_legacy_kern(two)[(36, 57)] == -80
    assert office.read_legacy_kern(b"") == {}


# -- Advance tables with their kern pairs ------------------------------------------------






