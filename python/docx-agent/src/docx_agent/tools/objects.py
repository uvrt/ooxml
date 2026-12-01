"""Objects: tables (``word_edit_table``, ``word_format_table``; a new table is Markdown,
through ``word_insert_markdown``), pictures and other drawings (``word_drawings``) and
content controls (``word_controls``) -- the Rust host's, with the roles the tool layer
gives their listing actions (``Tool.action_roles``)."""

from __future__ import annotations

from ooxml_edit.tools import REVIEW

#: The tool that finds the application's catalogue assets, where it configured one
#: (:func:`docx_agent.tools.docx_format`'s ``assets``).
FIND_ASSET = "word_find_asset"

#: What the tool layer holds of each tool beside its Rust definition.
HOST = {name: {"action_roles": {"list": REVIEW}} for name in ("word_drawings", "word_controls")}
