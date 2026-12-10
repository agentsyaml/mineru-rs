use std::{sync::Arc, time::Duration};

use crate::{TaskWorkLease, VlmError, vlm_http::worker::json_worker};

#[tokio::test]
async fn timed_out_json_worker_holds_task_lease_until_it_exits() {
    let gate = Arc::new(tokio::sync::Semaphore::new(1));
    let permit = gate.clone().acquire_owned().await.unwrap();
    let root = TaskWorkLease::from_permit(permit);
    let worker_lease = root.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let deadline = tokio::time::Instant::now() + Duration::from_millis(20);
    let task = tokio::spawn(async move {
        json_worker(Some(deadline), "chat", &worker_lease, move || {
            let _ = started_tx.send(());
            release_rx.recv().unwrap();
            Ok(())
        })
        .await
    });
    started_rx.await.unwrap();
    assert!(matches!(
        task.await.unwrap(),
        Err(VlmError::Timeout { operation: "chat" })
    ));
    drop(root);
    assert!(gate.clone().try_acquire_owned().is_err());
    release_tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if gate.clone().try_acquire_owned().is_ok() {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}
