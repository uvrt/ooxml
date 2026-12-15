"""The format-neutral half of the OOXML agents: their tool layer, and what every format reads
the same way.

* :mod:`.tools` -- the plumbing of an agent tool layer: tool definitions for Claude and the
  OpenAI APIs from one schema, a validating dispatcher, in-memory sessions, a worker pool
  with deadlines, and the facade to the Rust host that holds every document
  (:mod:`.tools.hosted`).  The format libraries build their tools on it.
* :mod:`.provenance`, :mod:`.dates`, :mod:`.errors`, :mod:`.contrast`, :mod:`.chunks` --
  provenance records, date patterns, the libraries' refusals, the contrast of two colours, and a saved file's chunks for a co-authoring host.

The documents themselves -- the package, its XML, undo and save -- are the Rust host's.
Nothing here may know about any one document format -- no vocabulary of any one markup
language, no format-specific tag, part path or relationship type.
``tests/test_neutrality.py`` enforces the rule, for the core and for :mod:`.tools`.

Dependencies: ooxml-core (the Rust host), and ooxml-common for what every library reads the
same way (number format codes, the measured date names, the locale).  ooxml-common never
imports this package; this package may import it.
"""

__version__ = "0.130.5"
