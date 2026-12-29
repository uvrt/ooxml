"""PowerPoint tools for an agent tool layer (``ooxml_edit.tools``): definitions.

An application puts these in a :class:`ooxml_edit.tools.Toolbox` with the pptx :data:`FORMAT`
(and, beside them, another library's tools for its documents)::

    from ooxml_edit.tools import Toolbox
    from pptx_agent.tools import FORMAT, GROUPS, TOOLS

    toolbox = Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS)
    session = toolbox.session(clock=fixed_clock)
    d1 = session.open(deck_bytes, name="q3-review.pptx")
    tools = toolbox.definitions("anthropic", groups="core")
    openai_tools = toolbox.definitions("openai-responses")   # or "openai-chat"
    result = toolbox.dispatch(session, "describe", {"doc": "d1"})

Every deck is held by the Rust host (:mod:`ooxml_edit.tools.hosted`, the format's
:attr:`~ooxml_edit.tools.DocumentFormat.host`): it opens, holds, undoes and saves it, and runs
every call of a deck tool.  A deck tool's definition is the host's spec (``tool_specs("pptx")``)
with what only the tool layer holds of it (the roles of its actions, the calls of it that only
read).  The shared tools (``open_document``, ``save_document``, ``find_text``, ``render``...)
are one definition for every format (``ooxml_edit.tools.shared``, the host's specs byte for
byte); this package offers them for decks.

A tool the host has not been given yet for decks is refused as not supported: the error's
``details.not_supported`` names the tool and action, ``valid_options`` the tools a deck is
served by, and nothing changes.  ``SUPPORTED.md`` beside this module lists what is served.

How to run them with each provider (Claude, OpenAI Responses, Chat Completions):
``README.md`` in this package.
"""

from __future__ import annotations

import dataclasses
from collections.abc import Mapping
from typing import Any

from ooxml_edit.tools import REVIEW, ToolGroup, offered_by, shared

from .format import FIND_ASSET, FORMAT, KIND, PROMPT, STRICT_FIRST, TOOL_HINTS, detect
from .hosting import DeckHosting

GROUPS = [*shared.GROUPS,
          ToolGroup("ppt_text", "Formatting text: runs, paragraphs, frames, table cells."),
          ToolGroup("ppt_graphics", "Shapes (and measuring text for them; from an SVG), connectors, z-order, "
                    "groups, duplicates; a slide's design facts."),
          ToolGroup("ppt_objects", "Pictures and tables, their fill and borders."),
          ToolGroup("ppt_review", "Review comments on slides and shapes: threads, replies, "
                    "resolving."),
          ToolGroup("ppt_slides", "Adding, drafting, moving and deleting slides; the theme; "
                    "comparing a run of like slides, and making copies follow a sample.")]

#: The deck tools and the shared tools offered for decks, in the order they are offered (the
#: strict plan tries tools in order).  ``None``: a shared tool of ooxml-edit's, offered for
#: decks; a name: a deck tool of the host's specs.
ORDER = (
    "open_document", "close_document", "undo", "read_blob", "new_document", "save_document",
    "find_text", "replace_text", "render", "check", "set_properties", "describe", "ppt_read_slides",
    "ppt_set_text", "ppt_set_shape", "batch", "read_batch", "ppt_format_text", "ppt_add_shape",
    "ppt_tiles", "ppt_add_svg", "ppt_add_connector", "ppt_arrange", "ppt_add_picture", "ppt_add_table",
    "ppt_edit_table",
    "ppt_add_slide", "ppt_draft_slides", "ppt_manage_slides", "ppt_set_theme", "ppt_edit_master",
    "ppt_follow_sample", "edit_chart", "edit_smartart", "ppt_design_facts", "ppt_compare_slides",
    "ppt_comments", "style_by_value",
)

#: The shared tools a deck's calls of run on the host (``open_document``, ``close_document``,
#: ``undo``, ``read_blob``, ``batch`` and ``read_batch`` are the session's own).
SHARED = ("new_document", "save_document", "find_text", "replace_text", "render", "check",
          "set_properties", "describe", "edit_chart", "edit_smartart", "style_by_value")


def _measuring(arguments: Any) -> bool:
    """``ppt_add_shape``'s and ``ppt_add_table``'s calls that only measure: ``measure``."""
    return bool(arguments.get("measure"))


