//! Owns: the readers of a run's drawings ([`drawing`]: DrawingML; [`vml`]: VML) and the
//! layout path grammar ([`paths`]) that have not yet moved to the projection's reader
//! (`crate::projection::reader`, phase 3 PJ2c and PJ3).
//!
//! Must not: read anything but drawings and paths.

pub(crate) mod drawing;
pub mod paths;
pub mod vml;
