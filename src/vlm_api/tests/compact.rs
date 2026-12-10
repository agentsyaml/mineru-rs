use super::fixtures::effective;
use super::fixtures::far_deadline;
use super::fixtures::nested_fixture;
use super::*;

#[test]
pub(crate) fn compact_pdf_preserves_nested_inheritance_and_renderer_compatibility() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.pdf");
    let output = dir.path().join("out.pdf");
    std::fs::write(&input, nested_fixture()).unwrap();
    compact_pdf(&input, &output, 1, 99_999, 64 * 1024, far_deadline()).unwrap();
    let doc = lopdf::Document::load(&output).unwrap();
    assert_eq!(doc.get_pages().keys().copied().collect::<Vec<_>>(), [1, 2]);
    let pages: Vec<_> = doc.get_pages().into_values().collect();
    assert_eq!(pages.len(), 2);
    for (index, page) in pages.into_iter().enumerate() {
        assert_eq!(
            effective(&doc, page, b"MediaBox").as_array().unwrap(),
            &vec![0.into(), 0.into(), 200.into(), 300.into()]
        );
        assert_eq!(
            effective(&doc, page, b"CropBox").as_array().unwrap(),
            &vec![10.into(), 20.into(), 110.into(), 220.into()]
        );
        assert_eq!(effective(&doc, page, b"Rotate").as_i64().unwrap(), 90);
        assert!(matches!(
            effective(&doc, page, b"Resources"),
            Object::Reference(_) | Object::Dictionary(_)
        ));
        let contents = doc
            .get_object(
                doc.get_object(page)
                    .unwrap()
                    .as_dict()
                    .unwrap()
                    .get(b"Contents")
                    .unwrap()
                    .as_reference()
                    .unwrap(),
            )
            .unwrap()
            .as_stream()
            .unwrap()
            .content
            .clone();
        let marker: &[u8] = [b"SELECTED_GREEN".as_slice(), b"SELECTED_BLUE".as_slice()][index];
        assert!(contents.windows(marker.len()).any(|x| x == marker));
    }
    let bytes = std::fs::read(&output).unwrap();
    assert!(
        !bytes
            .windows(b"UNIQUE_DELETED".len())
            .any(|x| x == b"UNIQUE_DELETED")
    );
    assert!(
        bytes
            .windows(b"SELECTED_GREEN".len())
            .any(|x| x == b"SELECTED_GREEN")
    );
    assert!(
        bytes
            .windows(b"SELECTED_BLUE".len())
            .any(|x| x == b"SELECTED_BLUE")
    );
    let parsed = crate::pdf::parse_document(bytes, &crate::Limits::default()).unwrap();
    for index in 0..2 {
        let rendered =
            crate::pdf::render_page_safe(&parsed, index, &crate::Limits::default()).unwrap();
        assert_eq!(rendered.index, index);
        assert_eq!(rendered.size, [200.0, 100.0]);
    }
    assert!(compact_pdf(&input, &output, 0, 99_999, 64 * 1024, far_deadline()).is_ok());
    assert!(compact_pdf(&input, &output, 0, u64::MAX, 64 * 1024, far_deadline()).is_ok());
    assert!(compact_pdf(&input, &output, 3, 3, 64 * 1024, far_deadline()).is_err());
    assert!(compact_pdf(&input, &output, 2, 1, 64 * 1024, far_deadline()).is_err());
}

#[test]
pub(crate) fn compact_pdf_cap_is_exact_and_failure_is_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.pdf");
    let probe = dir.path().join("probe.pdf");
    std::fs::write(&input, nested_fixture()).unwrap();
    compact_pdf(&input, &probe, 1, 99_999, 64 * 1024, far_deadline()).unwrap();
    let cap = usize::try_from(std::fs::metadata(&input).unwrap().len()).unwrap();

    let exact = dir.path().join("exact.pdf");
    compact_pdf(&input, &exact, 1, 99_999, cap, far_deadline()).unwrap();
    assert!(usize::try_from(std::fs::metadata(&exact).unwrap().len()).unwrap() <= cap);

    let failure = dir.path().join("failure.pdf");
    let partial = failure.with_extension("pdf.partial");
    std::fs::write(&failure, b"sentinel").unwrap();
    std::fs::write(&partial, b"stale partial").unwrap();
    assert!(
        compact_pdf(
            &input,
            &failure,
            1,
            99_999,
            cap.checked_sub(1).unwrap(),
            far_deadline()
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&failure).unwrap(), b"sentinel");
    assert!(!partial.exists());
}

