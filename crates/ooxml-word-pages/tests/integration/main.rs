//! ooxml-word-pages's integration tests as one program: each module is a group of tests. New tests go in
//! a module here, not in a new file in tests/ (each file there is a program of its own, linked
//! again after every change; docs/architecture/README.md, section 12).

mod application_fonts;
mod contexts;
mod drawn_as;
mod engine;
mod laid_digest;
mod misnamed_faces;
mod since;
mod text_boxes;
