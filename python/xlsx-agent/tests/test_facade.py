"""xlsx-agent as the facade over the Rust host (Phase 4, S3).

- The definitions a toolbox of workbooks sends are xlsx-agent 0.1.43's, byte for byte, for
  every provider (the frozen reference's, ``crates/ooxml-oracle/frozen/xlsx-agent/definitions``),
  but for the tools a registered decision changed or added (``changed-definitions.toml``).
- A workbook opens, saves and closes on the host byte for byte: every part as the file stored it.
- The application's configuration is checked for its form by the host; a workbook with
  declared tables, a redaction or a write policy opens.
- A toolbox of workbooks and documents holds both on the host; a Word call that names a
  workbook's table reads its saved values (X1).
"""

from __future__ import annotations

import io
import json
import zipfile
from pathlib import Path
from typing import Any

import pytest

from ooxml_edit.tools import Toolbox

from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS, ConfigurationError, format, narrow, policy

ROOT = Path(__file__).resolve().parents[3]
FROZEN = ROOT / "crates" / "ooxml-oracle" / "frozen" / "xlsx-agent" / "definitions"
INPUTS = ROOT / "crates" / "ooxml-oracle" / "frozen" / "xlsx-agent" / "streams" / "inputs"
#: The providers and their variants frozen (frozen_streams.py's ``definitions``).
SENT = {"anthropic": True, "anthropic.undeferred": False, "openai-responses": True,
        "openai-responses.undeferred": False, "openai-chat": True}


def _workbook() -> Path:
    from conftest import workbook_paths

    return workbook_paths()[0]


@pytest.fixture(scope="module")
def toolbox():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
        yield box


#: The tools a registered decision changed or added since 0.1, each with its decision id
#: (crates/ooxml-oracle/changed-definitions.toml, decisions.toml): left out of the comparison,
#: held by the committed specs (test_tool_specs.py) instead.
def changed(library: str) -> dict[str, str]:
    """The file's ``[library]`` table, ``tool = "decision id"`` per line (Python 3.10 has no
    tomllib)."""
    out, table = {}, None
    listed = ROOT / "crates" / "ooxml-oracle" / "changed-definitions.toml"
    for line in listed.read_text(encoding="utf-8").splitlines():
        line = line.split("#", 1)[0].strip()
        if line.startswith("["):
            table = line.strip("[]").strip()
        elif "=" in line and table == library:
            tool, decision = (part.strip() for part in line.split("=", 1))
            out[tool] = decision.strip('"')
    return out


CHANGED = changed("xlsx")


def _name(definition: dict) -> str:
    return definition.get("name") or definition.get("function", {}).get("name", "")


def _groups(value: Any, tools: set[str]) -> set[str]:
    """The namespaces in ``value`` holding one of ``tools``."""
    if isinstance(value, list):
        return set().union(*(_groups(v, tools) for v in value))
    if isinstance(value, dict):
        own = {value["name"]} if value.get("type") == "namespace" and any(
            _name(t) in tools for t in value.get("tools", [])) else set()
        return own.union(*(_groups(v, tools) for v in value.values() if isinstance(v, list)))
    return set()


def _kept(value: Any, groups: set[str]) -> Any:
    """``value`` without the changed tools' definitions, at any depth (a provider's namespace
    holds its group's tools), and without the description of ``groups``' namespaces."""
    if isinstance(value, list):
        return [_kept(v, groups) for v in value if not (isinstance(v, dict) and _name(v) in CHANGED)]
    if isinstance(value, dict):
        holds = value.get("type") == "namespace" and value.get("name") in groups
        return {k: _kept(v, groups) for k, v in value.items() if not (holds and k == "description")}
    return value


def _named(value: Any, tool: str | None = None) -> list:
    """Every definition in ``value`` (its namespaces' too), in order; ``tool``'s only where given."""
    out = []
    if isinstance(value, list):
        for item in value:
            out.extend(_named(item, tool))
    elif isinstance(value, dict):
        if _name(value) and value.get("type") != "namespace" and tool in (None, _name(value)):
            out.append(value)
        for item in value.values():
            if isinstance(item, list):
                out.extend(_named(item, tool))
    return out


def _sent_and_frozen(toolbox, name: str) -> tuple[Any, Any]:
    provider = name.split(".")[0]
    sent = toolbox.definitions(provider) if SENT[name] else toolbox.definitions(provider, defer=False)
    return sent, json.loads((FROZEN / f"{name}.json").read_text(encoding="utf-8"))


