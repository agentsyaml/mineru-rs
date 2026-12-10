use super::parse::{parse_document, read_input};
use super::preview::extract_selected_pages_for_preview;
use super::render::{
    SCALE, admitted_window, page_dimensions, premultiplied_rgba_over_white, render_page,
    render_scale, render_window_for_task_tolerant,
};
use super::test_hook::{PageRenderTestHook, page_render_test_hook, scope_page_render_test_hook};
use crate::{Limits, PageResult, PdfInput, TaskWorkLease, preview};
use bytes::Bytes;
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn in_memory_pdf(actual_pages: usize, declared_pages: i64) -> Vec<u8> {
    in_memory_pdf_with_size(200.0, 300.0, actual_pages, declared_pages)
}

fn in_memory_pdf_with_size(
    width: f32,
    height: f32,
    actual_pages: usize,
    declared_pages: i64,
) -> Vec<u8> {
    let mut document = Document::with_version("1.5");
    let pages = document.new_object_id();
    let mut kids = Vec::with_capacity(actual_pages);
    for _ in 0..actual_pages {
        let page = document.new_object_id();
        let contents = document.add_object(Stream::new(Dictionary::new(), b"q\nQ\n".to_vec()));
        document.objects.insert(
            page,
            Object::Dictionary(dictionary! {
                "Type" => "Page",
                "Parent" => pages,
                "MediaBox" => vec![0.into(), 0.into(), width.into(), height.into()],
                "Resources" => Dictionary::new(),
                "Contents" => contents,
            }),
        );
        kids.push(page.into());
    }
    document.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => declared_pages,
        }),
    );
    let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    document.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
}

fn ordered_pdf() -> Vec<u8> {
    let mut document = Document::with_version("1.7");
    let pages = document.new_object_id();
    let mut kids = Vec::new();
    for index in 0..3 {
        let page = document.new_object_id();
        let contents = document.add_object(Stream::new(
            Dictionary::new(),
            format!("BT /F1 12 Tf 10 10 Td (PAGE_{index}) Tj ET").into_bytes(),
        ));
        document.objects.insert(
            page,
            dictionary! {
                "Type" => "Page", "Parent" => pages, "Contents" => contents,
                "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()],
                "UserUnit" => index as f32 + 1.0,
            }
            .into(),
        );
        kids.push(page.into());
    }
    document.objects.insert(
        pages,
        dictionary! {
            "Type" => "Pages", "Kids" => kids, "Count" => 3,
            "Resources" => dictionary! {
                "Font" => dictionary! {
                    "F1" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
                },
            },
        }
        .into(),
    );
    let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    document.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
}

#[test]
fn metadata_page_count_enforces_page_limit_before_rendering() {
    let limits = Limits {
        max_pages: 1,
        ..Limits::default()
    };
    let error = match parse_document(in_memory_pdf(2, 2), &limits) {
        Err(error) => error,
        Ok(_) => panic!("page limit should reject metadata count"),
    };
    assert!(matches!(
        error,
        crate::Error::LimitExceeded {
            resource: "pages",
            limit: 1,
            actual: 2,
        }
    ));
}

#[test]
fn declared_page_count_mismatch_is_rejected() {
    let error = match parse_document(in_memory_pdf(1, 2), &Limits::default()) {
        Err(error) => error,
        Ok(_) => panic!("page count mismatch should be rejected"),
    };
    assert!(
        error
            .to_string()
            .contains("renderer/source page mapping mismatch")
    );
}

#[test]
fn selected_preview_extraction_preserves_query_order_and_user_units() {
    let document = parse_document(ordered_pdf(), &Limits::default()).unwrap();
    let selected = extract_selected_pages_for_preview(&document, &[2, 0]).unwrap();
    assert_eq!(selected.page_indices, vec![2, 0]);
    assert_eq!(selected.user_units, vec![Some(3.0), Some(1.0)]);
    let extracted = Document::load_mem(&selected.bytes).unwrap();
    assert!(extracted.extract_text(&[1]).unwrap().contains("PAGE_2"));
    assert!(extracted.extract_text(&[2]).unwrap().contains("PAGE_0"));
}

