mod content_types;
mod detect;
mod entry;
mod limits;
mod rels;
mod syntax;
#[cfg(test)]
mod tests;

const RELS: &str = "_rels/.rels";
const TYPES: &str = "[Content_Types].xml";
const REL_NS: &[u8] = b"http://schemas.openxmlformats.org/package/2006/relationships";
const TYPE_NS: &[u8] = b"http://schemas.openxmlformats.org/package/2006/content-types";
const OFFICE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";

pub use detect::preflight_ooxml_bytes_with;

pub(crate) use detect::detect_bytes_with_limits;
