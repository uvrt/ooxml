- The Rust crates `fancy-regex` (0.22), `num-bigint` (0.5), `miniz_oxide` (0.9), `syn` (3) and `sha2` (0.11) are at
  their newest major versions. `hybrid-array` is new, brought by `sha2` in place of `generic-array`.
- A worksheet whose compressed data has an incomplete Huffman code is refused as damaged when it is read a part at a
  time, as it already was when read whole.
