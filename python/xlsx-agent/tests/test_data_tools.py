"""The data tools offered beside the workbook tools (``DATA_TOOLS``, opt-in): exports the
application registers -- a CSV, a zip of NDJSON -- opened, queried a page at a time and profiled
by name, listed by ``describe``; the user's locale deciding only where the application gave one;
no host path in any reply; the tools refused without ``data_dir``; a refusal naming only the tools
the application sends; and a join counting parents by their children in one call.  Round 64: the
system prompt follows the tools offered (F1), the known locales (F2), and the key the application
registered a file with in what a kept answer records (F3).

Every name and figure here is made up.
"""

from __future__ import annotations

import io
import json
import zipfile
from pathlib import Path

import pytest
from ooxml_common.locales import Locale
from ooxml_edit.errors import ArgumentError
from ooxml_edit.tools import Toolbox
from ooxml_edit.tools import prompts
from ooxml_edit.tools.limits import Limits
from ooxml_edit.tools.data import LANGUAGES, LOCALES, PROMPT
from xlsx_agent.tools import DATA_TOOLS, FORMAT, GROUPS, NEW_DOCUMENT, PROMPT as WORKBOOK, TOOLS

#: Made-up staff, one row per person.
STAFF = "id,name,dept,amount\n" + "".join(f"{i},Person {i},{'sales' if i % 2 else 'ops'},{i * 10}.5\n"
                                          for i in range(1, 121))

#: Made-up events, one JSON object per line.
EVENTS = "".join(json.dumps({"at": f"2026-01-{d:02d}", "kind": "login" if d % 3 else "logout", "n": d}) + "\n"
                 for d in range(1, 21))

#: Made-up departments and their floors.
DEPTS = "dept,floor\nsales,2\nops,5\n"

#: A made-up column of dates that read both ways (day first, or month first).
AMBIGUOUS = "day\n03/04/2026\n04/05/2026\n"

NL = Locale(decimal_separator=",", thousands_separator=".", date_order="dmy", language="nl-NL",
            list_separator=";")


def _zip(members: dict[str, str]) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in members.items():
            archive.writestr(name, text)
    return out.getvalue()


@pytest.fixture()
def exports(tmp_path: Path) -> Path:
    folder = tmp_path / "exports-made-up"
    folder.mkdir()
    (folder / "staff.csv").write_text(STAFF, encoding="utf-8")
    (folder / "q3.zip").write_bytes(_zip({"events/jan.ndjson": EVENTS, "depts.csv": DEPTS,
                                                            "notes.txt": "made up"}))
    (folder / "days.csv").write_text(AMBIGUOUS, encoding="utf-8")
    return folder


def _box(tmp_path: Path, **given):
    return Toolbox([*TOOLS, NEW_DOCUMENT, *DATA_TOOLS], formats=[FORMAT], groups=GROUPS, workers=0,
                   data_dir=tmp_path / "cache", **given)


def _call(box, session, name, arguments):
    result = box.dispatch(session, name, arguments)
    return result, json.dumps(result.to_json())


