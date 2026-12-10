const CENTRAL_CAP: u64 = 64 * 1024 * 1024;
const ZIP64_CAP: u64 = 64 * 1024;
const NAME_CAP: usize = 4 * 1024;
const COMPONENT_CAP: usize = 255;
const DEPTH_CAP: usize = 64;
const TOTAL_NAME_CAP: u64 = 32 * 1024 * 1024;
const TOTAL_COMPONENT_CAP: u64 = 1_000_000;
pub(super) const ENTRY_CAP: u64 = 100_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScanLimits {
    pub(crate) max_entries: u64,
    pub(crate) central_cap: u64,
    pub(crate) zip64_cap: u64,
    pub(crate) name_cap: usize,
    pub(crate) component_cap: usize,
    pub(crate) depth_cap: usize,
    pub(crate) total_name_cap: u64,
    pub(crate) total_component_cap: u64,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum ScanError {
    Fallback,
    Limit,
}
impl ScanLimits {
    /// Compiled-safe default scan policy. The entry count follows the caller's value exactly;
    /// `ENTRY_CAP` is only the compiled default, never a hidden ceiling on operator values.
    pub(crate) fn production(max_entries: u64) -> Self {
        Self {
            max_entries: max_entries.min(ENTRY_CAP),
            central_cap: CENTRAL_CAP,
            zip64_cap: ZIP64_CAP,
            name_cap: NAME_CAP,
            component_cap: COMPONENT_CAP,
            depth_cap: DEPTH_CAP,
            total_name_cap: TOTAL_NAME_CAP,
            total_component_cap: TOTAL_COMPONENT_CAP,
        }
    }

    /// Operator-resolved scan policy. `zip64_cap` (ZIP64 structure) and `component_cap`
    /// (portable 255-byte components) stay immutable; every other capacity follows the
    /// configured value with no hidden ceiling.
    pub(crate) fn from_resolved(
        max_entries: u64,
        central_cap: u64,
        name_cap: usize,
        depth_cap: usize,
        total_name_cap: u64,
        total_component_cap: u64,
    ) -> Result<Self, String> {
        let limits = Self {
            max_entries,
            central_cap,
            zip64_cap: ZIP64_CAP,
            name_cap,
            component_cap: COMPONENT_CAP,
            depth_cap,
            total_name_cap,
            total_component_cap,
        };
        if limits.max_entries == 0
            || limits.central_cap == 0
            || limits.zip64_cap < 44
            || limits.name_cap == 0
            || limits.component_cap == 0
            || limits.depth_cap == 0
            || limits.total_name_cap == 0
            || limits.total_component_cap == 0
        {
            return Err("ZIP scan limits must be positive".into());
        }
        Ok(limits)
    }
}

#[derive(Debug)]
pub(crate) struct ScanResult {
    pub(crate) count: u64,
    pub(in crate::mineru_api) central_start: u64,
}
