"""The system prompt's fragments (round 84): a sentence is printed when its tools are there.

Made-up fragments and tools here, and the shared fragments; each agent's ``test_prompt.py``
holds its own fragment and the whole text of its toolbox."""

from __future__ import annotations

import copy
import hashlib
import pickle

import pytest

from ooxml_edit.tools import EDIT, REVIEW, shared, string, tool
from ooxml_edit.tools.data import TOOLS as DATA_TOOLS
from ooxml_edit.tools.prompts import (CHANGER, DATA, EDITOR, GENERAL, READER, SEARCH, SHARED, SYSTEM,
                                      Fragment, bullet, either, fragment_problems, offered, part,
                                      section, system_prompt, tools_named)


def made_up(name, *actions, kind="docx", **more):
    """A tool of a made-up format's own; ``kind=None``: an application's own."""
    params = {"doc": string("Document id.")}
    if actions:
        params["action"] = string("What to do.", enum=list(actions))
    return tool(name, "Test only.", params, kind=kind, **more)(lambda call, **given: None)


TOOLS = [made_up("x_read"), made_up("x_save", mutates=True),
         made_up("x_fields", "list", "update", mutates=True, action_roles={"list": REVIEW}), shared.READ_BATCH]

FRAGMENT = Fragment(
    "Always printed.",
    section("Reading",
            bullet(part("x_read reads the pages;", "x_read"),
                   part("several reads go in one read_batch;", "read_batch"),
                   part("x_fields update brings the page numbers up to date.", "x_fields update"))),
    section("Saving",
            bullet(either(part("Save with x_save.", "x_save"), "The application saves."))))


@pytest.mark.parametrize(("there", "reading", "saving"), [
    ({"x_read", "read_batch", "x_fields update", "x_save"},
     "x_read reads the pages; several reads go in one read_batch; x_fields update brings the page "
     "numbers up to date.", "Save with x_save."),
    ({"x_read", "read_batch"}, "x_read reads the pages; several reads go in one read_batch.",
     "The application saves."),
    ({"read_batch", "x_save"}, "Several reads go in one read_batch.", "Save with x_save."),
    ({"x_fields update"}, "x_fields update brings the page numbers up to date.", "The application saves."),
    ({"x_fields"}, None, "The application saves."),         # (without its update action)
])
def test_a_sentence_is_printed_where_its_tools_are_there(there, reading, saving):
    """The clauses left make one whole sentence; a heading goes with the last line under it."""
    blocks = ["Always printed.", f"Reading\n- {reading}" if reading else None, f"Saving\n- {saving}"]
    assert FRAGMENT.said(there) == "\n\n".join(filter(None, blocks)) + "\n"


def test_a_fragment_is_its_whole_text_and_a_plain_string_is_printed_as_it_is():
    assert FRAGMENT == FRAGMENT.said() == FRAGMENT.said(FRAGMENT.needs())
    for again in (copy.deepcopy(FRAGMENT), pickle.loads(pickle.dumps(FRAGMENT))):
        assert again == FRAGMENT and again.said(set()) == FRAGMENT.said(set()) != FRAGMENT
    own = "Own format: read with x_read."
    assert own in system_prompt(own, offered=frozenset())


# -- what a new sentence forgot ----------------------------------------------------------------


@pytest.mark.parametrize(("line", "said"), [
    (bullet("Read with x_read."), "names x_read: write that it needs it, part(..., 'x_read')"),
    (bullet(part("X_read first.", READER)), "names x_read: write that it needs it"),
    (bullet(part("Save it.", "x_sav")), "needs 'x_sav', which is no tool, action or mark: correct it"),
    (bullet(part("x_fields remove does it.", "x_fields remove")), "needs 'x_fields remove', which is no tool"),
    (bullet("Read it all"), "has no end: give a sentence a full stop"),
    (bullet("Read it all;"), "nothing follows in its line: end it in a full stop"),
    (bullet("Read it;", "Then save it."), "start it with a word in lower case"),
    (bullet("Read it;", "checks.layout says more."), "start it with a word in lower case"),
    (bullet(either(part("Save it;", "x_save"), "It is saved."), "then stop."), "end both in ';', or both"),
])
def test_a_new_sentence_is_told_what_it_forgot(line, said):
    problems = fragment_problems(Fragment(line), TOOLS)
    assert any(said in problem for problem in problems), problems


def test_no_sentence_of_the_shared_fragments_forgot_anything():
    known = [*TOOLS, *(shared.definition(name) for name in shared.SPECS if name != "read_batch"), *DATA_TOOLS]
    assert [problem for fragment in (FRAGMENT, SHARED, GENERAL, DATA)
            for problem in fragment_problems(fragment, known)] == []


def test_a_tools_name_is_a_word_of_its_own_and_an_undo_step_no_tool():
    assert tools_named("Run check. checks say so; Render it.", ["check", "render", "undo"]) == {"check", "render"}
    assert tools_named("One call is one undo step.", ["undo"]) == set()
    assert tools_named("Our-Look first.", ["our-look", "look_at"]) == {"our-look"}


# -- the marks ---------------------------------------------------------------------------------


def on_a_document(name):
    return shared.handler(name, kind="docx")(lambda call, **given: None)


@pytest.mark.parametrize(("tools", "marks"), [
    ([made_up("x_read")], {READER}),
    ([on_a_document("describe")], {READER}),
    ([shared.READ_BATCH], {READER}),
    ([on_a_document("check"), on_a_document("render")], set()),     # (they only look at it)
    ([made_up("x_save", mutates=True)], {CHANGER, EDITOR}),
    ([made_up("x_notes", "list", "add", mutates=True, action_roles={"list": REVIEW, "add": "any"})], {CHANGER}),
    ([made_up("x_fields", "list", "update", mutates=True, action_roles={"list": REVIEW})], {CHANGER, EDITOR}),
    ([made_up("app_note", mutates=True, kind=None), made_up("app_find", kind=None)], set()),
])
def test_the_marks_say_what_the_documents_tools_can_do(tools, marks):
    assert offered(tools) & {READER, CHANGER, EDITOR, SEARCH} == marks
    assert offered(tools, search=True) - offered(tools) == {SEARCH}


def test_a_tool_narrowed_to_a_role_counts_by_the_calls_it_has_left():
    fields = next(item for item in TOOLS if item.name == "x_fields")
    assert offered([fields.for_roles([REVIEW])]) == {"x_fields", "x_fields list"}
    assert offered([fields.for_roles([EDIT])]) == {"x_fields", "x_fields update", CHANGER, EDITOR}


# -- the whole texts --------------------------------------------------------------------------


@pytest.mark.parametrize(("text", "digest"), [(SYSTEM, "ff7327cf5a191285"), (GENERAL, "69fcec9c1d84c7df"), (DATA, "85f47a0619f3c278")])
def test_the_whole_shared_texts_are_the_ones_applications_cache(text, digest):
    """Applications cache the whole texts, and tune their agents on them.  Changed on purpose?
    Put the new digest here."""
    assert hashlib.sha256(text.encode()).hexdigest()[:16] == digest


def test_the_shared_fragment_names_read_batch_where_it_is_sent():
    line = "- read_batch makes many reads"
    assert line not in SYSTEM and line not in system_prompt()
    batches = system_prompt(reads=True).split("Fewer, larger calls\n")[1].split("\n\n")[0].splitlines()
    assert [text.split(" ")[1] for text in batches] == ["Tools", "read_batch"]
