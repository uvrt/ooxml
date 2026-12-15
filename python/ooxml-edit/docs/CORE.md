# The core

The modules of `ooxml_edit` outside its tool layer.

## What is in it

| Module | What it is |
| --- | --- |
| `ooxml_edit.provenance` | Provenance records: where values placed from a source came from, as compact versioned JSON (`record`, `dumps`, `loads`, `RecordError`), and `Holder`, `watch` and `note`, through which an embedded object that keeps a record in its own part says it was used, for code that places values without knowing that kind of object (see docs/TOOLS.md, "Source addresses in the saved file") |
| `ooxml_edit.errors` | The libraries' refusals of a value they were given: `ArgumentError` (a `ValueError`), `ArgumentTypeError` (also a `TypeError`) and `UnitError` (a number, date or length out of its range); the tool layer says `invalid_arguments` for the first two and `unit` for the third (see docs/TOOLS.md, "The libraries' refusals and their codes") |
| `ooxml_edit.dates` | Date patterns in Office's date tokens (`d mmmm yyyy`, `dd/mm/yyyy`): `format_date` writes fixed text in a locale's measured month and day names (`NAMES`, eight locales; others refuse a name token), `format_code` the number format code Office stores for it (`[$-413]d\ mmmm\ yyyy`), `serial`/`from_serial` for the 1900 date system, `DateCategory` for a chart's date categories (see docs/TOOLS.md, "Date patterns") |

The documents themselves -- the package and its parts, their XML, undo and redo, saving --
are the Rust host's (ooxml-core, reached through `ooxml_edit.tools.hosted`). ooxml-edit 0.1's
Python package model (`ooxml_edit.opc`, `.xml`, `.history`) is gone; it lives on only as the
frozen reference the Rust XML and save contracts are held to.
