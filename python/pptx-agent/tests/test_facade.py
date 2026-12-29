"""pptx-agent as the facade over the Rust host (Phase 4, S1).

- The definitions a toolbox of decks sends are pptx-agent 0.1.27's, byte for byte, for every
  provider (the frozen reference's, ``crates/ooxml-oracle/frozen/pptx-agent/definitions``).
- A deck opens, saves and closes on the host byte for byte: every part as the file stored it.
- Every deck tool not served yet is refused as not supported (decision D1's shape) and changes
  nothing.
- A toolbox of decks and documents holds both on the host; a Word call that names a deck is
  refused as not supported.
"""

from __future__ import annotations

import io
import json
import tomllib
import zipfile
from pathlib import Path
from typing import Any

import pytest

from ooxml_edit.tools import Result, Toolbox, string, tool

from pptx_agent.tools import FORMAT, GROUPS, TOOLS, deck_format

ROOT = Path(__file__).resolve().parents[3]
FROZEN = ROOT / "crates" / "ooxml-oracle" / "frozen" / "pptx-agent" / "definitions"
DECK = Path(__file__).parent / "fixtures" / "real-basic-theme.pptx"
#: The providers and their variants frozen (frozen_streams.py's ``definitions``).
SENT = {"anthropic": True, "anthropic.undeferred": False, "openai-responses": True,
        "openai-responses.undeferred": False, "openai-chat": True}


@pytest.fixture(scope="module")
def toolbox():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
        yield box


#: The tools a registered decision changed since 0.1, each with its decision id
#: (crates/ooxml-oracle/changed-definitions.toml, decisions.toml): left out of the comparison,
#: held by the committed specs (test_tool_specs.py) instead.
def changed(library: str) -> dict[str, str]:
    """The file's ``[library]`` table, ``tool = "decision id"`` per line."""
    listed = ROOT / "crates" / "ooxml-oracle" / "changed-definitions.toml"
    return tomllib.loads(listed.read_text(encoding="utf-8")).get(library, {})


CHANGED = changed("pptx")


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


def _sent_and_frozen(toolbox, name: str) -> tuple[list, list]:
    provider = name.split(".")[0]
    sent = toolbox.definitions(provider) if SENT[name] else toolbox.definitions(provider, defer=False)
    return sent, json.loads((FROZEN / f"{name}.json").read_text(encoding="utf-8"))


@pytest.mark.parametrize("name", sorted(SENT))
def test_the_definitions_are_pptx_agent_0_1s_byte_for_byte(toolbox, name):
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
    # (a deferred variant sends a changed tool as 0.1 did: one variant that differs is enough)
    differs = []
    for name in SENT:
        sent, frozen = _sent_and_frozen(toolbox, name)
        differs.append(_named(sent, tool) != _named(frozen, tool))
    assert any(differs), f"{tool} is 0.1's again: take it out of changed-definitions.toml"


def _parts(data: bytes) -> dict[str, bytes]:
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        return {info.filename: archive.read(info) for info in archive.infolist()}


def test_a_deck_opens_saves_and_closes_on_the_host_byte_for_byte(toolbox, pptx_path):
    session = toolbox.session()
    data = pptx_path.read_bytes()
    doc = session.open(data, pptx_path.name)
    assert toolbox.dispatch(session, "undo", {"doc": doc}).ok is False   # nothing to undo
    saved = session.save(doc)
    assert _parts(saved.data) == _parts(data)
    session.close(doc)
    assert doc not in session.documents


def test_open_document_summarises_the_deck_as_0_1_did(toolbox):
    session = toolbox.session()
    blob = session.add_blob(DECK.read_bytes(), DECK.name)
    result = toolbox.dispatch(session, "open_document", {"blob": blob})
    assert result.ok, result.error
    assert result.data["kind"] == "pptx"
    assert result.data["summary"]["next"] == "call describe"
    assert set(result.data["summary"]) == {"slides", "title", "size", "next"}


