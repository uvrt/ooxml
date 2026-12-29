"""The application's own font folders through the tool layer: ``Toolbox(font_dirs=...)``,
a session's own, or ``OOXML_FONT_DIRS`` -- for the layout (reflow, coverage, saving's
facts) and the render, in the worker process too.

Production: with Aptos only in an application's folder, docx2svg given
``font_dirs=[folder]`` laid a document out completely, and the ``render`` tool reported it
incomplete, Aptos missing.  The face here is an open one -- Cousine from the
``ooxml-fonts`` bundle, or Liberation Mono where CI installs it -- relabelled in a
temporary folder as a family nothing else answers to, so no system copy can stand in.
"""

from __future__ import annotations

import io
import json
import multiprocessing
import sys
import warnings
import zipfile
from pathlib import Path

import pytest

from ooxml_common.fonts import bundle_dir
from ooxml_common.fonts.sfnt import relabel
from ooxml_edit.tools import Toolbox

from docx2svg import ConvertOptions, rust
from docx_agent.tools import FORMAT, GROUPS, TOOLS
from pixels import pixels

FONT_DIRS_ENV = rust.core().FONT_DIRS_ENV

FAMILY = "Fontdirs Probe Mono"
_W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'
_CT = "application/vnd.openxmlformats-officedocument.wordprocessingml"
_REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"


def _open_face() -> Path | None:
    """An open monospaced face to relabel: the bundle's Cousine, else Liberation Mono."""
    bundle = bundle_dir()
    if bundle is not None and (bundle / "Cousine-Regular.ttf").is_file():
        return bundle / "Cousine-Regular.ttf"
    found = rust.word_fonts(ConvertOptions(font_dirs=[])).face("Liberation Mono")
    return Path(found) if found and found.endswith(".ttf") else None


@pytest.fixture(autouse=True)
def _no_environment(monkeypatch):
    monkeypatch.delenv(FONT_DIRS_ENV, raising=False)


@pytest.fixture
def folder(tmp_path) -> Path:
    source = _open_face()
    if source is None:
        pytest.skip("no open monospaced face here (ooxml-fonts, or fonts-liberation)")
    target = tmp_path / "app-fonts" / "probe"
    target.mkdir(parents=True)
    data = relabel(source.read_bytes(), FAMILY, bold=False, italic=False)
    (target / "FontdirsProbeMono-Regular.ttf").write_bytes(data)
    return tmp_path / "app-fonts"


