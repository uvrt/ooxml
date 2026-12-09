"""The font files resvg loads, in its order (:mod:`ooxml_common.fonts.rasterdb`): what
docx2svg hands its rasteriser and ooxml-edit's render cache keys on."""

from __future__ import annotations

import os
import sys
import struct
from pathlib import Path

import pytest

from ooxml_common.fonts import office, rasterdb
from ooxml_common.fonts.sfnt import write_sfnt


def _name(families: dict[int, str]) -> bytes:
    records, storage = [], b""
    for name_id, text in families.items():
        raw = text.encode("utf-16-be")
        records.append(struct.pack(">HHHHHH", 3, 1, 0x409, name_id, len(raw), len(storage)))
        storage += raw
    return struct.pack(">HHH", 0, len(records), 6 + 12 * len(records)) + b"".join(records) + storage


def _cmap(chars: str, platform: int = 3, encoding: int = 10) -> bytes:
    codes = sorted({ord(char) for char in chars})
    groups = b"".join(struct.pack(">III", code, code, index + 1) for index, code in enumerate(codes))
    subtable = struct.pack(">HHIII", 12, 0, 16 + len(groups), 0, len(codes)) + groups
    return struct.pack(">HHHHI", 0, 1, platform, encoding, 12) + subtable


def _font(path: Path, family: str, chars: str = "abcdefghijklmnopqrstuvwxyz ") -> Path:
    names = {1: family}
    path.write_bytes(write_sfnt([(b"name", _name(names)), (b"cmap", _cmap(chars))]))
    return path


@pytest.fixture(autouse=True)
def fresh():
    office.refresh_font_dirs()
    yield
    office.refresh_font_dirs()


def test_the_load_order_is_resvgs(tmp_path):
    folder = tmp_path / "fonts"
    (folder / "sub").mkdir(parents=True)
    _font(folder / "sub" / "inner.ttf", "Same")
    _font(folder / "outer.TTF", "Same")
    _font(folder / "mixed.Ttf", "Same")           # not an extension resvg loads from a folder
    _font(folder / ".ttf", "Same")                # no extension at all
    (folder / "notes.txt").write_text("not a font")
    explicit = _font(tmp_path / "explicit.otf", "Same")
    # The files named first, then the folder as the system lists it, a subfolder where
    # it is met; a file that is not there is not loaded.
    order = []
    for entry in os.scandir(folder):
        if entry.name == "sub":
            order.append(str(folder / "sub" / "inner.ttf"))
        elif entry.name == "outer.TTF":
            order.append(str(folder / "outer.TTF"))
    files = [str(explicit), str(tmp_path / "absent.ttf")]
    assert rasterdb.load_order(files, [str(folder)]) == [str(explicit), *order]


def test_file_stamps_are_the_load_order_with_times_and_sizes(tmp_path):
    from ooxml_common.fonts.rasterdb import file_stamps, forget, load_order

    folder = tmp_path / "fonts"
    folder.mkdir()
    (folder / "a.ttf").write_bytes(b"x" * 10)
    (folder / "b.otf").write_bytes(b"y" * 20)
    (folder / "notes.txt").write_bytes(b"z")
    single = tmp_path / "c.ttf"
    single.write_bytes(b"w" * 5)
    forget()
    stamps = file_stamps([str(single)], [str(folder)])
    assert [path for path, _, _ in stamps] == load_order([str(single)], [str(folder)])
    assert sorted(size for _, _, size in stamps) == [5, 10, 20]
    (folder / "d.ttf").write_bytes(b"v" * 7)              # a face added: a new stamp set
    # The folder's time as a later change leaves it (Windows' clock may not have moved).
    stamp = os.stat(folder).st_mtime_ns + 2_000_000_000
    os.utime(folder, ns=(stamp, stamp))
    assert len(file_stamps([str(single)], [str(folder)])) == 4


@pytest.mark.skipif(sys.platform == "win32", reason="symbolic links need privileges on Windows")
def test_links_are_followed_to_their_target_once(tmp_path):
    store = tmp_path / "store"
    store.mkdir()
    target = _font(store / "real.ttf", "Linked")
    folder = tmp_path / "fonts"
    folder.mkdir()
    (folder / "link.ttf").symlink_to(target)
    (folder / "again.ttf").symlink_to(target)
    (folder / "gone.ttf").symlink_to(tmp_path / "absent.ttf")
    assert rasterdb.load_order(font_dirs=[str(folder)]) == [os.path.realpath(target)]


def test_a_font_added_to_a_folder_is_seen(tmp_path):
    _font(tmp_path / "a.ttf", "Alpha")
    assert [os.path.basename(p) for p in rasterdb.load_order(font_dirs=[str(tmp_path)])] == ["a.ttf"]
    _font(tmp_path / "b.ttf", "Beta")
    stamp = os.stat(tmp_path).st_mtime_ns + 1_000_000_000
    os.utime(tmp_path, ns=(stamp, stamp))
    assert sorted(os.path.basename(p) for p in rasterdb.load_order(font_dirs=[str(tmp_path)])) == ["a.ttf", "b.ttf"]
    assert rasterdb.load_order(font_dirs=[str(tmp_path / "absent")]) == []


@pytest.mark.parametrize("platform", ["darwin", "win32", "linux"])
def test_the_system_folders_are_resvgs_for_each_platform(platform, monkeypatch):
    monkeypatch.setattr(sys, "platform", platform)
    monkeypatch.setenv("HOME", "/home/someone")
    monkeypatch.setenv("SYSTEMROOT", "C:\\Windows")
    monkeypatch.setenv("USERPROFILE", "C:\\Users\\someone")
    found = rasterdb.resvg_system_dirs()
    if platform == "linux":
        assert found is None                    # fontconfig's
    elif platform == "darwin":
        assert found[:2] == ["/Library/Fonts", "/System/Library/Fonts"]
        assert found[-1] == os.path.join("/home/someone", "Library/Fonts")
    else:
        assert found[0].endswith("Fonts") and len(found) == 3
