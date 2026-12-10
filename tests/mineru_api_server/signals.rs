use crate::support::{SERIAL, health, spawn};
use std::time::Duration;
use tokio::sync::Mutex as TokioMutex;

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}
#[cfg(unix)]
pub(crate) const SIGINT: i32 = 2;
#[cfg(unix)]
pub(crate) const SIGTERM: i32 = 15;
#[cfg(unix)]
pub(crate) fn signal(pid: u32, value: i32) {
    assert_eq!(unsafe { kill(pid as i32, value) }, 0);
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "process-level API server e2e"]
async fn sigint_exits_while_stdin_watcher_is_blocked() {
    let _lock = SERIAL.get_or_init(|| TokioMutex::new(())).lock().await;
    let (mut server, port) = spawn("127.0.0.1", &[("MINERU_API_SHUTDOWN_ON_STDIN_EOF", "1")]);
    health(&mut server, port).await;

    #[cfg(unix)]
    signal(server.child.id(), SIGINT);
    assert!(server.exit(Duration::from_secs(10)).await.success());
}
