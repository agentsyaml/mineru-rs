use super::constants::{
    OOXML_ARCHIVE_ENV, OOXML_EXPANDED_ENV, OOXML_RATIO_ENV, OOXML_XML_ATTRIBUTES_ENV,
    OOXML_XML_DEPTH_ENV, OOXML_XML_ENTRY_ENV, OOXML_XML_EVENTS_ENV, OOXML_XML_NAMESPACES_ENV,
    OOXML_XML_TOTAL_ENV,
};
use crate::document_limits::{GIB, MIB};
use crate::mineru_api::zip_scan::ScanLimits;
use std::ffi::OsString;

/// Resolved OOXML preflight policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OoxmlLimits {
    pub archive_bytes: u64,
    pub expanded_bytes: u64,
    pub xml_entry_bytes: u64,
    pub xml_total_bytes: u64,
    pub ratio: u64,
    pub xml_depth: usize,
    pub xml_events: usize,
    pub xml_attributes: usize,
    pub xml_namespaces: usize,
    /// Operator ZIP-scan policy shared by every ZIP preflight in this lane.
    pub scan: ScanLimits,
}

impl OoxmlLimits {
    pub fn default_resolved() -> Self {
        Self {
            archive_bytes: GIB,
            expanded_bytes: 256 * MIB,
            xml_entry_bytes: 8 * MIB,
            xml_total_bytes: 32 * MIB,
            ratio: 500,
            xml_depth: 128,
            xml_events: 100_000,
            xml_attributes: 256,
            xml_namespaces: 256,
            scan: ScanLimits::from_resolved(10_000, 64 * MIB, 4 * 1024, 64, 32 * MIB, 1_000_000)
                .expect("compiled scan defaults are valid"),
        }
    }

    pub fn validate(self) -> Result<Self, String> {
        if self.archive_bytes == 0
            || self.expanded_bytes == 0
            || self.xml_entry_bytes == 0
            || self.xml_total_bytes == 0
            || self.ratio == 0
            || self.xml_depth == 0
            || self.xml_events == 0
            || self.xml_attributes == 0
            || self.xml_namespaces == 0
        {
            return Err("OOXML limits must be positive".into());
        }
        Ok(self)
    }

    /// Returns the resolved policy as explicit child-environment pairs for the office helper.
    ///
    /// The operator ZIP-scan policy is serialized with its canonical `MINERU_*` env spellings so
    /// the child preflight agrees with the parent. `zip64_cap` and `component_cap` are immutable
    /// invariants forced by `ScanLimits::from_resolved` and are deliberately not serialized.
    pub fn child_env(&self) -> Vec<(OsString, OsString)> {
        let text = |value: u64| OsString::from(value.to_string());
        vec![
            (OOXML_ARCHIVE_ENV.into(), text(self.archive_bytes)),
            (OOXML_EXPANDED_ENV.into(), text(self.expanded_bytes)),
            (OOXML_XML_ENTRY_ENV.into(), text(self.xml_entry_bytes)),
            (OOXML_XML_TOTAL_ENV.into(), text(self.xml_total_bytes)),
            (OOXML_RATIO_ENV.into(), text(self.ratio)),
            (OOXML_XML_DEPTH_ENV.into(), text(self.xml_depth as u64)),
            (OOXML_XML_EVENTS_ENV.into(), text(self.xml_events as u64)),
            (
                OOXML_XML_ATTRIBUTES_ENV.into(),
                text(self.xml_attributes as u64),
            ),
            (
                OOXML_XML_NAMESPACES_ENV.into(),
                text(self.xml_namespaces as u64),
            ),
            (
                "MINERU_ARCHIVE_MAX_ENTRIES".into(),
                text(self.scan.max_entries),
            ),
            (
                "MINERU_ZIP_SCAN_CENTRAL_CAP".into(),
                text(self.scan.central_cap),
            ),
            (
                "MINERU_ZIP_SCAN_NAME_CAP".into(),
                text(self.scan.name_cap as u64),
            ),
            (
                "MINERU_ZIP_SCAN_DEPTH_CAP".into(),
                text(self.scan.depth_cap as u64),
            ),
            (
                "MINERU_ZIP_SCAN_TOTAL_NAME_CAP".into(),
                text(self.scan.total_name_cap),
            ),
            (
                "MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP".into(),
                text(self.scan.total_component_cap),
            ),
        ]
    }

    /// Writes the resolved policy into an explicit child environment before spawn.
    pub fn apply_to_child_env(&self, command: &mut tokio::process::Command) {
        for (name, value) in self.child_env() {
            command.env(name, value);
        }
    }

    /// Reads the parent-provided child environment exactly once at helper startup.
    pub fn from_child_env() -> Self {
        let read_u64 = |name: &str| {
            std::env::var(name)
                .ok()
                .and_then(|value| value.trim().parse::<u64>().ok())
                .filter(|value| *value > 0)
        };
        let read_usize = |name: &str| {
            std::env::var(name)
                .ok()
                .and_then(|value| value.trim().parse::<usize>().ok())
                .filter(|value| *value > 0)
        };
        let defaults = Self::default_resolved();
        // `read_*` already filters non-positive values and the parent wrote a validated policy,
        // so `from_resolved` cannot fail on the child side. `zip64_cap`/`component_cap` stay the
        // immutable compiled values regardless of the parent policy.
        let scan = ScanLimits::from_resolved(
            read_u64("MINERU_ARCHIVE_MAX_ENTRIES").unwrap_or(defaults.scan.max_entries),
            read_u64("MINERU_ZIP_SCAN_CENTRAL_CAP").unwrap_or(defaults.scan.central_cap),
            read_usize("MINERU_ZIP_SCAN_NAME_CAP").unwrap_or(defaults.scan.name_cap),
            read_usize("MINERU_ZIP_SCAN_DEPTH_CAP").unwrap_or(defaults.scan.depth_cap),
            read_u64("MINERU_ZIP_SCAN_TOTAL_NAME_CAP").unwrap_or(defaults.scan.total_name_cap),
            read_u64("MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP")
                .unwrap_or(defaults.scan.total_component_cap),
        )
        .expect("parent-resolved ZIP scan policy is valid");
        Self {
            archive_bytes: read_u64(OOXML_ARCHIVE_ENV).unwrap_or(defaults.archive_bytes),
            expanded_bytes: read_u64(OOXML_EXPANDED_ENV).unwrap_or(defaults.expanded_bytes),
            xml_entry_bytes: read_u64(OOXML_XML_ENTRY_ENV).unwrap_or(defaults.xml_entry_bytes),
            xml_total_bytes: read_u64(OOXML_XML_TOTAL_ENV).unwrap_or(defaults.xml_total_bytes),
            ratio: read_u64(OOXML_RATIO_ENV).unwrap_or(defaults.ratio),
            xml_depth: read_usize(OOXML_XML_DEPTH_ENV).unwrap_or(defaults.xml_depth),
            xml_events: read_usize(OOXML_XML_EVENTS_ENV).unwrap_or(defaults.xml_events),
            xml_attributes: read_usize(OOXML_XML_ATTRIBUTES_ENV).unwrap_or(defaults.xml_attributes),
            xml_namespaces: read_usize(OOXML_XML_NAMESPACES_ENV).unwrap_or(defaults.xml_namespaces),
            scan,
        }
    }
}
