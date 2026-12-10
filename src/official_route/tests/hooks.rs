use super::*;

#[tokio::test]
async fn render_test_hook_is_task_local_and_scope_isolated() {
    let first = render_test_hook(|_| Box::pin(async { Ok(()) }), |_, _| {}, |_| {});
    let second = render_test_hook(|_| Box::pin(async { Ok(()) }), |_, _| {}, |_| {});
    let first_ptr = Arc::as_ptr(&first) as usize;
    let second_ptr = Arc::as_ptr(&second) as usize;
    let (seen_first, seen_second) = tokio::join!(
        scope_window_render_test_hook(first, async {
            Arc::as_ptr(&window_render_test_hook().expect("first hook")) as usize
        }),
        scope_window_render_test_hook(second, async {
            Arc::as_ptr(&window_render_test_hook().expect("second hook")) as usize
        }),
    );

    assert_eq!(seen_first, first_ptr);
    assert_eq!(seen_second, second_ptr);
    assert!(window_render_test_hook().is_none());
}

#[tokio::test]
async fn render_test_hook_reports_start_completion_and_actual_rgb_bytes_once() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let hook = render_test_hook(
        {
            let events = Arc::clone(&events);
            move |info| {
                events.lock().expect("events").push(("before", info, 0));
                Box::pin(async { Ok(()) })
            }
        },
        {
            let events = Arc::clone(&events);
            move |info, bytes| events.lock().expect("events").push(("after", info, bytes))
        },
        |_| panic!("completed render must not report drop"),
    );
    let info = RenderTestInfo {
        role: RenderRole::Prefetch,
        indexes: vec![3, 4],
        planned_bytes: 17,
    };

    let value = observe_route_render(Some(hook), info.clone(), async { Ok(7usize) }, |value| {
        Ok(*value * 3)
    })
    .await
    .expect("render observation");

    assert_eq!(value, 7);
    assert_eq!(
        *events.lock().expect("events"),
        vec![("before", info.clone(), 0), ("after", info, 21)]
    );
}

#[tokio::test]
async fn dropped_controlled_render_reports_drop_without_completion() {
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let started_tx = Arc::new(Mutex::new(Some(started_tx)));
    let drops = Arc::new(Mutex::new(Vec::new()));
    let after = Arc::new(AtomicBool::new(false));
    let hook = render_test_hook(
        {
            let started_tx = Arc::clone(&started_tx);
            move |_| {
                if let Some(started_tx) = started_tx.lock().expect("start sender").take() {
                    let _ = started_tx.send(());
                }
                Box::pin(std::future::pending())
            }
        },
        {
            let after = Arc::clone(&after);
            move |_, _| after.store(true, Ordering::SeqCst)
        },
        {
            let drops = Arc::clone(&drops);
            move |info| drops.lock().expect("drops").push(info)
        },
    );
    let info = RenderTestInfo {
        role: RenderRole::Current,
        indexes: vec![8],
        planned_bytes: 9,
    };
    let task = tokio::spawn(observe_route_render(
        Some(hook),
        info.clone(),
        async { Ok(()) },
        |_| Ok(0),
    ));

    started_rx.await.expect("before started");
    task.abort();
    let _ = task.await;
    assert_eq!(*drops.lock().expect("drops"), vec![info]);
    assert!(!after.load(Ordering::SeqCst));
}
