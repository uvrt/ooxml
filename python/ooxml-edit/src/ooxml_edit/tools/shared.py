"""The shared tools: one definition each, for every document kind.

Tools S1-S13 of the tool layer do the same job for a deck, a document and a workbook -- open,
save, undo, describe, find, replace, render, check, charts, SmartArt, properties -- so each has
**one** canonical definition here (:data:`SPECS`).  Every call of one runs on the Rust host
(:mod:`.hosted`), which holds the documents; a format library offers the tool for its kind
with the host's handler::

    from ooxml_edit.tools import shared
    from ooxml_edit.tools.hosted import on_host

    TOOLS = [shared.handler("render", kind="pptx")(on_host), ..., *shared.SESSION_TOOLS]

The toolbox merges same-named tools whose definitions are identical into one tool with a
handler per kind (and refuses two different definitions under one name), so a deck library
and a document library loaded together give the model one ``render``.  The definitions are
the host's specs of these tools byte for byte (docx-agent's ``test_shared_tool_specs`` holds
them so).

``batch`` runs other calls as one; it is never sent strict, because its ops' arguments are
free-form objects, and the host validates each op against its own tool instead.
``read_batch`` (:data:`READ_BATCH`, round 32) runs reading calls the same way, each answered
as if alone; it is a reader's (``review``), changes nothing, and a library lists it in its
tools itself.

How a call finds its handler:

* a tool that names a document (``doc``) runs the handler for that document's kind;
* ``new_document`` names no document yet: its ``kind`` argument picks the handler;
* ``describe`` gives the document at a glance, its own way per kind: one schema (``doc``)
  and one description saying what each kind returns; every kind's result also lists the
  session's datasets (``datasets``: id, columns, types, rows, from), whichever document is
  described; without ``doc`` the host answers for the session alone (its open documents,
  datasets and exports);
* ``edit_chart`` also reads (``action: "read"``): that call runs as a reading one
  (``Tool.reads``), with no undo step and no checks;
* ``open_document``, ``close_document``, ``undo``, ``batch`` and ``read_blob``
  (an input's text, a page at a time) work the same for every kind: one tool each, in
  :data:`SESSION_TOOLS`.  Every library lists the same objects; the toolbox keeps one.

A parameter that applies to one format says so in its description (``slides`` for decks,
``pages`` and ``range`` for documents, ``find_text``'s ``range`` for workbooks too: a sheet,
range or table); the handler of another kind answers ``invalid_arguments`` naming the field
to use instead.  A spec names such parameters in ``kind_fields`` (and enum values in
``kind_values``, one-kind descriptions in ``kind_descriptions``; round 23), so a library's
toolbox is not even sent another kind's: :attr:`~.registry.Tool.kind_fields`.  Such a
parameter given at its default for a kind it does not apply to -- empty, ``false``, or a
value of ``kind_neutral`` (``find_text``'s ``stories: "body"`` for a workbook) -- is
ignored with a warning instead (round 31, R5e: :meth:`~.registry.Tool.ignored_for`): a
strict decoder writes every optional field.
Lengths are points, as everywhere in the tool layer.

The kinds (:data:`KINDS`) are each application's main kind: ``pptx``,
``docx`` and ``xlsx``.  The enums that name them (``new_document``'s ``kind``,
``save_document``'s ``format``) are static, like the descriptions: one definition whichever
libraries are loaded, so that two libraries' tools merge.  A toolbox without a kind's
library answers a call for it ``invalid_arguments`` with the kinds it has.
"""

from __future__ import annotations

from typing import Any, Callable, Mapping

from .hosted import on_host
from .registry import (ANY_ROLE, CORE, EDIT, RESOLVE, REVIEW, AliasWhen, Param, Tool, ToolGroup, array,
                       boolean, build_schema, free_object, integer, names_as, number, obj, string)

#: What a scale's ``show`` takes: the value as written, or its step's label (round 38).
SCALE_SHOW = ("value", "label")

#: ``edit_chart``'s chart types for ``add``.
CHART_TYPES = ("column", "stacked_column", "bar", "stacked_bar", "line", "pie", "scatter",
               "radar", "radar_filled", "bubble", "dot")

#: ``edit_chart``'s ``blanks``: how a chart draws its blank points (``c:dispBlanksAs``).
BLANKS = ("gap", "zero", "span")

#: The ``edit_chart`` actions that take ``blanks``: those that give a chart values.
BLANKS_ACTIONS = ("add", "set_values", "set_value", "add_series", "add_category")

#: The group of the shared tools that are not core: loaded on demand.
MISC = "shared_misc"

GROUPS = [ToolGroup(MISC, "Session housekeeping, charts, SmartArt and document properties.")]

#: Every document kind a shared tool may serve.
KINDS = ("pptx", "docx", "xlsx")

_DOC = string("Document id.")
_TARGET = string("Address as a read tool printed it, or $ref.")


