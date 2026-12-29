"""The docx :class:`~ooxml_edit.tools.DocumentFormat`: how the tool layer recognises a Word
document, the Rust host that holds it (:attr:`~ooxml_edit.tools.DocumentFormat.host`,
:class:`.hosting.WordHosting`: it opens, edits, checks, lays out, renders and saves every Word
document, and runs every call of a Word tool), and the Word system-prompt fragment (mechanics
only: no house style)."""

from __future__ import annotations

import io
import zipfile

from ooxml_edit.tools import DocumentFormat
from ooxml_edit.tools.prompts import CHANGER, EDITOR, Fragment, bullet, either, part, section

from .hosting import HOSTING, TemplateOpened

KIND = "docx"
EXTENSIONS = (".docx", ".docm", ".dotx", ".dotm")

_WORDS = "To change words inside a paragraph, prefer"
_FIELDS = "check with include validate, reflow and fields;"

#: The Word fragment: each sentence with the tools it needs (:func:`ooxml_edit.tools.prompts.part`
#: says how to add one).
PROMPT = Fragment(section(
    "Word documents",
    bullet(part("describe first: headings with ids, sections, styles, comments, revisions, fields, "
                "tables, pages.", "describe"),
           part("word_read gives Markdown with an id comment before each block; pass a range to read part "
                "of it.", "word_read"),
           part("Several reads go in one read_batch.", "read_batch")),
    bullet("Addresses: p:3B212964 a paragraph; p:3B212964@4:11 characters 4-11 of it; p:A@5 a position; "
           "p:A..t:B the blocks from A through B; h:p:A a heading with every block under it (to the next "
           "heading of its level or higher), wherever a span is taken; t: table, c: comment, rev: revision, "
           "fn:/en: note, d: drawing, cc: content control, fld: field, s:2 a section (s:body the last), "
           "header1/footer1 stories. A paragraph's id can change when it is edited: the result's renamed "
           "maps old to new; the old id keeps working."),
    bullet(part("Never paste word_read's Markdown into a text tool: it is escaped. Pass plain text.",
                "word_read", CHANGER)),
    bullet(part("A figure from a dataset or table goes into text as {{d:<id>/<key>/<column>}} or "
                "{{t:<table>/<key>/<column>}}, :0.0 after it to round, a date pattern such as :d mmmm yyyy "
                "for a date: the tool writes the value in the locale and reports its source.", EDITOR),
           either(part("A text value too, verbatim: in word_insert_markdown its Markdown (from: "
                       "d:<id>/#12/<column>, or each {{...}} alone between blank lines); never retype it.",
                       "word_insert_markdown"),
                  part("A text value too, verbatim; never retype it.", EDITOR))),
    bullet(either(part(f"{_WORDS} replace_text with expect one, or word_insert_text and word_delete with "
                       "find;", "replace_text", "word_insert_text", "word_delete"),
                  part(f"{_WORDS} replace_text with expect one;", "replace_text"),
                  part(f"{_WORDS} word_insert_text and word_delete with find;", "word_insert_text",
                       "word_delete")),
           part("word_set_text rewrites a whole paragraph.", "word_set_text"),
           part("word_format sets styles and run or paragraph formatting.", "word_format"),
           part("A new table is a Markdown table through word_insert_markdown.", "word_insert_markdown")),
    bullet(part("Tracked changes: word_set_tracking on makes every later edit a revision by its author;",
                "word_set_tracking"),
           either(part("word_changes lists, accepts and rejects them.", "word_set_tracking",
                       "word_changes accept"),
                  part("word_changes lists them.", "word_set_tracking", "word_changes"),
                  part("Tracked changes: word_changes lists, accepts and rejects them.",
                       "word_changes accept"),
                  part("Tracked changes: word_changes lists them.", "word_changes")),
           part("Comments, replies and resolving are never revisions.", "word_comments")),
    bullet(part("Fields (TOC, page numbers, cross-references) are caches: after changing headings or "
                "moving text, word_fields update.", "word_fields update")),
    bullet(part("Renders show the final view (revisions accepted, comments hidden);", "render"),
           part("read markup with word_read view markup.", "word_read")),
    bullet(either(part(f"Before saving: {_FIELDS}", "check", "save_document", EDITOR),
                  part(f"Before you finish: {_FIELDS}", "check", EDITOR)),
           part("update stale fields.", "check", "word_fields update"))))

