//! Official output publication: staged writes, validation, and atomic install.

mod cleanup;
mod install;
mod paths;
mod stage;
mod stage_output;
mod stage_write;
#[cfg(test)]
mod tests;
mod validate;

pub use self::validate::canonical_stem;

#[allow(unused_imports)]
pub(crate) use self::cleanup::{CleanupOutcome, OfficialCommit};
pub(crate) use self::paths::{open_child_nofollow, open_or_create_root};
pub(crate) use self::stage::{OfficialOutputStage, OfficialOutputTarget};

#[cfg(test)]
use self::cleanup::{create_private_stage, remove_private_stage};
#[cfg(test)]
use self::install::install_stage_in;
#[cfg(all(test, windows))]
use self::paths::windows_root_anchor;
#[cfg(test)]
use self::paths::{OutputTree, write_bytes_in};
