#[cfg(unix)]
use super::containment::clamp_limit;
#[cfg(windows)]
use super::containment::job_limits;
#[cfg(feature = "legacy-office")]
use super::convert::{format_matches, text_format};
#[cfg(feature = "office")]
use super::convert::{pdf_format, requested_kind_matches, valid_pdf_output};
use super::*;
#[cfg(feature = "legacy-office")]
use anydoc::Format as AnyDocFormat;
#[cfg(feature = "office")]
use office2pdf::config::Format as PdfFormat;

#[cfg(feature = "office")]
#[test]
fn rejects_exact_kind_mismatch() {
    assert!(!requested_kind_matches(Ok(Some("pptx")), "docx"));
    assert!(!requested_kind_matches(Ok(None), "docx"));
    assert!(!requested_kind_matches(Err("bad archive".into()), "docx"));
}

#[cfg(feature = "office")]
#[test]
fn output_cap_is_inclusive() {
    assert!(!valid_pdf_output(b"not a PDF", 64));
    let mut at_cap = vec![b'x'; 64];
    at_cap[..5].copy_from_slice(b"%PDF-");
    assert!(valid_pdf_output(&at_cap, 64));
    at_cap.push(b'x');
    assert!(!valid_pdf_output(&at_cap, 64));
}

#[cfg(feature = "office")]
#[test]
fn pdf_format_mapping_is_closed() {
    assert_eq!(pdf_format("docx"), Some(("docx", PdfFormat::Docx)));
    assert_eq!(pdf_format("pptx"), Some(("pptx", PdfFormat::Pptx)));
    assert_eq!(pdf_format("xlsx"), Some(("xlsx", PdfFormat::Xlsx)));
    assert_eq!(pdf_format("doc"), None);
    assert_eq!(pdf_format("DOCX"), None); // helper receives lowercase names only
}

#[cfg(feature = "legacy-office")]
#[test]
fn text_format_mapping_is_closed() {
    for (name, format) in [
        ("doc", AnyDocFormat::Doc),
        ("ppt", AnyDocFormat::Ppt),
        ("xls", AnyDocFormat::Excel),
        ("odt", AnyDocFormat::Odt),
        ("rtf", AnyDocFormat::Rtf),
        ("epub", AnyDocFormat::Epub),
        ("ods", AnyDocFormat::Ods),
        ("odp", AnyDocFormat::Odp),
        ("csv", AnyDocFormat::Csv),
    ] {
        assert_eq!(text_format(name), Some((name, format)), "{name}");
    }
    assert_eq!(text_format("docx"), None);
    assert_eq!(text_format("bad"), None);
}

#[cfg(feature = "legacy-office")]
#[test]
fn legacy_content_cross_validation_matches_or_rejects() {
    assert!(format_matches(
        "rtf",
        AnyDocFormat::Rtf,
        b"{\\rtf1\\ansi hello}"
    ));
    // A UTF-8 BOM is skipped for detection, so a BOM-prefixed RTF still matches.
    assert!(format_matches(
        "rtf",
        AnyDocFormat::Rtf,
        b"\xef\xbb\xbf{\\rtf1\\ansi hello}"
    ));
    // A signature-less container cannot be detected: CSV is accepted as declared.
    assert!(format_matches("csv", AnyDocFormat::Csv, b"a,b\n1,2\n"));
    // Mismatched or undetectable content is rejected with the shared mismatch error.
    assert!(!format_matches(
        "doc",
        AnyDocFormat::Doc,
        b"{\\rtf1\\ansi hello}"
    ));
    assert!(!format_matches("doc", AnyDocFormat::Doc, b"garbage"));
}

#[test]
fn office_limits_round_trip_through_child_env() {
    use std::sync::{LazyLock, Mutex};
    static LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
    let _guard = LOCK.lock().unwrap();
    let mut saved = Vec::new();
    for name in mineru::command::service::OFFICE_ENV_NAMES {
        saved.push((name, std::env::var_os(name)));
    }
    let limits = OfficeLimits {
        input_bytes: 3,
        output_bytes: 5,
        stderr_bytes: 7,
        wall: std::time::Duration::from_secs(9),
        cpu_seconds: 11,
        nofile: 13,
        address_space_bytes: 17,
        active_process_limit: 19,
        process_memory_bytes: 23,
        job_memory_bytes: 29,
        process_time_seconds: 31,
        job_time_seconds: 37,
    };
    for (name, value) in limits.child_env() {
        // SAFETY: serialized by the mutex in this single-threaded test process.
        unsafe { std::env::set_var(name, value) };
    }
    let read = OfficeLimits::from_child_env();
    assert_eq!(read, limits);
    for (name, value) in saved {
        match value {
            Some(value) => unsafe { std::env::set_var(name, value) },
            None => unsafe { std::env::remove_var(name) },
        }
    }
}

#[cfg(unix)]
#[test]
fn limit_clamping_only_tightens_existing_limits() {
    let tightened = clamp_limit(
        libc::rlimit {
            rlim_cur: 60,
            rlim_max: 90,
        },
        120,
    );
    assert_eq!((tightened.rlim_cur, tightened.rlim_max), (60, 90));
    let requested = clamp_limit(
        libc::rlimit {
            rlim_cur: libc::RLIM_INFINITY,
            rlim_max: libc::RLIM_INFINITY,
        },
        120,
    );
    assert_eq!((requested.rlim_cur, requested.rlim_max), (120, 120));
    let inconsistent = clamp_limit(
        libc::rlimit {
            rlim_cur: 500,
            rlim_max: 100,
        },
        120,
    );
    assert_eq!((inconsistent.rlim_cur, inconsistent.rlim_max), (100, 100));
}

#[cfg(windows)]
#[test]
fn job_configuration_requires_a_retained_kill_handle() {
    use windows_sys::Win32::System::JobObjects::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let limits = OfficeLimits::default();
    assert_ne!(
        job_limits(&limits).BasicLimitInformation.LimitFlags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        0
    );
    assert_eq!(
        job_limits(&limits).BasicLimitInformation.ActiveProcessLimit,
        limits.active_process_limit
    );
}