#[test]
fn encrypted_metadata_maps_to_the_project_error_before_extraction() {
    let mut document = Document::load_mem(&in_memory_pdf(1, 1)).unwrap();
    document.trailer.set(
        "ID",
        vec![
            Object::String(vec![1; 16], lopdf::StringFormat::Literal),
            Object::String(vec![2; 16], lopdf::StringFormat::Literal),
        ],
    );
    let state = lopdf::EncryptionState::try_from(lopdf::EncryptionVersion::V1 {
        document: &document,
        owner_password: "owner",
        user_password: "user",
        permissions: lopdf::Permissions::default(),
    })
    .unwrap();
    document.encrypt(&state).unwrap();
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();

    let error = match parse_document(bytes, &Limits::default()) {
        Err(error) => error,
        Ok(_) => panic!("encrypted PDF should be rejected before selected extraction"),
    };
    assert!(matches!(
        error,
        crate::Error::Pdf(message) if message == "encrypted PDFs are unsupported"
    ));
}

#[test]
fn premultiplied_alpha_is_composited_over_white() {
    let image = premultiplied_rgba_over_white(1, 1, &[64, 32, 0, 128]).unwrap();
    assert_eq!(image.as_raw(), &[191, 159, 127]);
}

#[test]
fn fixture_dimensions_use_200_dpi_scale_and_rgb_byte_count() {
    let document = parse_document(
        include_bytes!("../../tests/fixtures/pdf/minimal.pdf").to_vec(),
        &Limits::default(),
    )
    .unwrap();
    let (points_width, points_height, bytes) =
        page_dimensions(&document, 0, &Limits::default()).unwrap();
    assert_eq!(
        bytes,
        (points_width * SCALE).ceil() as usize * (points_height * SCALE).ceil() as usize * 3
    );
}

#[test]
fn oversized_page_adaptively_scales_within_pixel_and_byte_budgets() {
    // A 5000x5000 pt page would be ~13900x13900 px (~580 MB RGB) at fixed 200 DPI. With a
    // 1M-pixel cap the adaptive scale must shrink it into budget instead of failing.
    let limits = Limits {
        max_page_pixels: 1_000_000,
        ..Limits::default()
    };
    let document =
        parse_document(in_memory_pdf_with_size(5000.0, 5000.0, 1, 1), &limits).expect("fixture");
    let (points_w, points_h, bytes) = page_dimensions(&document, 0, &limits).unwrap();
    assert_eq!(points_w, 5000.0);
    assert_eq!(points_h, 5000.0);
    let scale = render_scale(points_w, points_h, &limits);
    assert!(scale < SCALE, "oversized page must drop below 200 DPI");
    let width = (points_w * scale).ceil();
    let height = (points_h * scale).ceil();
    let pixels = (width as u64).saturating_mul(height as u64);
    assert!(pixels <= limits.max_page_pixels);
    assert!(bytes <= limits.max_rendered_image_bytes);
    assert_eq!(bytes, pixels.saturating_mul(3) as usize);
}

#[test]
fn oversized_page_renders_at_the_adaptive_scale_matching_page_dimensions() {
    let limits = Limits {
        max_page_pixels: 1_000_000,
        ..Limits::default()
    };
    let document =
        parse_document(in_memory_pdf_with_size(5000.0, 5000.0, 1, 1), &limits).expect("fixture");
    let (points_w, points_h, _) = page_dimensions(&document, 0, &limits).unwrap();
    let scale = render_scale(points_w, points_h, &limits);
    let page = render_page(&document, 0, &limits).unwrap();
    assert_eq!(page.size, [points_w, points_h], "size stays in PDF points");
    assert_eq!(page.scale, scale);
    assert_eq!(page.image.width(), (points_w * scale).ceil() as u32);
    assert_eq!(page.image.height(), (points_h * scale).ceil() as u32);
    assert_eq!(
        page.image.as_raw().len(),
        (points_w * scale).ceil() as usize * (points_h * scale).ceil() as usize * 3
    );
}

