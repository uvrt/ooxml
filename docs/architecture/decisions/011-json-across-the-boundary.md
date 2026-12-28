# ADR-011: JSON between Python and Rust; `ooxml_core` internal

**Decided.** A tool call crosses from Python to Rust as JSON, and its reply comes back as JSON with images and files as bytes
beside it. The provider adapters stay in Python and read the specs Rust exports. The module `ooxml_core` is internal:
applications use `ooxml_edit.tools`.

**Why.**
- JSON is what the providers send, so there is one schema, and calls can be logged and replayed.
- A Python class per tool would be a second schema to keep in step. It would save about 2 µs a call (2.2 against 4.1 µs,
  November 2026), under 0.1 % of what an edit was allowed to cost.

No reason was recorded for keeping the adapters in Python or for making `ooxml_core` internal.

**Rules out.**
- A typed Python API per tool.
- Provider knowledge in Rust.
- Importing `ooxml_core` from an application or a format package (`tools/test_core_boundary.py`).
