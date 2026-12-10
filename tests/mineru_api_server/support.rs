use std::{
    collections::VecDeque,
    io::Read,
    net::TcpListener,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Mutex as TokioMutex;

pub(crate) static SERIAL: OnceLock<TokioMutex<()>> = OnceLock::new();
const DIAGNOSTIC_CAP: usize = 16 * 1024;
pub(crate) struct Server {
    pub(crate) child: Child,
    stdin: Option<ChildStdin>,
    stderr: Arc<Mutex<VecDeque<u8>>>,
    reader: Option<thread::JoinHandle<()>>,
    pub(crate) cwd: TempDir,
}
impl Server {
    pub(crate) fn diagnostics(&self) -> String {
        String::from_utf8_lossy(
            &self
                .stderr
                .lock()
                .unwrap()
                .iter()
                .copied()
                .collect::<Vec<_>>(),
        )
        .into_owned()
    }
    pub(crate) fn close_stdin(&mut self) {
        self.stdin.take();
    }
    fn finish_reader(&mut self) {
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
    pub(crate) async fn exit(&mut self, limit: Duration) -> std::process::ExitStatus {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                self.finish_reader();
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "server did not exit: {}",
                self.diagnostics()
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }
    pub(crate) async fn alive_after(&mut self, duration: Duration) {
        tokio::time::sleep(duration).await;
        assert!(
            self.child.try_wait().unwrap().is_none(),
            "server exited early: {}",
            self.diagnostics()
        );
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.close_stdin();
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        self.finish_reader();
    }
}
pub(crate) fn scrub(command: &mut Command) {
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("MINERU_API_") {
            command.env_remove(key);
        }
    }
    for key in [
        "MINERU_PROCESSING_WINDOW_SIZE",
        "MINERU_PDF_RENDER_THREADS",
        "MINERU_PDF_RENDER_TIMEOUT",
        "MINERU_FORMULA_ENABLE",
        "MINERU_TABLE_ENABLE",
        "MINERU_VL_SERVER",
        "MINERU_VL_MODEL_NAME",
        "MINERU_VL_API_KEY",
        "MINERU_VL_DEBUG_ENABLE",
        "MINERU_VLM_END_TOKEN",
        "MINERU_LOG_LEVEL",
    ] {
        command.env_remove(key);
    }
}
pub(crate) fn run_help() -> (std::process::ExitStatus, Vec<u8>, Vec<u8>) {
    struct HelpOwner {
        child: Child,
        stdout: Option<thread::JoinHandle<Vec<u8>>>,
        stderr: Option<thread::JoinHandle<Vec<u8>>>,
    }
    impl HelpOwner {
        fn reap(&mut self) {
            if self.child.try_wait().ok().flatten().is_none() {
                let _ = self.child.kill();
            }
            let _ = self.child.wait();
        }
    }
    impl Drop for HelpOwner {
        fn drop(&mut self) {
            self.reap();
            if let Some(reader) = self.stdout.take() {
                let _ = reader.join();
            }
            if let Some(reader) = self.stderr.take() {
                let _ = reader.join();
            }
        }
    }
    let mut command = Command::new(env!("CARGO_BIN_EXE_mineru-api"));
    scrub(&mut command);
    let mut owner = HelpOwner {
        child: command
            .arg("--help")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
        stdout: None,
        stderr: None,
    };
    let mut out_pipe = owner.child.stdout.take().unwrap();
    owner.stdout = Some(thread::spawn(move || {
        let mut bytes = Vec::new();
        out_pipe.read_to_end(&mut bytes).unwrap();
        bytes
    }));
    let mut err_pipe = owner.child.stderr.take().unwrap();
    owner.stderr = Some(thread::spawn(move || {
        let mut bytes = Vec::new();
        err_pipe.read_to_end(&mut bytes).unwrap();
        bytes
    }));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match owner.child.try_wait() {
            Ok(Some(status)) => {
                let _ = owner.child.wait();
                let stdout = owner.stdout.take().unwrap().join().unwrap();
                let stderr = owner.stderr.take().unwrap().join().unwrap();
                return (status, stdout, stderr);
            }
            Ok(None) => {}
            Err(error) => {
                owner.reap();
                let diagnostics =
                    String::from_utf8_lossy(&owner.stderr.take().unwrap().join().unwrap())
                        .into_owned();
                let _ = owner.stdout.take().unwrap().join();
                panic!("--help status check failed: {error}: {diagnostics}");
            }
        }
        if Instant::now() >= deadline {
            owner.reap();
            let diagnostics =
                String::from_utf8_lossy(&owner.stderr.take().unwrap().join().unwrap()).into_owned();
            let _ = owner.stdout.take().unwrap().join();
            panic!("--help timed out: {diagnostics}");
        }
        thread::sleep(Duration::from_millis(25));
    }
}
pub(crate) async fn pre_body_policy(port: u16) -> (u16, String) {
    tokio::time::timeout(Duration::from_secs(3), async move {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream
            .write_all(b"POST /tasks HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: multipart/form-data; boundary=test\r\nContent-Length: 1\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.unwrap();
        let response = String::from_utf8(response).unwrap();
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, body.into())
    })
    .await
    .unwrap()
}
pub(crate) fn reserve_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}
pub(crate) async fn health(server: &mut Server, port: u16) {
    let client = reqwest::Client::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(Ok(response)) = tokio::time::timeout(
            Duration::from_secs(1),
            client.get(format!("http://127.0.0.1:{port}/health")).send(),
        )
        .await
        {
            if response.status() == reqwest::StatusCode::OK {
                return;
            }
        }
        if let Some(status) = server.child.try_wait().unwrap() {
            server.finish_reader();
            panic!(
                "server exited before health ({status}): {}",
                server.diagnostics()
            );
        }
        assert!(
            Instant::now() < deadline,
            "health did not become ready: {}",
            server.diagnostics()
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
pub(crate) fn spawn(host: &str, envs: &[(&str, &str)]) -> (Server, u16) {
    let port = reserve_port();
    // Reserve immediately before spawn; the listener is dropped before the child binds.
    let server = Server::start_at(host, port, envs);
    (server, port)
}
impl Server {
    pub(crate) fn start_at(host: &str, port: u16, envs: &[(&str, &str)]) -> Self {
        let cwd = tempfile::tempdir().unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_mineru-api"));
        scrub(&mut command);
        command
            .args(["--host", host, "--port", &port.to_string()])
            .current_dir(cwd.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        for &(key, value) in envs {
            command.env(key, value);
        }
        let mut child = command.spawn().unwrap();
        let stderr = Arc::new(Mutex::new(VecDeque::new()));
        let saved = stderr.clone();
        let mut pipe = child.stderr.take().unwrap();
        let reader = thread::spawn(move || {
            let mut bytes = [0; 4096];
            while let Ok(n) = pipe.read(&mut bytes) {
                if n == 0 {
                    break;
                }
                let mut out = saved.lock().unwrap();
                out.extend(bytes[..n].iter().copied());
                while out.len() > DIAGNOSTIC_CAP {
                    out.pop_front();
                }
            }
        });
        Self {
            stdin: child.stdin.take(),
            child,
            stderr,
            reader: Some(reader),
            cwd,
        }
    }
}