def _slide_addresses(what: str) -> Param:
    """Every shared tool's slides (``find_text``, ``replace_text``, ``render``, ``check``): a
    number, or an address -- ``s:<id>`` or a ``$ref`` -- which stays the same slide while
    other calls add or move slides.  A string to the provider (the subset has no unions); a number still passes (``orInteger``)."""
    return array(string(or_integer=1), f"Decks: slide numbers from 1, or ids (s:256, $ref){what}.",
                 optional=True)


def _pages(what: str) -> Param:
    return array(integer(minimum=1), f"Documents: page numbers from 1{what}.", optional=True)


_RANGE = string("Documents: only within this block or span (p:A..t:B).", optional=True)
_FIND_RANGE = string("Documents: only within this block or span (p:A..t:B). Workbooks: a "
                     "sheet, range or table.", optional=True)
_STORIES = string("Documents: body (default) or all stories. Decks: body is the slides; "
                  "layouts, masters, or all.", enum=["body", "all", "layouts", "masters"],
                  optional=True)
_CURSOR = string("next_cursor of the previous page.", optional=True)


#: Round 23 (V3): what each kind's toolbox is sent of the shared parameters a kind does not
#: take.  slides: a deck's (a document's handler reads find's and replace's as refused, its
#: render's and check's as pages); pages: a document's (a deck's handlers refuse it); range: a
#: document's and, in find_text, a workbook's (a deck's handlers refuse it); stories: a
#: deck's and a document's (a workbook's find_text refuses it), layouts and masters a deck's
#: alone (a document reads any other value as its body).
_SLIDES = ("pptx",)
_PAGES = ("docx",)
_STORY_VALUES = {"layouts": ("pptx",), "masters": ("pptx",)}
_STORY_TEXTS = {"pptx": "Body (default): the slides; layouts, masters, or all.",
                "docx": "Body (default) or all stories."}


class Spec:
    """One shared tool's definition, without handlers."""

    def __init__(self, name: str, description: str, params: Mapping[str, Param], *,
                 group: str = CORE, mutates: bool = False, exactly_one: tuple = (),
                 documents: Any = ("doc",), route: str | None = None, strict: bool = True,
                 batchable: bool = True, read_batchable: bool = False,
                 composite: bool = False, refs: tuple[str, ...] = (),
                 datasets: tuple[str, ...] = (),
                 sources: tuple[str, ...] = (), facts: tuple[str, ...] = (),
                 reads: Callable[[Mapping[str, Any]], bool] | None = None,
                 aliases: Mapping[str, Any] | None = None, role: str | None = None,
                 action_roles: Mapping[str, str] | None = None,
                 action_fields: Mapping[str, tuple[str, ...]] | None = None,
                 kind_fields: Mapping[str, tuple[str, ...]] | None = None,
                 kind_values: Mapping[str, Mapping[str, tuple[str, ...]]] | None = None,
                 kind_descriptions: Mapping[str, Mapping[str, str]] | None = None,
                 kind_neutral: Mapping[str, tuple[Any, ...]] | None = None,
                 defaults: Mapping[str, Any] | None = None) -> None:
        self.name = name
        self.description = description
        self.params = dict(params)
        self.group = group
        self.mutates = mutates
        self.exactly_one = exactly_one
        self.documents = documents
        self.route = route
        self.strict = strict
        self.batchable = batchable
        self.read_batchable = read_batchable
        self.composite = composite
        self.refs = refs
        self.datasets = datasets
        self.sources = sources
        self.facts = facts
        self.reads = reads
        #: Argument names read as the tool's own (:attr:`~.registry.Tool.aliases`).
        self.aliases = dict(aliases or {})
        #: The roles its calls need (:attr:`~.registry.Tool.role`).
        self.role = role
        self.action_roles = dict(action_roles or {})
        #: The parameters only some actions take (:attr:`~.registry.Tool.action_fields`).
        self.action_fields = {name: tuple(actions) for name, actions in (action_fields or {}).items()}
        #: The parameters that apply to some kinds only (:attr:`~.registry.Tool.kind_fields`):
        #: a library's toolbox is sent the tool without the others' parameters.
        self.kind_fields = {name: tuple(kinds) for name, kinds in (kind_fields or {}).items()}
        #: Enum values that apply to some kinds only, and one-kind descriptions
        #: (:attr:`~.registry.Tool.kind_values`, :attr:`~.registry.Tool.kind_descriptions`).
        self.kind_values = {param: {value: tuple(kinds) for value, kinds in values.items()}
                            for param, values in (kind_values or {}).items()}
        self.kind_descriptions = {param: dict(texts)
                                  for param, texts in (kind_descriptions or {}).items()}
        #: Values of those that ask nothing of another kind, ignored with a warning there
        #: (:attr:`~.registry.Tool.kind_neutral`, round 31).
        self.kind_neutral = {param: tuple(values) for param, values in (kind_neutral or {}).items()}
        named = ({kind for kinds in self.kind_fields.values() for kind in kinds}
                 | {kind for values in self.kind_values.values() for kinds in values.values()
                    for kind in kinds}
                 | {kind for texts in self.kind_descriptions.values() for kind in texts})
        unknown = named - set(KINDS)
        if unknown:
            raise ValueError(f"{name}: kind_fields, kind_values or kind_descriptions name "
                             f"{sorted(unknown)}; kinds are {KINDS}")
        #: :attr:`~.registry.Tool.defaults` (round 50).
        self.defaults = dict(defaults or {})

    def make(self, handlers: Mapping[str | None, Callable[..., Any]]) -> Tool:
        return Tool(name=self.name, description=self.description,
                    schema=build_schema(self.params), handlers=dict(handlers),
                    group=self.group, mutates=self.mutates, documents=self.documents,
                    exactly_one=self.exactly_one, route=self.route, strict=self.strict,
                    batchable=self.batchable, read_batchable=self.read_batchable,
                    composite=self.composite, refs=self.refs,
                    datasets=self.datasets, sources=self.sources, facts=self.facts,
                    reads=self.reads,
                    aliases=self.aliases, role=self.role, action_roles=self.action_roles,
                    action_fields=self.action_fields,
                    kind_fields=self.kind_fields, kind_values=self.kind_values,
                    kind_descriptions=self.kind_descriptions, kind_neutral=self.kind_neutral,
                    defaults=self.defaults)

    @property
    def schema(self) -> dict[str, Any]:
        return build_schema(self.params)


