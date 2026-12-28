# ADR-004: touched parts in libxml2's form, untouched parts raw

**Decided.** A part an edit touched is written exactly as libxml2 writes it. A part no edit touched keeps its stored bytes.
This is permanent. The algorithm is written out in [`write.rs`](../../../crates/ooxml-xml/src/write.rs), so that no library
defines it.

**Why.**
- Word accepts the form, and it kept every golden file and saved byte as they were under the earlier Python packages.
- It can be proved: the writer equalled lxml on all 620 distinct parts of the 80 test packages of the time, 386 of which
  lxml writes differently from the stored bytes.
- Keeping the original bytes of untouched elements inside a touched part would give smaller diffs but no better fidelity.

**Rules out.**
- Writing a part in Word's own form, or "tidying" it.
- A mode that keeps element bytes inside touched parts, without a measured reason and approval.
- Approximating input the form cannot reproduce. It is refused (section 11).
