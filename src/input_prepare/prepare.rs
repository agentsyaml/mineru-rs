use crate::{OfficeWorkers, OfficialPdfOptions, mineru_api::ooxml};
use bytes::Bytes;
use std::time::{Duration, Instant};

use super::imaging::{format_for, image_pdf, jp2_pdf, validate_prepared_pdf};
use super::kind::DocumentKind;
use super::raster::RasterWorkers;

#[derive(Debug)]
pub struct PreparedPdf {
    pub bytes: Bytes,
    pub kind: DocumentKind,
    pub original: Bytes,
}

pub async fn prepare(
    bytes: impl Into<Bytes>,
    declared: DocumentKind,
    options: &OfficialPdfOptions,
    workers: &OfficeWorkers,
    raster_workers: &RasterWorkers,
    remaining: Duration,
) -> Result<PreparedPdf, String> {
    prepare_with_warning(bytes, declared, options, workers, raster_workers, remaining)
        .await
        .map(|(prepared, _)| prepared)
}

#[doc(hidden)]
pub async fn prepare_with_warning(
    bytes: impl Into<Bytes>,
    declared: DocumentKind,
    options: &OfficialPdfOptions,
    workers: &OfficeWorkers,
    raster_workers: &RasterWorkers,
    remaining: Duration,
) -> Result<(PreparedPdf, Option<String>), String> {
    prepare_with_warning_and_ooxml(
        bytes,
        declared,
        options,
        workers,
        raster_workers,
        remaining,
        crate::command::service::OoxmlLimits::default_resolved(),
    )
    .await
}

/// Crate-private variant carrying the frozen Phase-1B OOXML preflight policy.
pub(crate) async fn prepare_with_warning_and_ooxml(
    bytes: impl Into<Bytes>,
    declared: DocumentKind,
    options: &OfficialPdfOptions,
    workers: &OfficeWorkers,
    raster_workers: &RasterWorkers,
    remaining: Duration,
    ooxml: crate::command::service::OoxmlLimits,
) -> Result<(PreparedPdf, Option<String>), String> {
    let bytes = bytes.into();
    let original = bytes.clone();
    let deadline = Instant::now()
        .checked_add(remaining)
        .ok_or("input preparation deadline overflow")?;
    let mut validation_options = options.clone();
    if declared != DocumentKind::Pdf {
        validation_options.start_page = 0;
        validation_options.end_page = None;
    }
    validation_options.validate().map_err(|e| e.to_string())?;
    if bytes.len() > options.max_pdf_bytes {
        return Err(format!(
            "input exceeds PDF byte limit ({} bytes; limit {} bytes); raise with --max-pdf-bytes or MINERU_MAX_PDF_BYTES",
            bytes.len(),
            options.max_pdf_bytes
        ));
    }
    if remaining.is_zero() {
        return Err("input preparation deadline expired".into());
    }
    if declared == DocumentKind::Pdf {
        if !bytes.starts_with(b"%PDF-") {
            return Err("suffix/content mismatch".into());
        }
        deadline_expired(deadline)?;
        return Ok((
            PreparedPdf {
                bytes: bytes.clone(),
                kind: declared,
                original,
            },
            None,
        ));
    }
    if declared.is_office() {
        let (bytes, detected) = tokio::task::spawn_blocking(move || {
            let detected = ooxml::detect_bytes_with_limits(&bytes, ooxml);
            (bytes, detected)
        })
        .await
        .map_err(|_| "input preparation worker stopped".to_string())?;
        let found = detected
            .map_err(|e| format!("invalid OOXML: {e}"))?
            .ok_or("invalid OOXML")?;
        let kind = match found {
            "docx" => DocumentKind::Docx,
            "pptx" => DocumentKind::Pptx,
            "xlsx" => DocumentKind::Xlsx,
            _ => return Err("invalid OOXML".into()),
        };
        if kind != declared {
            return Err("suffix/content mismatch".into());
        }
        let timeout = deadline
            .checked_duration_since(Instant::now())
            .filter(|timeout| !timeout.is_zero())
            .ok_or("input preparation deadline expired")?;
        let (pdf, warning) = workers
            .convert_with_warning(found, bytes, timeout)
            .await
            .map_err(|e| e.to_string())?;
        validate_prepared_pdf(&pdf, options)?;
        deadline_expired(deadline)?;
        return Ok((
            PreparedPdf {
                bytes: pdf.into(),
                kind,
                original,
            },
            warning,
        ));
    }
    let options = options.clone();
    let pdf = raster_workers
        .submit(move || {
            if declared == DocumentKind::Jp2 {
                jp2_pdf(bytes, &options)
            } else {
                image_pdf(
                    bytes,
                    format_for(declared).ok_or("unsupported document kind")?,
                    &options,
                )
            }
        })
        .await?;
    deadline_expired(deadline)?;
    Ok((
        PreparedPdf {
            bytes: pdf.into(),
            kind: declared,
            original,
        },
        None,
    ))
}

pub(super) fn deadline_expired(deadline: Instant) -> Result<(), String> {
    if Instant::now() >= deadline {
        Err("input preparation deadline expired".into())
    } else {
        Ok(())
    }
}
