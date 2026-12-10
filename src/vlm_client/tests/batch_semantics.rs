use super::*;

use super::fixtures::{block, image_input, sized_image_input};
use super::support::{delete_paths_client, mock_client, mock_client_incremental, mock_state};
use super::window_support::*;

#[tokio::test]
async fn axum_stepping_finishes_layout_phase_before_flattened_extraction() {
    let state = mock_state();
    let client = mock_client(state.clone()).await;
    let output = client
        .stepping_two_step_extract(
            vec![image_input(), image_input()],
            VlmBatchPriority::All(None),
            vec![],
            None,
        )
        .await
        .unwrap();
    let phases = state.phases.lock().await.clone();
    assert_eq!(&phases[..2], ["layout", "layout"]);
    assert!(phases[2..].iter().all(|phase| phase == "extract"));
    assert_eq!(output.len(), 2);
    assert!(output.iter().all(|page| page.layout_completion.is_some()));
}

#[tokio::test]
async fn two_step_and_stepping_batch_admit_paths_before_reuse() {
    fn write_png(path: &std::path::Path) {
        let VlmImageInput::Bytes { data, .. } = sized_image_input(2, 2) else {
            unreachable!()
        };
        std::fs::write(path, data).unwrap();
    }

    let single_dir = tempfile::tempdir().unwrap();
    let single = single_dir.path().join("single.png");
    write_png(&single);
    let client = delete_paths_client(vec![single.clone()]).await;
    let output = client
        .two_step_extract(VlmImageInput::Path(single.clone()), None, vec![], None)
        .await
        .unwrap();
    assert!(!single.exists());
    assert_eq!(output.blocks[0].content.as_deref(), Some("recognized"));

    let batch_dir = tempfile::tempdir().unwrap();
    let paths = [
        batch_dir.path().join("first.png"),
        batch_dir.path().join("second.png"),
    ];
    for path in &paths {
        write_png(path);
    }
    let client = delete_paths_client(paths.to_vec()).await;
    let output = client
        .stepping_two_step_extract(
            paths.iter().cloned().map(VlmImageInput::Path).collect(),
            VlmBatchPriority::All(None),
            vec![],
            None,
        )
        .await
        .unwrap();
    assert!(paths.iter().all(|path| !path.exists()));
    assert_eq!(output.len(), 2);
    assert!(
        output
            .iter()
            .all(|page| page.blocks[0].content.as_deref() == Some("recognized"))
    );
}

#[tokio::test]
async fn concurrent_two_step_uses_configured_semaphore_and_keeps_order() {
    let state = window_state();
    let client = window_client_incremental(state.clone()).await;
    let task = tokio::spawn(async move {
        client
            .concurrent_two_step_extract(
                vec![image_input(), image_input(), image_input()],
                VlmBatchPriority::All(None),
                vec![],
                None,
            )
            .await
    });
    timeout(Duration::from_secs(5), state.first_two.wait())
        .await
        .unwrap();
    assert_eq!(state.peak.load(Ordering::SeqCst), 2);
    assert_eq!(state.layouts.load(Ordering::SeqCst), 2);
    state.release.notify_waiters();
    let output = timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(state.peak.load(Ordering::SeqCst), 2);
    // Incremental priorities admit pages as Some(0), Some(1), Some(2).
    assert_eq!(
        output
            .iter()
            .map(|page| page.blocks[0].bbox.left)
            .collect::<Vec<_>>(),
        vec![0.0, 0.001, 0.002]
    );
}

#[tokio::test]
async fn axum_aio_batch_content_uses_caller_semaphore_and_keeps_order() {
    let state = mock_state();
    let client = mock_client(state.clone()).await;
    let semaphore = Arc::new(tokio::sync::Semaphore::new(1));
    let output = client
        .aio_batch_content_extract(
            vec![image_input(), image_input()],
            vec!["text".into(), "text".into()],
            VlmBatchPriority::All(None),
            Some(semaphore),
        )
        .await
        .unwrap();
    assert_eq!(state.peak.load(Ordering::SeqCst), 1);
    assert_eq!(
        output,
        vec![Some("recognized".into()), Some("recognized".into())]
    );
}