#[test]
pub(crate) fn compact_pdf_rejects_sparse_source_above_cap_before_lopdf() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("oversize.pdf");
    let output = dir.path().join("selected.pdf");
    std::fs::File::create(&input).unwrap().set_len(9).unwrap();
    let error = compact_pdf(&input, &output, 0, 0, 8, far_deadline()).unwrap_err();
    assert!(error.to_string().contains("PDF exceeds size limit"));
    assert!(!output.exists() && !output.with_extension("pdf.partial").exists());
}

#[test]
pub(crate) fn compact_pdf_rejects_oversized_object_stream_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("bomb.pdf");
    let output = dir.path().join("selected.pdf");
    let mut document = lopdf::Document::load_mem(&nested_fixture()).unwrap();
    let stream = document.add_object(Object::String(
        vec![b' '; 64 * 1024],
        lopdf::StringFormat::Literal,
    ));
    let root = document
        .trailer
        .get(b"Root")
        .unwrap()
        .as_reference()
        .unwrap();
    document
        .get_object_mut(root)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Extra", stream);
    let mut bytes = Vec::new();
    document.save_modern(&mut bytes).unwrap();
    assert!(bytes.len() < 8 * 1024);
    std::fs::write(&input, bytes).unwrap();
    std::fs::write(&output, b"sentinel").unwrap();
    assert!(compact_pdf(&input, &output, 0, 99_999, 8 * 1024, far_deadline()).is_err());
    assert_eq!(std::fs::read(&output).unwrap(), b"sentinel");
    assert!(!output.with_extension("pdf.partial").exists());
}

#[test]
pub(crate) fn compact_deadline_failure_is_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.pdf");
    let output = dir.path().join("out.pdf");
    let partial = output.with_extension("pdf.partial");
    std::fs::write(&input, nested_fixture()).unwrap();
    std::fs::write(&output, b"sentinel").unwrap();
    assert!(compact_pdf(&input, &output, 0, 99_999, 64 * 1024, Instant::now()).is_err());
    assert_eq!(std::fs::read(&output).unwrap(), b"sentinel");
    assert!(!partial.exists());
    compact_pdf(&input, &output, 0, 99_999, 64 * 1024, far_deadline()).unwrap();
    assert_eq!(lopdf::Document::load(&output).unwrap().get_pages().len(), 3);
}

pub(crate) async fn terminal(slot: Arc<Semaphore>, age: Duration) -> Arc<Record> {
    let root = tempfile::tempdir().unwrap();
    let record = Arc::new(Record {
        sequence: 0,
        base_url: "http://127.0.0.1:1".into(),
        input: JobInput {
            upload: root.path().join("upload.pdf"),
            canonical_filename: "out.pdf".into(),
            stem: "out".into(),
            kind: DocumentKind::Pdf,
            options: Submit::default(),
            _slot: slot.acquire_owned().await.unwrap(),
            deadline: far_deadline(),
            root,
        },
        state: Mutex::new(TaskState::Pending),
        created_at: timestamp(),
    });
    *record_state(&record) = TaskState::Completed {
        result: ResultFile {
            path: record.input.root.path().join("result.zip"),
            content_type: "application/zip",
            keepalive: None,
        },
        started_at: timestamp(),
        completed_at: timestamp(),
        terminal_at: Instant::now() - age,
    };
    record
}

#[tokio::test]
pub(crate) async fn cleanup_drops_expired_map_owner_but_not_stream_owner() {
    let slots = Arc::new(Semaphore::new(1));
    let record = terminal(slots.clone(), Duration::from_secs(2)).await;
    let root = record.input.root.path().to_owned();
    let records = Arc::new(Mutex::new(HashMap::from([("old".into(), record.clone())])));
    cleanup_records(&records, Duration::from_secs(1));
    assert!(records.lock().unwrap().is_empty());
    assert!(root.exists());
    assert!(slots.try_acquire().is_err());
    drop(record);
    assert!(slots.try_acquire().is_ok());
}

