"""The module ``ooxml_core`` itself (internal: decision D6, used by ooxml-edit's facade and
docx2svg): its tool specs are the registry's exports, and on a free-threaded build it keeps the
interpreter lock off.  The Rust host's sessions are tested through the facade (docx-agent's
suite, the host goldens' facade replay) and in ``crates/ooxml-host``."""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import sysconfig
from pathlib import Path

import ooxml_core
import pytest


def test_tool_specs_are_the_exports():
    specs = json.loads(ooxml_core.tool_specs("docx"))
    # the registry's tools in registration order (ooxml-session's tests/integration/registry.rs holds each
    # to its golden export): describe first, read_batch over the others last, each once
    names = [s["name"] for s in specs]
    assert names[0] == "describe" and names[-1] == "read_batch" and len(set(names)) == len(names)
    assert {"word_read", "word_set_text"} <= set(names)
    # decks: every deck tool defined in Rust
    decks = [s["name"] for s in json.loads(ooxml_core.tool_specs("pptx"))]
    assert {"ppt_read_slides", "ppt_set_text", "describe", "edit_chart"} <= set(decks)
    assert decks[-1] == "read_batch" and len(set(decks)) == len(decks)
    # workbooks: every workbook tool defined in Rust
    books = [s["name"] for s in json.loads(ooxml_core.tool_specs("xlsx"))]
    assert {"xlsx_read", "xlsx_set_cells", "describe", "find_text", "save_document"} <= set(books)
    assert books[-1] == "read_batch" and len(set(books)) == len(books)
    # the data tools, offered by a host with a data folder
    data = json.loads(ooxml_core.tool_specs("data"))
    assert {"data_open", "data_query", "data_profile", "data_close"} <= {s["name"] for s in data}
    with pytest.raises(ValueError):
        ooxml_core.tool_specs("doc")



def test_the_font_bundle_is_found_at_import():
    # ooxml-core depends on ooxml-fonts: the folder of its files, which every host draws decks with
    import ooxml_fonts

    assert ooxml_core.FONT_BUNDLE is not None
    assert Path(ooxml_core.FONT_BUNDLE).resolve() == ooxml_fonts.FILES_DIR
    assert any(Path(ooxml_core.FONT_BUNDLE).glob("Carlito-*.ttf"))


def _host_in(tmp_path: Path, prelude: str, path: list[str] | None = None) -> subprocess.CompletedProcess[str]:
    """A fresh interpreter that runs ``prelude``, imports the module and makes a host, printing
    ``FONT_BUNDLE`` and the host's refusal, if any."""
    code = (f"{prelude}\nimport ooxml_core\nprint(repr(ooxml_core.FONT_BUNDLE))\n"
            "try:\n    ooxml_core.Host()\nexcept ValueError as e:\n    print('refused:', e)\nelse:\n    print('made')\n")
    env = dict(os.environ)
    if path:
        env["PYTHONPATH"] = os.pathsep.join([*path, env.get("PYTHONPATH", "")])
    return subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, env=env, cwd=tmp_path,
                          check=True, timeout=300)


def test_a_host_without_the_font_bundle_is_refused(tmp_path):
    # the module still imports; a host says what to install
    out = _host_in(tmp_path, "import sys\nsys.modules['ooxml_fonts'] = None").stdout
    assert out.startswith("None\n"), out
    assert "refused: the font bundle is missing" in out and "install ooxml-fonts==" in out, out


def test_a_host_with_another_release_of_the_font_bundle_is_refused(tmp_path):
    import ooxml_fonts

    # a made-up ooxml_fonts ahead of the installed one: its files the bundle's, one changed
    package = tmp_path / "site" / "ooxml_fonts"
    files = package / "files"
    files.mkdir(parents=True)
    (package / "__init__.py").write_text("", encoding="utf-8")
    for face in Path(ooxml_fonts.FILES_DIR).glob("*.ttf"):
        if face.name == "Lato-Regular.ttf":
            data = bytearray(face.read_bytes())
            data[-1] ^= 0xFF
            (files / face.name).write_bytes(bytes(data))
        else:
            shutil.copyfile(face, files / face.name)
    out = _host_in(tmp_path, "", [str(tmp_path / "site")]).stdout
    assert str(files) in out.splitlines()[0], out
    assert "refused: the font bundle at" in out and "different Lato-Regular.ttf (SHA-256" in out, out
    assert "install ooxml-fonts==" in out, out


def test_a_host_with_the_installed_bundle_is_made(tmp_path):
    assert _host_in(tmp_path, "").stdout.splitlines()[-1] == "made"


def test_the_module_keeps_a_free_threaded_build_free():
    if not sysconfig.get_config_var("Py_GIL_DISABLED"):
        pytest.skip("not a free-threaded build")
    assert not sys._is_gil_enabled()


def test_the_session_api_of_before_is_gone():
    # Phase 3 E2: the process's own sessions went with the Python host of Word documents
    for name in ("Session", "CallOptions", "CallDocuments", "CallLayout", "CallWriting", "CallContext",
                 "CancelToken", "Limits", "StepGroup", "GroupMark"):
        assert not hasattr(ooxml_core, name), name
