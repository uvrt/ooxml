"""Open Packaging Conventions reader: the ZIP container, content types and relationships.

A .pptx is a ZIP of XML "parts" wired together by relationship files.  Every part
``word/foo.xml`` has its relationships in the sibling ``word/_rels/foo.xml.rels``, and
references inside the XML are by relationship id (``r:embed="rId3"``) rather than by
path -- so resolving a picture means: part path -> rels file -> target -> normalise
against the part's directory.
"""

from __future__ import annotations

import posixpath


CONTENT_TYPES_PART = "[Content_Types].xml"

REL_IMAGE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image"
REL_CHART = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart"
REL_OFFICE_DOCUMENT = (
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument"
)

def normalize_part_path(path: str) -> str:
    path = path.replace("\\", "/").lstrip("/")
    return posixpath.normpath(path) if path else path


