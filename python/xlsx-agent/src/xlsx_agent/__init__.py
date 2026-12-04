"""xlsx-agent: Excel workbooks for a model, as tool calls on the Rust host.

Every workbook is held by the Rust host (``ooxml_edit.tools.hosted``): it opens, holds, undoes
and saves it, and runs every call of a workbook tool.  xlsx-agent is the tool layer on it, for
``ooxml_edit.tools``::

    from ooxml_edit.tools import Toolbox
    from xlsx_agent.tools import FORMAT, GROUPS, TOOLS

    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS) as toolbox:
        session = toolbox.session()
        d1 = session.open(workbook_bytes, name="inventory.xlsx")
        result = toolbox.dispatch(session, "describe", {"doc": d1})

The Python ``Workbook`` API of 0.1 is gone (CHANGELOG.md); its configuration refusals,
``DeclarationError`` and ``PolicyError``, remain (both a ``tools.ConfigurationError``).
"""

from typing import Any

__version__ = "0.1.43"


def __getattr__(name: str) -> Any:
    """0.1's configuration refusals, ``DeclarationError`` and ``PolicyError``
    (:mod:`xlsx_agent.tools`), imported when first asked for."""
    if name in ("DeclarationError", "PolicyError"):
        from . import tools
        return getattr(tools, name)
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")


__all__ = ["DeclarationError", "PolicyError", "__version__"]
