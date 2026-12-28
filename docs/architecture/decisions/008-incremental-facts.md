# ADR-008: incremental facts without a framework; identity from the index

**Decided.** Facts are kept up to date with a few small structures of our own (`ooxml-derive`), not with a framework such as
salsa. A block's identity comes from its part's index, never from an element's address.

**Why not salsa.** List labels in 70,273 blocks, read far below an edit (November 2026; computing them all takes 0.83 ms):

| Edit | salsa | Our monoid tree |
|---|---|---|
| Text only | 248 µs | 12 µs |
| An item's level changed | 12,423 µs | 19 µs |
| A paragraph made a list item | 7,642 µs | 183 µs |
| Memory | 22.3 MB | 1.5 MB |

- Its natural form is slower than computing everything again when a fact depends on order.
- Setting an input cancels queries running elsewhere, but readers must never wait.
- It hides its cost and memory.

**Why not pointers.** The tree shares equal subtrees, so two empty paragraphs can be one element in memory. The address of a
freed element may also be given to another.

**Rules out.**
- Naming, aligning or following a block by its element's address. An address may only key a memo of that element's content,
  and only while the entry's element is the very one asked about.
- Using a `BlockKey` as a memo's key.
- A derived fact without a test against computing it from scratch.
