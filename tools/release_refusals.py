"""What the release notes say of each form the tools refuse as not supported yet.

Each format's forms are declared as ``[[not_supported]]`` entries -- a glob on
``details.not_supported`` with its cause, written for whoever ports it -- in DECLARED's file:
for Word crates/ooxml-oracle/known-differences.toml, the gates' allow-list of the forms the Rust
tools refuse when the gates call them directly; for decks and workbooks tools/not-supported/.
The release notes (tools/release_notes.py, "Refused at this release, returning later") say
instead which calls the team gets refused through each package's Toolbox -- where, for Word,
the tool layer answers some forms first (a reference's value, a dataset's rows, ``check``'s
``scale`` and ``numbers``) and every document is the session's own and laid out by its engine.

READERS has, per package, one entry per declared form (tools/test_changelog.py holds Word's
keys equal to the TOML's, tools/test_release_refusals.py the deck's and workbook's, and holds
those TOML files to the forms the deck and workbook crates, and the session, host and chart
crates they share, refuse in): what the team is refused, or ``None`` where no call through the Toolbox is refused in that form (served there,
not reached, or not reached with a made-up document yet) -- such a form is not listed.
python/docx-agent/tests/test_release_refusals.py makes, through the Toolbox, a call refused in
each listed Word form.  A lane that serves a form removes its entry here and in the TOML; a
lane that adds a form adds both (for Word, and a case to that test where it lists the form).

Entries that say the same are listed once.  Standard library only.

    python tools/release_refusals.py    # what the notes list, per package
"""

from __future__ import annotations

import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

#: ``edit_chart``'s refusals (ooxml-tools-chart, shared by Word and decks), said once.
CHART = ("`edit_chart` of a chart it cannot read or write yet: a chart part or embedded workbook that cannot be "
         "read, a formula or cell it cannot read or spell, series that draw their values from no range, a series "
         "or category named with characters newer than Unicode 15.0 or with digits outside ASCII, a new title or "
         "`set_text_style` without a language, and some style actions")

#: What is refused, by Word form (known-differences.toml): a call or argument, said for the team
#: that calls the tools; ``None``: not listed (see the module's text).
WORD: dict[str, str | None] = {
    "word_edit_table *":
        "`word_edit_table` `sync` from a single value, and any edit of a table in which a cell's paragraph "
        "mark is deleted while its row stays (Accept All would join the next cell's text into it)",
    "check: *":
        "`check`'s layout facts (`include: [\"layout\"]`) of a document the page layout cannot lay out "
        "throughout (for example a VML shape without a size in a footnote)",
    "render: *": None,  # the Toolbox's documents are the session's own and laid out by its engine
    "* of a document the session does not own": None,  # likewise
    "word_read final view of Accept All's cell ends":
        "`word_read`'s final view of a document with a table cell whose paragraph mark is deleted while its "
        "row stays (a pending deletion of a whole row is read)",
    "word_inspect of Accept All's cell ends":
        "`word_inspect` of a document with a table cell whose paragraph mark is deleted while its row stays",
    "* by reference": None,  # the tool layer writes a reference's value, or resolves a $name, first
    "replace_text *":
        "`replace_text` with an empty `find`, or styled text in `replace` (`**`, `*`, `[text]{Style}`, escapes; "
        "with `regex`, a backslash is the replacement's group)",
    "word_delete a *":
        "`word_delete` of a picture (a `d:` target) or of a heading alone (an `h:` target without a range)",
    "word_insert_markdown *":
        "`word_insert_markdown` with `like` naming a table (its frame for new tables)",
    "a picture in Markdown": None,  # served (R136b): a blob, a data URI, a catalogue asset, an SVG
    "a footnote in Markdown":
        "A footnote in Markdown given to `word_insert_markdown`",
    "* into an empty container": None,
    "a block of * without an id": None,
    "ranges sharing a paragraph with a range across paragraphs": None,
    "word_drawings *": None,  # served: a tinted SVG (lane word-tint); a chart in a group not reached yet
    "edit_chart*": CHART,
    "* the layout cannot lay out":
        "`render`, the live view, `check` with `reflow`, `layout`, or numbers or a scale on `pages`, and "
        "`word_inspect` with `layout` of a document "
        "holding something the page layout cannot lay out yet: some frames in a header or footer, a frame "
        "in a note, a text box or a drawing text wraps beside in a header, footer "
        "or note; a drop cap outside the body's top level; a text box holding a floating drawing",
    "copy_from *": None,
    "a list number docx-agent cannot read": None,
    "a theme whose colours docx-agent cannot read": None,
    "a copied style *": None,
    "word_controls fill *": None,
    "word_changes accept moving the document's only table record*": None,
    "a document without a settings part":
        "`word_headers_footers` with `type: \"even\"` on a document without a settings part",
    "the section of *: a section given by what a block holds":
        "`word_headers_footers` given a section by something a block holds (a bookmark, link, drawing, "
        "note, comment, field or change) instead of by a block",
    "word_template reflow without the layout": None,  # the session's engine lays every document out
    "a field update that needs the layout": None,  # likewise
    "no layout": None,  # likewise
    "a page cross-reference without the layout": None,  # likewise
    "the layout of this version: *": None,
    "a table of contents whose end is not in a paragraph beside its begin": None,
}