def test_registered_exports_are_opened_queried_profiled_and_listed(tmp_path, exports):
    with _box(tmp_path, locale=NL) as box:
        session = box.session()
        session.register_data("staff.csv", exports / "staff.csv")
        session.register_data("q3.zip", exports / "q3.zip")
        replies = []

        # data_open with the user's locale named
        result, text = _call(box, session, "data_open", {"export": "staff.csv"})
        replies.append(text)
        assert result.ok, text
        assert result.data["locale"] == "nl-NL"
        assert result.data["exports"][0]["tables"][0]["rows"] == 120

        # a zip of NDJSON: its data member opened, the other document skipped
        result, text = _call(box, session, "data_open", {"export": "q3.zip"})
        replies.append(text)
        assert result.ok, text
        assert [e["export"] for e in result.data["exports"]] == ["q3.zip/events/jan.ndjson", "q3.zip/depts.csv"]
        assert "q3.zip/notes.txt" in json.dumps(result.data["skipped"])

        # data_query a page at a time: every row once, the total before the cut
        seen, arguments = [], {"export": "staff.csv", "columns": ["id"], "limit": 50}
        while True:
            result, text = _call(box, session, "data_query", arguments)
            replies.append(text)
            assert result.ok, text
            assert result.data["from"]["file"] == "staff.csv"
            seen += [row[0] for row in result.data["rows"]]
            cursor = result.to_json().get("next_cursor")
            if cursor is None:
                break
            assert result.data["cut"]["by"] == "limit"
            arguments = {**arguments, "cursor": cursor}
        assert seen == list(range(1, 121))

        result, text = _call(box, session, "data_query", {"export": "q3.zip/events/jan.ndjson",
                                                          "where": [{"column": "kind", "op": "eq",
                                                                     "value": "logout"}]})
        replies.append(text)
        assert result.ok, text
        assert result.total == 6 and "total" not in result.data

        # data_group: a count and a sum by department
        result, text = _call(box, session, "data_group", {"export": "staff.csv", "group_by": ["dept"],
                                                          "measures": [{"fn": "count"},
                                                                       {"fn": "sum", "column": "amount"}],
                                                          "sort": [{"column": "dept"}]})
        replies.append(text)
        assert result.ok, text
        assert result.data["columns"] == ["dept", "count", "sum(amount)"]
        assert result.data["rows"] == [["ops", 60, 36630.0], ["sales", 60, 36030.0]]

        # data_join: a CSV with a zip's member, read from the zip on disk, by department
        result, text = _call(box, session, "data_join", {"left": "staff.csv", "right": "q3.zip/depts.csv",
                                                         "on": [["dept", "dept"]],
                                                         "columns": ["id", "floor"], "limit": 2})
        replies.append(text)
        assert result.ok, text
        assert result.data["from"]["right"]["file"] == "q3.zip/depts.csv"
        assert result.data["rows"] == [[1, 2], [2, 5]]

        # data_profile
        result, text = _call(box, session, "data_profile", {"export": "staff.csv", "columns": ["dept", "amount"]})
        replies.append(text)
        assert result.ok, text
        assert result.data["rows"][0][:4] == ["dept", "text", 0, 2]

        # describe lists what is registered and what is open, never a path
        made, text = _call(box, session, "new_document", {"kind": "xlsx", "name": "made-up.xlsx"})
        assert made.ok, text
        result, text = _call(box, session, "describe", {"doc": made.doc})
        replies.append(text)
        assert result.ok, text
        listed = {e["export"]: e for e in result.data["exports"]}
        assert listed["staff.csv"] == {"export": "staff.csv", "kind": "csv",
                                       "tables": [{"table": "root", "rows": 120}]}
        assert listed["q3.zip"]["kind"] == "zip"
        assert listed["q3.zip/events/jan.ndjson"]["tables"] == [{"table": "root", "rows": 20}]

        for text in replies:
            assert str(exports) not in text and str(tmp_path) not in text, text



def test_describe_without_a_document_lists_the_session(tmp_path, exports):
    with _box(tmp_path) as box:
        session = box.session()
        # nothing open or registered yet: nothing listed, the summary says so
        result, text = _call(box, session, "describe", {})
        assert result.ok, text
        assert result.data == {}, text
        session.register_data("staff.csv", exports / "staff.csv")
        result, text = _call(box, session, "describe", {})
        assert result.ok, text
        assert result.data == {"exports": [{"export": "staff.csv", "kind": "csv"}]}, text
        kept, text = _call(box, session, "data_group", {"export": "staff.csv", "group_by": "dept",
                                                        "id": "by_dept"})
        assert kept.ok, text
        made, text = _call(box, session, "new_document", {"kind": "xlsx", "name": "made-up.xlsx"})
        assert made.ok, text
        result, text = _call(box, session, "describe", {})
        assert result.ok, text
        assert list(result.data) == ["documents", "datasets", "exports"], text
        assert result.data["documents"] == [{"doc": made.doc, "kind": "xlsx"}], text
        assert result.data["datasets"][0]["id"] == "d:by_dept", text
        assert result.data["exports"][0]["tables"] == [{"table": "root", "rows": 120}], text
        assert str(exports) not in text and str(tmp_path) not in text, text

