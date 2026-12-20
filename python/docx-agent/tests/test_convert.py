"""``docx_agent.convert``: a Word document's body read as Markdown where the package lies
(round 67, P6).  Every document is made up here, with ``zipfile``."""

from __future__ import annotations

import io
import os
import struct
import subprocess
import sys
import threading
import zipfile

import pytest

import hashlib

import ooxml_edit.convert

from docx_agent.convert import (
    Embedded,
    EncryptedDocumentError,
    Media,
    NotAWordPackageError,
    PackageLimitError,
    Picture,
    open_docx,
)

W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
WP = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
PIC = "http://schemas.openxmlformats.org/drawingml/2006/picture"
O = "urn:schemas-microsoft-com:office:office"
V = "urn:schemas-microsoft-com:vml"
IMAGE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image"
OLE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject"


def png(width: int, height: int) -> bytes:
    """A PNG's signature and header: what a media description reads."""
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + struct.pack(">I", 13) + b"IHDR" + ihdr + b"\0\0\0\0" + b"\0" * 64


def paragraph(text: str, style: str | None = None) -> str:
    props = f'<w:pPr><w:pStyle w:val="{style}"/></w:pPr>' if style else ""
    return f"<w:p>{props}<w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r></w:p>"


def picture(rid: str, ordinal: int, alt: str, name: str) -> str:
    return (
        f'<w:p><w:r><w:drawing><wp:inline><wp:extent cx="952500" cy="476250"/>'
        f'<wp:docPr id="{ordinal}" name="{name}" descr="{alt}"/>'
        f'<a:graphic><a:graphicData uri="{PIC}"><pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="{name}"/>'
        f'<pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rid}"/></pic:blipFill>'
        f"<pic:spPr/></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
    )


def embedded_object(rid: str, prog_id: str) -> str:
    return (
        f'<w:p><w:r><w:object><v:shape id="s1" style="width:60pt;height:40pt"/>'
        f'<o:OLEObject Type="Embed" ProgID="{prog_id}" ShapeID="s1" r:id="{rid}"/></w:object></w:r></w:p>'
    )


def docx(body: str, *, rels: str = "", media: dict[str, bytes] | None = None,
         extra: dict[str, bytes] | None = None, method: int = zipfile.ZIP_DEFLATED) -> bytes:
    """A made-up Word package: ``body`` (WordprocessingML blocks) in its main part."""
    document = (
        f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        f'<w:document xmlns:w="{W}" xmlns:r="{R}" xmlns:wp="{WP}" xmlns:a="{A}" xmlns:pic="{PIC}" '
        f'xmlns:o="{O}" xmlns:v="{V}"><w:body>{body}<w:sectPr/></w:body></w:document>'
    )
    types = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Default Extension="png" ContentType="image/png"/>'
        '<Default Extension="tiff" ContentType="image/tiff"/>'
        '<Default Extension="bin" ContentType="application/vnd.openxmlformats-officedocument.oleObject"/>'
        '<Override PartName="/word/document.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
        "</Types>"
    )
    package_rels = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
        'officeDocument" Target="word/document.xml"/></Relationships>'
    )
    document_rels = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>'
    )
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", method) as z:
        z.writestr("[Content_Types].xml", types)
        z.writestr("_rels/.rels", package_rels)
        z.writestr("word/document.xml", document)
        z.writestr("word/_rels/document.xml.rels", document_rels)
        for name, data in (media or {}).items():
            z.writestr(name, data)
        for name, data in (extra or {}).items():
            z.writestr(name, data)
    return out.getvalue()


def rel(rid: str, kind: str, target: str, external: bool = False) -> str:
    mode = ' TargetMode="External"' if external else ""
    return f'<Relationship Id="{rid}" Type="{kind}" Target="{target}"{mode}/>'


