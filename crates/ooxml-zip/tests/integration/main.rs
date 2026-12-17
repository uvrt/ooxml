//! ooxml-zip's integration tests as one program: each module is a group of tests. New tests go in
//! a module here, not in a new file in tests/ (each file there is a program of its own, linked
//! again after every change; docs/architecture/README.md, section 12).

mod chunk_edges;
mod chunk_fixtures;
mod chunk_vectors;
mod crc32;
mod file_archive;
mod source_archive;