def test_the_users_locale_decides_only_where_the_application_gave_one(tmp_path, exports):
    with _box(tmp_path) as box:
        session = box.session()
        session.register_data("days.csv", exports / "days.csv")
        result, text = _call(box, session, "data_open", {"export": "days.csv"})
        assert result.ok, text
        assert "locale" not in result.data
        assert result.data["exports"][0]["tables"][0]["types"] == ["text"]
        nl = box.session(locale=NL)
        nl.register_data("days.csv", exports / "days.csv")
        result, text = _call(box, nl, "data_query", {"export": "days.csv"})
        assert result.ok, text
        assert result.data["types"] == ["date"]
        assert result.data["rows"][0] == ["2026-04-03"]


def test_a_tag_is_a_locale_and_an_export_may_have_its_own(tmp_path, exports):
    # the toolbox's tag: documents take its language, the data tools its CLDR ways
    with _box(tmp_path, locale="nl-BE") as box:
        session = box.session()
        session.register_data("days.csv", exports / "days.csv")
        result, text = _call(box, session, "data_query", {"export": "days.csv"})
        assert result.ok, text
        assert result.data["from"]["locale"] == "nl-BE"
        assert result.data["rows"][0] == ["2026-04-03"]
    # one export's own locale; the session's (none) stays for the rest
    with _box(tmp_path) as box:
        session = box.session()
        session.register_data("be.csv", exports / "days.csv", locale="nl-BE")
        session.register_data("plain.csv", exports / "days.csv")
        result, text = _call(box, session, "data_query", {"export": "be.csv"})
        assert result.data["types"] == ["date"] and result.data["from"]["locale"] == "nl-BE", text
        result, text = _call(box, session, "data_query", {"export": "plain.csv"})
        assert result.data["types"] == ["text"] and "locale" not in result.data["from"], text
        with pytest.raises(ArgumentError, match="nl-BE"):
            session.register_data("xx.csv", exports / "days.csv", locale="xx-YY")


def test_an_id_keeps_the_answer_for_the_workbook_tools(tmp_path, exports):
    with _box(tmp_path) as box:
        session = box.session()
        session.register_data("staff.csv", exports / "staff.csv")
        result, text = _call(box, session, "data_group", {"export": "staff.csv", "group_by": "dept",
                                                          "measures": [{"fn": "sum", "column": "amount"}],
                                                          "id": "by_dept"})
        assert result.ok, text
        assert result.datasets == ["d:by_dept"] and result.data["kept"]["rows"] == 2, text
        # the lean envelope: nothing that says nothing
        assert {"doc", "version", "changed", "checks"}.isdisjoint(result.to_json()), text
        kept = session.datasets["by_dept"].dataset
        assert kept.provenance["tool"] == "data_group" and kept.provenance["file"] == "staff.csv"
        assert kept.sources[0][0][0].endswith("(60 records)")
        made, text = _call(box, session, "new_document", {"kind": "xlsx", "name": "made-up.xlsx"})
        assert made.ok, text
        result, text = _call(box, session, "xlsx_write_table", {"doc": made.doc, "at": "Sheet1!A1",
                                                                "from": "d:by_dept"})
        assert result.ok, text
        result, text = _call(box, session, "xlsx_derive", {"from": "d:by_dept", "id": "sales",
                                                           "where": [{"column": "dept", "op": "eq",
                                                                      "value": "sales"}]})
        assert result.ok, text
        assert session.datasets["sales"].dataset.rows == (("sales", 36030.0),)


def test_the_data_tools_need_a_data_dir(tmp_path, exports):
    with pytest.raises(ArgumentError, match="data_dir"):
        Toolbox([*TOOLS, *DATA_TOOLS], formats=[FORMAT], groups=GROUPS, workers=0)
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = box.session()
        assert "data_query" not in box.tools
        with pytest.raises(ArgumentError, match="data_dir"):
            session.register_data("staff.csv", exports / "staff.csv")
        result = box.dispatch(session, "data_query", {"export": "staff.csv"})
        assert not result.ok
        assert result.error.details["setting"] == "data_dir"
        assert "data_dir" in result.error.message


