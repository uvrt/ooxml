"""The Phase 4 frozen reference's pieces (frozen_reference.py, frozen_streams.py, the freezers'
session table): the entries reference.toml names, the state store, the replay report's classes,
and the frozen streams on disk whole.  None of it needs the frozen reference installed; the
replay itself runs in its own environment (the gates' frozen job)."""

from __future__ import annotations

import gc
import io
import json
import sys
import zipfile
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import freeze_values  # noqa: E402
import frozen_reference  # noqa: E402
import frozen_streams  # noqa: E402
import host_goldens  # noqa: E402


def _package(parts: dict[str, bytes]) -> bytes:
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as out:
        for name, body in parts.items():
            out.writestr(name, body)
    return buffer.getvalue()


# -- reference.toml ----------------------------------------------------------------------------


def test_each_frozen_package_has_its_entry_at_the_release_commit() -> None:
    found = {entry.package: entry for entry in frozen_reference.entries()}
    assert {name: entry.version for name, entry in found.items()} == {
        "pptx-agent": "0.1.27", "pptx2svg": "0.3.10", "xlsx-agent": "0.1.43"}
    assert frozen_reference.commit() == "2441c66ddc2aa4f2cf80c8901842dc6284f37b44"
    folders = frozen_reference.folders()
    assert folders.index("ooxml-common") < folders.index("ooxml-edit") < folders.index("pptx-agent")
    assert "ooxml-core" not in folders and "docx-agent" not in folders


def test_entries_at_two_commits_are_refused(tmp_path: Path) -> None:
    toml = tmp_path / "reference.toml"
    toml.write_text('[phase4.pptx-agent]\nsha = "' + "a" * 40 + '"\nversion = "1"\n'
                    '[phase4.xlsx-agent]\nsha = "' + "b" * 40 + '"\nversion = "1"\n')
    with pytest.raises(SystemExit, match="2 commits"):
        frozen_reference.commit(path=toml)
    toml.write_text('[phase4.pptx-agent]\nsha = "abc"\nversion = "1"\n')
    with pytest.raises(SystemExit, match="full commit id"):
        frozen_reference.entries(path=toml)


# -- the freezers' session table ---------------------------------------------------------------


class Session:
    pass


class SessionView:
    def __init__(self, session: object) -> None:
        self.session = session


def test_a_session_and_its_views_share_one_entry_and_it_goes_with_the_session() -> None:
    table = freeze_values.SessionTable()
    session = Session()
    table.of(session)["d1"] = "opened"
    assert table.of(SessionView(SessionView(session)))["d1"] == "opened"
    other = Session()
    assert table.of(other) == {}
    del session
    gc.collect()
    assert len(table._items) == 1           # only ``other``'s: no later session can take it over


# -- a library's configured format -------------------------------------------------------------


class Format:
    def __init__(self, kind: str) -> None:
        self.kind = kind


def test_a_format_a_library_made_with_settings_is_its_kind_with_those_settings() -> None:
    reference, made, own = Format("pptx"), Format("pptx"), Format("pptx")
    host_goldens.remember_format(made, {"min_text_size": 12})
    assert host_goldens.format_settings(made) == {"min_text_size": 12}
    assert host_goldens._same_format(reference, reference) and host_goldens._same_format(made, reference)
    assert not host_goldens._same_format(own, reference)          # the application's own format
    with pytest.raises(host_goldens.NotJson):
        host_goldens.remember_format(Format("pptx"), {"assets": object()})
    del made
    gc.collect()
    assert all(ref() is not None for ref, _settings in host_goldens._MADE.values())


def test_a_toolbox_offering_new_workbooks_is_the_xlsx_kit_with_its_offer() -> None:
    xlsx = pytest.importorskip("xlsx_agent.tools")
    from ooxml_edit.tools import Toolbox

    new_document = host_goldens.offered_tool("xlsx", "new_document")
    with Toolbox([*xlsx.TOOLS, new_document], formats=[xlsx.FORMAT], groups=xlsx.GROUPS, workers=0) as box:
        assert host_goldens.kit_of(box) == ("xlsx", ("new_document",))
        config = host_goldens.toolbox_config(box)
        assert config == {"kit": "xlsx", "offers": ["new_document"]}
        with host_goldens.make_toolbox(config) as again:
            assert list(again.tools) == list(box.tools)
    with Toolbox(xlsx.TOOLS, formats=[xlsx.FORMAT], groups=xlsx.GROUPS, workers=0) as box:
        assert host_goldens.toolbox_config(box) == {"kit": "xlsx"}         # as every stream holds it
    with pytest.raises(ValueError):
        host_goldens.kit_parts("pptx", ["new_document"])


