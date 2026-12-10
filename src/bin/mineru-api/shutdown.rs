use std::future::{Future, pending};
use std::io::Read;

async fn ctrl_c_shutdown() {
    if tokio::signal::ctrl_c().await.is_err() {
        pending::<()>().await;
    }
}

#[cfg(unix)]
async fn sigterm_shutdown() {
    let Ok(mut signal) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    else {
        pending::<()>().await;
        return;
    };
    if signal.recv().await.is_none() {
        pending::<()>().await;
    }
}

async fn process_shutdown() {
    #[cfg(unix)]
    tokio::select! {
        () = ctrl_c_shutdown() => (),
        () = sigterm_shutdown() => (),
    }
    #[cfg(not(unix))]
    ctrl_c_shutdown().await;
}

fn read_until_eof_or_error(reader: &mut impl Read) {
    let mut bytes = [0; 1024];
    while reader.read(&mut bytes).is_ok_and(|count| count != 0) {}
}

fn stdin_watcher(enabled: bool) -> Option<tokio::sync::oneshot::Receiver<()>> {
    enabled.then(|| {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let _ = std::thread::Builder::new().spawn(move || {
            let mut stdin = std::io::stdin().lock();
            read_until_eof_or_error(&mut stdin);
            let _ = sender.send(());
        });
        receiver
    })
}

async fn stdin_shutdown(receiver: tokio::sync::oneshot::Receiver<()>) {
    if receiver.await.is_err() {
        pending::<()>().await;
    }
}

pub(super) fn shutdown(enabled: bool) -> impl Future<Output = ()> {
    let stdin = stdin_watcher(enabled);
    async move {
        tokio::select! {
            () = process_shutdown() => (),
            () = async { match stdin { Some(receiver) => stdin_shutdown(receiver).await, None => pending::<()>().await } } => (),
        }
    }
}
