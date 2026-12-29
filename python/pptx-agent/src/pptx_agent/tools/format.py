"""The pptx :class:`~ooxml_edit.tools.DocumentFormat`: how the tool layer recognises a deck, the
Rust host that holds it (:attr:`~ooxml_edit.tools.DocumentFormat.host`,
:class:`.hosting.DeckHosting`: it opens, holds, undoes and saves every deck, and runs every call
of a deck tool), and the deck system-prompt fragment (mechanics only: no house style)."""

from __future__ import annotations

import io
import zipfile

from ooxml_edit.tools import DocumentFormat
from ooxml_edit.tools.prompts import EDITOR, Fragment, bullet, either, part, section

from .hosting import HOSTING

KIND = "pptx"

#: The tool that finds the application's catalogue assets, where it configured one
#: (:func:`pptx_agent.tools.deck_format`'s ``assets``).
FIND_ASSET = "ppt_find_asset"

_FIT = "check (fit, collisions, validate) and resolve the overflows and collisions the task does not intend;"

#: The deck fragment: each sentence with the tools it needs (:func:`ooxml_edit.tools.prompts.part`
#: says how to add one).
PROMPT = Fragment(section(
    "PowerPoint decks",
    bullet(part("describe first: slides with ids and content areas, theme colours and fonts, layouts "
                "and their placeholders.", "describe"),
           either(part("Then ppt_read_slides for the slides the task touches;", "describe", "ppt_read_slides"),
                  part("ppt_read_slides reads the slides the task touches;", "ppt_read_slides")),
           part("several reads go in one read_batch.", "read_batch")),
    bullet("Addresses: s:256 a slide (its id; it never changes; slide numbers 1, 2... are "
           "positions). 256.5 a shape (256.5#2 when the deck numbered two shapes alike), 256.5/p1 a "
           "paragraph, 256.5/p1/r0 a run, 256.7/cell1,2 a table cell (row, column from 0), 256/notes "
           "the speaker notes. L2.5, M0.7: a layout's or master's shape;",
           part("an edit there shows on every slide built on it (checks.affects). The text tools take "
                "all of these.", EDITOR)),
    bullet("Positions and sizes are points from the slide's top-left corner."),
    bullet(part("Text: text keeps the formatting of what it replaces; paragraphs (the text spec) states "
                "runs, bullets and frame.", EDITOR),
           part("To make a page like a finished one: ppt_read_slides detail write on it, then in one batch "
                "ppt_manage_slides duplicate with a ref and ppt_set_text with those items, other words in "
                "them, targets $ref.7/cell1,0.",
                "ppt_read_slides", "batch", "ppt_manage_slides duplicate", "ppt_set_text"),
           part("To size a box, measure first: ppt_add_shape with measure true and the spec and preset "
                "(or like) the shape will get adds nothing and returns box_height; or set fit_height "
                "when adding.", "ppt_add_shape")),
    bullet(part("A figure from a dataset or table goes into text as {{d:<id>/<key>/<column>}} or "
                "{{t:<table>/<key>/<column>}}, :0.0 after it to round, a date pattern such as :d mmmm yyyy "
                "for a date: the tool writes the value in the locale and keeps its source. "
                "{{slide:s:<id>}} writes that slide's number, kept current as slides are added, moved or "
                "deleted.", EDITOR)),
    bullet("checks name shapes: overflows, collisions, off_slide. within_allowance is not an overflow.",
           either(part("A line behind an opaque shape is not a collision: send a marker line behind bars "
                       "rather than splitting it.", EDITOR),
                  "A line behind an opaque shape is not a collision."),
           part("checks.layout: shapes you touched that almost line up, space or size like their "
                "neighbours but not quite, each with the exact fix; apply it unless the difference is "
                "intended.", EDITOR)),
    bullet(either(part(f"Before saving: {_FIT}", "check", "save_document", EDITOR),
                  part(f"Before you finish: {_FIT}", "check", EDITOR)),
           either(part("save_document lists any left.", "check", "save_document", EDITOR),
                  part("save_document lists the overflows and collisions left.", "save_document")),
           part("For slides with graphics, ppt_design_facts reports what the application's guidance may "
                "ask about.", "ppt_design_facts"),
           either(part("After building a run of like slides, ppt_compare_slides lists where they differ;",
                       "ppt_compare_slides", EDITOR),
                  part("ppt_compare_slides lists where a run of like slides differs;", "ppt_compare_slides")),
           either(part("after revising their sample, ppt_follow_sample makes the copies follow it.",
                       "ppt_compare_slides", "ppt_follow_sample"),
                  part("after revising the sample of a run of like slides, ppt_follow_sample makes the "
                       "copies follow it.", "ppt_follow_sample")))))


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


FORMAT = DocumentFormat(
    kind=KIND, detect=detect, prompt=PROMPT, strict_first=STRICT_FIRST,
    tool_hints=TOOL_HINTS, host=HOSTING)