#: Claude's strict mode fits only some tools (20 tools, 24 optional parameters and, measured,
#: about 32 free-text strings per request): the writing tools the reference transcripts
#: (w1-w6, batch-30) call most -- 23 of their calls, 24 optional parameters, 23 strings.
#: word_changes counts its list calls too.  edit_chart left the list in T4: with its add
#: action it has 14 optional parameters, more than half the request's.  X1's from,
#: from_columns and header took word_insert_markdown to seven, and edit_smartart, which
#: filled the last two places, out of the strict set (23 optional parameters now).
STRICT_FIRST = ("replace_text", "word_changes", "word_set_tracking", "word_insert_markdown",
                "word_template")


def detect(data: bytes, name: str) -> bool:
    if not data.startswith(b"PK"):
        return False
    if name.lower().endswith(EXTENSIONS):
        return True
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            return "word/document.xml" in archive.namelist()
    except zipfile.BadZipFile:
        return False


#: Tool names a model writes that ooxml-edit's reading of names (its tools' names and
#: actions, verbs and plurals read) does not settle, or settles wrongly -- a link is a
#: hyperlink, not a header's link to the previous one; a page break is a paragraph's
#: ``page_break_before`` (``DocumentFormat.tool_hints``; each key covers its spellings with
#: another verb, a plural or no prefix).  Wording only.
TOOL_HINTS = {
    "word_add_image": "word_drawings insert_picture",
    "word_add_textbox": "word_drawings insert_text_box",
    "word_add_table": "word_insert_markdown",
    "word_add_heading": "word_insert_markdown",
    "word_add_paragraph": "word_insert_markdown",
    "word_add_bullet": "word_lists add",
    "word_add_link": "word_links add_hyperlink",
    "word_add_url": "word_links add_hyperlink",
    "word_add_page_break": "word_format",
    "word_set_font": "word_format",
    "word_apply_style": "word_format",
    "word_set_paragraph_style": "word_format",
    "word_format_cell": "word_format_table",
    "word_shade_cell": "word_format_table",
    "word_track_changes": "word_set_tracking",
    "word_enable_tracking": "word_set_tracking",
    "word_add_header": "word_headers_footers set",
    "word_add_footer": "word_headers_footers set",
    "word_add_page_number": "word_headers_footers set",
    "word_set_margins": "word_sections set",
    "word_set_orientation": "word_sections set",
    "word_set_page_size": "word_sections set",
    "word_set_columns": "word_sections set",
    "word_add_checkbox": "word_controls insert",
    "word_add_dropdown": "word_controls insert",
    "word_add_content_control": "word_controls insert",
    "word_find": "find_text",
    "word_replace": "replace_text",
    "word_find_replace": "replace_text",
    "word_save": "save_document",
    "word_upgrade": "word_template upgrade_to_modern",
}


#: The tools out of docx-agent since 0.2.0 until the Rust host has them, each with what
#: to call instead (a call of one is refused with this way out, not as an unknown tool).
WITHDRAWN = {
    "edit_smartart": "SmartArt is kept as it is; word_drawings inserts a text box or a shape "
                     "(insert_text_box, insert_shape) to draw the diagram's content instead.",
    "style_by_value": "check with scale lists the values with the wrong step or none; style each "
                      "with word_format_table (shading, for a cell) or word_format (color).",
    "word_find_asset": "give the picture as an image blob: word_drawings with action insert_picture "
                       "and image.",
}


FORMAT = DocumentFormat(
    kind=KIND, detect=detect, warnings=(TemplateOpened,), prompt=PROMPT,
    strict_first=STRICT_FIRST, tool_hints=TOOL_HINTS, withdrawn=dict(WITHDRAWN), host=HOSTING)
