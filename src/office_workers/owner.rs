use bytes::Bytes;
use std::{ffi::OsString, path::PathBuf, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command, sync::watch, task::JoinHandle};

use super::bounded::{ReadCapError, managed_timeout, read_stderr_cap, read_stdout_cap, sanitize};
#[cfg(test)]
use super::probe::{MARKDOWN_FAKE_MARKER, TestProbe};
#[cfg(test)]
use super::reap::ReapOutcome;
use super::reap::{CHILD_REAP_GRACE, ReapMode, kill_and_reap};
#[cfg(unix)]
use super::reap::{ProcessGroup, kill_process_group};
use super::types::{ConvertMode, OfficeConvertError};
#[cfg(test)]
use std::sync::{Arc, atomic::Ordering};

pub(super) async fn owner(
    executable: PathBuf,
    prefix: Vec<OsString>,
    format: &'static str,
    input: Bytes,
    timeout: Duration,
    mut cancel: watch::Receiver<bool>,
    limits: crate::command::service::OfficeLimits,
    ooxml: crate::command::service::OoxmlLimits,
    mode: ConvertMode,
    #[cfg(test)] probe: Arc<TestProbe>,
    #[cfg(test)] ready: Option<PathBuf>,
) -> Result<(Vec<u8>, Option<String>), OfficeConvertError> {
    let now = tokio::time::Instant::now();
    let route_deadline = now
        .checked_add(timeout)
        .ok_or_else(|| OfficeConvertError::Failed("invalid timeout".into()))?;
    let deadline = route_deadline.min(now + managed_timeout(timeout, limits.wall));
    let mut command = Command::new(executable);
    #[cfg(test)]
    let fake_child = !prefix.is_empty();
    command.args(prefix);
    // The resolved parent policy is written into the explicit child environment; the helper
    // reads it exactly once at startup and never re-reads a drifting process environment.
    limits.apply_to_child_env(&mut command);
    ooxml.apply_to_child_env(&mut command);
    command.env(
        "MINERU_OFFICE_CONVERT_MODE",
        match mode {
            ConvertMode::Pdf => "pdf",
            ConvertMode::LegacyPdf => "legacy-pdf",
            ConvertMode::Markdown => "markdown",
            ConvertMode::NativePdf { .. } => "native-pdf",
        },
    );
    #[cfg(test)]
    if fake_child {
        command.env("MINERU_OFFICE_FAKE_MODE", format);
        if let Some(path) = ready {
            command.env("MINERU_OFFICE_FAKE_READY", path);
        }
    }
    #[cfg(test)]
    if !fake_child {
        command.arg(format);
    }
    #[cfg(not(test))]
    command.arg(format);
    if let ConvertMode::NativePdf {
        max_pages,
        max_output_bytes,
    } = mode
    {
        command.args([max_pages.to_string(), max_output_bytes.to_string()]);
    }
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    // Linux-only: die with the parent if it is SIGKILLed, so a killed parent never strands the
    // helper as an orphan. macOS has no equivalent mechanism; on Windows the job object
    // KILL_ON_JOB_CLOSE already covers this. Note PDEATHSIG only signals the direct child, not
    // the helper's own grandchildren (e.g. soffice).
    #[cfg(target_os = "linux")]
    {
        let parent_pid = std::process::id();
        // SAFETY: PR_SET_PDEATHSIG is a single async-signal-safe prctl before exec; the parent
        // pid captured above identifies the parent this process will die with.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // The parent may have died between fork() and prctl(), in which case
                // PDEATHSIG was never armed; exiting here avoids orphaning the helper.
                if libc::getppid() != parent_pid as libc::pid_t {
                    libc::_exit(1);
                }
                Ok(())
            });
        }
    }
    #[cfg(test)]
    command.env("MINERU_OFFICE_FAKE_CHILD", "1");
    let mut child = command
        .spawn()
        .map_err(|_| OfficeConvertError::Unavailable)?;
    let process_group = child.id();
    #[cfg(unix)]
    let mut process_group_guard = ProcessGroup(process_group);
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (mut stdin, mut stdout, mut stderr) = match (stdin, stdout, stderr) {
        (Some(stdin), Some(stdout), Some(stderr)) => (stdin, stdout, stderr),
        (stdin, stdout, stderr) => {
            drop(stdin);
            drop(stdout);
            drop(stderr);
            let _reap = kill_and_reap(child, process_group, false, ReapMode::Normal).await;
            #[cfg(test)]
            match _reap {
                ReapOutcome::Reaped => {
                    probe.waited.fetch_add(1, Ordering::Relaxed);
                }
                ReapOutcome::Detached => {
                    probe.detached.fetch_add(1, Ordering::Relaxed);
                }
                ReapOutcome::AlreadyReaped => {}
            }
            return Err(OfficeConvertError::Failed("pipe unavailable".into()));
        }
    };
    let mut write: Option<JoinHandle<Result<(), ()>>> = Some(tokio::spawn(async move {
        stdin.write_all(&input).await.map_err(|_| ())?;
        stdin.shutdown().await.map_err(|_| ())
    }));
    let output_cap = match mode {
        ConvertMode::NativePdf {
            max_output_bytes, ..
        } => max_output_bytes,
        ConvertMode::Pdf | ConvertMode::LegacyPdf | ConvertMode::Markdown => limits.output_bytes,
    };
    let stderr_cap = limits.stderr_bytes;
    let mut out = Some(tokio::spawn(async move {
        #[cfg(test)]
        if matches!(format, "pipe_failure" | "reap_wait_error") {
            return Err(ReadCapError::Io);
        }
        let result = read_stdout_cap(&mut stdout, output_cap).await;
        #[cfg(test)]
        match format {
            "child_exit_pipe_hang" => std::future::pending().await,
            "normal_completion_delayed_pipe" => {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            _ => {}
        }
        result
    }));
    let mut err = Some(tokio::spawn(async move {
        let result = read_stderr_cap(&mut stderr, stderr_cap).await;
        #[cfg(test)]
        if format == "child_failure_stderr_hang" {
            std::future::pending().await
        }
        result
    }));
    let mut status = None;
    let mut child_reaped = false;
    let mut output = None;
    let mut diagnostic = None;
    let mut failure = None;
    let mut child_failed = false;

    loop {
        tokio::select! {
            result = child.wait(), if status.is_none() => {
                #[cfg(test)] probe.waited.fetch_add(1, Ordering::Relaxed);
                match result {
                    Ok(value) => {
                        child_reaped = true;
                        status = Some(value);
                    }
                    Err(_) => {
                        failure = Some("child failed");
                    }
                }
            },
            result = async { write.as_mut().expect("guarded writer").await }, if write.is_some() => {
                write = None;
                #[cfg(test)] probe.stdin.fetch_add(1, Ordering::Relaxed);
                if !matches!(result, Ok(Ok(()))) {
                    failure = Some("pipe failure");
                }
            },
            result = async { out.as_mut().expect("guarded stdout reader").await }, if out.is_some() => {
                out = None;
                #[cfg(test)] probe.stdout.fetch_add(1, Ordering::Relaxed);
                match result {
                    Ok(Ok(value)) => output = Some(value),
                    Ok(Err(ReadCapError::TooLarge)) => failure = Some("output too large"),
                    _ => failure = Some("pipe failure"),
                }
            },
            result = async { err.as_mut().expect("guarded stderr reader").await }, if err.is_some() => {
                err = None;
                #[cfg(test)] probe.stderr.fetch_add(1, Ordering::Relaxed);
                match result {
                    Ok(Ok(value)) => diagnostic = Some(value.bytes),
                    _ => failure = Some("pipe failure"),
                }
            },
            _ = cancel.changed() => failure = Some("cancelled"),
            _ = tokio::time::sleep_until(deadline) => failure = Some("timed out"),
        }
        if status.as_ref().is_some_and(|value| !value.success()) {
            child_failed = true;
            failure = Some("child failed");
        }
        if failure.is_some()
            || (status.is_some() && write.is_none() && out.is_none() && err.is_none())
        {
            break;
        }
    }

    if child_failed {
        if let Some(task) = write.take() {
            task.abort();
            #[cfg(test)]
            probe.stdin.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(task) = out.take() {
            task.abort();
            #[cfg(test)]
            probe.stdout.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(reader) = err.as_mut() {
            let diagnostic_deadline = deadline.min(tokio::time::Instant::now() + CHILD_REAP_GRACE);
            tokio::select! {
                result = reader => {
                    err = None;
                    #[cfg(test)] probe.stderr.fetch_add(1, Ordering::Relaxed);
                    if let Ok(Ok(value)) = result {
                        diagnostic = Some(value.bytes);
                    }
                },
                _ = cancel.changed() => {},
                _ = tokio::time::sleep_until(diagnostic_deadline) => {},
            }
        }
    }

    if let Some(message) = failure {
        if let Some(task) = write.take() {
            task.abort();
            #[cfg(test)]
            probe.stdin.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(task) = out.take() {
            task.abort();
            #[cfg(test)]
            probe.stdout.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(task) = err.take() {
            task.abort();
            #[cfg(test)]
            probe.stderr.fetch_add(1, Ordering::Relaxed);
        }
        #[cfg(test)]
        let reap_mode = match format {
            "reap_timeout" => ReapMode::Timeout,
            "reap_wait_error" => ReapMode::WaitError,
            _ => ReapMode::Normal,
        };
        #[cfg(not(test))]
        let reap_mode = ReapMode::Normal;
        let _reap = kill_and_reap(child, process_group, child_reaped, reap_mode).await;
        #[cfg(test)]
        match _reap {
            ReapOutcome::Reaped => {
                probe.waited.fetch_add(1, Ordering::Relaxed);
            }
            ReapOutcome::Detached => {
                probe.detached.fetch_add(1, Ordering::Relaxed);
            }
            ReapOutcome::AlreadyReaped => {}
        }
        return Err(OfficeConvertError::Failed(if child_failed {
            sanitize(diagnostic.as_deref().unwrap_or_default(), stderr_cap)
        } else {
            message.into()
        }));
    }

    if !status.as_ref().is_some_and(|value| value.success()) {
        return Err(OfficeConvertError::Failed(sanitize(
            diagnostic.as_deref().unwrap_or_default(),
            stderr_cap,
        )));
    }
    #[cfg(unix)]
    {
        // The direct child and every pipe are complete; clear lingering descendants before any
        // PDF validation can delay us, then discard the PGID before it can be reused.
        kill_process_group(process_group);
        process_group_guard.disarm();
    }
    let output = output.unwrap_or_default();
    #[cfg(test)]
    let output = if fake_child {
        match mode {
            ConvertMode::Pdf | ConvertMode::LegacyPdf => output
                .windows(5)
                .position(|window| window == b"%PDF-")
                .map_or(output.clone(), |start| output[start..].to_vec()),
            ConvertMode::Markdown => output
                .windows(MARKDOWN_FAKE_MARKER.len())
                .position(|window| window == MARKDOWN_FAKE_MARKER)
                .map_or(output.clone(), |start| {
                    output[start + MARKDOWN_FAKE_MARKER.len()..].to_vec()
                }),
            ConvertMode::NativePdf { .. } => output
                .windows(MARKDOWN_FAKE_MARKER.len())
                .position(|window| window == MARKDOWN_FAKE_MARKER)
                .map_or(output.clone(), |start| {
                    output[start + MARKDOWN_FAKE_MARKER.len()..].to_vec()
                }),
        }
    } else {
        output
    };
    match mode {
        ConvertMode::Pdf | ConvertMode::LegacyPdf => {
            if !output.starts_with(b"%PDF-") {
                return Err(OfficeConvertError::Failed(sanitize(
                    diagnostic.as_deref().unwrap_or_default(),
                    stderr_cap,
                )));
            }
            let document = lopdf::Document::load_mem(&output)
                .map_err(|_| OfficeConvertError::Failed("invalid PDF output".into()))?;
            if document.is_encrypted() || document.get_pages().is_empty() {
                return Err(OfficeConvertError::Failed("invalid PDF output".into()));
            }
        }
        ConvertMode::Markdown | ConvertMode::NativePdf { .. } => {
            if output.is_empty() || std::str::from_utf8(&output).is_err() {
                return Err(OfficeConvertError::Failed("invalid text output".into()));
            }
        }
    }
    let warning = diagnostic
        .as_deref()
        .filter(|bytes| !bytes.is_empty())
        .map(|bytes| crate::sanitize_event_text(&String::from_utf8_lossy(bytes), stderr_cap));
    Ok((output, warning))
}
