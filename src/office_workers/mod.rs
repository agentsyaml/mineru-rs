//! Bounded subprocess isolation for the Office converter helper.

mod bounded;
mod owner;
#[cfg(test)]
mod probe;
mod reap;
mod types;
mod workers;

pub use types::OfficeConvertError;
pub use workers::OfficeWorkers;

#[cfg(test)]
mod tests;