# -- the state store ---------------------------------------------------------------------------


def test_a_state_is_kept_by_its_parts_once_and_comes_back_in_its_order(tmp_path: Path) -> None:
    store = frozen_streams.StateStore(tmp_path / "states")
    first = _package({"[Content_Types].xml": b"<Types/>", "ppt/slides/slide1.xml": b"<p:sld>one</p:sld>"})
    second = _package({"[Content_Types].xml": b"<Types/>", "ppt/slides/slide1.xml": b"<p:sld>two</p:sld>"})
    a, b = store.keep(first), store.keep(second)
    assert a != b and store.keep(first) == a
    assert len(list((tmp_path / "states" / "parts").iterdir())) == 3          # the content types once
    rebuilt = store.package(a)
    assert host_goldens.part_digests(rebuilt) == host_goldens.part_digests(first)
    assert zipfile.ZipFile(io.BytesIO(rebuilt)).namelist() == ["[Content_Types].xml", "ppt/slides/slide1.xml"]
    assert store.prune({b}) == 2                                              # a's listing and its slide
    assert host_goldens.part_digests(store.package(b)) == host_goldens.part_digests(second)


# -- the replay report -------------------------------------------------------------------------


def _case(*events: dict) -> list[dict]:
    return [{"case": "c#1", "at": 0, "event": "case"},
            *({"case": "c#1", "at": at, **event} for at, event in enumerate(events, 1))]


def test_each_answer_is_equal_known_waiting_or_different() -> None:
    ok = {"ok": True, "data": {"n": 1}}
    expected = _case({"event": "open", "returned": "d1"},
                     {"event": "call", "tool": "ppt_read_slides", "arguments": {"doc": "d1"}, "result": ok},
                     {"event": "call", "tool": "ppt_set_text", "arguments": {"doc": "d1"}, "result": ok},
                     {"event": "call", "tool": "ppt_add_table", "arguments": {"doc": "d1"}, "result": ok},
                     {"event": "calls", "calls": [["describe", {}], ["ppt_slides", {}]], "results": [ok, ok]})
    refused = {"ok": False, "error": {"code": "refused", "details": {"not_supported": "ppt_set_text (Rust host)"}}}
    replayed = [dict(e) for e in expected]
    replayed[2] = {**replayed[2], "result": {"ok": True, "data": {"n": 1}, "warnings": ["new"]}}
    replayed[3] = {**replayed[3], "result": refused}
    replayed[4] = {**replayed[4], "result": {"ok": True, "data": {"n": 2}}}
    replayed[5] = {**replayed[5], "results": [ok, {"ok": True, "data": {"n": 2}}]}
    found = host_goldens.differences(expected, replayed)
    known = [{"stream": "tests/*", "tool": "ppt_read_slides", "fields": ["result.warnings"], "rule": 1, "cause": "x"}]
    left, used = host_goldens.unlisted("tests/test_x", "c#1", found, known)
    assert used == {0}
    rows = frozen_streams.classify(expected, replayed, left, found)
    assert [(row["tool"], row["class"]) for row in rows] == [
        ("(open)", "equal"), ("ppt_read_slides", "known"), ("ppt_set_text", "waiting"),
        ("ppt_add_table", "different"), ("describe", "equal"), ("ppt_slides", "different")]
    found_report = frozen_streams.report({"tests/test_x": rows})
    assert found_report["total"] == {"equal": 2, "known": 1, "waiting": 1, "different": 2}
    assert found_report["tools"]["ppt_set_text"] == {"waiting": 1}
    assert "| ppt_add_table | 0 | 0 | 0 | 1 |" in frozen_streams.table(found_report, "tools")


def test_a_taken_up_call_counts_its_version_from_the_reference_s() -> None:
    call = {"event": "call", "tool": "describe", "arguments": {"doc": "d1"}, "result": {"version": 0}}
    frozen_streams._from_version(call, {"d1": 2})
    assert call["result"]["version"] == 2
    other = {"event": "call", "tool": "describe", "arguments": {"doc": "d2"}, "result": {"version": 0}}
    frozen_streams._from_version(other, {"d1": 2})
    assert other["result"]["version"] == 0