TEXT = "".join(paragraph(f"Paragraph {k} of the made-up report, with *stars* and ü.") for k in range(1, 41))
PLAIN = docx(TEXT)
RICH = docx(
    paragraph("Quarterly notes")
    + picture("rIdImg1", 1, "A blue square", "Picture 1")
    + paragraph("Between the pictures.")
    + picture("rIdImg2", 2, "", "Picture 2")
    + picture("rIdExt", 3, "Far away", "Picture 3")
    + embedded_object("rIdOle", "Excel.Sheet.12"),
    rels=rel("rIdImg1", IMAGE, "media/image1.png")
    + rel("rIdImg2", IMAGE, "media/image2.png")
    + rel("rIdExt", IMAGE, "https://example.invalid/far.png", external=True)
    + rel("rIdOle", OLE, "embeddings/oleObject1.bin"),
    media={"word/media/image1.png": png(120, 80), "word/media/image2.png": png(16, 9)},
    extra={"word/embeddings/oleObject1.bin": b"made-up object"},
)


def read_all(source, **kwargs) -> str:
    with open_docx(source, **kwargs) as doc:
        return "".join(doc.markdown())


@pytest.fixture(scope="module")
def plain_text() -> str:
    return read_all(PLAIN)


def test_the_body_reads_as_markdown(plain_text):
    assert plain_text.startswith("Paragraph 1 of the made-up report, with \\*stars\\* and ü.")
    assert "Paragraph 40 of the made-up report" in plain_text
    assert plain_text.count("Paragraph ") == 40


def test_every_kind_of_source_reads_the_same(tmp_path, plain_text):
    path = tmp_path / "report.docx"
    path.write_bytes(PLAIN)
    assert read_all(str(path)) == plain_text
    assert read_all(path) == plain_text
    assert read_all(bytearray(PLAIN)) == plain_text
    assert read_all(memoryview(PLAIN)) == plain_text
    assert read_all(io.BytesIO(PLAIN)) == plain_text
    with path.open("rb") as f:
        f.seek(7)
        assert read_all(f) == plain_text
        # read through a descriptor of its own: the caller's position is left as it is
        assert f.tell() == 7
    with path.open("rb", buffering=0) as f:
        assert read_all(f) == plain_text


def test_a_text_file_object_is_refused(tmp_path):
    path = tmp_path / "report.docx"
    path.write_bytes(PLAIN)
    with path.open("r", encoding="latin-1") as f, pytest.raises(TypeError, match="mode 'rb'"):
        read_all(f)
    with pytest.raises(TypeError, match="a path, bytes or a binary file object"):
        read_all(42)


@pytest.mark.parametrize("size", [1, 7, 100, 65536])
def test_chunks_are_bounded_and_join_to_the_same_text(size, plain_text):
    with open_docx(PLAIN) as doc:
        chunks = list(doc.markdown(size))
    assert "".join(chunks) == plain_text
    assert all(1 <= len(c) <= size for c in chunks)
    assert all(len(c) == size for c in chunks[:-1])


def test_a_chunk_size_below_one_is_refused():
    with open_docx(PLAIN) as doc, pytest.raises(ValueError, match="at least 1"):
        doc.markdown(0)


def test_write_markdown_to_a_text_or_binary_sink(plain_text):
    with open_docx(PLAIN) as doc:
        text = io.StringIO()
        assert doc.write_markdown(text, chunk_chars=10) == len(plain_text)
        binary = io.BytesIO()
        doc.write_markdown(binary)
    assert text.getvalue() == plain_text
    assert binary.getvalue() == plain_text.encode("utf-8")


def test_pictures_and_embedded_objects_are_recorded_where_their_markers_are():
    with open_docx(RICH) as doc:
        text = "".join(doc.markdown(5))
        pictures, embedded = doc.pictures(), doc.embedded()
    assert '![A blue square](word/media/image1.png "Picture 1")' in text
    assert "[Embedded object: Excel.Sheet.12](word/embeddings/oleObject1.bin)" in text
    assert [p.ordinal for p in pictures] == [1, 2, 3]
    first = pictures[0]
    assert isinstance(first, Picture)
    assert (first.target, first.rel_id, first.source_part) == ("word/media/image1.png", "rIdImg1", "word/document.xml")
    assert (first.alt, first.title, first.size_emu, first.size_px) == (
        "A blue square", "Picture 1", (952500, 476250), (100, 50))
    for p in pictures:
        assert text[p.offset:].startswith("![")
    assert pictures[2].external and pictures[2].target == "https://example.invalid/far.png"
    [ole] = embedded
    assert (ole.prog_id, ole.target, ole.rel_id, ole.external) == (
        "Excel.Sheet.12", "word/embeddings/oleObject1.bin", "rIdOle", False)
    assert text[ole.offset:].startswith("[Embedded object: ")


