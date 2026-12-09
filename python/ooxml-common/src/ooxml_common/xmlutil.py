"""Namespace-agnostic helpers over ``xml.etree.ElementTree``.

OOXML mixes a dozen namespaces (``a:``, ``p:``, ``r:``, ``dgm:`` ...) and the same
local name means the same thing in each.  pptx-glimpse matches on local names
throughout; these helpers do the same so callers never spell out a namespace URI.

Element order is significant in DrawingML (a paragraph's runs and breaks interleave),
and ElementTree preserves document order, so ``children()`` is the ordered view that
the TypeScript port had to reconstruct by hand from fast-xml-parser output.
"""

from __future__ import annotations


# Relationship namespaces we need to spell out, because the attribute name alone
# (``id``, ``embed``, ``link``) is ambiguous without them.
NS_R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"

