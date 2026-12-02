"""pptx-agent: PowerPoint decks for a model, as tool calls on the Rust host.

Every deck is held by the Rust host (``ooxml_edit.tools.hosted``): it opens, holds, undoes and
saves it, and runs every call of a deck tool.  pptx-agent is the tool layer on it, for
``ooxml_edit.tools``::

    from ooxml_edit.tools import Toolbox
    from pptx_agent.tools import FORMAT, GROUPS, TOOLS

    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS) as toolbox:
        session = toolbox.session()
        d1 = session.open(deck_bytes, name="q3-review.pptx")
        result = toolbox.dispatch(session, "describe", {"doc": d1})

The Python ``Document`` API of 0.1 is gone (CHANGELOG.md).
"""

__version__ = "0.1.27"

__all__ = ["__version__"]