def test_records_before_the_markdown_is_read_come_from_a_pass_of_their_own():
    with open_docx(RICH) as doc:
        early = doc.pictures(), doc.embedded()
        "".join(doc.markdown())
        assert (doc.pictures(), doc.embedded()) == early


def test_media_describes_the_pictures_without_decoding_them():
    with open_docx(RICH) as doc:
        media = doc.media()
    by_target = {m.target: m for m in media}
    one = by_target["word/media/image1.png"]
    assert isinstance(one, Media)
    assert (one.part, one.content_type, one.format, one.pixels, one.external) == (
        "word/media/image1.png", "image/png", "png", (120, 80), False)
    assert one.size == len(png(120, 80)) and one.compressed_size > 0
    assert by_target["word/media/image2.png"].pixels == (16, 9)
    far = by_target["https://example.invalid/far.png"]
    assert far.external and far.part is None and far.size is None


STYLES = (
    f'<w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/>'
    '</w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style>'
    '<w:style w:type="paragraph" w:styleId="Beschriftung"><w:name w:val="caption"/></w:style></w:styles>'
)
STYLES_REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles"
CAPTIONED = docx(
    paragraph("Results", "Heading1")
    + picture("rIdImg1", 1, "A blue square", "Picture 1")
    + paragraph("Figure 1: The three stages", "Beschriftung")
    + f'<w:tbl><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr>'
    f'<w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr>{paragraph("tall")}</w:tc>'
    f'<w:tc>{picture("rIdImg1", 2, "In a cell", "Picture 2")}</w:tc></w:tr><w:tr>'
    f'<w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc><w:tc>{paragraph("b")}</w:tc></w:tr></w:tbl>'
    + picture("rIdExt", 3, "Far away", "Picture 3")
    + embedded_object("rIdOle", "Excel.Sheet.12"),
    rels=rel("rIdImg1", IMAGE, "media/image1.png")
    + rel("rIdExt", IMAGE, "https://example.invalid/far.png", external=True)
    + rel("rIdOle", OLE, "embeddings/oleObject1.bin")
    + rel("rIdS", STYLES_REL, "styles.xml"),
    media={"word/media/image1.png": png(120, 80)},
    extra={"word/embeddings/oleObject1.bin": b"made-up object", "word/styles.xml": STYLES.encode()},
)


def test_the_records_are_ooxml_edits_shared_ones():
    assert Picture is ooxml_edit.convert.Picture
    assert Embedded is ooxml_edit.convert.Embedded
    assert Media is ooxml_edit.convert.Media


def test_pictures_carry_caption_heading_digest_and_their_parts_description():
    digest = hashlib.sha256(png(120, 80)).hexdigest()
    with open_docx(CAPTIONED) as doc:
        text = "".join(doc.markdown())
        first, cell, far = doc.pictures()
        [ole] = doc.embedded()
        media = {m.target: m for m in doc.media()}
    assert (first.caption, first.heading) == ("Figure 1: The three stages", "Results")
    assert (first.sha256, first.pixels, first.format, first.content_type) == (digest, (120, 80), "png", "image/png")
    # in a table written as HTML: its offset is its <img
    assert text[cell.offset:].startswith('<img src="word/media/image1.png"')
    assert (cell.caption, cell.heading, cell.sha256) == (None, "Results", digest)
    assert far.external and (far.sha256, far.pixels, far.format, far.content_type) == (None, None, None, None)
    assert ole.sha256 == hashlib.sha256(b"made-up object").hexdigest() and ole.heading == "Results"
    assert media["word/media/image1.png"].sha256 == digest
    assert media["https://example.invalid/far.png"].sha256 is None


