# ADR-003: an immutable XML tree of our own

**Decided.** Each part is an immutable, lossless tree with shared subtrees, in its own crate (`ooxml-xml`). An element with
many children keeps them in a B-tree rope written here. Names and small equal subtrees are shared.

**Why.** Versions must be values: undo, readers and transactions all hold one. Measured in November 2026 on a document of
2,988 pages, whose body has 29,183 children:

| | One paragraph replaced | Five blocks inserted |
|---|---|---|
| Children in one flat list | 705 KB, 1.3 ms | |
| `imbl`'s persistent vector | 4.8 KB | 124 KB |
| Our rope | 3.1 KB | 3.4 KB |

- `rowan` has flat child lists, and no model for names or attributes.
- `imbl` is MPL-2.0, which the dependency policy does not take.
- With a mutable tree and an undo log, versions are not values.
- With each block kept as bytes, every reader parses it again.

**Rules out.**
- Changing a node in place, or a node that knows its parent.
- Taking a node's address for a block's identity ([ADR-008](008-incremental-facts.md)).
