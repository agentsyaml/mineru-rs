use super::*;

#[tokio::test]
async fn expired_deadline_rejects_work_without_waiting() {
    let deadline = RouteDeadline(
        Instant::now()
            .checked_sub(Duration::from_secs(1))
            .expect("one second is representable"),
    );
    assert!(matches!(
        deadline
            .future(std::future::pending::<crate::VlmResult<()>>())
            .await,
        Err(crate::VlmError::Timeout { .. })
    ));
}

#[test]
fn deadline_construction_uses_checked_add() {
    assert!(RouteDeadline::new(Duration::MAX).is_err());
}

#[tokio::test]
async fn render_timeout_is_specific_and_never_extends_the_route_deadline() {
    let deadline = RouteDeadline::new(Duration::from_secs(1)).expect("deadline");
    assert!(matches!(
        render_with_timeout(
            deadline,
            Duration::from_millis(1),
            std::future::pending::<crate::VlmResult<()>>(),
        )
        .await,
        Err(crate::VlmError::Timeout {
            operation: "PDF rendering"
        })
    ));
    let expired = RouteDeadline(
        Instant::now()
            .checked_sub(Duration::from_secs(1))
            .expect("representable"),
    );
    assert!(matches!(
        render_with_timeout(
            expired,
            Duration::MAX,
            std::future::pending::<crate::VlmResult<()>>(),
        )
        .await,
        Err(crate::VlmError::Timeout {
            operation: "official PDF"
        })
    ));
}

#[test]
fn timed_out_queued_blocking_job_is_aborted() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .max_blocking_threads(1)
        .build()
        .expect("runtime");
    let (release, held) = mpsc::channel();
    let ran = Arc::new(AtomicBool::new(false));
    runtime.block_on(async {
        tokio::task::spawn_blocking(move || held.recv().expect("release worker"));
        tokio::time::sleep(Duration::from_millis(10)).await;
        let deadline = RouteDeadline::new(Duration::from_millis(10)).expect("deadline");
        let task_work_lease = crate::TaskWorkLease::default();
        let job_ran = Arc::clone(&ran);
        assert!(matches!(
            deadline
                .blocking(&task_work_lease, move || job_ran
                    .store(true, Ordering::SeqCst))
                .await,
            Err(crate::VlmError::Timeout { .. })
        ));
    });
    release.send(()).expect("release worker");
    std::thread::sleep(Duration::from_millis(20));
    assert!(!ran.load(Ordering::SeqCst));
}

#[test]
fn timed_out_queued_stage_owner_detaches_cleanup() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .max_blocking_threads(1)
        .build()
        .expect("runtime");
    let root = tempfile::tempdir().expect("root");
    let stage = OfficialOutputStage::begin(
        root.path(),
        "document",
        crate::official_output::OfficialOutputTarget::Vlm,
        u64::MAX,
        u64::MAX,
        None,
    )
    .expect("stage");
    let (release, held) = mpsc::channel();
    runtime.block_on(async {
        tokio::task::spawn_blocking(move || held.recv().expect("release worker"));
        tokio::time::sleep(Duration::from_millis(10)).await;
        let started = Instant::now();
        let task_work_lease = crate::TaskWorkLease::default();
        assert!(matches!(
            RouteDeadline::new(Duration::from_millis(10))
                .expect("deadline")
                .blocking(&task_work_lease, move || drop(stage))
                .await,
            Err(crate::VlmError::Timeout { .. })
        ));
        assert!(started.elapsed() < Duration::from_secs(1));
    });
    release.send(()).expect("release worker");
    std::thread::spawn({
        let root = root.path().join("document");
        move || {
            let deadline = Instant::now() + Duration::from_secs(1);
            while std::fs::read_dir(&root)
                .expect("document root")
                .any(|entry| {
                    entry
                        .expect("entry")
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".vlm-staging-parent-")
                })
            {
                assert!(Instant::now() < deadline, "stage cleanup timed out");
                std::thread::yield_now();
            }
        }
    })
    .join()
    .expect("cleanup waiter");
}

#[test]
fn expired_admitted_commit_detaches_cleanup_without_waiting() {
    let root = tempfile::tempdir().expect("root");
    let stage = OfficialOutputStage::begin(
        root.path(),
        "document",
        crate::official_output::OfficialOutputTarget::Vlm,
        u64::MAX,
        u64::MAX,
        None,
    )
    .expect("stage");
    let (permit, receiver) = mpsc::sync_channel(1);
    permit.send(()).expect("permit");
    let expired = RouteDeadline(
        Instant::now()
            .checked_sub(Duration::from_secs(1))
            .expect("representable"),
    );
    let started = Instant::now();
    assert!(matches!(
        admitted_commit(stage, receiver, expired),
        Err(crate::VlmError::Timeout { .. })
    ));
    assert!(started.elapsed() < Duration::from_secs(1));
    let document = root.path().join("document");
    for _ in 0..100 {
        if !std::fs::read_dir(&document)
            .expect("document root")
            .any(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".vlm-staging-parent-")
            })
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("detached cleanup did not finish within one second");
}