def test_hash_false_reads_no_part_for_a_digest():
    with open_docx(CAPTIONED) as doc:
        pictures = doc.pictures(hash=False)
        assert all(p.sha256 is None for p in pictures)
        assert pictures[0].pixels == (120, 80)
        assert all(m.sha256 is None for m in doc.media(hash=False))
        assert all(e.sha256 is None for e in doc.embedded(hash=False))
        with pytest.raises(TypeError, match="hash must be True or False"):
            doc.pictures(hash=1)


def test_open_part_reads_a_part_as_it_is_inflated():
    with open_docx(RICH) as doc:
        assert "word/embeddings/oleObject1.bin" in doc.part_names()
        with doc.open_part("word/embeddings/oleObject1.bin") as f:
            assert f.size == len(b"made-up object")
            assert f.read(4) == b"made"
            assert f.read() == b"-up object"
            assert f.read() == b""
        with doc.open_part("word/media/image1.png") as f:
            assert f.read() == png(120, 80)
        with pytest.raises(KeyError, match="part_names"):
            doc.open_part("word/media/nothing.png")


def test_counters_are_none_before_a_reading_ends_then_the_documents_own():
    with open_docx(PLAIN) as doc:
        assert doc.counters() is None, "no reading has ended"
        chunks = doc.markdown(100)
        next(chunks)
        assert doc.counters() is None, "a reading part way is not one that ended"
        text = "".join(chunks)
        counters = doc.counters()
        assert counters is not doc.counters(), "a new dict each call"
    assert set(counters) == {"paragraphs", "pictures", "window_peak", "largest_block", "code_held",
                             "outstanding_peak", "held_peak"}
    assert counters["paragraphs"] == 40 and counters["pictures"] == 0 and text
    with open_docx(PLAIN) as doc:
        doc.pictures()
        assert doc.counters()["paragraphs"] == 40, "pictures() before a reading reads the package once"
    with pytest.raises(ValueError, match="closed"):
        doc.counters()


def test_a_closed_document_says_so():
    with open_docx(PLAIN) as doc:
        pass
    with pytest.raises(ValueError, match="closed"):
        doc.markdown()


def compound(names: list[str]) -> bytes:
    """A made-up compound file: 512-byte sectors, the FAT in sector 0, the directory in
    sector 1 holding ``names``."""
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


def test_refusals_are_typed():
    with pytest.raises(EncryptedDocumentError, match="password"):
        read_all(compound(["EncryptionInfo", "EncryptedPackage"]))
    with pytest.raises(NotAWordPackageError, match="legacy binary"):
        read_all(compound(["WordDocument", "1Table"]))
    with pytest.raises(NotAWordPackageError, match="not a ZIP"):
        read_all(b"not a package at all")
    no_types = io.BytesIO()
    with zipfile.ZipFile(no_types, "w") as z:
        z.writestr("word/document.xml", "<w:document/>")
    with pytest.raises(NotAWordPackageError, match=r"\[Content_Types\].xml"):
        read_all(no_types.getvalue())
    # an OPC package whose main part is a workbook's
    workbook = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(PLAIN)) as source, zipfile.ZipFile(workbook, "w") as target:
        for name in source.namelist():
            data = source.read(name)
            if name == "[Content_Types].xml":
                data = data.replace(b"wordprocessingml.document.main+xml", b"spreadsheetml.sheet.main+xml")
            target.writestr(name, data)
    workbook = workbook.getvalue()
    with pytest.raises(NotAWordPackageError, match="not a Word document"):
        read_all(workbook)