def _previewing(arguments: Any) -> bool:
    """``ppt_tiles``' calls that add nothing: ``preview``."""
    return bool(arguments.get("preview"))


def _listing(arguments: Any) -> bool:
    """``ppt_comments``' calls that only read: ``list``."""
    return arguments.get("action") == "list"


#: What the tool layer holds of a deck tool beside its Rust definition.
HOST: dict[str, dict[str, Any]] = {
    "ppt_add_shape": {"reads": _measuring},
    "ppt_add_table": {"reads": _measuring},
    "ppt_tiles": {"reads": _previewing},
    "ppt_manage_slides": {
        "action_roles": {"find_by_title": REVIEW},
        "action_fields": {"slide": ("duplicate", "move", "delete", "delete_empty_placeholders", "set_layout",
                                    "import"),
                          "notes": ("duplicate", "import"), "ref": ("duplicate", "import"),
                          "to": ("move", "duplicate", "import"), "title": ("find_by_title",),
                          "layout": ("set_layout", "import"), "source_doc": ("import",)}},
    "ppt_compare_slides": {"review_core": True},
    "ppt_comments": {"action_roles": dict(shared.COMMENT_ACTION_ROLES), "call_role": shared.comment_role,
                     "reads": _listing, "review_core": True},
}


def _specs(assets: bool = False) -> dict[str, Mapping[str, Any]]:
    """The host's specs of the deck tools, by name."""
    from ooxml_edit.tools.hosted import tool_specs

    return {spec["name"]: spec for spec in tool_specs(KIND, assets=assets)}


def _deck_tool(spec: Mapping[str, Any]) -> Any:
    from ooxml_edit.tools.hosted import tool_of

    return dataclasses.replace(tool_of(spec, KIND), **HOST.get(spec["name"], {}))


def _tools() -> list[Any]:
    """Every tool offered for decks, in :data:`ORDER`."""
    from ooxml_edit.tools.hosted import on_host

    specs = _specs()
    session = {tool.name: tool for tool in [*shared.SESSION_TOOLS, shared.READ_BATCH]}
    own = [name for name in ORDER if name.startswith("ppt_")]
    missing = [name for name in own if name not in specs]
    if missing:
        raise RuntimeError(f"the Rust host has no spec of {', '.join(missing)}: install the ooxml-core this "
                           "pptx-agent was built with")
    out = []
    for name in ORDER:
        if name in session:
            out.append(session[name])
        elif name in SHARED:
            out.append(shared.handler(name, kind=KIND)(on_host))
        else:
            out.append(_deck_tool(specs[name]))
    return offered_by(KIND, out)


#: Every tool offered for decks, the shared ones included, in the order they are offered.
TOOLS = _tools()

#: The kinds of deck text ``deck_format``'s ``min_text_size`` sets a minimum for.
TEXT_KINDS = ("body", "table", "chart")


def _minimums(value: Any) -> "dict[str, float] | None":
    """``min_text_size`` as the host takes it: ``None``, or points by kind (a number is every
    kind's; a kind a mapping leaves out, or gives ``None``, is not checked); a ``ValueError``
    for anything else, here rather than at the first check."""
    if value is None:
        return None

    def points(given: Any) -> float:
        if isinstance(given, bool) or not isinstance(given, (int, float)) or not 1 <= given <= 400:
            raise ValueError(f"min_text_size {given!r}: points between 1 and 400, a mapping of "
                             "body, table and chart to points, or None for no minimum")
        return float(given)

    if isinstance(value, Mapping):
        unknown = [kind for kind in value if kind not in TEXT_KINDS]
        if unknown:
            raise ValueError(f"min_text_size has no kind {unknown[0]!r}; the kinds are "
                             f"{', '.join(TEXT_KINDS)} (a kind left out is not checked)")
        if not value:
            raise ValueError("min_text_size is an empty mapping; name body, table or chart, or give "
                             "None for no minimum")
        return {kind: points(given) for kind, given in value.items() if given is not None}
    found = points(value)
    return {kind: found for kind in TEXT_KINDS}


