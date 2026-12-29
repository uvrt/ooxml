- `Toolbox.system_prompt` prints a sentence when its tools are there. That is among the tools you send (`tools=` or `groups=`), or
  else among those the toolbox has. An agent with writing tools alone is no longer told to describe, render, check or save. One line
  says instead that the document's state is in its task and in the replies. An agent with reading tools alone is told to change and
  save nothing. docs/TOOLS.md, "The prompt follows the tools".

  **What stays.** With all the tools the texts for decks and for documents are the same bytes as before. So is the text of a reviewer
  given by `roles=` alone (`review` without `edit`): it names the calls that would fix its findings.

  **What changes.** The text for `tools=` and `groups=` where some tools are not sent, for a toolbox made of some tools, and for the
  other role sets where they lack a tool (`roles=["edit"]` has none that reads, and its text says so). A prompt you cache is written to
  the cache again once.

  **If your model searches for tools**, pass the definitions, not the names: `system_prompt(tools=toolbox.definitions(...))`. Only they
  say that there is a search, and with names the line about searching is left out.
- A format's `prompt` may be a `tools.prompts.Fragment`: sentences, each with the tools it needs beside it. `tools.prompts.part` says
  how to write one, and `fragment_problems` finds what a new one forgot. A plain string is printed as it is, as before. The constant
  `tools.prompts.READS` is gone: its line is in the shared fragment, `tools.prompts.SHARED`.