#[tokio::test]
async fn axum_aio_batch_layout_uses_caller_semaphore_and_keeps_order() {
    let state = mock_state();
    let client = mock_client_incremental(state.clone()).await;
    let output = client
        .aio_batch_layout_detect(
            vec![image_input(), image_input(), image_input()],
            VlmBatchPriority::All(None),
            Some(Arc::new(tokio::sync::Semaphore::new(1))),
        )
        .await
        .unwrap();
    assert_eq!(state.peak.load(Ordering::SeqCst), 1);
    // Incremental priorities admit pages as Some(0), Some(1), Some(2).
    assert_eq!(
        output
            .iter()
            .map(|page| page.blocks[0].bbox.left)
            .collect::<Vec<_>>(),
        vec![0.0, 0.001, 0.002]
    );
}

#[tokio::test]
async fn axum_batch_layout_uses_configured_shared_semaphore() {
    let state = window_state();
    let client = window_client_incremental(state.clone()).await;
    let task = tokio::spawn(async move {
        client
            .batch_layout_detect(
                vec![image_input(), image_input(), image_input()],
                VlmBatchPriority::All(None),
            )
            .await
    });
    timeout(Duration::from_secs(5), state.first_two.wait())
        .await
        .unwrap();
    assert_eq!(state.peak.load(Ordering::SeqCst), 2);
    state.release.notify_waiters();
    let output = timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        output
            .iter()
            .map(|page| page.blocks[0].bbox.left)
            .collect::<Vec<_>>(),
        vec![0.0, 0.001, 0.002]
    );
}

