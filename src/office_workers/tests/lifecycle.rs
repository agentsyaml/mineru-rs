use super::super::bounded::managed_timeout;
use super::super::probe::INPUT_CAP;
use super::super::{OfficeConvertError, OfficeWorkers};
use super::{convert, workers};
use std::{path::PathBuf, sync::atomic::Ordering, time::Duration};

#[tokio::test]
async fn deadline_and_caller_abort_are_reaped_by_drain() {
    let w = workers();
    let start = tokio::time::Instant::now();
    assert!(
        w.convert("hang", vec![1], Duration::from_millis(100))
            .await
            .is_err()
    );
    assert!(start.elapsed() < Duration::from_secs(2));
    let task = tokio::spawn({
        let w = w.clone();
        async move { convert(&w, "hang").await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    task.abort();
    w.drain().await;
    assert!(w.probe.waited.load(Ordering::Relaxed) >= 2);
}

#[tokio::test]
async fn child_exit_does_not_complete_hung_pipe() {
    let w = workers();
    let start = tokio::time::Instant::now();
    let error = w
        .convert("child_exit_pipe_hang", vec![], Duration::from_millis(100))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("timed out"));
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn pipe_failure_has_bounded_cleanup() {
    let w = workers();
    let start = tokio::time::Instant::now();
    let error = w
        .convert("pipe_failure", vec![], Duration::from_secs(5))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("pipe failure"));
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn inner_wait_error_detaches_without_replacing_pipe_failure() {
    let w = workers();
    let error = w
        .convert("reap_wait_error", vec![], Duration::from_secs(5))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("pipe failure"));
    tokio::time::timeout(Duration::from_secs(1), w.drain())
        .await
        .expect("drain must not own the best-effort reaper");
    assert_eq!(w.probe.detached.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn normal_completion_waits_for_every_pipe() {
    let w = workers();
    let start = tokio::time::Instant::now();
    w.convert(
        "normal_completion_delayed_pipe",
        vec![],
        Duration::from_secs(5),
    )
    .await
    .unwrap();
    assert!(start.elapsed() >= Duration::from_millis(100));
    assert_eq!(w.probe.stdin.load(Ordering::Relaxed), 1);
    assert_eq!(w.probe.stdout.load(Ordering::Relaxed), 1);
    assert_eq!(w.probe.stderr.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn deadline_and_cancellation_cannot_block_drain_on_reap() {
    let w = workers();
    assert!(
        w.convert("reap_timeout", vec![], Duration::from_millis(50))
            .await
            .is_err()
    );

    let task = tokio::spawn({
        let w = w.clone();
        async move {
            w.convert("reap_timeout", vec![], Duration::from_secs(5))
                .await
        }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    task.abort();
    tokio::time::timeout(Duration::from_secs(1), w.drain())
        .await
        .expect("drain must not wait for detached reapers");
}

#[tokio::test]
async fn output_cap_kills_without_waiting_for_deadline() {
    let w = workers();
    let start = tokio::time::Instant::now();
    assert!(
        w.convert("largeout", vec![], Duration::from_secs(10))
            .await
            .is_err()
    );
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[tokio::test]
async fn rejects_invalid_requests_and_drain_race() {
    let w = workers();
    assert!(
        w.convert("ok", vec![0; INPUT_CAP + 1], Duration::from_secs(1))
            .await
            .is_err()
    );
    assert!(w.convert("ok", vec![], Duration::ZERO).await.is_err());
    let unavailable = OfficeWorkers::with_executable(PathBuf::from("definitely-not-an-executable"));
    assert!(convert(&unavailable, "ok").await.is_err());
    w.drain().await;
    assert!(matches!(
        convert(&w, "ok").await,
        Err(OfficeConvertError::Draining)
    ));
}

#[tokio::test]
async fn input_limit_error_names_the_raise_knob() {
    let mut w = workers();
    w.limits.input_bytes = 16;
    let error = w
        .convert("ok", vec![0; 17], Duration::from_secs(1))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("input too large"));
    assert!(error.contains("--office-input-bytes") && error.contains("MINERU_OFFICE_INPUT_BYTES"));
}

#[tokio::test]
async fn early_pipe_completion_does_not_panic_and_completed_owner_is_reaped() {
    let w = workers();
    convert(&w, "early").await.unwrap();
    convert(&w, "ok").await.unwrap();
    w.drain().await;
}

#[tokio::test]
async fn abort_after_activity_reaps_everything_once() {
    let mut w = workers();
    let ready = tempfile::NamedTempFile::new().unwrap();
    let path = ready.path().to_path_buf();
    std::fs::remove_file(&path).unwrap();
    w.ready = Some(path.clone());
    let task = tokio::spawn({
        let w = w.clone();
        async move {
            w.convert(
                "abort_activity",
                vec![7; 1024 * 1024],
                Duration::from_secs(5),
            )
            .await
        }
    });
    tokio::time::timeout(Duration::from_secs(2), async {
        while !path.exists() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    task.abort();
    w.drain().await;
    assert_eq!(w.probe.waited.load(Ordering::Relaxed), 1);
    assert_eq!(w.probe.stdin.load(Ordering::Relaxed), 1);
    assert_eq!(w.probe.stdout.load(Ordering::Relaxed), 1);
    assert_eq!(w.probe.stderr.load(Ordering::Relaxed), 1);
}
#[tokio::test]
async fn overflow_timeout_rejects_before_spawning() {
    let w = workers();
    assert!(w.convert("ok", vec![], Duration::MAX).await.is_err());
    assert_eq!(w.probe.waited.load(Ordering::Relaxed), 0);
    assert_eq!(w.probe.stdin.load(Ordering::Relaxed), 0);
    assert_eq!(w.probe.stdout.load(Ordering::Relaxed), 0);
    assert_eq!(w.probe.stderr.load(Ordering::Relaxed), 0);
}

#[test]
fn managed_wall_time_is_capped_independently_of_route_deadline() {
    assert_eq!(
        managed_timeout(Duration::from_secs(1), Duration::from_secs(180)),
        Duration::from_secs(1)
    );
    assert_eq!(
        managed_timeout(Duration::from_secs(24 * 60 * 60), Duration::from_secs(180)),
        Duration::from_secs(180)
    );
}

#[cfg(unix)]
#[tokio::test]
async fn timeout_kills_the_helper_process_group() {
    let mut w = workers();
    let ready = tempfile::NamedTempFile::new().unwrap();
    let path = ready.path().to_path_buf();
    std::fs::remove_file(&path).unwrap();
    w.ready = Some(path.clone());
    let conversion = tokio::spawn({
        let w = w.clone();
        async move {
            w.convert("group_hang", vec![], Duration::from_secs(1))
                .await
        }
    });
    let pid = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(pid) = std::fs::read_to_string(&path)
                && let Ok(pid) = pid.trim().parse::<libc::pid_t>()
            {
                break pid;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(conversion.await.unwrap().is_err());
    let gone = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            // SAFETY: `pid` was reported by the disposable test child.
            if unsafe { libc::kill(pid, 0) } == -1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    if gone.is_err() {
        // SAFETY: prevent a failed assertion from leaking the disposable child.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
    assert!(gone.is_ok(), "process-group descendant survived cleanup");
}