def _contrasts(text: Any, large: Any) -> "tuple[float | None, float | None]":
    """``min_contrast`` and ``min_contrast_large`` as the host takes them; a ``ValueError`` for
    anything else, here rather than at the first call."""
    for name, given in (("min_contrast", text), ("min_contrast_large", large)):
        if given is not None and (isinstance(given, bool) or not isinstance(given, (int, float))
                                  or not 1 <= given <= 21):
            raise ValueError(f"{name} {given!r}: a contrast ratio between 1 and 21 (4.5 is WCAG's), or None "
                             "for no minimum")
    if text is None and large is not None:
        raise ValueError("min_contrast_large is large text's part of min_contrast; give min_contrast too")
    return text, large


def _catalogue_of(assets: Any) -> "tuple[str, str | None]":
    """``(folder, index)`` of the catalogue ``assets`` names: a folder's path, or an
    ``ooxml_edit`` ``FolderCatalogue``'s folder and index; a ``ValueError`` for anything else."""
    import os

    from ooxml_edit.tools.assets import FolderCatalogue

    if isinstance(assets, FolderCatalogue):
        return str(assets.folder), str(assets.index)
    if isinstance(assets, (str, os.PathLike)):
        return os.fspath(assets), None
    raise ValueError(f"assets is a folder with its index (index.json or index.csv), as a path or an "
                     f"ooxml_edit FolderCatalogue; not {type(assets).__name__}: the Rust host reads the "
                     "catalogue itself and calls no application object")


def deck_format(*, min_text_size: "float | dict[str, float] | None" = None, min_contrast: "float | None" = None,
                min_contrast_large: "float | None" = None, assets: Any = None) -> Any:
    """:data:`FORMAT` with the application's own settings -- never tool arguments, so the
    definitions the model is sent stay the same unless a setting adds a tool.  The settings go
    to the Rust host that holds the format's decks (:class:`.hosting.DeckHosting`):

    ``min_text_size`` (points): the minimum for the text of decks, which the deck checks report
    text below once they are served.  One number is the minimum for all text; a mapping sets it
    per kind -- ``body`` (shapes, text boxes and placeholders), ``table`` (table cells),
    ``chart`` (a chart's text) -- and a kind it leaves out is not checked::

        toolbox = Toolbox(TOOLS, formats=[deck_format(min_text_size=12)], groups=GROUPS)
        deck_format(min_text_size={"body": 12, "table": 10, "chart": 10})

    ``min_contrast`` (WCAG 2's ratio, 4.5 for its level AA): every changing call then reports the
    text it left below it as ``contrast`` in its checks -- the text it wrote, and text whose
    background it changed -- and does not repeat it in later calls; ``check`` without a ``contrast``
    of its own, ``render``'s facts and ``save_document`` report against it too.
    ``min_contrast_large`` is what large text (18 pt, or 14 pt bold) is held to; left out, two
    thirds of ``min_contrast``, which is 3 for 4.5::

        deck_format(min_contrast=4.5)
        deck_format(min_contrast=7, min_contrast_large=4.5)

    ``assets``: the application's asset catalogue -- brand icons, logos -- as a folder and its
    index (``index.json`` or ``index.csv`` in it; :class:`ooxml_edit.tools.FolderCatalogue`'s
    format), given as the folder's path or as a ``FolderCatalogue``.  With one the toolbox
    offers ``ppt_find_asset`` (deferred, in ``ppt_objects``: ids, names and keywords for words)
    and ``ppt_add_picture`` takes ``asset``, an id, in place of ``image``, and ``ppt_add_svg`` one as
    an image's address; without one none of this is sent.  One host reads one catalogue for every format that offers it::

        toolbox = Toolbox(TOOLS, formats=[deck_format(assets="brand-icons")], groups=GROUPS)
    """
    minimums = _minimums(min_text_size)
    contrasts = _contrasts(min_contrast, min_contrast_large)
    catalogue = None if assets is None else _catalogue_of(assets)
    host = DeckHosting(min_text_size=minimums, min_contrast=contrasts, assets=catalogue)
    tools: tuple[Any, ...] = ()
    if catalogue is not None:
        from ooxml_edit.tools.hosted import tool_of

        specs = _specs(assets=True)
        placing = (_deck_tool(specs[name]) for name in ("ppt_add_picture", "ppt_add_svg"))
        tools = (*placing, tool_of(specs[FIND_ASSET], KIND))
    return dataclasses.replace(FORMAT, host=host, tools=tools)


__all__ = ["FORMAT", "GROUPS", "KIND", "PROMPT", "STRICT_FIRST", "TEXT_KINDS", "TOOLS", "TOOL_HINTS", "deck_format",
           "detect"]
