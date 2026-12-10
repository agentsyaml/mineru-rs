//! Image fixtures are generated from solid colors. See `fixtures/input/README.md`
//! for exact commands, tool versions and hashes; tests invoke none of those tools.

#[cfg(feature = "office")]
#[path = "../support/office_fixtures.rs"]
mod office_fixtures;

mod limits;
#[cfg(feature = "office")]
mod office;
mod rasters;
mod snapshots;
mod support;
