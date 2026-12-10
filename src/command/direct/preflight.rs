use super::*;

/// Returns the message for a document whose on-disk length trips any preparation limit, in the
/// same wording `snapshot` uses. The batch preflight is advisory only: `snapshot` stays the final
/// enforcer (TOCTOU-safe, no-follow open preserved), so the two must agree on the wording.
pub(super) fn preflight_limit_message(
    label: &str,
    len: u64,
    kind: DocumentKind,
    max_input_bytes: u64,
    max_pdf_bytes: usize,
    ooxml_archive_bytes: u64,
    office_input_bytes: usize,
) -> Option<String> {
    if len > max_input_bytes {
        return Some(format!(
            "input \"{label}\" is {len} bytes; exceeds configured input limit of {max_input_bytes} bytes; raise with --max-input-bytes or MINERU_MAX_INPUT_BYTES"
        ));
    }
    if len > max_pdf_bytes as u64 {
        return Some(format!(
            "input \"{label}\" is {len} bytes; exceeds resident preparation limit of {max_pdf_bytes} bytes; raise with --max-pdf-bytes or MINERU_MAX_PDF_BYTES"
        ));
    }
    // The resident cap (`max_pdf_bytes`, checked above) applies to every kind: snapshot enforces
    // it for legacy and OOXML inputs too, with the PDF-named wording, so preflight announces it
    // for them as well. The OOXML archive limit below is OOXML-package-specific; legacy's
    // container-size gate here is the office input limit after it (the helper enforces it
    // TOCTOU-safe on the raw bytes it reads, so this stays advisory).
    if kind.is_office() && len > ooxml_archive_bytes {
        return Some(format!(
            "input \"{label}\" is {len} bytes; exceeds OOXML archive limit of {ooxml_archive_bytes} bytes; raise with --ooxml-archive-bytes or MINERU_OOXML_ARCHIVE_BYTES"
        ));
    }
    if (kind.is_office() || kind.is_legacy_office()) && len > office_input_bytes as u64 {
        return Some(format!(
            "input \"{label}\" is {len} bytes; exceeds office conversion input limit of {office_input_bytes} bytes; raise with --office-input-bytes or MINERU_OFFICE_INPUT_BYTES"
        ));
    }
    None
}

/// Feature gates for the office lanes. A build without the owning feature must reject the kind at
/// plan time instead of spawning the helper, which only knows the formats compiled into it and
/// would fail with a generic "invalid format" (or a misleading "unavailable" when the helper
/// binary is absent).
pub(super) fn feature_unavailable_message(kind: DocumentKind) -> Option<&'static str> {
    if kind.is_legacy_office() && !cfg!(feature = "legacy-office") {
        Some(
            "legacy office conversion is unavailable (build with --features legacy-office, or first convert the file with Microsoft Office or LibreOffice to DOCX, XLSX, or PPTX)",
        )
    } else if kind.is_office() && !cfg!(feature = "office") {
        Some("office conversion is unavailable")
    } else {
        None
    }
}

/// Joins per-document failures into the batch summary: count, then the first 16 details.
pub(super) fn format_failures(failures: &[(String, String)]) -> String {
    let details = failures
        .iter()
        .take(16)
        .map(|(stem, message)| format!("{stem}: {message}"))
        .collect::<Vec<_>>()
        .join("; ");
    let suffix = if failures.len() > 16 { "; ..." } else { "" };
    format!("{} document(s) failed: {details}{suffix}", failures.len())
}

#[cfg(feature = "legacy-office")]
pub(super) fn legacy_message_once(message: String, recommendation_emitted: &mut bool) -> String {
    let recommendation = crate::legacy_office::LEGACY_PDF_RECOMMENDATION;
    if message.contains(recommendation) {
        if !*recommendation_emitted {
            *recommendation_emitted = true;
            return message;
        }
        return message
            .replace(&format!("; {recommendation}."), "")
            .replace(&format!("; {recommendation}"), "");
    }
    if !*recommendation_emitted {
        *recommendation_emitted = true;
        format!("{message}; {recommendation}")
    } else {
        message
    }
}