@pytest.mark.parametrize("name", sorted(SENT))
def test_the_definitions_are_xlsx_agent_0_1s_byte_for_byte(toolbox, name):
    sent, frozen = _sent_and_frozen(toolbox, name)
    # every tool of 0.1 still sent, in its order; the changed and added ones held by the specs,
    # with the description of a group given a tool 0.1 did not have (it names its tools)
    groups = _groups(sent, {t for t in CHANGED if not _named(frozen, t)})
    assert ([_name(d) for d in _named(_kept(sent, groups))]
            == [_name(d) for d in _named(_kept(frozen, groups))])
    assert (json.dumps(_kept(sent, groups), indent=1, ensure_ascii=False)
            == json.dumps(_kept(frozen, groups), indent=1, ensure_ascii=False))


@pytest.mark.parametrize("tool", sorted(CHANGED))
def test_a_tool_listed_as_changed_still_differs_from_0_1(toolbox, tool):
    # (a deferred variant may send a changed tool as 0.1 did: one variant that differs is enough)
    differs = []
    for name in SENT:
        sent, frozen = _sent_and_frozen(toolbox, name)
        differs.append(_named(sent, tool) != _named(frozen, tool))
    assert any(differs), f"{tool} is 0.1's again: take it out of changed-definitions.toml"


def _parts(data: bytes) -> dict[str, bytes]:
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        return {info.filename: archive.read(info) for info in archive.infolist()}


def test_a_workbook_opens_saves_and_closes_on_the_host_byte_for_byte(toolbox, xlsx_path):
    session = toolbox.session()
    data = xlsx_path.read_bytes()
    doc = session.open(data, xlsx_path.name)
    assert toolbox.dispatch(session, "undo", {"doc": doc}).ok is False   # nothing to undo
    saved = session.save(doc)
    assert _parts(saved.data) == _parts(data)
    session.close(doc)
    assert doc not in session.documents


def test_open_document_summarises_the_workbook_as_0_1_did(toolbox):
    session = toolbox.session()
    path = _workbook()
    blob = session.add_blob(path.read_bytes(), "stock.xlsx")
    result = toolbox.dispatch(session, "open_document", {"blob": blob})
    assert result.ok, result.error
    assert result.data["kind"] == "xlsx"
    assert result.data["summary"]["next"] == "call describe"
    assert {"kind", "sheets", "tables", "next"} <= set(result.data["summary"])


def test_a_new_workbook_is_made_where_the_application_offers_new_document():
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = box.session()
        made = box.dispatch(session, "new_document", {"kind": "xlsx", "name": "stock.xlsx", "title": "Stock"})
        assert made.ok, made.error
        assert made.created == ["d1"] and made.summary == "Made stock.xlsx as d1"
        assert made.data["sheets"] == ["Sheet1"]
        blob = session.add_blob(session.save("d1").data, name="stock.xlsx")
        again = box.dispatch(session, "new_document", {"kind": "xlsx", "template_blob": blob, "author": "Ann"})
        assert again.ok and again.warnings == [
            "author ignored: a workbook made from a template keeps the template's properties"]


def test_the_configuration_is_checked_for_its_form_by_the_host():
    with pytest.raises(ConfigurationError) as refused:
        format(tables=[{"name": "checks", "sheets": "Area *", "header_row": 0, "first_row": 0}])
    assert (refused.value.code, refused.value.path) == ("bad_rows", "tables[0].first_row")
    assert str(refused.value) == "declaration tables[0].first_row: a row number from 1"
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = box.session()
        with pytest.raises(ConfigurationError) as refused:
            policy(session, {"cels": []})
        assert refused.value.code == "bad_policy"
        assert refused.value.valid_options == ["cells"]


def test_a_workbook_with_declared_tables_a_redaction_or_a_policy_opens():
    path = _workbook()
    # (declared tables are declared at open, e2a-1a, their columns cleaned, e2a-1b; terms
    # redacted, e2a-2)
    for tables in ([{"name": "stock", "sheets": "Stock"}],
                   [{"name": "stock", "sheets": "Stock",
                     "fields": [{"column": "A", "clean": {"collapse_space": True}}]}],
                   [{"redact": ["Acme Corp"]}, {"name": "stock", "sheets": "Stock"}]):
        with Toolbox(TOOLS, formats=[format(tables=tables)], groups=GROUPS, workers=0) as box:
            session = box.session()
            blob = session.add_blob(path.read_bytes(), path.name)
            assert box.dispatch(session, "open_document", {"blob": blob}).ok
    # (a write policy is checked against the workbook as it opens, e2a-2)
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = box.session()
        policy(session, {"cells": ["Stock!B2:B9"]})
        with pytest.raises(ValueError, match="narrow it"):
            policy(session, {"cells": []})
        narrow(session, {"cells": ["Stock!B2"]})
        blob = session.add_blob(path.read_bytes(), path.name)
        assert box.dispatch(session, "open_document", {"blob": blob}).ok
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = box.session()
        policy(session, {"cells": ["Nowhere!A1"]})
        blob = session.add_blob(path.read_bytes(), path.name)
        result = box.dispatch(session, "open_document", {"blob": blob})
        assert result.error.code == "refused", result.error
        assert result.error.details == {"code": "bad_policy", "path": "cells[0]"}
        assert result.error.message == "write policy cells[0]: names no sheet of the workbook"