def test_only_a_refusal_naming_not_supported_is_waiting() -> None:
    assert frozen_streams.waiting({"ok": False, "error": {"details": {"not_supported": "x"}}})
    assert not frozen_streams.waiting({"ok": False, "error": {"code": "invalid_arguments"}})
    assert not frozen_streams.waiting({"ok": True, "data": {"not_supported": 1}})


def _batch(*errors: dict | None) -> dict:
    return {"ok": True, "data": {"ops": [{"op": i, **({"error": e} if e else {"summary": "done"})}
                                         for i, e in enumerate(errors)]}}


def test_a_batch_op_refused_after_a_waiting_call_is_waiting_where_the_reference_applied_it() -> None:
    expected = [{"at": 0, "event": "open"}, {"at": 1, "event": "call", "tool": "ppt_add_slide"},
                {"at": 2, "event": "call", "tool": "batch", "result": _batch(None, None)}]
    replayed = [{"at": 0}, {"at": 1, "event": "call", "result": {"ok": False, "error": {"details": {"not_supported": "x"}}}},
                {"at": 2, "event": "call", "result": _batch(None, {"code": "not_found"})}]
    left = [{"at": 2, "event": "call", "paths": ["result.data.ops[1].error.code"]}]
    rows = frozen_streams.classify(expected, replayed, left, left)
    assert [r["class"] for r in rows] == ["waiting", "waiting"]
    assert rows[1].get("after")


def test_what_the_session_made_after_a_waiting_call_is_waiting_any_other_difference_different() -> None:
    expected = [{"at": 0, "event": "open"}, {"at": 1, "event": "call", "tool": "xlsx_derive"},
                {"at": 2, "event": "call", "tool": "describe", "result": {"ok": True}}]
    replayed = [{"at": 0}, {"at": 1, "event": "call", "result": {"ok": False, "error": {"details": {"not_supported": "x"}}}},
                {"at": 2, "event": "call", "result": {"ok": True}}]
    made = [{"at": 2, "event": "call", "paths": ["result.data.datasets[0].id", "result.data.datasets[0].rows"]}]
    rows = frozen_streams.classify(expected, replayed, made, made)
    assert [r["class"] for r in rows] == ["waiting", "waiting"] and rows[1].get("taken_up")
    other = [{"at": 2, "event": "call", "paths": ["result.data.datasets[0].id", "result.data.regions[0].rows"]}]
    assert [r["class"] for r in frozen_streams.classify(expected, replayed, other, other)] == ["waiting", "different"]
    # no waiting call before it: different
    alone = [expected[0], expected[2]]
    assert [r["class"] for r in frozen_streams.classify(alone, [replayed[0], replayed[2]], made, made)] == ["different"]


def test_a_batch_op_refused_compares_without_a_waiting_call_or_where_the_reference_refused_it_too() -> None:
    assert not frozen_streams.waiting(_batch(None, {"code": "not_found"}))
    assert frozen_streams.refused(_batch(None, {"code": "not_found"}), _batch(None, None))
    assert not frozen_streams.refused(_batch(None, {"code": "not_found"}), _batch(None, {"code": "not_found"}))
    assert not frozen_streams.refused(_batch(None, {"code": "not_found"}))
    assert not frozen_streams.refused(_batch(None, None), _batch(None, None))
    # no waiting call before it in the case: different
    expected = [{"at": 0, "event": "open"}, {"at": 1, "event": "call", "tool": "batch", "result": _batch(None, None)}]
    replayed = [{"at": 0}, {"at": 1, "event": "call", "result": _batch(None, {"code": "not_found"})}]
    left = [{"at": 1, "event": "call", "paths": ["result.data.ops[1].error.code"]}]
    assert [r["class"] for r in frozen_streams.classify(expected, replayed, left, left)] == ["different"]


