use super::*;

use super::window_support::*;

#[tokio::test]
async fn snapshot_window_degrades_layout_bytes_over_encoded_request_cap() {
    let state = window_state();
    state.layouts.store(2, Ordering::SeqCst); // no admission hold in this degrade test
    let client = window_client_with_layout(state.clone(), (256, 256)).await;
    let image = Arc::new(RgbImage::new(256, 256));
    let layout_bytes = client
        .preprocessor
        .prepare_rgb_for_layout_capped(&image, u64::MAX)
        .unwrap()
        .image
        .data
        .len();
    let pages = client
        .official_two_step_snapshot_window(
            vec![image],
            false,
            true,
            true,
            4,
            2,
            2,
            layout_bytes - 1, // layout request alone exceeds the cap
            layout_bytes - 1,
            1 << 20,
            1 << 20,
            Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    let (snapshot, _, _, _, warnings) = &pages[0];
    assert!(snapshot.is_empty());
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("continuing with an empty layout")),
        "{warnings:?}"
    );
}

#[tokio::test]
async fn snapshot_window_degrades_layout_block_cap_overflow() {
    let state = window_state();
    state.layouts.store(2, Ordering::SeqCst);
    let client = window_client(state.clone()).await;
    let image = Arc::new(RgbImage::new(8, 8));
    let pages = client
        .official_two_step_snapshot_window(
            vec![image],
            false,
            true,
            true,
            0, // below the single block the mock layout returns
            2,
            2,
            1 << 20,
            1 << 20,
            1 << 20,
            1 << 20,
            Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    let (snapshot, _, _, _, warnings) = &pages[0];
    assert!(snapshot.is_empty());
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("continuing with an empty layout")),
        "{warnings:?}"
    );
}

#[tokio::test]
async fn snapshot_window_truncates_semantic_requests_over_cap() {
    let state = window_state();
    state.layouts.store(2, Ordering::SeqCst);
    let client = window_client(state.clone()).await;
    let image = Arc::new(RgbImage::new(8, 8));
    let pages = client
        .official_two_step_snapshot_window(
            vec![image],
            false,
            true,
            true,
            4,
            0, // drop all semantic candidates
            2,
            1 << 20,
            1 << 20,
            1 << 20,
            1 << 20,
            Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    let (snapshot, _, _, _, warnings) = &pages[0];
    assert_eq!(snapshot.len(), 1); // the layout block survives
    assert!(snapshot[0].content.is_none());
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("semantic requests exceed the per-page cap")),
        "{warnings:?}"
    );
}

#[tokio::test]
async fn snapshot_window_skips_semantic_request_encoded_over_cap() {
    let state = window_state();
    state.layouts.store(2, Ordering::SeqCst);
    // A tiny layout image keeps the layout bytes small while the semantic crop (taken from
    // the original, larger page image) encodes well above that size.
    let client = window_client_with_layout(state.clone(), (11, 10)).await;
    // Low-amplitude noise keeps the downscaled layout image (and thus the mock's bbox
    // anchor pixel) near black, while the full-size page crops encode much larger.
    let image = Arc::new(RgbImage::from_fn(600, 600, |x, y| {
        image::Rgb([
            ((x * 31 + y * 17) % 4) as u8,
            ((x * 17 + y * 31) % 4) as u8,
            ((x + y) % 4) as u8,
        ])
    }));
    let tiny_layout = client
        .preprocessor
        .prepare_rgb_for_layout_capped(&image, u64::MAX)
        .unwrap()
        .image
        .data
        .len();
    let pages = client
        .official_two_step_snapshot_window(
            vec![image],
            false,
            true,
            true,
            4,
            2,
            2,
            tiny_layout, // layout passes exactly; the semantic crop overflows it
            1 << 20,
            1 << 20,
            1 << 20,
            Instant::now() + Duration::from_secs(5),
        )
        .await
        .unwrap();
    let (snapshot, _, _, _, warnings) = &pages[0];
    assert_eq!(snapshot.len(), 1);
    assert_eq!(snapshot[0].content.as_deref(), Some(""));
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("exceed the per-request cap")),
        "{warnings:?}"
    );
}