@pytest.mark.parametrize("name,arguments", [
    ("xlsx_read", {"target": "d:by_region"}),
    ("xlsx_query", {"table": "d:by_region"}),
])
def test_a_workbook_tool_naming_no_document_has_its_dataset_checked_first(toolbox, name, arguments):
    # (a dataset read alone, as 0.1 read one: the host checks the dataset it names, then the
    # format answers the call, Format::without_document; an unknown one is not found, no document named)
    result = toolbox.dispatch(toolbox.session(), name, arguments)
    assert not result.ok
    assert result.error.code == "not_found", result.error
    assert result.error.message == "no dataset d:by_region"
    assert result.doc is None


@pytest.mark.parametrize("name,arguments", [
    ("xlsx_read", {"target": "Sheet1!A1:B2"}),
    ("xlsx_query", {"table": "t:Sales"}),
    ("xlsx_derive", {"from": "t:Sales", "id": "by_region"}),
])
def test_a_workbook_read_naming_no_document_and_no_dataset_needs_doc(toolbox, name, arguments):
    # (as 0.1's workbook_of refused it: invalid_arguments at doc, not a form refused as not supported)
    result = toolbox.dispatch(toolbox.session(), name, arguments)
    assert result.error.code == "invalid_arguments", result.error
    assert result.error.field == "doc"
    assert result.error.message == "doc names the workbook (only a dataset, d:, needs none)"
    assert result.error.try_call["arguments"] == {**arguments, "doc": "<doc>"}


#: Floats whose shortest text a JSON reader without ``float_roundtrip`` reads one unit in the
#: last place off (the first, from a dataset 0.1 derived), and some any reader reads right.
SHORTEST = [0.09930555555555555, 0.30000000000000004, 123456.78901234567, 2.2250738585072014e-308, 0.1]


def test_a_dataset_number_crosses_to_the_host_and_back_as_written(toolbox):
    import math

    from ooxml_edit.tools.datasets import Dataset, DatasetEntry

    session = toolbox.session()
    # each value, and the float just above it: kept as JSON text and read back, each exactly
    rows = [(v,) for x in SHORTEST for v in (x, math.nextafter(x, math.inf))]
    session.keep_datasets([DatasetEntry("floats", Dataset(("x",), tuple(rows)))])
    read = toolbox.dispatch(session, "xlsx_read", {"target": "d:floats", "limit": 20})
    assert [row[0]["v"] for row in read.data["rows"]] == [r[0] for r in rows]


def test_a_file_the_format_refuses_names_the_toolboxs_kinds_only(toolbox):
    # (a kind the toolbox does not offer is no way out, as 0.1's toolbox of workbooks said)
    session = toolbox.session()
    blob = session.add_blob(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1" + bytes(504), "old.xls")
    result = toolbox.dispatch(session, "open_document", {"blob": blob})
    assert result.error.code == "invalid_arguments", result.error
    assert result.error.valid_options == ["xlsx"]


def test_an_open_by_the_application_refused_is_the_tools_refusal():
    from ooxml_edit.tools import ToolError

    path = _workbook()
    with Toolbox(TOOLS, formats=[format(tables=[{"name": "list", "sheets": "Nowhere"}])],
                 groups=GROUPS, workers=0) as box:
        session = box.session()
        with pytest.raises(ToolError) as refused:
            session.open(path.read_bytes(), path.name)
        assert refused.value.details["code"] == "unknown_sheet"

def test_a_declaration_or_policy_refused_raises_0_1s_class():
    import xlsx_agent
    from xlsx_agent.tools import DeclarationError, PolicyError

    with pytest.raises(xlsx_agent.DeclarationError) as refused:
        format(tables=[{"name": "checks", "sheets": "Area *", "header_row": 0, "first_row": 0}])
    assert type(refused.value) is DeclarationError
    assert isinstance(refused.value, ConfigurationError) and isinstance(refused.value, ValueError)
    assert (refused.value.code, refused.value.path) == ("bad_rows", "tables[0].first_row")
    assert str(refused.value) == refused.value.message == "declaration tables[0].first_row: a row number from 1"
    made = DeclarationError("bad_rows", "tables[0].first_row", "a row number from 1")
    assert str(made) == str(refused.value)
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = box.session()
        with pytest.raises(xlsx_agent.PolicyError) as refused:
            policy(session, {"cels": []})
        assert type(refused.value) is PolicyError and refused.value.code == "bad_policy"
        assert refused.value.valid_options == ["cells"]
        assert str(refused.value) == str(PolicyError(refused.value.path, str(refused.value).split(": ", 1)[1]))
