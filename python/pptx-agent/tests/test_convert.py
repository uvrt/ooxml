"""``pptx_agent.convert``: a deck's slides read as Markdown where the package lies (round 71,
X3).  Every deck is made up here, with ``zipfile``."""

from __future__ import annotations

import concurrent.futures
import hashlib
import io
import json
import struct
import subprocess
import sys
import threading
import time
import zipfile
import zlib

import pytest

import ooxml_edit.convert
from docx_agent.convert import EncryptedDocumentError as WordEncrypted
from docx_agent.convert import NotAWordPackageError
from docx_agent.convert import PackageLimitError as WordLimit
from pptx_agent.convert import (
    Embedded,
    EncryptedDocumentError,
    Media,
    NotAPackageError,
    PackageLimitError,
    Picture,
    Prepared,
    open_pptx,
)

P = "http://schemas.openxmlformats.org/presentationml/2006/main"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
PKG = "http://schemas.openxmlformats.org/package/2006/relationships"
CT = "application/vnd.openxmlformats-officedocument.presentationml."
NS = f'xmlns:a="{A}" xmlns:r="{R}" xmlns:p="{P}"'
TREE = '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>'


def png(width: int, height: int) -> bytes:
    """A whole PNG of one grey, ``width`` by ``height``."""
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    rows = b"".join(b"\0" + bytes([128]) * width for _ in range(height))
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def sp(sid: int, name: str, ph: str, paragraphs: list[str]) -> str:
    body = "".join(f'<a:p><a:r><a:rPr lang="en-US"/><a:t>{t}</a:t></a:r></a:p>' for t in paragraphs)
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{sid}" name="{name}"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr>'
            '<p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm></p:spPr>'
            f'<p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody></p:sp>')


def pic(sid: int, name: str, rid: str, alt: str, attr: str = "r:embed") -> str:
    return (f'<p:pic><p:nvPicPr><p:cNvPr id="{sid}" name="{name}" descr="{alt}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>'
            f'<p:blipFill><a:blip {attr}="{rid}"/></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/>'
            '<a:ext cx="1905000" cy="952500"/></a:xfrm></p:spPr></p:pic>')


def ole(sid: int, rid: str) -> str:
    return (f'<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{sid}" name="Object {sid}"/><p:cNvGraphicFramePr/>'
            '<p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></p:xfrm>'
            '<a:graphic><a:graphicData uri="x"><mc:AlternateContent '
            'xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="v">'
            f'<p:oleObj progId="Excel.Sheet.12" r:id="{rid}"/></mc:Choice></mc:AlternateContent>'
            '</a:graphicData></a:graphic></p:graphicFrame>')


def rels(items: list[tuple[str, str, str]], external: set[str] = frozenset()) -> str:
    mode = ' TargetMode="External"'
    body = "".join(f'<Relationship Id="{i}" Type="{REL}{k}" Target="{t}"{mode if i in external else ""}/>'
                   for i, k, t in items)
    return f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG}">{body}</Relationships>'