def _value(schema: dict[str, Any]) -> Any:
    """The smallest value of ``schema``'s type: an enum's first value, an object of its
    required properties, an array of one item."""
    if schema.get("enum"):
        return schema["enum"][0]
    kind = schema.get("type")
    if kind == "object":
        return {name: _value(schema["properties"][name]) for name in schema.get("required", ())}
    if kind == "array":
        return [_value(schema["items"])]
    if kind in ("integer", "number"):
        return max(1, schema.get("minimum", 1))
    if kind == "boolean":
        return False
    return "s:256"


def _call(tool: Any, doc: str) -> dict[str, Any]:
    arguments = _value(tool.schema)
    for group in tool.exactly_one:
        arguments[group[0]] = _value(tool.schema["properties"][group[0]])
    arguments["doc"] = doc
    return arguments


#: The tools a deck is served by.
SERVED = {"open_document", "new_document", "close_document", "read_blob", "undo", "batch", "read_batch", "describe", "ppt_read_slides",
          "find_text", "replace_text", "render", "check", "save_document", "set_properties", "ppt_design_facts", "ppt_compare_slides", "ppt_set_text", "ppt_format_text", "ppt_add_shape",
          "ppt_tiles", "ppt_add_svg", "ppt_add_connector", "ppt_set_shape", "ppt_arrange", "ppt_add_picture", "ppt_add_table",
          "ppt_edit_table", "edit_chart", "edit_smartart", "ppt_add_slide", "ppt_draft_slides", "ppt_manage_slides",
          "ppt_set_theme", "ppt_edit_master", "ppt_comments", "style_by_value"}


#: Tools that settle their arguments against the deck (and may refuse them) before they wait.
SETTLED_FIRST = {"ppt_follow_sample"}


@pytest.mark.parametrize("name", sorted(t.name for t in TOOLS if t.name not in SERVED | SETTLED_FIRST))
def test_every_deck_tool_is_refused_not_supported_changing_nothing(toolbox, name):
    tool = next(t for t in TOOLS if t.name == name)
    session = toolbox.session()
    doc = session.open(DECK.read_bytes(), DECK.name)
    before = session.save(doc).data
    result = toolbox.dispatch(session, name, _call(tool, doc))
    assert not result.ok
    assert result.error.code == "refused", result.error
    form = result.error.details["not_supported"]
    assert form.startswith(name) and form.endswith(" on a deck"), form
    assert "is not supported yet" in result.error.message
    assert result.error.valid_options == ["open_document", "new_document", "close_document", "read_blob", "undo", "find_text",
                                           "replace_text", "render", "check", "save_document", "set_properties", "describe", "ppt_read_slides", "ppt_design_facts", "ppt_compare_slides",
                                           "ppt_set_text", "ppt_format_text", "ppt_add_shape", "ppt_tiles", "ppt_add_svg",
                                           "ppt_add_connector", "ppt_set_shape", "ppt_arrange",
                                           "ppt_add_picture", "ppt_add_table", "ppt_edit_table",
                                           "edit_chart", "edit_smartart", "ppt_add_slide",
                                           "ppt_draft_slides", "ppt_manage_slides", "ppt_set_theme", "ppt_edit_master",
                                           "ppt_comments", "style_by_value"]
    assert session.save(doc).data == before


def test_a_new_deck_is_made_in_rust(toolbox):
    session = toolbox.session()
    result = toolbox.dispatch(session, "new_document", {"kind": "pptx", "size": "4:3"})
    assert result.ok, result.error
    assert result.summary == "Made d1: a new deck"
    assert result.data["size"] == {"w": 720.0, "h": 540.0} and len(result.data["layouts"]) == 11