def test_a_file_registered_with_its_key_reopens_from_its_store(tmp_path, exports):
    # The key is the application's SHA-256 of the file: trusted, so made-up digits do.
    key = "5e" * 32
    with _box(tmp_path) as box:
        session = box.session()
        session.register_data("staff.csv", exports / "staff.csv", key=key)
        result, text = _call(box, session, "data_open", {"export": "staff.csv"})
        assert result.ok, text
        # F3: the key the application holds, beside the store's content key (not the same)
        listed = result.data["exports"][0]
        assert listed["registered_key"] == key and listed["key"] != key[:16], text
        result, text = _call(box, session, "data_query", {"export": "staff.csv", "id": "all_staff",
                                                          "limit": 3})
        assert result.ok, text
        provenance = session.datasets["all_staff"].dataset.provenance
        assert provenance["registered_key"] == key and len(provenance["key"]) == 64
        assert provenance["key"].startswith(listed["key"]) and provenance["key"] != key
    (exports / "staff.csv").unlink()
    with _box(tmp_path) as box:
        session = box.session()
        session.register_data("staff.csv", exports / "staff.csv", key=key.upper())
        result, text = _call(box, session, "data_open", {"export": "staff.csv"})
        assert result.ok, text
        assert result.data["exports"][0]["tables"][0]["rows"] == 120
        session.register_data("gone.csv", exports / "gone.csv", key="ab" * 32)
        result, text = _call(box, session, "data_open", {"export": "gone.csv"})
        assert result.to_json()["error"]["code"] == "not_found", text
        with pytest.raises(ArgumentError, match="64 hexadecimal digits"):
            session.register_data("staff.csv", exports / "staff.csv", key="not-a-key")


def _data_box(tmp_path: Path):
    """An agent of the data tools alone: the workbook format only hosts them."""
    return Toolbox(DATA_TOOLS, formats=[FORMAT], workers=0, data_dir=tmp_path / "cache")


def test_a_data_agents_prompt_is_the_data_tools_alone(tmp_path):
    with _data_box(tmp_path) as box:
        prompt = box.system_prompt()
    assert prompt.startswith(prompts.GENERAL.strip()) and PROMPT.strip() in prompt, prompt
    assert WORKBOOK.strip() not in prompt and "Excel" not in prompt
    # nothing it cannot act on: no documents, saving, checks, renders or addresses
    lowered = prompt.lower()
    for word in ("document", "save", "saving", "check", "render", "undo", "batch", "describe",
                 "open_document"):
        assert word not in lowered, word


def test_the_workbook_prompt_comes_with_the_workbook_tools_only(tmp_path):
    with Toolbox([*TOOLS, *DATA_TOOLS], formats=[FORMAT], groups=GROUPS, workers=0,
                 data_dir=tmp_path / "cache") as box:
        both = box.system_prompt()
        data_only = box.system_prompt(tools=[tool.name for tool in DATA_TOOLS])
        with_describe = box.system_prompt(tools=["describe", *(tool.name for tool in DATA_TOOLS)])
        without_join = box.system_prompt(tools=["data_open", "data_query"])
        workbook_only = box.system_prompt(tools=["describe", "xlsx_read"])
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as plain:
        without_data = plain.system_prompt()
    assert WORKBOOK.strip() in both and PROMPT.strip() in both
    assert both.startswith(prompts.SYSTEM.split("\n")[0])
    # shared tools (describe) are no workbook tool: the data agent's prompt still
    assert data_only == with_describe and "Excel workbooks" not in data_only
    assert PROMPT.strip() in data_only
    # each fragment for the tools that are there (round 84)
    assert "data_join" not in without_join and "- data_open lists each table" in without_join
    assert "Data exports" not in workbook_only and "Excel workbooks" in workbook_only
    assert "xlsx_read reads cells by any address, paged." in workbook_only and "xlsx_query" not in workbook_only
    # a workbook toolbox without the data tools: the shared fragment and Excel's
    assert WORKBOOK.strip() in without_data and "Data exports" not in without_data