#: ``check``'s and ``render``'s ``range`` (round 35, R18): the blocks to check or draw the
#: pages of, as a document's read tools take them; one string is read as a list of one.
_BLOCK_RANGES = array(string(), "Documents: blocks, spans p:A..t:B or sections s:2; their "
                      "facts, pages.", or_single=True, optional=True)
#: ``check``'s ``copies`` (round 35, R19): each copy's blocks and what it was made from, in
#: this document or another open one (named in the tool's documents, ``copies[].reference.doc``,
#: so it is locked too); round 43: ``lists`` -- ``run_on`` where the caller says the copies'
#: numbered lists count on from copy to copy (never inferred: a copy that counts on looks the
#: same as one that should not).
_COPIES = array(obj({"blocks": string("The copy's block or span."),
                     "reference": obj({"doc": string("Its document. Default doc.",
                                                     optional=True),
                                       "block": string("Its block or span.")},
                                      "What it was made from."),
                     # Round 43: numbered lists that run on through the copies, as stated.
                     "lists": string("run_on: numbered lists count on from the copy before.",
                                     enum=["sample", "run_on"], optional=True,
                                     aliases={"runs_on": "run_on", "run on": "run_on",
                                              "run-on": "run_on", "continue": "run_on"})}),
                "Documents: copies compared with their reference.", optional=True)


def _scale(description: str, *, optional: bool, described: bool) -> Param:
    """A scale (round 36, R31; the Rust host applies it): ``style_by_value``'s, its steps' fields
    described; ``check``'s the same object, described once (a core tool: its words are paid
    for in every request)."""

    def say(text: str) -> str | None:
        return text if described else None

    step = obj({"fill": string(say("RRGGBB.")),
                "min": number(say("Lowest value; the step runs to the next min."), optional=True),
                "max": number(say("Highest value; above it, to the next min, no step."),
                              optional=True),
                "value": string(say("Or the one value or text it takes."), or_integer=0,
                                optional=True),
                "text": string(say("Text colour; auto: white or black, more contrast."),
                               enum=["auto", "white", "black"], optional=True),
                "label": string(say("Named in its style."), optional=True)})
    least = 1 if described else None          # parse refuses an empty list either way
    return obj({"steps": array(step, say("Lowest first: each a min, or each a value."),
                               min_items=least),
                "targets": array(string(), say("Paragraphs, ranges, shapes, cells; a table's "
                                               "column (/col1); decks: a chart's points, or one "
                                               "series' (/series0); {{d:x/*/y}} written values."),
                                 min_items=least),
                "name": string(say("Names the styles: Score -> Score 1 Low. Default Step."),
                               optional=True),
                # Round 38: the text shows its step's label, its value kept (scales notes).
                "show": string(say("label: the text becomes its step's label, the value kept; "
                                   "check flags labels not their value's."),
                               enum=list(SCALE_SHOW), optional=True)},
               description, optional=optional)


_SCALE = _scale("Steps given once, and the values they style.", optional=False, described=True)
_CHECK_SCALE = _scale("As style_by_value's: its values with the wrong step or none.",
                      optional=True, described=False)


def _no_documents(arguments: Mapping[str, Any]) -> list[str]:
    return []


#: The roles of a comments tool's actions (``ppt_comments``, ``word_comments``): a reviewer
#: lists, adds and replies; closing, reopening and deleting a thread is ``resolve``'s;
#: editing a comment's text is every role's (the user's decision, 2026-10-17: who wrote a
#: comment is not known, and keeping a model from rewording one is not the library's aim).
COMMENT_ACTION_ROLES = {"list": REVIEW, "add": REVIEW, "reply": REVIEW,
                        "resolve": RESOLVE, "reopen": RESOLVE, "delete": RESOLVE,
                        "edit": ANY_ROLE}