def test_limits_are_settings_by_name_and_their_refusal_names_one():
    with pytest.raises(PackageLimitError) as refused:
        read_all(PLAIN, limits={"max_entries": 2})
    assert refused.value.limit == "max_entries" and refused.value.value == 2
    with pytest.raises(PackageLimitError) as refused:
        read_all(PLAIN, limits={"max_depth": 2})
    assert refused.value.limit == "max_depth"
    with pytest.raises(ValueError, match='no setting "max_size"; the settings are max_entries'):
        read_all(PLAIN, limits={"max_size": 1})
    with pytest.raises(TypeError, match="mapping"):
        read_all(PLAIN, limits=[("max_entries", 2)])
    # raised far past the defaults: nothing caps the package beyond them
    assert read_all(PLAIN, limits={"max_total_size": 64 << 30}) == read_all(PLAIN)


COMMENTS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments"
COMMENTED = docx(
    '<w:p><w:r><w:t xml:space="preserve">Revenue </w:t></w:r><w:commentRangeStart w:id="0"/>'
    '<w:r><w:t>grew</w:t></w:r></w:p><w:p><w:r><w:t>by half</w:t></w:r><w:commentRangeEnd w:id="0"/>'
    '<w:r><w:commentReference w:id="0"/></w:r><w:r><w:t xml:space="preserve"> this year.</w:t></w:r></w:p>',
    rels=rel("rIdC", COMMENTS, "comments.xml"),
    extra={"word/comments.xml": (
        f'<w:comments xmlns:w="{W}"><w:comment w:id="0" w:author="Ann"><w:p><w:r><w:t>Source?</w:t></w:r>'
        f'</w:p></w:comment><w:comment w:id="1"><w:p><w:r><w:t>Unanchored, no author.</w:t></w:r></w:p>'
        "</w:comment></w:comments>"
    ).encode()},
)


def test_comments_are_listed_with_their_anchors_when_asked_for(tmp_path):
    body = "Revenue grew\n\nby half this year.\n"
    assert read_all(COMMENTED) == body
    listed = body + '\n> Comment (Ann): Source?\\\n> On: "grew by half"\n\n> Comment: Unanchored, no author.\n'
    assert read_all(COMMENTED, comments=True) == listed
    path = tmp_path / "commented.docx"
    path.write_bytes(COMMENTED)
    assert read_all(path, comments=True) == listed
    with path.open("rb") as f:
        assert read_all(f, comments=True) == listed
    assert read_all(PLAIN, comments=True) == read_all(PLAIN)
    with pytest.raises(TypeError, match="comments must be True or False, not 'yes'"):
        read_all(COMMENTED, comments="yes")


CHILD = r"""
import resource, sys
from docx_agent.convert import open_docx
def peak():
    rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    return rss if sys.platform == "darwin" else rss * 1024
with open_docx(sys.argv[1]) as doc:
    before, total = peak(), 0
    with doc.open_part("word/embeddings/big.bin") as f:
        while chunk := f.read(1 << 20):
            total += len(chunk)
    print(total, peak() - before)
"""


def test_a_large_part_is_read_with_flat_memory(tmp_path):
    block = os.urandom(1 << 12)
    big = block * (100 * 256)  # 100 MiB, deflated to a fraction of it
    path = tmp_path / "big.docx"
    path.write_bytes(docx(TEXT, extra={"word/embeddings/big.bin": big}))
    del big
    done = subprocess.run([sys.executable, "-c", CHILD, str(path)], capture_output=True, text=True, timeout=600)
    assert done.returncode == 0, done.stderr
    total, growth = map(int, done.stdout.split())
    assert total == 100 << 20
    assert growth < 32 << 20, f"peak memory grew {growth / 2**20:.1f} MiB reading a 100 MiB part"


