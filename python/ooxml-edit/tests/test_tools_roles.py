"""Roles (round 7, item 9): additive toolsets -- ``review``, ``resolve``, ``accept``,
``edit`` -- that a
toolbox or session loads in any combination, enforced by the dispatcher, inside ``batch``
too.  All three, the default, is the toolbox as it was without roles.  Made-up tools only."""

from __future__ import annotations

import pytest

from ooxml_edit.tools import (ACCEPT, ANY_ROLE, EDIT, RESOLVE, REVIEW, ROLES, Result, SubsetError,
                              array, boolean, obj, shared,
                              string, tool)


COMMENT_ACTIONS = ["list", "add", "reply", "resolve", "reopen", "edit", "delete"]


@tool("t_comments", "Comment threads: list, add, reply, resolve, reopen, edit, delete.",
      {"doc": string("Document id."),
       "action": string("What to do.", enum=COMMENT_ACTIONS),
       "items": array(obj({"text": string("The text.", optional=True),
                           "resolve": boolean("reply: also resolve.", optional=True)}),
                      "The comments.", optional=True)},
      kind="docx", group="t_review", mutates=True,
      reads=lambda arguments: arguments.get("action") == "list",
      action_roles=shared.COMMENT_ACTION_ROLES, call_role=shared.comment_role,
      review_core=True)
def t_comments(call, doc, action, items=None):
    return Result(summary=f"{action}: {len(items or [])} comment(s)")


@tool("t_chart", "Read or retitle a chart.",
      {"doc": string("Document id."),
       "action": string("What to do; read changes nothing.", enum=["read", "set_title"]),
       "text": string("set_title: the title.", optional=True)},
      kind="docx", group="t_objects", mutates=True,
      reads=lambda arguments: arguments.get("action") == "read",
      action_roles={"read": REVIEW})
def t_chart(call, doc, action, text=None):
    return Result(summary=f"chart {action}")


@tool("t_changes", "Tracked changes: list, accept or reject them.",
      {"doc": string("Document id."),
       "action": string("What to do; list changes nothing.", enum=["list", "accept", "reject"])},
      kind="docx", group="t_review", mutates=True,
      reads=lambda arguments: arguments.get("action") == "list",
      action_roles={"list": REVIEW, "accept": ACCEPT, "reject": ACCEPT}, review_core=True)
def t_changes(call, doc, action):
    return Result(summary=f"changes {action}")


@tool("t_tracking", "Turn tracking on or off.", {"doc": string("Document id."),
                                                 "on": boolean("Track.")},
      kind="docx", group="t_objects", mutates=True)
def t_tracking(call, doc, on):
    return Result(summary="tracking set")


@tool("t_check", "Facts about the document.", {"doc": string("Document id.")}, kind="docx")
def t_check(call, doc):
    return {"items": len(call.document.items())}


# -- the role of a tool and of a call -----------------------------------------------------------


def test_a_tool_s_roles_come_from_its_actions_and_whether_it_changes():
    assert t_check.roles == {REVIEW}                   # a reading tool
    assert t_tracking.roles == {EDIT}                  # a changing one
    assert t_chart.roles == {REVIEW, EDIT}
    assert t_comments.roles == set(ROLES)
    # Editing a comment's text is every role's (the user's decision, 2026-10-17).
    assert t_comments.actions_for([REVIEW]) == ["list", "add", "reply", "edit"]
    assert t_comments.actions_for([REVIEW, RESOLVE]) == ["list", "add", "reply", "resolve",
                                                         "reopen", "edit", "delete"]
    assert t_comments.actions_for([EDIT]) == ["edit"]
    assert t_changes.roles == {REVIEW, ACCEPT}
    assert t_changes.actions_for([ACCEPT]) == ["accept", "reject"]
    assert t_comments.role_of({"action": "add"}) == REVIEW
    assert t_comments.role_of({"action": "reply", "items": [{"text": "ok"}]}) == REVIEW
    assert t_comments.role_of({"action": "reply",
                               "items": [{"text": "ok", "resolve": True}]}) == RESOLVE
    assert t_comments.role_of({"action": "delete"}) == RESOLVE
    assert t_comments.role_of({"action": "edit"}) == ANY_ROLE