def comment_role(arguments: Mapping[str, Any]) -> str | None:
    """A comments tool's :attr:`~.registry.Tool.call_role`: a reply that also resolves its
    thread (an item's ``resolve: true``) needs ``resolve``."""
    items = arguments.get("items")
    if arguments.get("action") == "reply" and isinstance(items, list) and any(
            isinstance(item, Mapping) and item.get("resolve") for item in items):
        return RESOLVE
    return None


def _reading_action(arguments: Mapping[str, Any]) -> bool:
    """``action: "read"``: the call reads, changing nothing."""
    return arguments.get("action") == "read"


SPECS: dict[str, Spec] = {spec.name: spec for spec in [
    # S1
    Spec("open_document",
         "Open an input blob as a deck or document. Returns its doc id and a summary; "
         "describe it next.",
         {"blob": string("Blob handle, e.g. b1.")},
         documents=_no_documents, batchable=False, role=ANY_ROLE),
    # S2
    Spec("new_document",
         "Make a new deck or document, optionally from a template blob (its layouts, styles "
         "and theme, not its content). Returns its doc id.",
         {"kind": string("pptx: a deck; docx: a document; xlsx: a workbook.",
                         enum=list(KINDS)),
          "template_blob": string("Template blob handle (.potx, .dotx...).", optional=True),
          "size": string("Decks 16:9 (default) or 4:3; documents A4, Letter...",
                         optional=True),
          "title": string("Title property.", optional=True),
          "author": string("Author property.", optional=True),
          "name": string("Name, e.g. plan.pptx. Default new.<kind>.", optional=True)},
         documents=_no_documents, route="kind", batchable=False, role=EDIT),
    # S3
    Spec("save_document",
         "Give the document to the application as a file. Refuses new validation problems. "
         "Returns the name, format, size and validation report, never the content.",
         {"doc": _DOC,
          "name": string("File name, e.g. q3-review.pptx."),
          "format": string("potx/dotx/xltx: a template; outline (decks) or markdown "
                           "(documents): a text copy.",
                           enum=["pptx", "potx", "docx", "dotx", "xlsx", "xlsm", "xltx",
                                 "markdown", "outline"]),
          # Round 16, F11: a document's alone (kind_fields).
          "clean": boolean("Documents: strip what Word never draws (orphaned parts, "
                           "rsids, web divs, template link). Default false.", optional=True)},
         batchable=False, role=ANY_ROLE,
         # Round 23: a document's alone (another kind's handler refuses clean: true).
         kind_fields={"clean": ("docx",)}),
    # S4 (list_documents went post-T4: the application names the documents and inputs)
    Spec("close_document", "Close a document, discarding unsaved changes. The session holds "
         "a few documents at a time: close a source once you have taken what you need.",
         {"doc": _DOC}, group=MISC, batchable=False, role=ANY_ROLE),
    # S5
    Spec("undo",
         "Undo the last changing calls, one call per step; redo=true steps forward again. "
         "Returns the version.",
         {"doc": _DOC,
          "steps": integer("Steps, 1-50. Default 1.", minimum=1, maximum=50, optional=True),
          "redo": boolean("Redo instead. Default false.", optional=True),
          # Round 10: each kind's scope (Format.undo_scope); a document takes none.
          "scope": string("A slide's (256) or sheet's (Sales) changes only. Default: the "
                          "latest, anywhere.", optional=True)},
         batchable=False, role=EDIT,
         # Round 23: decks' and workbooks' (their formats' undo_scope); a document's undo
         # refuses scope, document-wide.  undo serves every kind: the toolbox's formats decide.
         kind_fields={"scope": ("pptx", "xlsx")},
         kind_descriptions={"scope": {
             "pptx": "A slide's (256) changes only. Default: the latest, anywhere.",
             "xlsx": "A sheet's (Sales) changes only. Default: the latest, anywhere."}}),
    # S16: describe, one schema for every kind
    Spec("describe",
         "The document at a glance; call once, first. Decks: slides (id, title, layout, "
         "content area), size, theme colours, fonts, roles and tints, layouts and their "
         "placeholders. Documents: headings with ids, sections, styles in use, comments, "
         "revisions, fields, tables, drawings, pages. Workbooks: sheets, tables and regions "
         "with key columns, column types and fill, sample rows, flags. All: the problems it "
         "opened with.",
         # Round 62 (S6): without doc, the session's (the host answers).
         {"doc": string("Document id. Omit for the session: open documents, datasets and exports.",
                        optional=True),
          # Round 61 (#13): a workbook's catalogue within this target, 0.1's
          # catalogue(max_tokens=60000) the largest (the Rust handler's MAX_TOKENS).
          "max_tokens": integer("Workbooks: the reply's token target; default 3000, at most 60000 (every "
                                "region and column, if it fits).", minimum=1000, maximum=60000,
                                optional=True)},
         kind_fields={"max_tokens": ("xlsx",)}),
    # S6
    Spec("find_text",
         "Find text: each match's address, kind and context, in order, across slides, notes, "
         "tables, SmartArt, a document's stories and a workbook's cells, names and comments.",
         {"doc": _DOC,
          "text": string("Text to find."),
          "regex": boolean("text is a Python regex. Default false.", optional=True),
          "slides": _slide_addresses(". Default all"),
          "range": _FIND_RANGE,
          "stories": _STORIES,
          "cursor": _CURSOR},
         refs=("slides[]",),
         kind_fields={"slides": _SLIDES, "range": ("docx", "xlsx"),
                      "stories": ("pptx", "docx")},
         kind_values={"stories": _STORY_VALUES},
         # In the schema's order (range, then stories): the Rust definition writes them so.
         kind_descriptions={"range": {"docx": "Only within this block or span (p:A..t:B).",
                                      "xlsx": "Only within this sheet, range or table."},
                            "stories": _STORY_TEXTS},
         # Round 31 (R5e): a workbook's search is all its text, so body and all ask it
         # nothing; layouts and masters are still refused there.
         kind_neutral={"stories": ("body", "all")}),
    # S7
    Spec("replace_text",
         "Replace text, keeping its formatting. expect=one needs exactly one match (else the "
         "error lists them); all replaces every match. Returns the count and addresses.",
         {"doc": _DOC,
          "find": string("Text to replace."),
          "replace": string("Replacement; with regex, \\1 is a group."),
          "expect": string("Matches expected.", enum=["one", "all"]),
          "slides": _slide_addresses(". Default all"),
          "range": _RANGE,
          "stories": _STORIES,
          # Round 23: regex last.  With a deck's slides gone from a document's definition,
          # regex came straight after the required expect, and Claude (Sonnet 5.5, strict,
          # effort low) left it out in 6 of 6 calls asked for every field; last, in none
          # (feedback-round23 probe).  Strict decoding keeps the order given.
          "regex": boolean("find is a Python regex. Default false.", optional=True)},
         mutates=True, facts=("replace",), refs=("slides[]",),
         # Round 50 (R102): an op of a batch that leaves expect out (the op's arguments are
         # free-form there) is read as expect one, as a call is: exactly one match or the
         # matches listed, never more replaced than meant.
         defaults={"expect": "one"},
         kind_fields={"slides": _SLIDES, "range": ("docx",), "stories": ("pptx", "docx")},
         kind_values={"stories": _STORY_VALUES},
         kind_descriptions={"stories": _STORY_TEXTS}),
    # S8
    Spec("render",
         "Render slides or pages to PNG to look at them, at most {images_per_render} per "
         "call. Images cost tokens; the result states how many.",
         {"doc": _DOC,
          "slides": _slide_addresses("; layouts L2, masters M0"),
          "pages": _pages(""),
          "width": integer("Pixels, 200-2576. Default 1280 (slides), 1000 (pages).",
                           minimum=200, maximum=2576, optional=True),
          # N1: a contact sheet (tiles.tiling_of): columns 1-8, default 4; each tile's
          # width 160-1280 px, default 360; at most tiles.MAX_TILES.
          "sheet": obj({"columns": integer(minimum=1, maximum=8, optional=True),
                        "width": integer("Each tile's px.", minimum=160, maximum=1280,
                                         optional=True)},
                       "Up to 30 in one labelled image; {} for defaults.", optional=True),
          # Round 35, R18: the pages some blocks fall on.
          "range": _BLOCK_RANGES,
          "fast": Param({**boolean("Changes nothing: images are exact. Taken from calls "
                                   "written when it was sent.").schema, "notSent": True}, optional=True)},
         # Round 35, R20: in read_batch too, its images in the reply within its budget.
         batchable=False, read_batchable=True, refs=("slides[]",),
         kind_fields={"slides": _SLIDES, "pages": _PAGES, "range": ("docx",), "fast": ("docx",)}),
    # S9
    Spec("check",
         "Facts as the document will show: text that does not fit, collisions, validation "
         "problems, and on request design or layout facts. Facts, not verdicts.",
         {"doc": _DOC,
          "slides": _slide_addresses(". Default all"),
          "pages": _pages(". Default all"),
          "include": array(string(enum=[
              "fit", "collisions", "facts", "design", "validate", "reflow", "fields", "layout",
              "app", "numbers", "template"],
              aliases={"looks": "template"}),
              "Default: fit, collisions, validate (decks); validate, reflow, fields "
              "(documents).", optional=True),
          "boxes": boolean("Decks: also text boxes that overlap where their text does not. "
                           "Default false.", optional=True),
          # Q1 (round 12): measured gaps, padding and clearances as drawn, nearest first.
          # A number, not {"below": 8}: half the tokens in every format's core.
          "spacing": number("Decks: also the gaps, padding and frame clearances below this, "
                            "pt; 8 is usual.", minimum=0, maximum=200, optional=True),
          # T2 (round 15): text in low contrast with what is behind it, measured.  A number
          # (the ratio), not true | ratio: one type, strict-safe, as spacing.
          "contrast": number("Also text below this contrast ratio with what is behind it; "
                             "4.5 is WCAG's.", minimum=1, maximum=21, optional=True),
          # F8 (round 16): a document's layout facts (include layout) measure text against
          # these two; either asks for them.
          "min_size": number("Documents: also text below this, pt.", minimum=1,
                             maximum=400, optional=True),
          "styles": array(string(), "Documents: the allowed paragraph and table styles; "
                          "others listed.", optional=True),
          # Round 35, R18 and R19: some blocks' facts; copies against their reference.
          "range": _BLOCK_RANGES,
          "copies": _COPIES,
          # Round 36, R31: values styled by a scale's steps or not.
          "scale": _CHECK_SCALE},
         refs=("slides[]", "scale.targets[]"), documents=("doc", "copies[].reference.doc"),
         # Round 23, V3: each library's toolbox is sent only its kind's parameters; a call
         # that passes another's still gets that handler's refusal (kept, as before).
         # contrast is both's since W-facts WF1 (the Rust core measures a document's).
         # (In the parameters' order: the Rust definition's, lane P5a.)
         kind_fields={"slides": _SLIDES, "pages": _PAGES, "boxes": ("pptx",),
                      "spacing": ("pptx",), "min_size": ("docx",),
                      "styles": ("docx",), "range": ("docx",), "copies": ("docx",),
                      "scale": ("pptx", "docx")},
         # The facts each kind reports: a document's handler refuses a deck's; a deck's
         # notes reflow and fields as "documents only".  validate, layout and app are both's.
         kind_values={"include": {"fit": ("pptx",), "collisions": ("pptx",),
                                  "facts": ("pptx",), "design": ("pptx",),
                                  "reflow": ("docx",), "fields": ("docx",),
                                  # Round 36: both, each format giving its texts
                                  # (DocumentFormat.number_texts).
                                  "numbers": ("pptx", "docx"),
                                  "template": ("pptx",)}},
         kind_descriptions={"include": {"pptx": "Default: fit, collisions, validate. "
                                                "template: what departs from its table "
                                                "style and looks.",
                                        "docx": "Default: validate, reflow, fields."},
                            "contrast": {"pptx": "Decks: also text below this contrast ratio "
                                                 "with what is behind it; 4.5 is WCAG's."}}),
    # S10, S11: edit_chart reads too
    Spec("edit_chart",
         "Add, read or change a chart. add: a new chart, styled as Office inserts one. read: "
         "type, data, formats, scales, and what Edit Data holds. Others change data, titles, "
         "legend, labels, axes, colours, series type, text or gridlines; values and workbook "
         "change together. Batch several changes.",
         {"doc": _DOC,
          "target": string("The chart; add: decks the slide, documents the paragraph to "
                           "follow. Or $ref."),
          "action": string("What to do; read changes nothing.", enum=[
              "read", "add", "set_values", "set_value", "add_category", "remove_category",
              "rename_category", "add_series", "remove_series", "rename_series", "set_title",
              "set_axis_title", "set_legend", "show_data_labels", "hide_data_labels",
              "set_gap_width", "set_axis_scale", "set_gridlines", "format_series",
              "format_point", "set_series_type", "set_text_style", "set_point_labels"]),
          "chart_type": string("add: the kind of chart; set_series_type: line or column.",
                               enum=list(CHART_TYPES), optional=True),
          "categories": array(string(or_integer=0), "add: category labels, in order; format_point: "
                              "several points.", optional=True),
          "data": array(obj({"name": string(), "values": array(number(or_null=True)),
                             "type": string("line: drawn as a line (column charts).",
                                            enum=["column", "line"], optional=True),
                             "size": array(number(), "Bubble sizes.", optional=True)}),
                        "add: each series' name and one value per category, null for a "
                        "blank.", optional=True),
          "box": obj({"x": number(), "y": number(), "w": number(), "h": number()},
                     "add, decks: the frame, pt.", optional=True),
          "width": number("add, documents: width in pt. Default 432.", minimum=36,
                          maximum=1584, optional=True),
          "number_format": string("add: the values'; show_data_labels: the labels'. Excel "
                                  "code, e.g. #,##0.0.", optional=True),
          "series": string("Series name, or number from 0.", or_integer=0, optional=True),
          "category": string("Category label, or number from 0.", or_integer=0, optional=True),
          "values": array(number(or_null=True), "One per category (set_values, add_series) "
                          "or series (add_category), null for a blank; add: scatter, bubble "
                          "x values.", optional=True),
          "value": number("set_value: the value; set_gap_width: % of a bar's width.",
                          optional=True),
          "text": string("New name, label or title; add: the chart title.", optional=True),
          # Round 80: many categories relabelled in one call, also a new chart's from a source.
          "renames": array(obj({"category": string("Label now, or number from 0."),
                                "text": string("Label to show.")}),
                           "add, rename_category: categories shown by other labels, e.g. codes "
                           "of from.", or_map=True, optional=True),
          "axis": string("set_axis_title, set_axis_scale, set_gridlines; add with scale.",
                         enum=["category", "value", "x", "y"], optional=True),
          "scale": obj({"min": number(optional=True), "max": number(optional=True),
                        "major_unit": number(optional=True), "minor_unit": number(optional=True),
                        "number_format": string(optional=True),
                        "reverse": boolean("Categories top-down.", optional=True),
                        "auto": array(string(enum=["min", "max", "major_unit", "minor_unit",
                                                   "number_format"]),
                                      "Back to automatic.", optional=True)},
                       "set_axis_scale, add: the axis' scale; keys left out stay.",
                       optional=True),
          "gridlines": string("set_gridlines, add: which gridlines.",
                              enum=["none", "major", "minor", "both"], optional=True),
          "data_labels": boolean("add: values as labels.", optional=True),
          "colors": array(string(), "add: series colours in order; one series or pie: one per value "
                          "colours its points.",
                          optional=True),
          "style": obj({"fill": string(optional=True), "line": string(optional=True),
                        "line_width": number(optional=True),
                        "dash": string(enum=["solid", "dash", "dot", "dash_dot", "long_dash"],
                                       optional=True),
                        "marker": string(enum=["none", "circle", "diamond", "square",
                                               "triangle", "dash", "dot", "x", "plus", "star"],
                                         optional=True),
                        "marker_size": integer(minimum=2, maximum=72, optional=True),
                        "marker_fill": string(optional=True), "font": string(optional=True),
                        "size": number(optional=True), "bold": boolean(optional=True),
                        "color": string(optional=True)},
                       "format_series, format_point: fill to marker_fill; set_text_style, "
                       "add: font to color. Colours as shapes take them, or none.", optional=True),
          "part": string("set_text_style, add: only this text. Default all.",
                         enum=["title", "axis_titles", "axis_labels", "data_labels",
                               "legend"], optional=True),
          "labels": array(string(), "set_point_labels: one per point.", optional=True),
          "cells": boolean("set_point_labels: also in the workbook (Value From Cells).",
                           optional=True),
          "secondary": boolean("set_series_type: on a second value axis.", optional=True),
          "position": string("set_legend, add: legend position, none hides it; "
                             "set_point_labels: label position.",
                             enum=["right", "left", "top", "bottom", "none", "center",
                                   "inside_end", "inside_base", "outside_end", "best_fit"],
                             optional=True),
          "ref": string("add: ref name for the new chart.", optional=True),
          "from": string("add, set_values, add_series: rows of d:<id> or table t:<name>.",
                         optional=True),
          "columns": array(string(), "from's category column, then series columns; default all.",
                           optional=True),
          "date_format": string("add from: category dates' pattern, e.g. d mmmm yyyy.",
                                optional=True),
          "blanks": string("How null values draw; span joins lines across. New charts: "
                           "gap.",
                           enum=list(BLANKS), optional=True),
          # Round 80: dot charts that lie down, and the line to their dots.
          "orientation": string("add dot; horizontal: category names down the side.",
                                enum=["vertical", "horizontal"], optional=True),
          "connector": string("add dot: a line from the axis to each dot, or from a category's "
                              "lowest dot to its highest.", enum=["axis", "range"], optional=True)},
         group=MISC, mutates=True, refs=("target",), sources=("from",),
         facts=("text", "renames[].text", "labels[]"),
         reads=_reading_action,
         action_roles={"read": REVIEW},
         # (a reviewer only reads charts: it is not sent how a new one is drawn)
         action_fields={"orientation": ("add",), "connector": ("add",)},
         aliases={"slide": AliasWhen("target", "action", "add"), "from_columns": "columns", "colours": "colors",
                  "category": names_as("category", "categories", any_list=True)}),
    # S12
    Spec("edit_smartart",
         "Change a SmartArt diagram's node text, or add and remove nodes. Returns the nodes.",
         {"doc": _DOC, "target": _TARGET,
          "action": string("What to do.", enum=["set_text", "add_node", "remove_node",
                                                "add_child"]),
          "node": integer("Node number from 0 (add_child: the parent).", minimum=0,
                          optional=True),
          "text": string("The node's text.", optional=True)},
         group=MISC, mutates=True, refs=("target",), facts=("text",)),
    # S13
    Spec("set_properties",
         "Set the title, author, language or subject property. Returns them all.",
         {"doc": _DOC,
          "title": string("Title.", optional=True),
          "author": string("Author.", optional=True),
          "language": string("Editing language, e.g. en-US.", optional=True),
          "subject": string("Subject.", optional=True),
          "clear": boolean("Decks: first remove every property naming people or origin (core, company, "
                           "manager, custom, thumbnail).", optional=True),
          # round 61 (#10, #12): a workbook's custom properties and PivotTables
          "custom": array(obj({"name": string(),
                               "text": string(optional=True),
                               "number": number(optional=True),
                               "bool": boolean(optional=True),
                               "date": string("YYYY-MM-DD or YYYY-MM-DDThh:mm:ssZ.", optional=True)}),
                          "Workbooks: custom properties set; one with no value removed.", optional=True),
          "refresh_pivots": boolean("Workbooks: PivotTables refreshed when Excel opens the file (Excel for "
                                    "Windows; Mac keeps the flag); false: not.", optional=True),
          "pivots": array(string(), "With refresh_pivots: these PivotTables only, by name.", optional=True)},
         group=MISC, mutates=True, facts=("title", "subject"),
         kind_fields={"clear": ("pptx",), "custom": ("xlsx",), "refresh_pivots": ("xlsx",),
                      "pivots": ("xlsx",)}),
    # Round 36, R31: values styled by a scale given once (on the host;
    # every kind); preview reads.  Strict where the limits leave room (a library lists it last).
    Spec("style_by_value",
         "Style values by a scale given once: each target's value picks its step, whose fill "
         "and text colour it gets (documents: a character style per step, cell shading; decks: "
         "direct). check with scale finds values styled wrong.",
         {"doc": _DOC,
          "scale": _SCALE,
          "preview": boolean("Report each value's step, change nothing.", optional=True)},
         group=MISC, mutates=True, refs=("scale.targets[]",),
         reads=lambda arguments: bool(arguments.get("preview"))),
    # S15
    Spec("read_blob",
         "Read a text input blob (CSV, Markdown, plain text, JSON) a page at a time. Open "
         "documents with open_document; place images with a picture tool.",
         {"blob": string("Blob handle, e.g. b2."),
          "cursor": _CURSOR},
         group=MISC, documents=_no_documents, batchable=False, role=ANY_ROLE),
    # the generic batch
    Spec("batch",
         "Run calls to several tools in order as one undo step, checks once at the end; a "
         "failing op is skipped with its error. Not for render, save_document or session "
         "tools.",
         {"ops": array(obj({"tool": string(),
                            "arguments": free_object("That tool's arguments.")}),
                       "The calls in order, at most {max_batch_ops}; later ops may use "
                       "earlier refs.", min_items=1),
          "atomic": boolean("All or none.", optional=True),
          "detail": string("full: every op's whole answer. Default short: only what its call did "
                           "not say (new ids, sizes, faults); an op not listed did as asked.",
                           enum=["short", "full"], optional=True)},
         documents=_no_documents, mutates=True, strict=False, batchable=False,
         composite=True, role=ANY_ROLE,
         # Round 83: the deck tools alone have a short form.
         kind_fields={"detail": ("pptx",)},
         # Round 77: a new slide's placeholders, before the reply that lists their ids.
         kind_descriptions={"ops": {
             "pptx": "The calls in order, at most {max_batch_ops}; later ops may use earlier "
                     "refs ($page/title: a new slide's title)."}}),
    # round 32, R15: many reads in one turn, for a reader too
    Spec("read_batch",
         "Read many things in one call: reading calls (describe, find, check, query, "
         "render...), each answered as alone, in its own size budget. Use it for any two or "
         "more reads. Changes nothing.",
         {"ops": array(obj({"tool": string(),
                            "arguments": free_object("That tool's arguments.")}),
                       "The reading calls, at most {max_batch_ops}.", min_items=1)},
         documents=_no_documents, strict=False, batchable=False, composite=True),
]}

