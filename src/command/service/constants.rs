// ---------------------------------------------------------------------------
// Environment spellings (the parent->helper child contract uses the office names).
// ---------------------------------------------------------------------------

/// Child-environment spelling for the Office helper input byte cap.
pub const OFFICE_INPUT_ENV: &str = "MINERU_OFFICE_INPUT_BYTES";
/// Child-environment spelling for the Office helper output byte cap.
pub const OFFICE_OUTPUT_ENV: &str = "MINERU_OFFICE_OUTPUT_BYTES";
/// Child-environment spelling for the Office helper stderr diagnostic cap.
pub const OFFICE_STDERR_ENV: &str = "MINERU_OFFICE_STDERR_BYTES";
/// Child-environment spelling for the Office helper wall-time cap.
pub const OFFICE_WALL_ENV: &str = "MINERU_OFFICE_WALL_SECONDS";
/// Child-environment spelling for the Unix CPU-seconds rlimit.
pub const OFFICE_CPU_ENV: &str = "MINERU_OFFICE_CPU_SECONDS";
/// Child-environment spelling for the Unix NOFILE rlimit.
pub const OFFICE_NOFILE_ENV: &str = "MINERU_OFFICE_NOFILE";
/// Child-environment spelling for the Linux RLIMIT_AS value.
pub const OFFICE_ADDRESS_SPACE_ENV: &str = "MINERU_OFFICE_ADDRESS_SPACE_BYTES";
/// Child-environment spelling for the Windows job ActiveProcessLimit.
pub const OFFICE_ACTIVE_PROCESS_ENV: &str = "MINERU_OFFICE_ACTIVE_PROCESS_LIMIT";
/// Child-environment spelling for the Windows per-process memory limit.
pub const OFFICE_PROCESS_MEMORY_ENV: &str = "MINERU_OFFICE_PROCESS_MEMORY_BYTES";
/// Child-environment spelling for the Windows job memory limit.
pub const OFFICE_JOB_MEMORY_ENV: &str = "MINERU_OFFICE_JOB_MEMORY_BYTES";
/// Child-environment spelling for the Windows per-process user time limit.
pub const OFFICE_PROCESS_TIME_ENV: &str = "MINERU_OFFICE_PROCESS_TIME_SECONDS";
/// Child-environment spelling for the Windows per-job user time limit.
pub const OFFICE_JOB_TIME_ENV: &str = "MINERU_OFFICE_JOB_TIME_SECONDS";

/// Child-environment spelling for the OOXML archive byte cap.
pub const OOXML_ARCHIVE_ENV: &str = "MINERU_OOXML_ARCHIVE_BYTES";
/// Child-environment spelling for the OOXML expanded byte cap.
pub const OOXML_EXPANDED_ENV: &str = "MINERU_OOXML_EXPANDED_BYTES";
/// Child-environment spelling for the per-XML-entry byte cap.
pub const OOXML_XML_ENTRY_ENV: &str = "MINERU_OOXML_XML_ENTRY_BYTES";
/// Child-environment spelling for the aggregate XML byte cap.
pub const OOXML_XML_TOTAL_ENV: &str = "MINERU_OOXML_XML_TOTAL_BYTES";
/// Child-environment spelling for the OOXML compression ratio cap.
pub const OOXML_RATIO_ENV: &str = "MINERU_OOXML_RATIO";
/// Child-environment spelling for the XML depth cap.
pub const OOXML_XML_DEPTH_ENV: &str = "MINERU_OOXML_XML_DEPTH";
/// Child-environment spelling for the XML event cap.
pub const OOXML_XML_EVENTS_ENV: &str = "MINERU_OOXML_XML_EVENTS";
/// Child-environment spelling for the per-element attribute cap.
pub const OOXML_XML_ATTRIBUTES_ENV: &str = "MINERU_OOXML_XML_ATTRIBUTES";
/// Child-environment spelling for the per-element namespace cap.
pub const OOXML_XML_NAMESPACES_ENV: &str = "MINERU_OOXML_XML_NAMESPACES";

/// All office-related environment names, including the OOXML names the helper re-reads once.
pub const OFFICE_ENV_NAMES: [&str; 12] = [
    OFFICE_INPUT_ENV,
    OFFICE_OUTPUT_ENV,
    OFFICE_STDERR_ENV,
    OFFICE_WALL_ENV,
    OFFICE_CPU_ENV,
    OFFICE_NOFILE_ENV,
    OFFICE_ADDRESS_SPACE_ENV,
    OFFICE_ACTIVE_PROCESS_ENV,
    OFFICE_PROCESS_MEMORY_ENV,
    OFFICE_JOB_MEMORY_ENV,
    OFFICE_PROCESS_TIME_ENV,
    OFFICE_JOB_TIME_ENV,
];

/// The OOXML child-environment names carried alongside the office limits.
pub const OOXML_ENV_NAMES: [&str; 9] = [
    OOXML_ARCHIVE_ENV,
    OOXML_EXPANDED_ENV,
    OOXML_XML_ENTRY_ENV,
    OOXML_XML_TOTAL_ENV,
    OOXML_RATIO_ENV,
    OOXML_XML_DEPTH_ENV,
    OOXML_XML_EVENTS_ENV,
    OOXML_XML_ATTRIBUTES_ENV,
    OOXML_XML_NAMESPACES_ENV,
];