def test_deck_format_takes_the_settings_and_a_catalogue_adds_its_tools(tmp_path):
    with pytest.raises(ValueError, match="no kind 'caption'"):
        deck_format(min_text_size={"caption": 9})
    with pytest.raises(ValueError, match="between 1 and 400"):
        deck_format(min_text_size=0)
    (tmp_path / "index.json").write_text("[]", encoding="utf-8")
    fmt = deck_format(min_text_size=12, assets=tmp_path)
    assert [tool.name for tool in fmt.tools] == ["ppt_add_picture", "ppt_add_svg", "ppt_find_asset"]
    assert 'href="asset:ID"' in fmt.tools[1].description
    assert "place one with ppt_add_picture asset, or in a drawing with ppt_add_svg." in fmt.tools[2].description
    picture = fmt.tools[0].canonical["properties"]["items"]["items"]
    assert {"image", "asset"} <= set(picture["properties"]) and not picture.get("required")
    with Toolbox(TOOLS, formats=[fmt], groups=GROUPS, workers=0) as box:
        session = box.session()
        found = box.dispatch(session, "ppt_find_asset", {"query": "arrow"})
        assert found.ok, found.error
        assert found.data["assets"] == []
        doc = session.open(DECK.read_bytes(), DECK.name)
        refused = box.dispatch(session, "ppt_add_picture", {"doc": doc, "slide": "s:256", "asset": "a"})
        assert refused.error.code == "not_found", refused.error
        assert refused.error.field == "asset"


def test_a_catalogue_is_searched_by_several_queries_and_a_style(tmp_path):
    """Round 80: the whole way from the index file to the reply, over made-up icons."""
    rows = [("chart-up", "line", "Growth chart", ["growth", "chart"]), ("team", "line", "Team", ["people"]),
            ("meeting", "solid", "Meeting", ["people", "meeting"]), ("chart-pie", "solid", "Pie chart", ["chart"])]
    (tmp_path / "index.json").write_text(json.dumps(
        [{"id": i, "file": f"{folder}/{i}.svg", "name": name, "keywords": words}
         for i, folder, name, words in rows]), encoding="utf-8")
    with Toolbox(TOOLS, formats=[deck_format(assets=tmp_path)], groups=GROUPS, workers=0) as box:
        session = box.session()

        def find(**arguments):
            result = box.dispatch(session, "ppt_find_asset", arguments)
            assert result.ok, result.error
            return result.data

        searches = find(queries=["growth chart icon outline", "people", "metting"])["searches"]
        assert [[a["id"] for a in s["assets"]] for s in searches] == [["chart-up", "chart-pie"], ["meeting", "team"], []]
        assert searches[0]["assets"][1]["matched"] == ["chart"]
        assert "matched" not in searches[0]["assets"][0]
        assert searches[2]["closest"] == ["meeting"]
        assert [a["id"] for a in find(query="people", style="solid")["assets"]] == ["meeting"]
        assert find(query="chart", limit=1)["more"] == 1
        said = find(query="people", style="watercolor")
        assert said["style"] == "no asset tells 'watercolor'; searched without it. Told: line 2, solid 2"
        assert len(said["assets"]) == 2


def test_a_minimum_contrast_is_told_by_the_call_that_breaks_it(toolbox):
    for given in ({"min_contrast": 0}, {"min_contrast": True}, {"min_contrast": 4.5, "min_contrast_large": 22}):
        with pytest.raises(ValueError, match="between 1 and 21"):
            deck_format(**given)
    with pytest.raises(ValueError, match="give min_contrast too"):
        deck_format(min_contrast_large=3)
    svg = ("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 300 100'><rect width='300' height='100' "
           "fill='#8BC34A'/><text x='20' y='50' font-size='14' fill='#FFFFFF'>Harbour plan</text></svg>")

    def drawn(box):
        session = box.session()
        doc = session.open(DECK.read_bytes(), DECK.name)
        result = box.dispatch(session, "ppt_add_svg", {"doc": doc, "slide": "s:256", "svg": svg,
                                                       "box": {"x": 40, "y": 300, "w": 300, "h": 100}})
        assert result.ok, result.error
        return result.checks

    with Toolbox(TOOLS, formats=[deck_format(min_contrast=4.5)], groups=GROUPS, workers=0) as box:
        assert [entry["ratio"] for entry in drawn(box)["contrast"]] == [2.1]
    assert "contrast" not in drawn(toolbox)