#[test]
fn bytes_input_keeps_its_backing_through_parsing_and_preview() {
    let input = Bytes::copy_from_slice(include_bytes!("../../tests/fixtures/pdf/minimal.pdf"));
    let pointer = input.as_ptr();
    let bytes = read_input(PdfInput::Bytes(input), &Limits::default()).unwrap();
    assert_eq!(bytes.as_ptr(), pointer);

    let document = parse_document(bytes, &Limits::default()).unwrap();
    let preview = preview::generate_until(
        document._bytes.as_ref(),
        &[PageResult {
            page_index: 0,
            page_size: [612.0, 792.0],
            blocks: Vec::new(),
        }],
        "minimal",
        &Limits::default(),
        1 << 20,
        std::time::Instant::now() + std::time::Duration::from_secs(60),
    )
    .unwrap();
    assert!(!preview.data.is_empty());
    assert_eq!(document._bytes.as_ptr(), pointer);
}

#[test]
fn aggregate_budget_rejects_an_oversized_first_page() {
    let mut oversized = vec![(4, 11), (5, 1)].into_iter().peekable();
    assert!(matches!(
        admitted_window(&mut oversized, 10),
        Err(crate::Error::LimitExceeded { actual: 11, .. })
    ));
    let mut pages = vec![(4, 5), (5, 6), (6, 1)].into_iter().peekable();
    assert_eq!(admitted_window(&mut pages, 10).unwrap(), vec![4]);
    assert_eq!(admitted_window(&mut pages, 10).unwrap(), vec![5, 6]);
}

#[tokio::test]
async fn page_render_test_hook_is_task_local_and_scope_isolated() {
    let first = Arc::new(PageRenderTestHook::new(|_| Ok(()), |_, _| {}));
    let second = Arc::new(PageRenderTestHook::new(|_| Ok(()), |_, _| {}));
    let first_ptr = Arc::as_ptr(&first) as usize;
    let second_ptr = Arc::as_ptr(&second) as usize;
    let (seen_first, seen_second) = tokio::join!(
        scope_page_render_test_hook(first, async {
            Arc::as_ptr(&page_render_test_hook().expect("first hook")) as usize
        }),
        scope_page_render_test_hook(second, async {
            Arc::as_ptr(&page_render_test_hook().expect("second hook")) as usize
        }),
    );

    assert_eq!(seen_first, first_ptr);
    assert_eq!(seen_second, second_ptr);
    assert!(page_render_test_hook().is_none());
}

#[tokio::test]
async fn page_render_test_hook_observes_actual_worker_success_once() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let hook = Arc::new(PageRenderTestHook::new(
        {
            let events = Arc::clone(&events);
            move |index| {
                events.lock().expect("events").push(("before", index, true));
                Ok(())
            }
        },
        {
            let events = Arc::clone(&events);
            move |index, result| {
                events
                    .lock()
                    .expect("events")
                    .push(("after", index, result.is_ok()));
            }
        },
    ));
    let document = parse_document(
        include_bytes!("../../tests/fixtures/pdf/minimal.pdf").to_vec(),
        &Limits::default(),
    )
    .expect("fixture");

    let rendered = scope_page_render_test_hook(
        hook,
        render_window_for_task_tolerant(
            document,
            vec![0],
            Limits::default(),
            1,
            TaskWorkLease::default(),
        ),
    )
    .await
    .expect("render")
    .0;

    assert_eq!(rendered.len(), 1);
    assert_eq!(
        *events.lock().expect("events"),
        vec![("before", 0, true), ("after", 0, true)]
    );
}

