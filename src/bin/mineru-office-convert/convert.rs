use crate::fail;
#[cfg(feature = "legacy-office")]
use anydoc::Format as AnyDocFormat;
use mineru::command::service::OfficeLimits;
#[cfg(feature = "legacy-office")]
use mineru::legacy_office;
#[cfg(feature = "office")]
use office2pdf::config::{ConvertOptions, Format as PdfFormat};
#[cfg(any(feature = "office", feature = "legacy-office"))]
use std::io::Write;

/// Dispatch on the requested format name. OOXML always converts to PDF; legacy formats use
/// Markdown for the compatibility lane or a bounded text PDF when the parent selects the
/// non-local VLM lane.
#[cfg_attr(
    not(any(feature = "office", feature = "legacy-office")),
    allow(unused_variables)
)]
pub(super) fn convert(requested: &str, input: &[u8], limits: OfficeLimits, legacy_pdf: bool) {
    if legacy_pdf {
        #[cfg(feature = "legacy-office")]
        if let Some((kind, format)) = text_format(requested) {
            return convert_legacy_pdf(limits, kind, format, input);
        }
        fail("legacy PDF conversion is unavailable");
    }
    #[cfg(feature = "office")]
    if let Some((kind, format)) = pdf_format(requested) {
        return convert_pdf(limits, kind, format, input);
    }
    #[cfg(feature = "legacy-office")]
    if let Some((kind, format)) = text_format(requested) {
        return convert_text(limits, kind, format, input);
    }
    fail("invalid format");
}

/// The requested OOXML format is resolved against the OOXML preflight before conversion.
#[cfg(feature = "office")]
pub(super) fn pdf_format(requested: &str) -> Option<(&'static str, PdfFormat)> {
    Some(match requested {
        "docx" => ("docx", PdfFormat::Docx),
        "pptx" => ("pptx", PdfFormat::Pptx),
        "xlsx" => ("xlsx", PdfFormat::Xlsx),
        _ => return None,
    })
}

/// The requested legacy format; `xls` shares the Excel parser with the OOXML family.
#[cfg(feature = "legacy-office")]
pub(super) fn text_format(requested: &str) -> Option<(&'static str, AnyDocFormat)> {
    let kind = legacy_office::kind_from_name(requested)?;
    Some((kind.suffix(), legacy_office::format_for_kind(kind)?))
}

/// Content cross-validation for the legacy family. CSV carries no file signature, so it is
/// accepted as declared; every other legacy format must match its container signature. A UTF-8
/// BOM (written by LibreOffice/Word for non-ASCII text) is not part of any signature, so it is
/// skipped for detection.
#[cfg(feature = "legacy-office")]
#[cfg(test)]
pub(super) fn format_matches(requested_kind: &str, _format: AnyDocFormat, input: &[u8]) -> bool {
    legacy_office::kind_from_name(requested_kind)
        .is_some_and(|kind| legacy_office::format_matches(kind, input))
}

#[cfg(feature = "office")]
fn convert_pdf(limits: OfficeLimits, requested_kind: &str, format: PdfFormat, input: &[u8]) {
    if !requested_kind_matches(
        mineru::preflight_ooxml_bytes_with(
            input,
            mineru::command::service::OoxmlLimits::from_child_env(),
        ),
        requested_kind,
    ) {
        fail("input format does not match requested format");
    }
    let result = office2pdf::convert_bytes(input, format, &ConvertOptions::default())
        .unwrap_or_else(|_| fail("conversion failed"));
    if !result.pdf.starts_with(b"%PDF-") {
        fail("conversion produced invalid PDF");
    }
    if result.pdf.len() > limits.output_bytes {
        fail("conversion produced oversized PDF");
    }
    if std::io::stdout().write_all(&result.pdf).is_err() {
        fail("output failed");
    }
    if !result.warnings.is_empty() {
        eprintln!("conversion warnings: {}", result.warnings.len());
    }
}

#[cfg(feature = "legacy-office")]
fn convert_text(limits: OfficeLimits, requested_kind: &str, _format: AnyDocFormat, input: &[u8]) {
    let kind =
        legacy_office::kind_from_name(requested_kind).unwrap_or_else(|| fail("invalid format"));
    // No image assets are written: embedded images are referenced but not extracted.
    let markdown = legacy_office::to_markdown_bytes(kind, input, limits).unwrap_or_else(|error| {
        if matches!(
            error.as_str(),
            "input format does not match requested format" | "conversion produced oversized output"
        ) {
            fail(&error);
        }
        fail("conversion failed");
    });
    if std::io::stdout().write_all(&markdown).is_err() {
        fail("output failed");
    }
}

#[cfg_attr(not(feature = "legacy-office"), allow(unused_variables))]
pub(super) fn convert_native_pdf(
    limits: OfficeLimits,
    input: &[u8],
    max_pages: usize,
    max_output_bytes: usize,
) {
    #[cfg(feature = "legacy-office")]
    {
        let markdown = legacy_office::native_pdf_to_markdown(input, max_pages, max_output_bytes)
            .unwrap_or_else(|error| fail(&error));
        if markdown.len() > max_output_bytes {
            fail("native PDF assessment produced oversized output");
        }
        if std::io::stdout().write_all(&markdown).is_err() {
            fail("output failed");
        }
    }
    #[cfg(not(feature = "legacy-office"))]
    fail("native PDF conversion is unavailable");
}

#[cfg(feature = "legacy-office")]
fn convert_legacy_pdf(
    limits: OfficeLimits,
    requested_kind: &str,
    _format: AnyDocFormat,
    input: &[u8],
) {
    let kind =
        legacy_office::kind_from_name(requested_kind).unwrap_or_else(|| fail("invalid format"));
    let pdf = legacy_office::to_pdf_bytes(kind, input, limits).unwrap_or_else(|error| {
        fail(&format!(
            "{error}; {}; {}",
            legacy_office::LEGACY_PDF_WARNING,
            legacy_office::LEGACY_PDF_RECOMMENDATION
        ))
    });
    if !pdf.starts_with(b"%PDF-") {
        fail("conversion produced invalid PDF");
    }
    if pdf.len() > limits.output_bytes {
        fail("conversion produced oversized PDF");
    }
    if std::io::stdout().write_all(&pdf).is_err() {
        fail("output failed");
    }
}

#[cfg(feature = "office")]
pub(super) fn requested_kind_matches(
    detected: Result<Option<&'static str>, String>,
    requested: &str,
) -> bool {
    matches!(detected, Ok(Some(kind)) if kind == requested)
}

#[cfg(feature = "office")]
#[cfg(test)]
pub(super) fn valid_pdf_output(pdf: &[u8], output_cap: usize) -> bool {
    pdf.len() <= output_cap && pdf.starts_with(b"%PDF-")
}
