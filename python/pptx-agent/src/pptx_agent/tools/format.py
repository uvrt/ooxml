"""The pptx :class:`~ooxml_edit.tools.DocumentFormat`: how the tool layer recognises a deck, the
Rust host that holds it (:attr:`~ooxml_edit.tools.DocumentFormat.host`,
:class:`.hosting.DeckHosting`: it opens, holds, undoes and saves every deck, and runs every call
of a deck tool), and the deck system-prompt fragment (mechanics only: no house style)."""

from __future__ import annotations

import io
import zipfile

from ooxml_edit.tools import DocumentFormat, ToolError

from .hosting import HOSTING

KIND = "pptx"

#: The tool that finds the application's catalogue assets, where it configured one
#: (:func:`pptx_agent.tools.deck_format`'s ``assets``).
FIND_ASSET = "ppt_find_asset"

PROMPT = """\
PowerPoint decks
- describe first: slides with ids and content areas, theme colours and fonts, layouts \
and their placeholders. Then ppt_read_slides for the slides the task touches; several \
reads go in one read_batch.
- Addresses: s:256 a slide (its id; it never changes; slide numbers 1, 2... are \
positions). 256.5 a shape (256.5#2 when the deck numbered two shapes alike), 256.5/p1 a \
paragraph, 256.5/p1/r0 a run, 256.7/cell1,2 a table cell (row, column from 0), 256/notes \
the speaker notes. L2.5, M0.7: a layout's or master's shape; an edit there shows on every \
slide built on it (checks.affects). The text tools take all of these.
- Positions and sizes are points from the slide's top-left corner.
- Text: text keeps the formatting of what it replaces; paragraphs (the text spec) states \
runs, bullets and frame. To size a box, measure first: ppt_add_shape with measure true \
and the spec and preset (or like) the shape will get adds nothing and returns box_height; \
or set fit_height when adding.
- A figure from a dataset or table goes into text as {{d:<id>/<key>/<column>}} or \
{{t:<table>/<key>/<column>}}, :0.0 after it to round, a date pattern such as :d mmmm yyyy \
for a date: the tool writes the value in the \
locale and keeps its source. {{slide:s:<id>}} writes that slide's number, kept current as \
slides are added, moved or deleted.
- checks name shapes: overflows, collisions, off_slide. within_allowance is not an \
overflow. A line behind an opaque shape is not a collision: send a marker line behind \
bars rather than splitting it. checks.layout: shapes you touched that almost line up, \
space or size like their neighbours but not quite, each with the exact fix; apply it \
unless the difference is intended.
- Before saving: check (fit, collisions, validate) and resolve the overflows and \
collisions the task does not intend; save_document lists any left. For slides with \
graphics, ppt_design_facts reports what the application's guidance may ask about. After \
building a run of like slides, ppt_compare_slides lists where they differ; after \
revising their sample, ppt_follow_sample makes the copies follow it.
"""


#: Claude's strict mode fits only some tools (20 tools, 24 optional parameters and, measured,
#: about 32 free-text strings per request): the writing tools the reference transcripts
#: (p1-p8, o1, m1) call most, while the optional parameters last.  ppt_set_text alone would
#: take 20 of the 24, so it is left to the dispatcher's validation, as are the option-heavy
#: shape tools.  edit_chart joined them in T4: with its add action it has 14 optional
#: parameters, more than half the request's.  ppt_align left the list with the layout tools
#: (post-T4).  ppt_arrange, strict until round 3, has eight optional parameters with align
#: and distribute and no longer fits beside the others; ppt_add_table takes its place.
STRICT_FIRST = ("ppt_add_slide", "ppt_manage_slides", "ppt_draft_slides")

#: Tool names a model writes that ooxml-edit's reading of names (its tools' names and
#: actions, verbs and plurals read) does not settle, or settles wrongly -- moving a shape is
#: not moving a slide, a slide's title is its text (``DocumentFormat.tool_hints``; each
#: key covers its spellings with another verb, a plural or no prefix).  Wording only.
TOOL_HINTS = {
    "ppt_delete_shape": "ppt_arrange delete",
    "ppt_delete_picture": "ppt_arrange delete",
    "ppt_delete_chart": "ppt_arrange delete",
    "ppt_delete_table": "ppt_arrange delete",
    "ppt_delete_connector": "ppt_arrange delete",
    "ppt_move_shape": "ppt_set_shape",
    "ppt_resize_shape": "ppt_set_shape",
    "ppt_rotate_shape": "ppt_set_shape",
    "ppt_format_shape": "ppt_set_shape",
    "ppt_set_fill": "ppt_set_shape",
    "ppt_move_picture": "ppt_set_shape",
    "ppt_resize_picture": "ppt_set_shape",
    "ppt_add_text_box": "ppt_add_shape",
    "ppt_add_textbox": "ppt_add_shape",
    "ppt_add_text": "ppt_add_shape",
    "ppt_add_image": "ppt_add_picture",
    "ppt_replace_image": "ppt_add_picture",
    "ppt_replace_picture": "ppt_add_picture",
    "ppt_add_line": "ppt_add_connector",
    "ppt_add_arrow": "ppt_add_connector",
    "ppt_set_title": "ppt_set_text",
    "ppt_set_slide_title": "ppt_set_text",
    "ppt_set_notes": "ppt_set_text",
    "ppt_set_speaker_notes": "ppt_set_text",
    "ppt_set_font": "ppt_format_text",
    "ppt_set_bullets": "ppt_format_text",
    "ppt_add_slide_number": "ppt_edit_master set_footer",
    "ppt_new_deck": "new_document",
    "ppt_new_presentation": "new_document",
    "ppt_save": "save_document",
    "ppt_save_deck": "save_document",
}

def detect(data: bytes, name: str) -> bool:
    """A PowerPoint package: a ZIP holding ``ppt/presentation.xml``."""
    if not data.startswith(b"PK"):
        return False
    if name.lower().endswith((".pptx", ".potx", ".pptm", ".potm")):
        return True
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            return "ppt/presentation.xml" in archive.namelist()
    except zipfile.BadZipFile:
        return False



def _opened_on_the_host(data: bytes, state: object = None) -> object:
    """The format's ``open``: never reached -- the Rust host opens a deck's bytes itself, and
    the tool layer holds no document of its own."""
    raise ToolError("internal", "a deck is opened by the Rust host, never by the tool layer")


FORMAT = DocumentFormat(
    kind=KIND, open=_opened_on_the_host, detect=detect, prompt=PROMPT, strict_first=STRICT_FIRST,
    tool_hints=TOOL_HINTS, host=HOSTING)
