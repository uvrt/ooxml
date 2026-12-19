# The core

The modules of `ooxml_edit` outside its tool layer.

## What is in it

| Module | What it is |
| --- | --- |
| `ooxml_edit.errors` | The libraries' refusals of a value they were given: `ArgumentError` (a `ValueError`), `ArgumentTypeError` (also a `TypeError`) and `UnitError` (a number, date or length out of its range); the tool layer says `invalid_arguments` for the first two and `unit` for the third (see docs/TOOLS.md, "The libraries' refusals and their codes") |
| `ooxml_edit.chunks` | A saved file's chunks for a co-authoring host (MS-FSSHTTPD): `chunk_file`, the Rust core's chunk writer, and `file_changes`, what changed in a session's document since the host last sent it |
| `ooxml_edit.convert` | Every format's converter (`Converter`: Markdown in chunks, descriptions supplied, records, `prepare`) and its records (`Picture`, `Embedded`, `Media`), which the format libraries' converters subclass (`docx_agent.convert`, `pptx_agent.convert`, `xlsx_agent.convert`) |
| `ooxml_edit.streams` | A package read as Markdown where it lies: the Rust core's `PackageStream` (one handle for every kind), `open_stream` and the refusals |

The documents themselves -- the package and its parts, their XML, undo and redo, saving --
are the Rust host's (ooxml-core, reached through `ooxml_edit.tools.hosted`). ooxml-edit 0.1's
Python package model (`ooxml_edit.opc`, `.xml`, `.history`) is gone; it lives on only as the
frozen reference the Rust XML and save contracts are held to.