def test_the_shared_tools_roles():
    by_name = {spec: shared.definition(spec) for spec in shared.SPECS}
    for name in ("open_document", "save_document", "close_document", "read_blob", "batch"):
        assert by_name[name].role == ANY_ROLE and by_name[name].roles == set(ROLES), name
    for name in ("new_document", "undo", "replace_text", "edit_smartart", "set_properties"):
        assert by_name[name].roles == {EDIT}, name
    for name in ("describe", "find_text", "render", "check"):
        assert by_name[name].roles == {REVIEW}, name
    chart = by_name["edit_chart"]
    assert chart.roles == {REVIEW, EDIT}
    assert chart.actions_for([REVIEW]) == ["read"]
    assert chart.role_of({"action": "read"}) == REVIEW
    assert chart.role_of({"action": "add"}) == EDIT
    for name in ("orientation", "connector"):           # round 80: how a new chart is drawn
        assert name in chart.schema["properties"]
        assert name not in chart.for_roles([REVIEW]).schema["properties"]
        assert name in chart.for_roles([REVIEW, EDIT]).schema["properties"]


def test_a_definition_with_a_wrong_role_is_refused_when_made():
    with pytest.raises(SubsetError, match="role 'author'"):
        tool("t_bad", "Bad.", {"doc": string("Document id.")}, role="author")(lambda call, doc: 0)
    with pytest.raises(SubsetError, match="'publish', which is not an action"):
        tool("t_bad", "Bad.", {"doc": string("Document id."),
                               "action": string("What.", enum=["read"])},
             action_roles={"publish": REVIEW})(lambda call, doc, action: 0)
    with pytest.raises(SubsetError, match="the role 'owner'"):
        tool("t_bad", "Bad.", {"doc": string("Document id."),
                               "action": string("What.", enum=["read"])},
             action_roles={"read": "owner"})(lambda call, doc, action: 0)

    with pytest.raises(SubsetError, match="'every', which is not an optional parameter"):
        tool("t_bad", "Bad.", {"doc": string("Document id."),
                               "action": string("What.", enum=["read"])},
             action_fields={"every": ["read"]})(lambda call, doc, action: 0)
    with pytest.raises(SubsetError, match="the action 'publish', which is not an action"):
        tool("t_bad", "Bad.", {"doc": string("Document id."),
                               "action": string("What.", enum=["read"]),
                               "all": boolean("Every one.", optional=True)},
             action_fields={"all": ["publish"]})(lambda call, doc, action, all=False: 0)


def test_a_parameter_of_actions_a_role_set_is_not_offered_is_not_sent():
    """Round 17: a reviewer offered only ``list`` is not sent ``accept``'s parameters."""
    changes = tool("t_changes_by_id", "Tracked changes: list, accept or reject them.",
                   {"doc": string("Document id."),
                    "action": string("What to do.", enum=["list", "accept", "reject"]),
                    "ids": array(string(), "accept, reject: these.", optional=True),
                    "author": string("Only this author's.", optional=True)},
                   kind="docx", mutates=True,
                   reads=lambda arguments: arguments.get("action") == "list",
                   action_roles={"list": REVIEW, "accept": ACCEPT, "reject": ACCEPT},
                   action_fields={"ids": ["accept", "reject"]})(
        lambda call, doc, action, ids=None, author=None: 0)
    review = changes.for_roles([REVIEW])
    assert review.actions == ["list"]
    assert list(review.schema["properties"]) == ["doc", "action", "author"]
    for roles in ([ACCEPT], [REVIEW, ACCEPT], ROLES):
        assert "ids" in changes.for_roles(roles).schema["properties"]
    assert "ids" in changes.schema["properties"]          # the tool itself keeps it


# -- the default: the toolbox as without roles --------------------------------------------------


# -- definitions per role set -------------------------------------------------------------------


# -- refusals ------------------------------------------------------------------------------------


# -- batch: each op held to the roles ------------------------------------------------------------


# -- the prompt ---------------------------------------------------------------------------------


# -- accept: settling tracked changes ------------------------------------------------------------


