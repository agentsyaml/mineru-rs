use crate::mineru_api::zip_scan::ScanLimits;

#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub(super) archive: u64,
    pub(super) total: u64,
    pub(super) xml: u64,
    pub(super) ratio: u64,
    pub(super) xml_total: u64,
    pub(super) xml_depth: usize,
    pub(super) xml_events: usize,
    pub(super) xml_attributes: usize,
    pub(super) xml_namespaces: usize,
    pub(super) scan: ScanLimits,
}
#[cfg(test)]
impl Default for Limits {
    fn default() -> Self {
        Self::from_resolved(crate::command::service::OoxmlLimits::default_resolved())
            .expect("compiled OOXML defaults are valid")
    }
}
impl Limits {
    pub(super) fn from_resolved(
        ooxml: crate::command::service::OoxmlLimits,
    ) -> Result<Self, String> {
        let ooxml = ooxml.validate()?;
        Ok(Self {
            archive: ooxml.archive_bytes,
            total: ooxml.expanded_bytes,
            xml: ooxml.xml_entry_bytes,
            ratio: ooxml.ratio,
            xml_total: ooxml.xml_total_bytes,
            xml_depth: ooxml.xml_depth,
            xml_events: ooxml.xml_events,
            xml_attributes: ooxml.xml_attributes,
            xml_namespaces: ooxml.xml_namespaces,
            scan: ooxml.scan,
        })
    }
}