#[tokio::test]
async fn http_batch_uses_permits_released_after_creation_and_keeps_order() {
    let state = window_state();
    let client = window_client(state.clone()).await;
    let held = client
        .layout_semaphore
        .clone()
        .acquire_owned()
        .await
        .unwrap();
    let requests = [30, 10, 20]
        .into_iter()
        .map(|priority| {
            client.request(
                image_input(),
                "Layout Detection".into(),
                None,
                Some(priority),
            )
        })
        .collect();
    let backend = client.backend.clone();
    let semaphore = client.layout_semaphore.clone();
    let task =
        tokio::spawn(async move { backend.aio_batch_predict(requests, Some(semaphore)).await });
    timeout(Duration::from_secs(2), async {
        while state.layouts.load(Ordering::SeqCst) != 1 {
            sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    drop(held);
    timeout(Duration::from_secs(2), state.first_two.wait())
        .await
        .unwrap();
    state.release.notify_waiters();
    let output = timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(output[0].contains(">30 0 31 "));
    assert!(output[1].contains(">10 0 11 "));
    assert!(output[2].contains(">20 0 21 "));
}

#[tokio::test]
async fn axum_default_aio_layout_and_content_batches_share_configured_semaphore_and_order() {
    let state = mock_state();
    let client = mock_client_incremental(state.clone()).await;
    let (layouts, content) = tokio::join!(
        client.aio_batch_layout_detect(
            vec![image_input(), image_input(), image_input()],
            VlmBatchPriority::All(None),
            None,
        ),
        client.aio_batch_content_extract(
            vec![image_input(), image_input(), image_input()],
            vec!["text".into(), "text".into(), "text".into()],
            VlmBatchPriority::All(None),
            None,
        ),
    );
    assert!(state.peak.load(Ordering::SeqCst) <= 2);
    // Incremental priorities admit pages as Some(0), Some(1), Some(2).
    assert_eq!(
        layouts
            .unwrap()
            .iter()
            .map(|page| page.blocks[0].bbox.left)
            .collect::<Vec<_>>(),
        vec![0.0, 0.001, 0.002]
    );
    assert_eq!(
        content.unwrap(),
        vec![
            Some("recognized-0".into()),
            Some("recognized-1".into()),
            Some("recognized-2".into()),
        ]
    );
}

#[tokio::test]
async fn single_semantic_operations_share_the_configured_semaphore() {
    let state = mock_state();
    let client = mock_client(state.clone()).await;
    let (layout, content, two_step, external, aio_layout, aio_content, aio_external) = tokio::join!(
        client.layout_detect(image_input(), None),
        client.content_extract(image_input(), BlockKind::TEXT.into(), None),
        client.two_step_extract(image_input(), None, vec![], None),
        client.extract_with_layout(
            image_input(),
            vec![block(BlockKind::TEXT)],
            None,
            vec![],
            None,
        ),
        client.aio_layout_detect(image_input(), None, None),
        client.aio_content_extract(image_input(), BlockKind::TEXT.into(), None, None),
        client.aio_extract_with_layout(
            image_input(),
            vec![block(BlockKind::TEXT)],
            None,
            None,
            vec![],
            None,
        ),
    );
    assert!(state.peak.load(Ordering::SeqCst) <= 2);
    assert!(!layout.unwrap().blocks.is_empty());
    assert_eq!(content.unwrap(), Some("recognized".into()));
    assert!(!two_step.unwrap().blocks.is_empty());
    assert_eq!(
        external.unwrap().blocks[0].content.as_deref(),
        Some("recognized")
    );
    assert!(!aio_layout.unwrap().blocks.is_empty());
    assert_eq!(aio_content.unwrap(), Some("recognized".into()));
    assert_eq!(
        aio_external.unwrap().blocks[0].content.as_deref(),
        Some("recognized")
    );
}

#[tokio::test]
async fn axum_caller_layout_image_analysis_false_suppresses_visuals() {
    let state = mock_state();
    let client = mock_client(state.clone()).await;
    let output = client
        .extract_with_layout(
            image_input(),
            vec![block(BlockKind::IMAGE)],
            None,
            vec![],
            Some(false),
        )
        .await
        .unwrap();
    assert_eq!(state.requests.load(Ordering::SeqCst), 0);
    assert_eq!(output.blocks[0].block_type, BlockKind::IMAGE);
    assert!(output.blocks[0].content.is_none());
}

#[tokio::test]
async fn batch_extract_with_layout_keeps_item_and_priority_order() {
    let state = mock_state();
    let client = mock_client_incremental(state.clone()).await;
    let output = client
        .batch_extract_with_layout(
            vec![image_input(), image_input()],
            vec![vec![block(BlockKind::TEXT)], vec![block(BlockKind::TEXT)]],
            VlmBatchPriority::All(None),
            vec![],
            None,
        )
        .await
        .unwrap();
    assert_eq!(state.requests.load(Ordering::SeqCst), 2);
    assert_eq!(output[0].blocks[0].content.as_deref(), Some("recognized-0"));
    assert_eq!(output[1].blocks[0].content.as_deref(), Some("recognized-1"));
}

#[tokio::test]
async fn axum_external_layout_preserves_caller_underscore_metadata() {
    let state = mock_state();
    let client = mock_client(state).await;
    let mut layout = block(BlockKind::TEXT);
    layout.metadata.insert("_caller_key".into(), json!("kept"));
    layout.metadata.insert(POST_PROCESS_ORDER.into(), json!(42));
    let output = client
        .extract_with_layout(image_input(), vec![layout], None, vec![], None)
        .await
        .unwrap();
    assert_eq!(output.blocks[0].metadata["_caller_key"], "kept");
    assert_eq!(output.blocks[0].metadata[POST_PROCESS_ORDER], 42);
    assert_eq!(output.blocks[0].content.as_deref(), Some("recognized"));
}