def test_a_check_of_numbers_on_a_deck_reads_its_texts(toolbox):
    # (a deck's texts are a check of numbers', as 0.1 read them)
    session = toolbox.session()
    doc = session.open(DECK.read_bytes(), DECK.name)
    result = toolbox.dispatch(session, "check", {"doc": doc, "include": ["numbers"]})
    assert result.error is None, result.error
    assert "numbers" in result.data


def test_an_svg_fallback_is_drawn_with_the_folders_0_1_drew_it_with(monkeypatch):
    # 0.1's svg_to_png: the session's font_dirs, else OOXML_FONT_DIRS ([] reads neither), then
    # the bundle (the host's own, ooxml-fonts: ooxml-core's tests/test_module.py); the system's
    # fonts only without one. 0.1 measured a deck's text with the session's folders alone, so
    # the host is handed those.
    from pptx_agent.tools import hosting

    monkeypatch.setenv("OOXML_FONT_DIRS", "/env/fonts")
    assert hosting.deck_fonts(None) == ["/env/fonts"]
    assert hosting.deck_fonts(("/app/fonts",)) == ["/app/fonts"]
    assert hosting.deck_fonts(()) == []


def test_a_sessions_font_folders_reach_an_svg_fallback(monkeypatch):
    # (a face only the probe folder has draws its line: the session's font_dirs reached the host)
    monkeypatch.delenv("OOXML_FONT_DIRS", raising=False)
    probe = ROOT / "crates" / "ooxml-oracle" / "frozen" / "pptx-agent" / "streams" / "inputs"
    svg = (b'<svg xmlns="http://www.w3.org/2000/svg" width="200" height="40">'
           b'<text x="4" y="30" font-family="Fontdirs Probe Mono" font-size="22">Probe</text></svg>')

    def fallback(font_dirs: Any) -> bytes:
        with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0, font_dirs=font_dirs) as box:
            session = box.session()
            doc = session.open(DECK.read_bytes(), DECK.name)
            session.add_blob(svg, "probe.svg", mime="image/svg+xml")
            result = box.dispatch(session, "ppt_add_picture", {"doc": doc, "image": "b1", "slide": "s:256"})
            assert result.ok, result.error
            before = _parts(DECK.read_bytes())
            after = _parts(session.save(doc).data)
            (png,) = [data for name, data in after.items() if name.endswith(".png") and name not in before]
            return png

    assert fallback([str(probe)]) != fallback([])


@tool("stamp_depot", "Test only: an application's own tool.", {"depot": string("Its name.")}, documents=())
def stamp_depot(call, depot):
    return Result(summary=f"stamped {depot}")


def test_a_batch_answered_short_keeps_its_whole_lists_for_the_application():
    """Round 83: the model reads what its calls did not say; the application's fields say it all, and an op of
    its own tool, which no batch runs, is answered whole."""
    ops = [{"tool": "ppt_add_slide", "arguments": {"doc": "d1", "layout": "Title Only", "title": "Depots", "ref": "page"}},
           {"tool": "ppt_set_text", "arguments": {"doc": "d1", "items": [{"target": "$page/title", "text": "Vans"}]}},
           {"tool": "stamp_depot", "arguments": {"depot": "North"}}]
    with Toolbox([*TOOLS, stamp_depot], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        replies = []
        for more in ({}, {"detail": "full"}):
            session = box.session()
            box.dispatch(session, "new_document", {"kind": "pptx"})
            replies.append(box.dispatch(session, "batch", {"ops": ops, **more}))
            assert session.log[-1].summary == replies[0].summary
    short, whole = replies
    for field in ("ok", "summary", "created", "changed", "removed", "refs", "warnings", "checks", "touched_by_op"):
        assert getattr(short, field) == getattr(whole, field), field
    read = short.to_json()
    assert read["summary"].startswith("Ran 2 of 3 ops as one step; an op not in data.ops did as asked. Not applied")
    assert not {"created", "changed", "removed"} & set(read)
    assert read["checks"] == {"slides": 1, "found": 0} and short.checks["slides"] == ["s:256"]
    assert read["data"]["failed"] == [2] and read["data"]["ops"] == whole.data["ops"][2:]
    assert "call it alone" in read["data"]["ops"][0]["error"]["message"]