def test_the_known_locales_are_the_tables_own():
    tags = [known.tag for known in LOCALES]
    assert tags == sorted(tags) and len(tags) == len(set(tags))
    by_tag = {known.tag: known for known in LOCALES}
    assert by_tag["nl-BE"] == ("nl-BE", ",", ".", "dmy")
    assert by_tag["en-US"].decimal == "." and by_tag["en-US"].date_order == "mdy"
    assert by_tag["fr-FR"].group == "\u202f"
    assert LANGUAGES["nl"] == "nl-NL" and all(tag in by_tag for tag in LANGUAGES.values())


def test_a_refusal_names_only_the_tools_the_application_sends(tmp_path, exports):
    with _box(tmp_path) as box:
        data_only = box.definitions("anthropic", groups=None)
        data_only = [d for d in data_only if d["name"].startswith("data_")]
        for tools, named in ((None, "xlsx_read"), (data_only, "data_group")):
            session = box.session(tools=tools)
            session.register_data("staff.csv", exports / "staff.csv")
            kept, text = _call(box, session, "data_group", {"export": "staff.csv", "group_by": "dept",
                                                            "id": "by_dept"})
            assert kept.ok, text
            result, text = _call(box, session, "data_query", {"export": "d:by_dept"})
            assert not result.ok
            assert result.error.try_call["tool"] == named, text
            if tools is not None:
                assert "xlsx_" not in text, text


def test_a_join_counts_parents_by_their_children_in_one_call(tmp_path, exports):
    (exports / "users.csv").write_text("user_id,dept,enabled\n1,sales,true\n2,sales,true\n3,ops,true\n"
                                       "4,ops,false\n5,hr,true\n", encoding="utf-8")
    (exports / "methods.csv").write_text("user_id,method\n1,fido2\n2,password\n3,fido2\n4,password\n",
                                         encoding="utf-8")
    with _box(tmp_path) as box:
        session = box.session()
        for name in ("users.csv", "methods.csv"):
            session.register_data(name, exports / name)
        result, text = _call(box, session, "data_join", {
            "left": "users.csv", "right": "methods.csv", "on": "user_id", "kind": "anti",
            "right_where": {"column": "method", "op": "eq", "value": "fido2"},
            "where": {"column": "enabled", "op": "is_true"}, "group_by": "dept", "sort": {"column": "dept"}})
        assert result.ok, text
        assert result.data["columns"] == ["dept", "count"], text
        assert result.data["rows"] == [["hr", 1], ["sales", 1]], text


def test_a_field_reads_whole_up_to_the_application_setting(tmp_path, exports):
    """Round 65, L1: a field past 32 KB reads whole under the 2 MiB default; an application
    lowering ``Limits.max_field_bytes`` has a longer field refused with its whole length, record,
    column and the setting."""
    notes = ("lorem ipsum " * 4_000)[:40_000]
    (exports / "notes.csv").write_text(f"id,notes\n1,{notes}\n2,short\n", encoding="utf-8")
    assert Limits().max_field_bytes == 2 * 1024 * 1024
    with _box(tmp_path) as box:
        session = box.session()
        session.register_data("notes.csv", exports / "notes.csv")
        result, text = _call(box, session, "data_query", {"export": "notes.csv", "text_chars": 10})
        assert not result.is_error, text
        assert result.to_json()["data"]["cut"]["long"] == [[1, "notes", 40_000]], text
    with _box(tmp_path / "lower", limits=Limits(max_field_bytes=30_000)) as box:
        session = box.session()
        session.register_data("notes.csv", exports / "notes.csv")
        result, text = _call(box, session, "data_query", {"export": "notes.csv"})
        assert result.is_error, text
        details = result.error.details
        assert (details["setting"], details["limit"], details["given"]) == ("max_field_bytes", 30_000, 40_000), text
        assert (details["record"], details["column"]) == (1, "notes"), text
