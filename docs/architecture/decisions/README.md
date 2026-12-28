# Decision records

One file per decision that is still in force and whose reason the code does not show. Each says what was decided, why,
and what it rules out. The design itself is in the [architecture document](../README.md).

- The numbers are cited in code (`ADR-003`). Never reuse or renumber one. A gap is a decision that is now plain from the
  design or no longer holds; git has its text.
- A change to a decision changes its record in the same pull request.
- Where Office's behaviour or an owner's ruling decides one detail, that is registered in
  [`decisions.toml`](../../../crates/ooxml-oracle/decisions.toml), not here.

| Record | Decision |
|---|---|
| [ADR-001](001-one-rust-core.md) | One Rust core, called from threads |
| [ADR-003](003-persistent-tree.md) | An immutable XML tree of our own |
| [ADR-004](004-write-contract.md) | Touched parts in libxml2's form, untouched parts raw |
| [ADR-005](005-generated-views.md) | Typed views are generated |
| [ADR-006](006-edits-as-transactions.md) | Edits are optimistic transactions |
| [ADR-008](008-incremental-facts.md) | Incremental facts without a framework; identity from the index |
| [ADR-010](010-png-from-the-svg.md) | A PNG is drawn from the SVG we wrote |
| [ADR-011](011-json-across-the-boundary.md) | JSON between Python and Rust; `ooxml_core` internal |
| [ADR-017](017-two-wheels.md) | A second wheel for free-threaded Python |
| [ADR-019](019-measured-office-over-the-frozen-reference.md) | Measured Office wins over the frozen reference |