#: The deck tools' refusal of a SmartArt node's text, said once.
SMARTART = ("`ppt_set_text` and `ppt_format_text` on a SmartArt node's text "
            "(`edit_smartart` `set_text` sets it; `replace_text` replaces in it)")

#: The two fitting actions' refusal of a template's table, said once.
FITTED = "`ppt_edit_table` `fit_rows` and `fit_columns` of a table on a layout or a master"

#: What is refused, by deck form (tools/not-supported/pptx.toml); ``None``: not listed.
DECK: dict[str, str | None] = {
    "ppt_set_text on SmartArt nodes on a deck": SMARTART,
    "ppt_format_text on SmartArt nodes on a deck": SMARTART,
    "ppt_format_text on a table's cells and SmartArt nodes on a deck": SMARTART,
    "* with a label holding characters newer than Unicode 15.0 on a deck":
        "`ppt_manage_slides` `find_by_title`, and `ppt_edit_table`'s row and column labels, where the label "
        "or a text it is matched with holds characters newer than Unicode 15.0",
    "ppt_add_table on a * on a deck":
        "`ppt_add_table` on a layout or a master (on a slide it is served)",
    "ppt_edit_table fit_columns on a layout's or master's table on a deck": FITTED,
    "ppt_edit_table fit_rows on a layout's or master's table on a deck": FITTED,
    "render without a raster": None,  # pptx-agent's host always hands its raster
    "ppt_add_picture asset without the application's catalogue": None,  # `asset` is offered only with one
    "ppt_add_picture without the session's blobs": None,  # the session always holds them
    "ppt_add_svg image without the session's blobs": None,  # the session always holds them
    "edit_chart*": CHART,
}

#: What is refused, by workbook form (tools/not-supported/xlsx.toml); ``None``: not listed.
BOOK: dict[str, str | None] = {
    "another editor's version of a xlsx document":
        "The session's `refresh` of a workbook (taking in another co-author's version)",
    "the changes feed of a xlsx document":
        "The session's `changes` of a workbook (the live changes feed)",
    "a redline of a xlsx document": None,  # a redline is for decks, by design (round 68)
}

#: Each package's declared forms (a ``[[not_supported]]`` TOML file) and what the team is told of
#: each.
READERS: dict[str, tuple[str, dict[str, str | None]]] = {
    "docx-agent": ("crates/ooxml-oracle/known-differences.toml", WORD),
    "pptx-agent": ("tools/not-supported/pptx.toml", DECK),
    "xlsx-agent": ("tools/not-supported/xlsx.toml", BOOK),
}


def forms(path: Path) -> list[str]:
    """The forms ``path``'s ``[[not_supported]]`` entries declare, in its order."""
    return [e["form"] for e in tomllib.loads(path.read_text(encoding="utf-8")).get("not_supported", [])
            if "form" in e]


def said(path: Path, reader: dict[str, str | None]) -> list[str]:
    """What is refused, for the team: ``reader`` of each form ``path`` declares, each said once;
    a form ``reader`` says ``None`` of is not listed."""
    declared = forms(path)
    unsaid = [form for form in declared if form not in reader]
    if unsaid:
        raise ValueError(f"tools/release_refusals.py does not say what these forms of {path.name} refuse: {unsaid}")
    return list(dict.fromkeys(text for text in (reader[form] for form in declared) if text is not None))


def listed() -> dict[str, list[str]]:
    """What the release notes list, by package."""
    return {package: said(ROOT / path, reader) for package, (path, reader) in READERS.items()}


def main() -> None:
    for package, lines in listed().items():
        print(f"**{package}**\n")
        print("\n".join(f"- {text}." for text in lines) or "- none")
        print()


if __name__ == "__main__":
    main()