def _document() -> bytes:
    """One page of text in the probe's family, A4."""
    run = f'<w:r><w:rPr><w:rFonts w:ascii="{FAMILY}" w:hAnsi="{FAMILY}"/></w:rPr><w:t>Licensed face</w:t></w:r>'
    styles = (f'<w:styles {_W}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="{FAMILY}" '
              f'w:hAnsi="{FAMILY}" w:cs="{FAMILY}"/><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults>'
              '<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>'
              '</w:styles>')
    document = (f'<w:document {_W}><w:body><w:p>{run}</w:p><w:sectPr><w:pgSz w:w="11906" w:h="16838"/>'
                '<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" '
                'w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>')
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        archive.writestr("[Content_Types].xml", (
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" '
            'ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" '
            f'ContentType="application/xml"/><Override PartName="/word/document.xml" '
            f'ContentType="{_CT}.document.main+xml"/><Override PartName="/word/styles.xml" '
            f'ContentType="{_CT}.styles+xml"/></Types>'))
        archive.writestr("_rels/.rels", (
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{_REL}/officeDocument" Target="word/document.xml"/></Relationships>'))
        archive.writestr("word/_rels/document.xml.rels", (
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{_REL}/styles" Target="styles.xml"/></Relationships>'))
        archive.writestr("word/document.xml", document)
        archive.writestr("word/styles.xml", styles)
    return buffer.getvalue()


def _absent(facts: dict) -> bool:
    """Whether the layout found the probe's face nowhere: named missing, or (since docx2svg's
    round 16, where a stand-in is installed: Courier New on a Mac with Office) laid out with
    an approximate substitute."""
    return FAMILY in facts.get("missing_fonts", []) or any(
        text.startswith(f"{FAMILY} -> ") for text in facts.get("substituted_fonts", []))


def _complete(facts: dict) -> bool:
    """Laid out completely, in the probe's own face."""
    return facts["complete"] and not _absent(facts)


def _box(**options) -> Toolbox:
    return Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, **options)


def _facts(box: Toolbox, **session_options) -> tuple[dict, dict, dict]:
    """The coverage ``render``, ``check`` and ``save_document`` report."""
    session = box.session(**session_options)
    session.open(_document(), "report.docx")
    render = box.dispatch(session, "render", {"doc": "d1", "pages": [1], "width": 400})
    check = box.dispatch(session, "check", {"doc": "d1", "include": ["reflow"]})
    save = box.dispatch(session, "save_document", {"doc": "d1", "name": "out.docx", "format": "docx"})
    assert render.ok and check.ok and save.ok, (render.error, check.error, save.error)
    return render.data["coverage"], check.data["reflow"]["coverage"], save.data["coverage"]


def test_the_toolbox_reaches_the_layout_and_the_worker(folder, monkeypatch):
    with _box(workers=1) as plain:
        assert all(_absent(facts) for facts in _facts(plain))

    with _box(workers=1, font_dirs=[folder]) as configured:
        assert all(_complete(facts) for facts in _facts(configured))
        # A session overrides the toolbox: [] is none (no environment variable either).
        assert all(_absent(facts) for facts in _facts(configured, font_dirs=[]))

    # The environment variable, read where the toolbox runs, reaches the worker too.
    monkeypatch.setenv(FONT_DIRS_ENV, str(folder))
    with _box(workers=1) as from_env:
        assert all(_complete(facts) for facts in _facts(from_env))
        assert all(_absent(facts) for facts in _facts(from_env, font_dirs=[]))


def test_in_process_the_render_draws_with_the_folder(folder):
    with _box(workers=0, font_dirs=[folder]) as box:
        session = box.session()
        session.open(_document(), "report.docx")
        render = box.dispatch(session, "render", {"doc": "d1", "pages": [1], "width": 400})
    assert render.ok and pixels(render.images[0].data)[0][0] == 400 and _complete(render.data["coverage"])


def test_the_definitions_and_prompt_do_not_change(folder):
    with _box() as plain, _box(font_dirs=[folder]) as configured:
        for provider in ("anthropic", "openai-responses"):
            assert json.dumps(plain.definitions(provider)) == json.dumps(configured.definitions(provider))
        assert plain.system_prompt() == configured.system_prompt()


# Python 3.14 made forkserver Linux's default start method (fork before).  The toolbox's
# pool names spawn itself; under each method this platform has, the layout and the folders
# handed to it cross to the worker the same.  fork only on Linux: macOS' system libraries
# are not safe to fork with threads running.
_METHODS = [method for method in multiprocessing.get_all_start_methods()
            if method != "fork" or sys.platform.startswith("linux")]


@pytest.mark.parametrize("method", _METHODS)
def test_the_worker_sees_the_folder_under(method, folder):
    with warnings.catch_warnings():
        # fork() with threads running is a DeprecationWarning since 3.12; this test asks.
        warnings.simplefilter("ignore", DeprecationWarning)
        with _box(workers=1, start_method=method, font_dirs=[folder]) as box:
            assert all(_complete(facts) for facts in _facts(box))
            assert not box.pool.in_process


def test_a_subprocess_worker_gets_the_folder_from_its_arguments(folder, monkeypatch, caplog):
    """What a daemonic process renders with (a Celery prefork child): the folders reach the
    worker as arguments, read where the toolbox runs -- not from the worker's own
    environment, fixed when it started; and the renderer is a registered task, so it runs
    in the worker, not in-process."""
    import logging
    import os

    from ooxml_edit.tools import SubprocessPool

    with caplog.at_level(logging.WARNING, "ooxml_edit.tools.worker"):
        with _box(runner=SubprocessPool(1)) as box:
            assert all(_absent(facts) for facts in _facts(box))     # starts the worker
            worker = box.pool.pids()
            monkeypatch.setenv(FONT_DIRS_ENV, str(folder))                 # set after it started
            assert all(_complete(facts) for facts in _facts(box))
            assert box.pool.pids() == worker and os.getpid() not in worker
    assert not [r for r in caplog.records if "not a registered" in r.getMessage()]