def test_threads_converting_at_once_read_what_one_thread_reads(tmp_path):
    """Eight threads, one process, each its own documents and one shared: the same text and
    records as one thread reads.  On the free-threaded build (3.15t, the nightly
    freethreading.yml leg) they run in parallel; elsewhere the GIL takes turns."""
    path = tmp_path / "rich.docx"
    path.write_bytes(RICH)
    sources = [PLAIN, RICH, path]
    expected = [read_all(s) for s in sources]
    with open_docx(RICH) as shared_doc:
        shared_pictures = shared_doc.pictures()
        failures: list[str] = []
        start = threading.Barrier(8)

        def work(k: int) -> None:
            start.wait()
            for round_ in range(5):
                for i, source in enumerate(sources):
                    with open_docx(source) as doc:
                        text = "".join(doc.markdown(97 + k))
                    if text != expected[i]:
                        failures.append(f"thread {k} round {round_} source {i}")
                if shared_doc.pictures() != shared_pictures:
                    failures.append(f"thread {k}: shared records")

        threads = [threading.Thread(target=work, args=(k,)) for k in range(8)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
    assert failures == []


def test_one_iterator_shared_by_threads_hands_each_chunk_once(plain_text):
    with open_docx(PLAIN) as doc:
        chunks = doc.markdown(3)
        got: list[list[str]] = [[] for _ in range(4)]

        def take(k: int) -> None:
            for chunk in chunks:
                got[k].append(chunk)

        threads = [threading.Thread(target=take, args=(k,)) for k in range(4)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
    assert sum(len(g) for g in got) == -(-len(plain_text) // 3)
    assert sorted(c for g in got for c in g) == sorted(plain_text[i:i + 3] for i in range(0, len(plain_text), 3))



# Descriptions written into the Markdown (round 71, A2): the supply protocol.

def described_text(source, **kwargs) -> tuple[str, list[Picture], list[Embedded]]:
    with open_docx(source) as doc:
        text = "".join(doc.markdown(7, **kwargs))
        return text, doc.pictures(), doc.embedded()


def test_a_mapping_describes_pictures_after_their_paragraph_and_offsets_follow():
    text, pictures, embedded = described_text(RICH, picture_text={1: "A *blue* square\n\non white", 2: None})
    assert '![A blue square](word/media/image1.png "Picture 1")\n\nA *blue* square\n\non white\n\n' in text
    for p in pictures:
        assert text[p.offset:].startswith("![")
    assert text[embedded[0].offset:].startswith("[Embedded object: ")


def test_a_callable_is_asked_once_per_marker_in_order():
    asked: list[int] = []

    def describe(ordinal: int) -> str:
        asked.append(ordinal)
        return f"Picture {ordinal}, described."

    text, _, _ = described_text(RICH, picture_text=describe, embedded_text=lambda n: f"Object {n}")
    assert asked == [1, 2, 3]
    assert text.endswith("(word/embeddings/oleObject1.bin)\n\nObject 1\n")
    assert "\n\nPicture 3, described.\n" in text


def test_no_text_reads_as_without_descriptions():
    plain = read_all(RICH)
    assert described_text(RICH, picture_text=lambda n: None, embedded_text={})[0] == plain
    assert described_text(RICH, picture_text=lambda n: "")[0] == plain


def test_a_description_that_is_not_text_names_its_ordinal():
    with pytest.raises(TypeError, match="picture 2 must be a str or None, not int"):
        described_text(RICH, picture_text={1: "fine", 2: 5})
    with pytest.raises(TypeError, match="picture_text must be a mapping"):
        described_text(RICH, picture_text=5)
    with pytest.raises(ValueError, match="ahead must be an int of at least 1"):
        described_text(RICH, picture_text={}, ahead=0)


def test_an_exception_from_the_callable_ends_the_reading_and_earlier_chunks_stay():
    plain = read_all(RICH)
    got: list[str] = []

    def describe(ordinal: int) -> str:
        if ordinal == 2:
            raise LookupError("no description service")
        return "first"

    with open_docx(RICH) as doc:
        with pytest.raises(LookupError, match="no description service"):
            for chunk in doc.markdown(3, picture_text=describe):
                got.append(chunk)
    text = "".join(got)
    marker = '![A blue square](word/media/image1.png "Picture 1")'
    assert plain.startswith(text.replace("\n\nfirst", "", 1)) and marker in text


def test_re_entry_into_the_same_reading_is_refused():
    with open_docx(RICH) as doc:
        chunks = doc.markdown(picture_text=lambda n: next(chunks))
        with pytest.raises(ValueError, match="generator already executing"):
            list(chunks)


def test_write_markdown_writes_the_descriptions():
    sink = io.StringIO()
    with open_docx(RICH) as doc:
        written = doc.write_markdown(sink, picture_text={1: "described"})
    assert written == len(sink.getvalue()) and "\n\ndescribed\n" in sink.getvalue()


def test_answers_in_any_order_give_the_same_text():
    """The core's protocol under the generator: requests held until the reading waits, then
    answered last first."""
    expected = described_text(RICH, picture_text=lambda n: f"d{n}", embedded_text=lambda n: f"e{n}")[0]
    with open_docx(RICH) as doc:
        chunks = doc._open().markdown(5, True, True, 64, 8 << 20)
        pending, text = [], []
        for item in chunks:
            if isinstance(item, str):
                text.append(item)
            elif item.waiting:
                for request in reversed(pending):
                    chunks.supply(request.kind, request.ordinal,
                                  f"{'d' if request.kind == 'picture' else 'e'}{request.ordinal}")
                pending.clear()
            else:
                assert item.context == "block"
                pending.append(item)
        with pytest.raises(ValueError, match="ended"):
            chunks.supply("picture", 1, None)
    assert "".join(text) == expected


SERIES = docx(
    "".join(paragraph(f"Figure {k}") + picture("rIdImg1", k, f"Figure {k}", f"Picture {k}") for k in range(1, 21)),
    rels=rel("rIdImg1", IMAGE, "media/image1.png"),
    media={"word/media/image1.png": png(10, 10)},
)


def test_futures_run_side_by_side_within_the_bounds():
    from concurrent.futures import ThreadPoolExecutor

    lock = threading.Lock()
    flying, most = 0, 0
    four = threading.Event()

    def describe(ordinal: int) -> str:
        nonlocal flying, most
        with lock:
            flying += 1
            most = max(most, flying)
            if flying >= 4:
                four.set()
        four.wait(10)
        with lock:
            flying -= 1
        return f"Figure {ordinal}, described."

    with ThreadPoolExecutor(4) as pool, open_docx(SERIES) as doc:
        text = "".join(doc.markdown(picture_text=lambda n: pool.submit(describe, n)))
        counters = doc.counters()
    assert most >= 4
    assert [line for line in text.split("\n") if line.endswith("described.")] == [
        f"Figure {k}, described." for k in range(1, 21)]
    assert counters["outstanding_peak"] <= 64
    with open_docx(SERIES) as doc:
        bounded = "".join(doc.markdown(picture_text=lambda n: f"Figure {n}, described.", ahead=2,
                                       max_held_bytes=100))
        counters = doc.counters()
    assert bounded == text
    assert counters["outstanding_peak"] <= 2 and counters["held_peak"] <= 300, counters


def test_threads_with_blocking_describers_fed_from_another_thread():
    """Eight threads, each reading its own document, each callable blocking until the main
    thread answers it: the interpreter is never held while one waits (3.15t: in parallel)."""
    import queue

    asks: queue.Queue = queue.Queue()
    results: dict[int, str] = {}

    def work(k: int) -> None:
        def describe(ordinal: int) -> str:
            answer: queue.Queue = queue.Queue()
            asks.put((k, ordinal, answer))
            return answer.get(timeout=30)

        with open_docx(RICH) as doc:
            results[k] = "".join(doc.markdown(11, picture_text=describe))

    threads = [threading.Thread(target=work, args=(k,)) for k in range(8)]
    for t in threads:
        t.start()
    for _ in range(8 * 3):
        k, ordinal, answer = asks.get(timeout=30)
        answer.put(f"thread {k} picture {ordinal}")
    for t in threads:
        t.join()
    for k in range(8):
        for ordinal in (1, 2, 3):
            assert f"\n\nthread {k} picture {ordinal}\n" in results[k]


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


def test_a_two_argument_describer_gets_the_text_before_and_the_record_with_its_caption():
    seen = check_context(open_docx, CAPTIONED, ("picture", "embedded"))
    first = seen[("picture", 1)]
    assert first.record.caption == "Figure 1: The three stages"
    assert first.before.endswith("# Results\n\n") and first.record.pixels == (120, 80)
    assert seen[("embedded", 1)].record.prog_id == "Excel.Sheet.12"
    # a mapping is asked as before
    with open_docx(CAPTIONED) as doc:
        assert "".join(doc.markdown(picture_text={1: "x"}, before_chars=10)) == "".join(
            doc.markdown(picture_text={1: "x"}))


@pytest.mark.parametrize("bad", [65537, -1, True, 2.0, "9"])
def test_before_chars_is_refused_past_its_limit(bad):
    with open_docx(CAPTIONED) as doc:
        with pytest.raises(ValueError, match="before_chars must be None or an int from 0 to 65,536"):
            doc.markdown(picture_text=lambda n, r: None, before_chars=bad)
    with open_docx(CAPTIONED) as doc:
        assert "".join(doc.markdown(picture_text=lambda n, r: None, before_chars=65536)) == "".join(doc.markdown())


def cell_read(cell_descriptions: str, slow_last: bool, answers: dict[int, str | None]):
    """The text of CAPTIONED with each picture described (in a table cell or not) as
    ``answers`` says, answered at once or by futures finishing last first, and the
    requests' contexts."""
    import time
    from concurrent.futures import ThreadPoolExecutor

    contexts = {}

    def answer(ordinal: int, request):
        contexts[ordinal] = request.context
        text = answers.get(ordinal)
        if not slow_last:
            return text
        return pool.submit(lambda: (time.sleep(0.02 * (4 - ordinal)), text)[1])

    with ThreadPoolExecutor(4) as pool, open_docx(CAPTIONED) as doc:
        text = "".join(doc.markdown(7, picture_text=answer, before_chars=0, cell_descriptions=cell_descriptions))
        cell = doc.pictures(hash=False)[1]
    assert text[cell.offset:].startswith('<img src="word/media/image1.png"')
    return text, contexts


def test_a_cells_description_goes_after_the_table_as_a_note_it_points_to():
    transcribed = "The screen lists:\n\n| Stage | Days |\n|---|---|\n| Draft | 3 |"
    answers = {1: "Above.", 2: transcribed, 3: None}
    text, contexts = cell_read("after_table", False, answers)
    assert cell_read("after_table", True, answers) == (text, contexts)
    assert contexts == {1: "block", 2: "after_table", 3: "block"}
    assert 'title="Picture 2">[^picture-2]</p></td>' in text
    note = ("</table>\n\n[^picture-2]: The screen lists:\n\n    | Stage | Days |\n    |---|---|\n"
            "    | Draft | 3 |\n\n![Far away]")
    assert note in text
    # auto: a line stays in its cell, a transcription goes after the table
    auto, contexts = cell_read("auto", True, answers)
    assert auto == text and contexts[2] == "cell"
    short, _ = cell_read("auto", False, {2: "A blue square"})
    assert 'title="Picture 2"> A blue square</p></td>' in short and "[^picture-2]" not in short
    # inline, the default: as without the option, byte for byte
    inline, _ = cell_read("inline", True, answers)
    with open_docx(CAPTIONED) as doc:
        assert inline == "".join(doc.markdown(7, picture_text=answers))
    assert "The screen lists:<br>| Stage | Days |" in inline
    # nothing to say: no pointer, no note
    for cells in ("after_table", "auto"):
        assert cell_read(cells, True, {2: " \n"})[0] == cell_read("inline", True, {})[0]


@pytest.mark.parametrize("bad", ["after", "", None, 1])
def test_cell_descriptions_is_refused_unless_one_of_three(bad):
    with open_docx(CAPTIONED) as doc:
        with pytest.raises(ValueError, match="cell_descriptions must be one of 'inline', 'after_table', 'auto'"):
            doc.markdown(picture_text={2: "x"}, cell_descriptions=bad)
    assert ooxml_edit.convert.CELL_DESCRIPTIONS == ("inline", "after_table", "auto")
