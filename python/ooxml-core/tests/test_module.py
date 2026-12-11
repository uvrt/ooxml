"""The module ``ooxml_core`` itself (internal: decision D6, used by ooxml-edit's facade and
docx2svg): its tool specs are the registry's exports, and on a free-threaded build it keeps the
interpreter lock off.  The Rust host's sessions are tested through the facade (docx-agent's
suite, the host goldens' facade replay) and in ``crates/ooxml-host``."""
from __future__ import annotations

import json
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
    # decks: every deck tool defined in Rust (each refused as not supported until its port)
    decks = [s["name"] for s in json.loads(ooxml_core.tool_specs("pptx"))]
    assert {"ppt_read_slides", "ppt_set_text", "describe", "edit_chart"} <= set(decks)
    assert decks[-1] == "read_batch" and len(set(decks)) == len(decks)
    # workbooks: every workbook tool defined in Rust (each refused as not supported until its port)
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


def test_the_module_keeps_a_free_threaded_build_free():
    if not sysconfig.get_config_var("Py_GIL_DISABLED"):
        pytest.skip("not a free-threaded build")
    assert not sys._is_gil_enabled()


def test_the_session_api_of_before_is_gone():
    # Phase 3 E2: the process's own sessions went with the Python host of Word documents
    for name in ("Session", "CallOptions", "CallDocuments", "CallLayout", "CallWriting", "CallContext",
                 "CancelToken", "Limits", "StepGroup", "GroupMark"):
        assert not hasattr(ooxml_core, name), name