THEME = (f'<a:theme xmlns:a="{A}" name="Made-up"><a:themeElements><a:clrScheme name="Made-up">'
         + "".join(f'<a:{n}><a:srgbClr val="{v}"/></a:{n}>' for n, v in (
             ("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "1F1F1F"), ("lt2", "EEEEEE"), ("accent1", "4472C4"),
             ("accent2", "ED7D31"), ("accent3", "A5A5A5"), ("accent4", "FFC000"), ("accent5", "5B9BD5"),
             ("accent6", "70AD47"), ("hlink", "0563C1"), ("folHlink", "954F72")))
         + '</a:clrScheme><a:fontScheme name="Made-up"><a:majorFont><a:latin typeface="Arial"/><a:ea typeface=""/>'
         '<a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Arial"/><a:ea typeface=""/>'
         '<a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Made-up"><a:fillStyleLst/>'
         '<a:lnStyleLst/><a:effectStyleLst/><a:bgFillStyleLst/></a:fmtScheme></a:themeElements></a:theme>')

#: The redline review's mark of a copy (ooxml_slides::redline::marker), as a slide tag.
MARK = json.dumps({"v": 1, "kind": "changed", "of": 256, "save": "made-up-1", "base": "0123"})


def slide_xml(n: int, hidden: bool, copy: bool) -> tuple[str, list[tuple[str, str, str]], set[str], dict[str, bytes]]:
    """Slide ``n`` of a made-up deck: its XML, relationships, external ones and its own parts."""
    shapes = sp(2, "Title", '<p:ph type="title"/>', [f"Quarter {n} review"])
    shapes += sp(3, "Body", '<p:ph idx="1"/>', ["Revenue up", "Costs flat"])
    items = [("rIdL", "slideLayout", "../slideLayouts/slideLayout1.xml")]
    external: set[str] = set()
    parts: dict[str, bytes] = {}
    if n % 3 == 1:
        items.append(("rIdP", "image", f"../media/image{n}.png"))
        shapes += pic(4, f"Picture {n}", "rIdP", f"Made-up chart {n}")
        parts[f"ppt/media/image{n}.png"] = png(8 + n, 4)
    if n % 5 == 0:
        items.append(("rIdG", "image", "../media/shared.png"))
        shapes += pic(5, f"Shared {n}", "rIdG", "The shared logo")
    if n == 3:
        items.append(("rIdO", "oleObject", "../embeddings/oleObject1.bin"))
        shapes += ole(6, "rIdO")
    if n == 4:
        items.append(("rIdX", "image", "https://example.invalid/made-up.png"))
        external.add("rIdX")
        shapes += pic(7, "Linked", "rIdX", "A linked picture", "r:link")
    custom = ""
    if copy:
        items.append(("rIdT", "tags", f"../tags/tag{n}.xml"))
        parts[f"ppt/tags/tag{n}.xml"] = (f'<p:tagLst {NS}><p:tag name="UVRT_REDLINE" val=\'{MARK}\'/></p:tagLst>').encode()
        custom = '<p:custDataLst><p:tags r:id="rIdT"/></p:custDataLst>'
    show = ' show="0"' if hidden or copy else ""
    xml = f'<p:sld {NS}{show}><p:cSld><p:spTree>{TREE}{shapes}</p:spTree>{custom}</p:cSld></p:sld>'
    return xml, items, external, parts


def deck(count: int = 6, *, hidden: int | None = 2, copy: bool = True) -> bytes:
    """A made-up deck of ``count`` slides: slide ``hidden`` hidden, the last one a redline copy
    where ``copy``."""
    out = io.BytesIO()
    types = [("/ppt/presentation.xml", CT + "presentation.main+xml"),
             ("/ppt/slideMasters/slideMaster1.xml", CT + "slideMaster+xml"),
             ("/ppt/slideLayouts/slideLayout1.xml", CT + "slideLayout+xml"),
             ("/ppt/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme+xml")]
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        ids, prels = [], [("rIdM", "slideMaster", "slideMasters/slideMaster1.xml"), ("rIdT", "theme", "theme/theme1.xml")]
        for n in range(1, count + 1):
            xml, items, external, parts = slide_xml(n, hidden == n, copy and n == count)
            z.writestr(f"ppt/slides/slide{n}.xml", xml)
            z.writestr(f"ppt/slides/_rels/slide{n}.xml.rels", rels(items, external))
            for name, data in parts.items():
                z.writestr(name, data)
                if name.startswith("ppt/tags/"):
                    types.append(("/" + name, CT + "tags+xml"))
            ids.append(f'<p:sldId id="{255 + n}" r:id="rIdS{n}"/>')
            prels.append((f"rIdS{n}", "slide", f"slides/slide{n}.xml"))
            types.append((f"/ppt/slides/slide{n}.xml", CT + "slide+xml"))
        z.writestr("ppt/media/shared.png", png(16, 16))
        z.writestr("ppt/embeddings/oleObject1.bin", b"made-up object")
        z.writestr("ppt/presentation.xml", (
            f'<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rIdM"/></p:sldMasterIdLst>'
            f'<p:sldIdLst>{"".join(ids)}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/>'
            '<p:notesSz cx="6858000" cy="9144000"/></p:presentation>'))
        z.writestr("ppt/_rels/presentation.xml.rels", rels(prels))
        z.writestr("ppt/slideMasters/slideMaster1.xml", (
            f'<p:sldMaster {NS}><p:cSld><p:spTree>{TREE}</p:spTree></p:cSld>'
            '<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" '
            'accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>'
            '<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rIdL"/></p:sldLayoutIdLst></p:sldMaster>'))
        z.writestr("ppt/slideMasters/_rels/slideMaster1.xml.rels",
                   rels([("rIdL", "slideLayout", "../slideLayouts/slideLayout1.xml"), ("rIdT", "theme", "../theme/theme1.xml")]))
        z.writestr("ppt/slideLayouts/slideLayout1.xml",
                   f'<p:sldLayout {NS}><p:cSld><p:spTree>{TREE}</p:spTree></p:cSld></p:sldLayout>')
        z.writestr("ppt/slideLayouts/_rels/slideLayout1.xml.rels",
                   rels([("rIdM", "slideMaster", "../slideMasters/slideMaster1.xml")]))
        z.writestr("ppt/theme/theme1.xml", THEME)
        z.writestr("_rels/.rels", rels([("rId1", "officeDocument", "ppt/presentation.xml")]))
        overrides = "".join(f'<Override PartName="{n}" ContentType="{t}"/>' for n, t in types)
        z.writestr("[Content_Types].xml", (
            '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>'
            '<Default Extension="bin" ContentType="application/vnd.openxmlformats-officedocument.oleObject"/>'
            f'{overrides}</Types>'))
    return out.getvalue()


DECK = deck()


def read_all(source, **kwargs) -> str:
    with open_pptx(source, **kwargs) as d:
        return "".join(d.markdown())


@pytest.fixture(scope="module")
def text() -> str:
    return read_all(DECK)


def test_slides_read_as_markdown_hidden_labelled_and_copies_left_out(text):
    assert text.startswith("Slide 1\n\n# Quarter 1 review\n")
    assert "\nSlide 2 (hidden)\n\n# Quarter 2 review\n" in text
    assert "Quarter 6" not in text and "Slide 6" not in text, "the redline copy is left out"
    assert "[Embedded object: Excel.Sheet.12](ppt/embeddings/oleObject1.bin)" in text
    assert "![Made-up chart 1](ppt/media/image1.png" in text
    with open_pptx(deck(hidden=None, copy=False)) as d:
        whole = "".join(d.markdown())
        assert d.main_part == "ppt/presentation.xml"
    assert "\nSlide 6\n\n# Quarter 6 review\n" in whole and "(hidden)" not in whole


def test_counters_are_none_before_a_reading_ends_then_the_decks_own():
    with open_pptx(DECK) as d:
        assert d.counters() is None
        "".join(d.markdown())
        counters = d.counters()
    assert set(counters) == {"slides", "copies", "largest_slide", "outstanding_peak", "held_peak"}
    assert counters["copies"] == 1 and counters["slides"] >= 1 and counters["outstanding_peak"] == 0


def test_every_kind_of_source_reads_the_same(tmp_path, text):
    path = tmp_path / "made-up.pptx"
    path.write_bytes(DECK)
    assert read_all(path) == text
    assert read_all(str(path)) == text
    assert read_all(bytearray(DECK)) == text
    assert read_all(memoryview(DECK)) == text
    assert read_all(io.BytesIO(DECK)) == text
    with open(path, "rb") as f:
        f.seek(5)
        assert read_all(f) == text
        assert f.tell() == 5, "the caller's position is left as it is"
    with open(path, encoding="utf-8", errors="ignore") as f, pytest.raises(TypeError, match="open_pptx reads a binary"):
        read_all(f)


@pytest.mark.parametrize("size", [1, 7, 100, 65536])
def test_chunks_are_bounded_and_join_to_the_whole(size, text):
    with open_pptx(DECK) as d:
        chunks = list(d.markdown(size))
    assert all(len(c) <= size for c in chunks)
    assert "".join(chunks) == text
    sink = io.BytesIO()
    with open_pptx(DECK) as d:
        assert d.write_markdown(sink) == len(text)
    assert sink.getvalue().decode() == text


def test_records_carry_their_slide_heading_and_part(text):
    with open_pptx(DECK) as d:
        pictures, objects, media = d.pictures(), d.embedded(), d.media()
    assert all(isinstance(p, Picture) and isinstance(p, ooxml_edit.convert.Picture) for p in pictures)
    assert isinstance(objects[0], Embedded) and isinstance(objects[0], ooxml_edit.convert.Embedded)
    assert [p.ordinal for p in pictures] == list(range(1, len(pictures) + 1))
    assert [(p.slide, p.target) for p in pictures] == [
        (1, "ppt/media/image1.png"), (4, "ppt/media/image4.png"), (4, "https://example.invalid/made-up.png"),
        (5, "ppt/media/shared.png")]
    first = pictures[0]
    assert text[first.offset:].startswith("![Made-up chart 1](ppt/media/image1.png")
    assert (first.alt, first.title, first.heading, first.caption) == ("Made-up chart 1", "Picture 1",
                                                                     "Quarter 1 review", None)
    assert first.source_part == "ppt/slides/slide1.xml" and first.rel_id == "rIdP"
    assert (first.pixels, first.format, first.content_type) == ((9, 4), "png", "image/png")
    assert first.sha256 == hashlib.sha256(png(9, 4)).hexdigest()
    linked = pictures[2]
    assert linked.external and linked.sha256 is None and linked.pixels is None
    (obj,) = objects
    assert (obj.slide, obj.prog_id, obj.heading, obj.target) == (3, "Excel.Sheet.12", "Quarter 3 review",
                                                                  "ppt/embeddings/oleObject1.bin")
    assert text[obj.offset:].startswith("[Embedded object: Excel.Sheet.12]")
    assert obj.sha256 == hashlib.sha256(b"made-up object").hexdigest()
    assert all(isinstance(m, Media) for m in media)
    assert [m.target for m in media][-1] == "https://example.invalid/made-up.png", "external pictures last, once"
    assert {m.part for m in media if not m.external} == {"ppt/media/image1.png", "ppt/media/image4.png",
                                                         "ppt/media/shared.png"}
    with open_pptx(DECK) as d:
        assert all(p.sha256 is None for p in d.pictures(hash=False))


def test_open_part_and_a_closed_deck():
    with open_pptx(DECK) as d:
        with d.open_part("ppt/embeddings/oleObject1.bin") as f:
            assert f.read() == b"made-up object"
        with pytest.raises(KeyError, match="part_names"):
            d.open_part("ppt/none.xml")
        assert "ppt/slides/slide1.xml" in d.part_names()
    with pytest.raises(ValueError, match="within open_pptx's with block"):
        d.pictures()


def test_prepare_a_slide_picture():
    with open_pptx(DECK) as d:
        picture = d.pictures()[0]
        prepared = d.prepare(picture, max_side=4)
        with pytest.raises(ValueError, match="never fetched"):
            d.prepare(d.pictures()[2])
    assert isinstance(prepared, Prepared)
    assert prepared.sha256 == picture.sha256 and prepared.source_pixels == (9, 4)
    assert max(prepared.overview.pixels) <= 4


def zipped(entries: dict[str, bytes]) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as z:
        for name, data in entries.items():
            z.writestr(name, data)
    return out.getvalue()


def test_refusals_are_the_word_librarys_types():
    assert EncryptedDocumentError is WordEncrypted and PackageLimitError is WordLimit
    assert issubclass(NotAWordPackageError, NotAPackageError) and issubclass(NotAPackageError, ValueError)
    with pytest.raises(NotAPackageError) as refused:
        read_all(b"not a package")
    assert not isinstance(refused.value, NotAWordPackageError)
    with pytest.raises(NotAPackageError, match="presentation part"):
        read_all(zipped({"[Content_Types].xml": b"<Types xmlns='http://schemas.openxmlformats.org/package/"
                         b"2006/content-types'/>", "_rels/.rels": rels([]).encode()}))
    with pytest.raises(EncryptedDocumentError, match="password"):
        read_all(compound(["EncryptionInfo", "EncryptedPackage"]))
    with pytest.raises(NotAPackageError, match="legacy binary"):
        read_all(compound(["PowerPoint Document", "Current User"]))


def compound(names: list[str]) -> bytes:
    """A made-up compound file (as docx-agent's test_convert.py makes one): 512-byte
    sectors, the FAT in sector 0, the directory in sector 1 holding ``names``."""
    end, free = 0xFFFFFFFE, 0xFFFFFFFF
    header = bytearray(512)
    header[:8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"
    header[0x1E:0x20] = struct.pack("<H", 9)
    header[0x2C:0x30] = struct.pack("<I", 1)
    header[0x30:0x34] = struct.pack("<I", 1)
    header[0x44:0x48] = struct.pack("<I", end)
    for k in range(109):
        header[0x4C + 4 * k:0x50 + 4 * k] = struct.pack("<I", 0 if k == 0 else free)
    fat = bytearray(512)
    for k in range(128):
        fat[4 * k:4 * k + 4] = struct.pack("<I", {0: 0xFFFFFFFD, 1: end}.get(k, free))
    directory = bytearray(512)
    for i, name in enumerate(["Root Entry", *names][:4]):
        units = name.encode("utf-16-le")
        entry = bytearray(128)
        entry[: len(units)] = units
        entry[0x40:0x42] = struct.pack("<H", len(units) + 2)
        entry[0x42] = 5 if i == 0 else 2
        directory[i * 128:(i + 1) * 128] = entry
    return bytes(header + fat + directory)


def test_limits_are_settings_by_name_and_their_refusal_names_one():
    with pytest.raises(PackageLimitError) as refused:
        read_all(DECK, limits={"max_entries": 3})
    assert refused.value.limit == "max_entries"
    with pytest.raises(ValueError, match='no setting "max_slides"'):
        read_all(DECK, limits={"max_slides": 1})
    with pytest.raises(TypeError, match="limits must be a mapping"):
        read_all(DECK, limits=3)


def described(source, **kwargs) -> tuple[str, list[Picture], list[Embedded]]:
    with open_pptx(source) as d:
        out = "".join(d.markdown(**kwargs))
        return out, d.pictures(), d.embedded()


def test_a_mapping_and_a_callable_describe_after_the_markers_block(text):
    out, pictures, objects = described(DECK, picture_text={1: "A **bar** chart.", 3: "Linked."},
                                       embedded_text=lambda n: f"Object {n}.")
    assert "\n\nA **bar** chart.\n\n" in out and "\n\nObject 1.\n\n" in out
    assert out[pictures[0].offset:].startswith("![Made-up chart 1]")
    assert out[objects[0].offset:].startswith("[Embedded object:")
    assert out.replace("A **bar** chart.\n\n", "").replace("Linked.\n\n", "").replace("Object 1.\n\n", "") == text
    asked: list[int] = []
    assert described(DECK, picture_text=lambda n: asked.append(n))[0] == text
    assert asked == [1, 2, 3, 4], "once per marker, in order"


def test_a_description_that_is_not_text_names_its_ordinal():
    with pytest.raises(TypeError, match="picture 2"):
        described(DECK, picture_text={2: 7})


def test_futures_completed_out_of_order_give_the_same_text():
    order = {1: 0.06, 2: 0.0, 3: 0.03, 4: 0.01}

    def slow(n: int) -> str:
        time.sleep(order[n])
        return f"Picture {n} described."

    expected = described(DECK, picture_text=slow)[0]
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        out, pictures, _ = described(DECK, picture_text=lambda n: pool.submit(slow, n), ahead=2)
    assert out == expected
    assert all(out[p.offset:].startswith("![") for p in pictures)


def test_threads_converting_at_once_read_what_one_thread_reads(tmp_path, text):
    path = tmp_path / "made-up.pptx"
    path.write_bytes(DECK)
    failures: list[str] = []
    start = threading.Barrier(8)
    with open_pptx(DECK) as shared:
        expected = shared.pictures()

        def work(k: int) -> None:
            start.wait()
            for round_ in range(3):
                if read_all(path if k % 2 else DECK) != text:
                    failures.append(f"thread {k} round {round_}")
                if shared.pictures() != expected:
                    failures.append(f"thread {k}: shared records")

        threads = [threading.Thread(target=work, args=(k,)) for k in range(8)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
    assert failures == []


CHILD = r"""
import resource, sys
from pptx_agent.convert import open_pptx
def peak():
    rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    return rss if sys.platform == "darwin" else rss * 1024
start = peak()
with open_pptx(sys.argv[2]) as d:  # a deck of one slide: the font bundle's tables made
    "".join(d.markdown())
fonts = peak()
with open_pptx(sys.argv[1]) as d:
    opened, chars = peak(), 0
    for chunk in d.markdown():
        chars += len(chunk)
    slides = d.counters()["slides"]
print(start, fonts, opened, peak(), chars, slides)
"""


def test_a_deck_of_2000_slides_is_read_within_64_mb(tmp_path):
    """The plan's target (round 71, section 6): a made-up 2,000-slide deck read from a path, in
    a process of its own, its peak at most 64 MB above the interpreter with the library
    imported (the input is read by position, never held)."""
    path, small = tmp_path / "large.pptx", tmp_path / "small.pptx"
    path.write_bytes(deck(2000, hidden=7, copy=False))
    small.write_bytes(deck(1, hidden=None, copy=False))
    done = subprocess.run([sys.executable, "-c", CHILD, str(path), str(small)], capture_output=True, text=True,
                          timeout=900)
    assert done.returncode == 0, done.stderr
    start, fonts, opened, peak, chars, slides = map(int, done.stdout.split())
    assert slides == 2000 and chars > 0
    mib = 2**20
    print(f"\n2,000 slides, input {path.stat().st_size / mib:.1f} MiB: peak {(peak - start) / mib:.1f} MiB above "
          f"the interpreter, of which the font tables {(fonts - start) / mib:.1f} MiB, the open "
          f"{(opened - fonts) / mib:.1f} MiB, the reading {(peak - opened) / mib:.1f} MiB")
    assert peak - start <= 64 * mib


def context_requests(open_, source, before_chars: int, slow_last: bool, **kinds):
    """The requests a two-argument describer is given (by kind and ordinal), and the text:
    answered at once, or by futures finishing last first (``slow_last``)."""
    import time
    from concurrent.futures import ThreadPoolExecutor

    seen = {}

    def answer(ordinal: int, request, kind: str):
        seen[(kind, ordinal)] = request
        text = f"About {kind} {ordinal}."
        if not slow_last:
            return text
        return pool.submit(lambda: (time.sleep(0.02 * (5 - min(ordinal, 4))), text)[1])

    with ThreadPoolExecutor(4) as pool, open_(source) as doc:
        describers = {f"{k}_text": (lambda n, r, k=k: answer(n, r, k)) for k in kinds}
        text = "".join(doc.markdown(5, before_chars=before_chars, **describers))
    return seen, text


def check_context(open_, source, kinds, before_chars=30):
    """Each request's text before, offset and record are the plain reading's, whatever
    order the answers come in; the described text is a one-argument describer's."""
    import dataclasses

    with open_(source) as doc:
        plain = "".join(doc.markdown())
        records = {"picture": doc.pictures(hash=False)}
        if "embedded" in kinds:
            records["embedded"] = doc.embedded(hash=False)
        one = "".join(doc.markdown(5, **{f"{k}_text": (lambda n, k=k: f"About {k} {n}.") for k in kinds}))
    seen, text = context_requests(open_, source, before_chars, False, **{k: True for k in kinds})
    late, late_text = context_requests(open_, source, before_chars, True, **{k: True for k in kinds})
    assert text == late_text == one
    shown = {(k, r.ordinal) for k, rs in records.items() for r in rs if r.offset is not None}
    assert set(seen) == set(late) == shown
    for (kind, ordinal), request in seen.items():
        met = records[kind][ordinal - 1]
        assert (request.kind, request.ordinal, request.waiting) == (kind, ordinal, False)
        assert request.plain_offset == met.offset
        assert request.before == plain[max(0, met.offset - before_chars):met.offset]
        assert type(request.record) is type(met)
        assert request.record == dataclasses.replace(met, offset=None)
        other = late[(kind, ordinal)]
        assert (other.before, other.plain_offset, other.record) == (request.before, request.plain_offset,
                                                                   request.record)
    return seen


def test_a_two_argument_describer_gets_the_text_before_and_the_record():
    seen = check_context(open_pptx, DECK, ("picture", "embedded"))
    assert all(r.record.offset is None and r.record.sha256 is None for r in seen.values())


def test_cell_descriptions_is_accepted_and_changes_nothing():
    # a deck's table cells hold no picture
    with open_pptx(DECK) as doc:
        given = {"picture_text": lambda n: f"Line one {n}\n\nline two", "embedded_text": {1: "x\ny"}}
        inline = "".join(doc.markdown(**given))
        for cells in ("after_table", "auto"):
            assert "".join(doc.markdown(cell_descriptions=cells, **given)) == inline
        with pytest.raises(ValueError, match="cell_descriptions must be one of"):
            doc.markdown(cell_descriptions="below")
