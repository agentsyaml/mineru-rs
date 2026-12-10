use crate::{OfficeWorkers, OfficialPdfOptions};
use bytes::Bytes;
use std::time::{Duration, Instant};

use super::imaging::validate_prepared_pdf;
use super::kind::DocumentKind;
use super::prepare::{PreparedPdf, deadline_expired};

/// Non-local legacy preparation: use the isolated helper's best-effort PDF fallback, then expose
/// the result through the same prepared-PDF seam used by OOXML and image inputs.
#[cfg(feature = "legacy-office")]
pub(crate) async fn prepare_legacy_with_warning(
    bytes: impl Into<Bytes>,
    declared: DocumentKind,
    options: &OfficialPdfOptions,
    workers: &OfficeWorkers,
    remaining: Duration,
) -> Result<(PreparedPdf, Option<String>), String> {
    let bytes = bytes.into();
    let original = bytes.clone();
    let deadline = Instant::now()
        .checked_add(remaining)
        .ok_or("input preparation deadline overflow")?;
    if !declared.is_legacy_office() {
        return Err(legacy_pdf_failure("legacy office kind required"));
    }
    if bytes.len() > options.max_pdf_bytes {
        return Err(legacy_pdf_failure(format!(
            "input exceeds resident preparation limit ({} bytes; limit {} bytes); raise with --max-pdf-bytes or MINERU_MAX_PDF_BYTES",
            bytes.len(),
            options.max_pdf_bytes
        )));
    }
    if remaining.is_zero() {
        return Err(legacy_pdf_failure("input preparation deadline expired"));
    }
    let timeout = deadline
        .checked_duration_since(Instant::now())
        .filter(|timeout| !timeout.is_zero())
        .ok_or_else(|| legacy_pdf_failure("input preparation deadline expired"))?;
    let (pdf, helper_warning) = workers
        .convert_legacy_pdf_with_warning(declared.suffix(), bytes, timeout)
        .await
        .map_err(|error| legacy_pdf_failure(error.to_string()))?;
    validate_prepared_pdf(&pdf, options).map_err(legacy_pdf_failure)?;
    deadline_expired(deadline).map_err(legacy_pdf_failure)?;
    let warning = match helper_warning {
        Some(helper_warning) => Some(format!(
            "{}; {}. Helper warning: {helper_warning}",
            crate::legacy_office::LEGACY_PDF_WARNING,
            crate::legacy_office::LEGACY_PDF_RECOMMENDATION
        )),
        None => Some(format!(
            "{}; {}.",
            crate::legacy_office::LEGACY_PDF_WARNING,
            crate::legacy_office::LEGACY_PDF_RECOMMENDATION
        )),
    };
    Ok((
        PreparedPdf {
            bytes: pdf.into(),
            // Keep the declared legacy kind so the official route publishes the original input
            // under the VLM target while ignoring non-PDF page-range controls.
            kind: declared,
            original,
        },
        warning,
    ))
}

#[cfg(feature = "legacy-office")]
fn legacy_pdf_failure(error: impl std::fmt::Display) -> String {
    let error = error.to_string();
    if error.contains(crate::legacy_office::LEGACY_PDF_RECOMMENDATION) {
        format!("legacy best-effort PDF conversion failed: {error}")
    } else {
        format!(
            "legacy best-effort PDF conversion failed: {error}; {}; {}",
            crate::legacy_office::LEGACY_PDF_WARNING,
            crate::legacy_office::LEGACY_PDF_RECOMMENDATION
        )
    }
}