#[tokio::test]
pub(crate) async fn pressure_eviction_continues_past_held_terminal_records() {
    let slots = Arc::new(Semaphore::new(2));
    let held = terminal(slots.clone(), Duration::from_secs(2)).await;
    let free = terminal(slots.clone(), Duration::from_secs(1)).await;
    let app = App {
        public_listener: false,
        allow_public_http_client: false,
        records: Arc::new(Mutex::new(HashMap::from([
            ("held".into(), held.clone()),
            ("free".into(), free),
        ]))),
        slots: slots.clone(),
        gate: Arc::new(Semaphore::new(1)),
        ids: Arc::new(AtomicU64::new(1)),
        output_root: tempfile::tempdir().unwrap().keep(),
        route: OfficialPdfOptions::default(),
        env_formula: None,
        env_table: None,
        env_image_analysis: None,
        official_page_concurrency: 4,
        concurrency_model: ConcurrencyModel::Classic,
        concurrency: 1,
        retention: RETENTION,
        cleanup_interval: CLEANUP_INTERVAL,
        workers: Arc::new(Mutex::new(Some(WorkerRegistry::new()))),
        office_workers: OfficeWorkers::new().unwrap(),
        raster_workers: RasterWorkers::default(),
        events: None,
        server_zip_cap: crate::DocumentLimitPolicy::defaults().server_zip_bytes,
        totals: crate::document_limits::OfficialDocumentTotals::from_options(
            &OfficialPdfOptions::default(),
        ),
        limits: RequestLimits {
            body: BODY_CAP,
            file: FILE_CAP,
            text: TEXT_CAP,
            text_total: TEXT_TOTAL_CAP,
            fields: 32,
        },
        record_cap: 32,
        ooxml: crate::command::service::OoxmlLimits::default_resolved(),
        vlm_text_before_image: false,
        vlm_allow_truncated_content: false,
        vlm_allow_remote_images: false,
        vlm_allow_private_remote_images: false,
        http_config: VlmHttpConfig::default(),
        temperature_retry: false,
        test_http: None,
    };
    let permit = reserve(&app);
    assert!(permit.is_some());
    drop(permit);
    assert!(app.records.lock().unwrap().is_empty());
    assert!(slots.try_acquire().is_ok());
    drop(held);
}

#[test]
pub(crate) fn operator_pins_override_per_request_form_fields() {
    // A request field that says `true` is overridden by an operator `false` pin for
    // formula, table, and image analysis alike.
    let mut options = OfficialPdfOptions::default();
    options.formula_enable = true;
    options.table_enable = true;
    options.image_analysis = true;
    apply_operator_pins(&mut options, Some(false), Some(false), Some(false));
    assert!(!options.formula_enable && !options.table_enable && !options.image_analysis);

    // No pin leaves the request field in control.
    let mut options = OfficialPdfOptions::default();
    options.formula_enable = false;
    options.table_enable = false;
    options.image_analysis = false;
    apply_operator_pins(&mut options, None, None, None);
    assert!(!options.formula_enable && !options.table_enable && !options.image_analysis);

    // A true pin forces true even when the request field says false.
    let mut options = OfficialPdfOptions::default();
    options.image_analysis = false;
    apply_operator_pins(&mut options, None, None, Some(true));
    assert!(options.image_analysis);
}

#[tokio::test]
pub(crate) async fn worker_registry_drain_waits_without_aborting() {
    let (started, release) = (
        Arc::new(tokio::sync::Notify::new()),
        Arc::new(tokio::sync::Notify::new()),
    );
    let mut workers = WorkerRegistry::new();
    let wait = release.clone();
    let signal = started.clone();
    workers.tasks.spawn(async move {
        signal.notify_one();
        wait.notified().await;
    });
    started.notified().await;
    assert!(
        tokio::time::timeout(Duration::from_millis(10), workers.tasks.join_next_with_id())
            .await
            .is_err()
    );
    release.notify_one();
    assert!(workers.tasks.join_next_with_id().await.unwrap().is_ok());
}
