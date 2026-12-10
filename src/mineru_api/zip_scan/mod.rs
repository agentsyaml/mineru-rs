mod bytes;
mod directory;
mod fields;
mod limits;
mod scan;

pub use self::limits::ScanLimits;

pub(crate) use self::limits::ScanError;
#[allow(unused_imports)]
pub(crate) use self::limits::ScanResult;
pub(crate) use self::scan::scan;

#[cfg(test)]
mod tests;
