//! Phase-1B service/ingestion/archive/Office policy seam.
//!
//! Every numeric operational policy that bounds remote-API ingestion, result archives, OOXML
//! preflight, or Office helper resources has exactly one environment spelling plus a flag on the
//! CLI that owns the operation, with the same strict precedence as the Phase-1A core seam:
//! compiled default -> frozen environment -> explicit CLI. Malformed, non-finite, zero-where-
//! invalid, overflow, or platform-unrepresentable values fail before any network or output work.
//!
//! Security invariants (path traversal, symlink/special-file rejection, CRC/ZIP structural
//! correctness, portable filenames, same-origin rules, fixed file-format semantics, ZIP64
//! structure, 255-byte components, process-reap mechanics) are not exposed here.

mod config;
mod constants;
mod office;
mod ooxml;
mod resolve;
mod server;
#[cfg(test)]
mod tests;

pub use self::config::{ServiceOverrides, parse_service_overrides};
pub use self::constants::*;
pub use self::office::OfficeLimits;
pub use self::ooxml::OoxmlLimits;
pub use self::resolve::{ResolvedService, resolve_service};
pub use self::server::ServerLimits;