#[tokio::test]
async fn render_window_honors_more_than_three_workers_subject_to_page_count() {
    // Six pages with eight configured workers must render six-way concurrent. The old
    // `clamp(1, 3)` policy would starve the six-party gate and fail with a clear error
    // instead of a hang.
    use std::sync::{Condvar, Mutex};
    use std::time::Instant;

    let document = parse_document(in_memory_pdf(6, 6), &Limits::default()).expect("fixture");
    let gate = Arc::new((Mutex::new(0usize), Condvar::new()));
    let hook = Arc::new(PageRenderTestHook::new(
        {
            let gate = Arc::clone(&gate);
            move |_| {
                let (lock, ready) = &*gate;
                let mut count = lock.lock().expect("gate");
                *count += 1;
                if *count == 6 {
                    ready.notify_all();
                    return Ok(());
                }
                let deadline = Instant::now() + Duration::from_secs(10);
                while *count < 6 && Instant::now() < deadline {
                    let (guard, _) = ready
                        .wait_timeout(count, Duration::from_millis(100))
                        .expect("gate");
                    count = guard;
                }
                if *count >= 6 {
                    Ok(())
                } else {
                    Err(crate::Error::Pdf("render concurrency gate timeout".into()))
                }
            }
        },
        |_, _| {},
    ));
    let rendered = tokio::time::timeout(
        Duration::from_secs(30),
        scope_page_render_test_hook(
            hook,
            render_window_for_task_tolerant(
                document,
                (0..6).collect(),
                Limits::default(),
                8,
                TaskWorkLease::default(),
            ),
        ),
    )
    .await
    .expect("render timed out")
    .expect("render")
    .0;
    assert_eq!(rendered.len(), 6);
}

#[tokio::test]
async fn tolerant_render_window_skips_failed_pages_with_warnings() {
    let hook = Arc::new(PageRenderTestHook::new(
        |index| {
            if index == 1 {
                Err(crate::Error::Pdf("render page 1 injected failure".into()))
            } else {
                Ok(())
            }
        },
        |_, _| {},
    ));
    let document = parse_document(in_memory_pdf(3, 3), &Limits::default()).expect("fixture");
    let (rendered, warnings) = scope_page_render_test_hook(
        hook,
        render_window_for_task_tolerant(
            document,
            (0..3).collect(),
            Limits::default(),
            2,
            TaskWorkLease::default(),
        ),
    )
    .await
    .expect("render");
    assert_eq!(rendered.len(), 2);
    assert!(rendered.iter().all(|page| page.index != 1));
    assert_eq!(
        warnings,
        vec!["render page 1 failed: PDF error: render page 1 injected failure".to_owned()]
    );
}

#[tokio::test]
async fn injected_worker_error_reports_after_and_releases_task_lease() {
    let after = Arc::new(Mutex::new(Vec::new()));
    let hook = Arc::new(PageRenderTestHook::new(
        |_| Err(crate::Error::Pdf("injected render worker failure".into())),
        {
            let after = Arc::clone(&after);
            move |index, result| after.lock().expect("after").push((index, result.is_err()))
        },
    ));
    let document = parse_document(
        include_bytes!("../../tests/fixtures/pdf/minimal.pdf").to_vec(),
        &Limits::default(),
    )
    .expect("fixture");
    let semaphore = Arc::new(tokio::sync::Semaphore::new(1));
    let permit = Arc::clone(&semaphore)
        .acquire_owned()
        .await
        .expect("permit");

    let result = scope_page_render_test_hook(
        hook,
        render_window_for_task_tolerant(
            document,
            vec![0],
            Limits::default(),
            1,
            TaskWorkLease::from_permit(permit),
        ),
    )
    .await;

    assert!(
        matches!(result, Err(crate::Error::Pdf(message)) if message == "injected render worker failure")
    );
    assert_eq!(*after.lock().expect("after"), vec![(0, true)]);
    let _permit = tokio::time::timeout(Duration::from_secs(1), semaphore.acquire_owned())
        .await
        .expect("tracked worker lease was not released")
        .expect("semaphore closed");
}
