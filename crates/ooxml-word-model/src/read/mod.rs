//! Owns: the layout path grammar ([`paths`]) that has not yet moved to the projection's
//! reader (`crate::projection::reader`, phase 3 PJ3).
//!
//! Must not: read anything but paths.

pub mod paths;