#: The shared tools in the core group (never deferred).
CORE_NAMES = [name for name, spec in SPECS.items() if spec.group == CORE]


def handler(name: str, *, kind: str) -> Callable[[Callable[..., Any]], Tool]:
    """A decorator: the shared tool ``name`` with ``kind``'s handler.

    The tool's definition is the shared one; only the handler is the library's.  Put the
    returned :class:`Tool` in the library's tool list.
    """
    if name not in SPECS:
        raise KeyError(f"no shared tool {name!r}; one of {sorted(SPECS)}")
    if kind not in KINDS:
        raise ValueError(f"kind {kind!r}; one of {KINDS}")
    spec = SPECS[name]

    def make(fn: Callable[..., Any]) -> Tool:
        return spec.make({kind: fn})

    return make


def definition(name: str) -> Tool:
    """The shared tool ``name`` without handlers: for tests and listings."""
    return SPECS[name].make({})


#: The session's own shared tools, one tool for every kind (the Rust host runs their calls:
#: :func:`.hosted.on_host`).  Each format library lists these same objects in its tools; the
#: toolbox keeps one of each.
SESSION_TOOLS: list[Tool] = [
    SPECS[name].make({None: on_host})
    for name in ("open_document", "close_document", "undo", "batch", "read_blob")
]

#: ``read_batch`` (round 32, R15): many reading calls in one, each with its own budget, in
#: the ``review`` role -- so a reader has it.  Not in :data:`SESSION_TOOLS`: a library lists
#: it in its tools when it offers it, as the agents do.
READ_BATCH: Tool = SPECS["read_batch"].make({None: on_host})

__all__ = ["COMMENT_ACTION_ROLES", "CORE_NAMES", "GROUPS", "KINDS", "MISC", "READ_BATCH",
           "SESSION_TOOLS", "SPECS", "Spec", "comment_role", "definition", "handler"]
