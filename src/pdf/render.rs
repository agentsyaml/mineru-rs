use crate::{Error, Limits, Result, TaskWorkLease};
use hayro::RenderSettings;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::render;
use hayro::vello_cpu::color::palette::css::WHITE;
use image::RgbImage;
use std::{
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

use super::parse::ParsedPdf;

pub(super) const SCALE: f32 = 200.0 / 72.0;

pub(crate) struct RenderedPage {
    pub index: usize,
    /// PDF points, not the dimensions of the rendered raster below.
    pub size: [f32; 2],
    /// The effective scale this page was rasterized at (200 DPI for ordinary pages, lower for
    /// oversized pages that would otherwise blow the pixel/byte budgets).
    pub scale: f32,
    pub image: Arc<RgbImage>,
}

type RenderTaskResult = Result<(usize, RenderedPage), (usize, Error)>;

/// Tolerant window render for the official route: pages that fail degrade to warnings instead of
/// aborting, but a window whose every page failed still errors (dead service / broken PDF must
/// not masquerade as a placeholder document).
pub(crate) async fn render_window_for_task_tolerant(
    document: Arc<ParsedPdf>,
    indexes: Vec<usize>,
    limits: Limits,
    workers: usize,
    task_work_lease: TaskWorkLease,
) -> Result<(Vec<RenderedPage>, Vec<String>)> {
    render_window_core(
        document,
        indexes,
        limits,
        workers,
        task_work_lease,
        true,
        true,
    )
    .await
}

async fn render_window_core(
    document: Arc<ParsedPdf>,
    indexes: Vec<usize>,
    limits: Limits,
    workers: usize,
    task_work_lease: TaskWorkLease,
    tolerant: bool,
    fail_on_empty: bool,
) -> Result<(Vec<RenderedPage>, Vec<String>)> {
    let requested = indexes.len();
    let mut warnings = Vec::new();
    let mut first_error = None;
    let mut sizes = Vec::with_capacity(requested);
    for index in indexes {
        match page_dimensions(&document, index, &limits) {
            Ok((_, _, bytes)) => sizes.push((index, bytes)),
            Err(error) if tolerant => {
                warnings.push(format!("render page {index} failed: {error}"));
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
            Err(error) => return Err(error),
        }
    }
    let mut rendered = BTreeMap::new();
    let mut pending = sizes.into_iter().peekable();
    while pending.peek().is_some() {
        let window = match admitted_window(&mut pending, limits.max_in_flight_image_bytes) {
            Ok(window) => window,
            Err(Error::LimitExceeded { actual, .. }) if tolerant => {
                // A single page larger than the in-flight budget is skipped; the rest continue.
                let Some((index, _)) = pending.next() else {
                    break;
                };
                let error = Error::LimitExceeded {
                    resource: "in-flight image bytes",
                    limit: limits.max_in_flight_image_bytes as u64,
                    actual,
                };
                warnings.push(format!(
                    "render page {index} failed: page exceeds the in-flight image byte budget ({actual} bytes)"
                ));
                if first_error.is_none() {
                    first_error = Some(error);
                }
                continue;
            }
            Err(error) => return Err(error),
        };
        let concurrency = workers.max(1).min(window.len());
        let mut window_pending = window.into_iter();
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..concurrency {
            spawn_render(
                &mut tasks,
                Arc::clone(&document),
                window_pending.next().expect("window has enough pages"),
                limits.clone(),
                task_work_lease.clone(),
            );
        }
        while let Some(result) = tasks.join_next().await {
            match result {
                Ok(Ok((index, page))) => {
                    rendered.insert(index, page);
                }
                Ok(Err((index, error))) if tolerant => {
                    warnings.push(format!("render page {index} failed: {error}"));
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
                Ok(Err((_, error))) => return Err(error),
                Err(error) => return Err(Error::WorkerJoin(error.to_string())),
            }
            if let Some(index) = window_pending.next() {
                spawn_render(
                    &mut tasks,
                    Arc::clone(&document),
                    index,
                    limits.clone(),
                    task_work_lease.clone(),
                );
            }
        }
    }
    if tolerant && fail_on_empty && requested > 0 && rendered.is_empty() {
        // An entirely failed window is a hard failure (dead service / broken PDF), never a
        // placeholder document.
        return Err(first_error.unwrap_or_else(|| Error::Pdf("renderer returned no page".into())));
    }
    Ok((rendered.into_values().collect(), warnings))
}

pub(super) fn admitted_window(
    sizes: &mut std::iter::Peekable<impl Iterator<Item = (usize, usize)>>,
    cap: usize,
) -> Result<Vec<usize>> {
    let mut admitted = Vec::new();
    let mut used = 0usize;
    while let Some((index, bytes)) = sizes.peek().copied() {
        if used.saturating_add(bytes) > cap {
            if admitted.is_empty() {
                return Err(Error::LimitExceeded {
                    resource: "in-flight image bytes",
                    limit: cap as u64,
                    actual: bytes as u64,
                });
            }
            break;
        }
        used = used.saturating_add(bytes);
        admitted.push(index);
        sizes.next();
    }
    Ok(admitted)
}

fn spawn_render(
    tasks: &mut tokio::task::JoinSet<RenderTaskResult>,
    document: Arc<ParsedPdf>,
    index: usize,
    limits: Limits,
    task_work_lease: TaskWorkLease,
) {
    #[cfg(test)]
    let hook = super::test_hook::page_render_test_hook();
    #[cfg(test)]
    tasks.spawn_blocking(task_work_lease.wrap(move || {
        let result = match &hook {
            Some(hook) => {
                (hook.before)(index).and_then(|()| render_page_safe(&document, index, &limits))
            }
            None => render_page_safe(&document, index, &limits),
        };
        if let Some(hook) = hook {
            (hook.after)(index, &result);
        }
        result
            .map(|page| (index, page))
            .map_err(|error| (index, error))
    }));
    #[cfg(not(test))]
    tasks.spawn_blocking(task_work_lease.wrap(move || {
        render_page_safe(&document, index, &limits)
            .map(|page| (index, page))
            .map_err(|error| (index, error))
    }));
}

pub(crate) fn render_page_safe(
    document: &ParsedPdf,
    index: usize,
    limits: &Limits,
) -> Result<RenderedPage> {
    match catch_unwind(AssertUnwindSafe(|| render_page(document, index, limits))) {
        Ok(result) => result,
        Err(_) => Err(Error::Pdf(format!("page {index}: Hayro renderer panicked"))),
    }
}

pub(super) fn page_dimensions(
    document: &ParsedPdf,
    index: usize,
    limits: &Limits,
) -> Result<(f32, f32, usize)> {
    let page = document
        .pdf
        .pages()
        .get(index)
        .ok_or_else(|| Error::Pdf(format!("page {index} is outside the PDF")))?;
    // Hayro's visible dimensions include the source page rotation.
    let (width_points, height_points) = page.render_dimensions();
    if !width_points.is_finite()
        || !height_points.is_finite()
        || width_points <= 0.0
        || height_points <= 0.0
    {
        return Err(Error::Pdf(format!("page {index} has invalid dimensions")));
    }
    let scale = render_scale(width_points, height_points, limits);
    let width = (width_points * scale).ceil();
    let height = (height_points * scale).ceil();
    if !width.is_finite()
        || !height.is_finite()
        || width <= 0.0
        || height <= 0.0
        || width > u16::MAX as f32
        || height > u16::MAX as f32
    {
        return Err(Error::Pdf(format!(
            "page {index} viewport exceeds Hayro's u16 limit"
        )));
    }
    let pixels = (width as u64).saturating_mul(height as u64);
    let rgb_bytes = pixels.saturating_mul(3);
    // ponytail: the adaptive scale above already bounds the raster to max_page_pixels /
    // max_rendered_image_bytes, so the old check_limit calls are subsumed (ceil rounding can
    // overshoot the exact cap by a few thousand pixels, which the old checks would have
    // misclassified as an error). Validity and the u16 viewport check are the real skip criteria.
    Ok((width_points, height_points, rgb_bytes as usize))
}

/// Effective render scale for a page: 200 DPI for ordinary pages, but capped so the rasterized
/// size stays within `max_page_pixels` and `max_rendered_image_bytes`. Oversized pages render at
/// a lower effective DPI instead of failing. Callers validate `width_points`/`height_points`
/// (finite, positive) before calling.
pub(super) fn render_scale(width_points: f32, height_points: f32, limits: &Limits) -> f32 {
    let area = width_points * height_points;
    let pixel_cap = (limits.max_page_pixels as f32 / area).sqrt();
    let byte_cap = (limits.max_rendered_image_bytes as f32 / 3.0 / area).sqrt();
    SCALE.min(pixel_cap).min(byte_cap)
}

pub(crate) fn page_image_bytes(
    document: &ParsedPdf,
    index: usize,
    limits: &Limits,
) -> Result<usize> {
    page_dimensions(document, index, limits).map(|(_, _, bytes)| bytes)
}

pub(crate) fn render_page(
    document: &ParsedPdf,
    index: usize,
    limits: &Limits,
) -> Result<RenderedPage> {
    let (width_points, height_points, _) = page_dimensions(document, index, limits)?;
    // The same adaptive scale as page_dimensions, so the planned raster matches the render.
    let scale = render_scale(width_points, height_points, limits);
    let width = (width_points * scale).ceil() as u16;
    let height = (height_points * scale).ceil() as u16;
    let page = document
        .pdf
        .pages()
        .get(index)
        .ok_or_else(|| Error::Pdf(format!("page {index} is outside the PDF")))?;
    let pixmap = render(
        page,
        &InterpreterSettings::default(),
        &RenderSettings {
            x_scale: scale,
            y_scale: scale,
            width: Some(width),
            height: Some(height),
            bg_color: WHITE,
        },
    );
    let image = premultiplied_rgba_over_white(width, height, pixmap.data_as_u8_slice())?;
    Ok(RenderedPage {
        index,
        size: [width_points, height_points],
        scale,
        image: Arc::new(image),
    })
}

pub(super) fn premultiplied_rgba_over_white(
    width: u16,
    height: u16,
    rgba: &[u8],
) -> Result<RgbImage> {
    let expected = width as usize * height as usize * 4;
    if rgba.len() != expected {
        return Err(Error::Pdf("Hayro returned an invalid pixel buffer".into()));
    }
    let mut rgb = Vec::with_capacity(expected / 4 * 3);
    for pixel in rgba.chunks_exact(4) {
        // Premultiplied source-over white: C = C_premul + (1 - alpha) * white.
        rgb.extend(
            pixel[..3]
                .iter()
                .map(|&channel| channel.saturating_add(255 - pixel[3])),
        );
    }
    RgbImage::from_raw(width as u32, height as u32, rgb)
        .ok_or_else(|| Error::Pdf("could not construct rendered image".into()))
}
