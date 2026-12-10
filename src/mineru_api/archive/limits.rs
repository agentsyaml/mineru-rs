use crate::mineru_api::zip_scan::ScanLimits;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ArchiveLimits {
    pub(crate) max_entries: u64,
    pub(crate) max_compressed_bytes: u64,
    pub(crate) max_expanded_bytes: u64,
    pub(crate) max_entry_bytes: u64,
    pub(crate) max_ratio: u64,
    pub(crate) scan: ScanLimits,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entries: 100_000,
            max_compressed_bytes: 8 * 1024 * 1024 * 1024,
            max_expanded_bytes: 32 * 1024 * 1024 * 1024,
            max_entry_bytes: 8 * 1024 * 1024 * 1024,
            max_ratio: 1000,
            scan: ScanLimits::production(100_000),
        }
    }
}

impl ArchiveLimits {
    pub(in crate::mineru_api) fn from_document_limits(policy: crate::DocumentLimitPolicy) -> Self {
        Self {
            max_entries: 100_000,
            max_compressed_bytes: policy.download_compressed_bytes,
            max_expanded_bytes: policy.expanded_archive_bytes,
            max_entry_bytes: policy.archive_entry_bytes,
            max_ratio: 1000,
            scan: ScanLimits::production(100_000),
        }
    }

    /// Document-derived byte caps combined with operator entry/ratio policy and the resolved
    /// scan policy. No arbitrary entry or ratio ceiling is applied; configured values are policy.
    pub(crate) fn from_document_limits_with_operator(
        policy: crate::DocumentLimitPolicy,
        max_entries: u64,
        max_ratio: u64,
        scan: ScanLimits,
    ) -> Result<Self, String> {
        let limits = Self {
            max_entries,
            max_compressed_bytes: policy.download_compressed_bytes,
            max_expanded_bytes: policy.expanded_archive_bytes,
            max_entry_bytes: policy.archive_entry_bytes,
            max_ratio,
            scan,
        };
        limits.validate()?;
        Ok(limits)
    }
    pub(super) fn validate(self) -> Result<Self, String> {
        if self.max_entries == 0
            || self.max_compressed_bytes == 0
            || self.max_expanded_bytes == 0
            || self.max_entry_bytes == 0
            || self.max_ratio == 0
        {
            return Err("archive limits must be positive".into());
        }
        self.max_entry_bytes
            .checked_mul(self.max_ratio)
            .ok_or_else(|| "archive limits are invalid".to_string())?;
        Ok(self)
    }
}

pub(super) fn ratio_exceeded(
    expanded: u64,
    compressed: u64,
    max_ratio: u64,
) -> Result<bool, String> {
    if expanded == 0 {
        return Ok(false);
    }
    if compressed == 0 {
        return Ok(true);
    }
    Ok(expanded
        > compressed
            .checked_mul(max_ratio)
            .ok_or_else(|| "archive limits are invalid".to_string())?)
}
