# ADR-019: measured Office wins over the frozen reference

**Decided.** The earlier Python packages are frozen as the reference the core is compared with. Where a measurement shows
that Office does something else, the core follows Office.
- A measurement comes from Office itself, through the probes in `crates/ooxml-oracle`. It is not copied from another source.
- A rule measured in one application is given to that application only. Slide text follows PowerPoint's measured rules, and
  Word keeps its own until Word is measured.
- Each difference from the reference is registered with its measurement or ruling in
  [`decisions.toml`](../../../crates/ooxml-oracle/decisions.toml).

**Rules out.**
- Changing the reference's recorded answers to make a difference go away.
- An unregistered difference, even an improvement.
- Guessing what Office does where it has not been measured.