def test_a_call_taken_up_differing_only_in_the_session_s_numbers_is_waiting_never_equal() -> None:
    made = {"ok": True, "version": 2, "created": ["256.4"], "app": {"touched": [{"created": ["256.4"]}]}}
    expected = [{"at": 0, "event": "open"}, {"at": 1, "event": "call", "tool": "ppt_add_slide"},
                {"at": 2, "event": "call", "tool": "ppt_add_shape", "result": made},
                {"at": 3, "event": "call", "tool": "ppt_add_shape", "result": made}]
    refused = {"ok": False, "error": {"details": {"not_supported": "x"}}}
    replayed = [{"at": 0}, {"at": 1, "event": "call", "result": refused},
                {"at": 2, "event": "call", "result": made}, {"at": 3, "event": "call", "result": made}]
    numbers = ["result.version", "result.created[0]", "result.app.touched[0].created[0]"]
    left = [{"at": 2, "event": "call", "paths": numbers},
            # one more difference beside the numbers: a difference
            {"at": 3, "event": "call", "paths": [*numbers, "result.summary"]}]
    rows = frozen_streams.classify(expected, replayed, left, left)
    assert [r["class"] for r in rows] == ["waiting", "waiting", "different"]
    assert rows[1].get("taken_up") and not rows[2].get("taken_up")
    assert frozen_streams.report({"tests/test_x": rows})["waiting_taken_up"] == 1
    # no waiting call before it in the case: not taken up, a difference
    assert [r["class"] for r in frozen_streams.classify(expected[:1] + expected[2:3], replayed[:1] + replayed[2:3],
                                                         left[:1], left[:1])] == ["different"]
    # a list grown or shrunk is not a number: a difference
    assert not frozen_streams._session_numbers_only({"paths": ["result.created"]})


# -- the frozen streams on disk ----------------------------------------------------------------

STREAMS = [(package, name, path) for package in frozen_streams.PACKAGES
           for name, path in host_goldens.streams(frozen_streams.streams_of(package)).items()]


@pytest.mark.parametrize(("package", "name", "path"), STREAMS, ids=[f"{p}/{n}" for p, n, _ in STREAMS])
def test_every_state_and_input_a_frozen_stream_names_is_there(package: str, name: str, path: Path) -> None:
    root = frozen_streams.streams_of(package)
    lines = host_goldens.read_stream(path)
    assert lines and lines[0]["event"] == "case"
    for ident in frozen_streams.packages_of(lines):
        for _part, digest in frozen_streams.StateStore(root / "states").listing(ident):
            assert (root / "states" / "parts" / f"{digest}.gz").is_file(), (name, ident, digest)
    for line in lines:
        if isinstance(line.get("input"), dict):
            assert host_goldens.input_bytes(line["input"], root), (name, line["at"])


@pytest.mark.parametrize("package", sorted(frozen_streams.PACKAGES))
def test_every_input_a_frozen_value_names_is_there(package: str) -> None:
    root = frozen_streams.values_root(package)
    path = root / "values.jsonl"
    if not path.exists():
        pytest.skip(f"{package} has no frozen values")
    for number, text in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = json.loads(text)
        for spec in frozen_streams._value_inputs(line):
            assert host_goldens.input_bytes(spec, root), (package, number)


# -- the application's own configuration ---------------------------------------------------------


def test_a_kept_datasets_values_come_back_as_they_were() -> None:
    import datetime as dt
    import decimal

    values = [None, True, 3, 2.5, "x", dt.date(2026, 1, 5), dt.datetime(2026, 1, 5, 9, 30), dt.time(9, 30),
              decimal.Decimal("1.10")]
    for value in values:
        back = host_goldens.given_value(json.loads(json.dumps(host_goldens.held_value(value))))
        assert back == value and type(back) is type(value)
    with pytest.raises(host_goldens.NotJson):
        host_goldens.held_value(object())


def test_a_folder_is_held_by_its_files_and_made_again(tmp_path: Path, monkeypatch) -> None:
    folder = tmp_path / "fonts"
    (folder / "probe").mkdir(parents=True)
    (folder / "probe" / "Probe-Regular.ttf").write_bytes(b"\0\1\0\0 a face")
    monkeypatch.setitem(host_goldens.FOLDERS, "keep", None)
    with pytest.raises(host_goldens.NotJson, match="pinned"):            # Word's host goldens hold none
        host_goldens.frozen_folder(folder)
    inputs = tmp_path / "host" / "inputs"
    monkeypatch.setitem(host_goldens.FOLDERS, "keep", lambda data, name: host_goldens.keep_input(data, name, inputs))
    monkeypatch.setitem(host_goldens.FOLDERS, "host", tmp_path / "host")
    held = host_goldens.frozen_folder(folder)
    assert list(held["files"]) == ["probe/Probe-Regular.ttf"]
    made = Path(host_goldens.made_folder(held))
    assert (made / "probe" / "Probe-Regular.ttf").read_bytes() == b"\0\1\0\0 a face"
