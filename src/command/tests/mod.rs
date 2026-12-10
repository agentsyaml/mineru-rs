mod cli;
mod rejection;
mod runtime;

use super::runner::WarningCollector;
use super::*;
use std::{
    ffi::OsString,
    future::Future,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering as AtomicOrdering},
    },
    time::Duration,
};

#[test]
fn run_clock_renders_indicatif_style_elapsed() {
    assert_eq!(RunClock::render(Duration::from_secs(0)), "00:00:00");
    assert_eq!(RunClock::render(Duration::from_secs(5)), "00:00:05");
    assert_eq!(RunClock::render(Duration::from_secs(65)), "00:01:05");
    assert_eq!(RunClock::render(Duration::from_secs(3661)), "01:01:01");
    assert_eq!(
        RunClock::render(Duration::from_secs(24 * 3600 + 61)),
        "1d 00:01:01"
    );
    let stamp = RunClock::start().stamp();
    assert!(stamp.starts_with("[+") && stamp.ends_with(']'));
    assert!(!stamp.contains('\x1b'));
}

#[test]
fn run_error_sanitizes_secrets_controls_and_length_at_creation() {
    let error = RunError::new(format!(
        "invalid option: Bearer super-secret\n\t\0{}",
        "x".repeat(FAILURE_CAP * 2)
    ));
    let message = error.to_string();
    assert!(message.starts_with("invalid option: Bearer [REDACTED]"));
    assert!(!message.contains("super-secret"));
    assert!(!message.chars().any(char::is_control));
    assert!(message.contains("\\n\\t\\0"));
    assert!(message.len() <= FAILURE_CAP);
    assert!(message.ends_with(" [truncated]"));
}

fn assert_send_future<F, T>(_: F)
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
}

#[test]
fn binding_entry_futures_are_send_and_static() {
    let helper = std::env::current_dir().unwrap().join("unused-helper");
    let context = RunContext::with_office_executable(helper).unwrap();
    assert_send_future(run_with_context(
        RunOptions::new("unused-input", "unused-output"),
        context.clone(),
    ));
    assert_send_future(run_cli(Vec::new(), context));
}

#[test]
fn context_requires_and_uses_absolute_helper() {
    assert!(RunContext::with_office_executable("relative".into()).is_err());
    let path = std::env::current_dir().unwrap().join("helper");
    let context = RunContext::with_office_executable(path.clone()).unwrap();
    assert_eq!(context.office_workers().executable(), &path);
}

#[test]
fn environment_snapshot_is_frozen() {
    for mode in ["present", "absent"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "command::tests::environment_snapshot_child",
                "--nocapture",
            ])
            .env("MINERU_ENV_SNAPSHOT_CHILD", mode)
            .env_remove("MINERU_VL_API_KEY")
            .env_remove("MINERU_VLM_END_TOKEN")
            .envs(
                (mode == "present")
                    .then_some([
                        ("MINERU_VL_API_KEY", "snapshot-key"),
                        ("MINERU_VLM_END_TOKEN", "snapshot-end"),
                    ])
                    .into_iter()
                    .flatten(),
            )
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let invalid = OsString::from_vec(vec![0xff]);
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "command::tests::environment_snapshot_child",
                "--nocapture",
            ])
            .env("MINERU_ENV_SNAPSHOT_CHILD", "non-utf8")
            .env("MINERU_VL_API_KEY", &invalid)
            .env("MINERU_VLM_END_TOKEN", &invalid)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn environment_snapshot_child() {
    let Ok(mode) = std::env::var("MINERU_ENV_SNAPSHOT_CHILD") else {
        return;
    };
    let original_key = std::env::var_os("MINERU_VL_API_KEY");
    let original_end = std::env::var_os("MINERU_VLM_END_TOKEN");
    let context =
        RunContext::with_office_executable(std::env::current_dir().unwrap().join("unused-helper"))
            .unwrap();
    // SAFETY: this test only mutates env in an exact-filtered child test process.
    unsafe {
        std::env::set_var("MINERU_VL_API_KEY", "late-key");
        if mode == "present" {
            std::env::remove_var("MINERU_VLM_END_TOKEN");
        } else {
            std::env::set_var("MINERU_VLM_END_TOKEN", "late-end");
        }
    }
    // The snapshot is read before the late mutation, so the frozen values still surface.
    match mode.as_str() {
        "present" => {
            assert_eq!(
                context.environment.string("MINERU_VL_API_KEY").as_deref(),
                Some("snapshot-key")
            );
            assert_eq!(
                context
                    .environment
                    .string("MINERU_VLM_END_TOKEN")
                    .as_deref(),
                Some("snapshot-end")
            );
        }
        "absent" | "non-utf8" => {
            assert_eq!(context.environment.string("MINERU_VL_API_KEY"), None);
            assert_eq!(context.environment.string("MINERU_VLM_END_TOKEN"), None);
        }
        _ => panic!("unknown child mode"),
    }
    // SAFETY: restore the child process environment before the test exits.
    unsafe {
        match original_key {
            Some(value) => std::env::set_var("MINERU_VL_API_KEY", value),
            None => std::env::remove_var("MINERU_VL_API_KEY"),
        }
        match original_end {
            Some(value) => std::env::set_var("MINERU_VLM_END_TOKEN", value),
            None => std::env::remove_var("MINERU_VLM_END_TOKEN"),
        }
    }
}

#[test]
fn remote_encoded_limit_is_rejected_in_a_scrubbed_process() {
    for mode in ["flag", "environment"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "command::tests::remote_encoded_limit_child",
                "--nocapture",
            ])
            .env("MINERU_REMOTE_ENCODED_CHILD", mode)
            .env_remove("MINERU_MAX_INPUT_BYTES")
            .env_remove("MINERU_MAX_OUTPUT_BYTES")
            .env_remove("MINERU_MAX_ENCODED_DOCUMENT_BYTES")
            .envs(
                (mode == "environment")
                    .then_some([("MINERU_MAX_ENCODED_DOCUMENT_BYTES", "malformed")])
                    .into_iter()
                    .flatten(),
            )
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let messages = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            messages.contains("cannot configure a remote server"),
            "{messages}"
        );
    }
}

#[tokio::test]
async fn remote_encoded_limit_child() {
    let Ok(mode) = std::env::var("MINERU_REMOTE_ENCODED_CHILD") else {
        return;
    };
    let context =
        RunContext::with_office_executable(std::env::current_dir().unwrap().join("unused-helper"))
            .unwrap();
    let mut args = vec![
        "-p".into(),
        "missing.pdf".into(),
        "-o".into(),
        "output".into(),
        "--api-url".into(),
        "http://127.0.0.1:1".into(),
    ];
    if mode == "flag" {
        args.extend(["--max-encoded-document-bytes".into(), "8".into()]);
    }
    assert_eq!(run_cli(args, context).await, 1);
}

#[test]
fn warnings_are_bounded_and_sanitized() {
    let mut collector = WarningCollector::default();
    for index in 0..=WARNING_CAP {
        collector.push(
            "api",
            &format!("{index} Bearer secret https://example.test/a\n"),
        );
    }
    assert_eq!(collector.warnings.len(), WARNING_CAP + 1);
    assert_eq!(collector.warnings.last().unwrap(), "warnings truncated");
    assert!(!collector.warnings.join(" ").contains("secret"));
    assert!(!collector.warnings.join(" ").contains("example.test"));
    assert!(
        collector
            .warnings
            .iter()
            .all(|warning| warning.len() <= TEXT_CAP)
    );
}

#[test]
fn high_level_api_captures_no_stderr() {
    for mode in ["static", "warning"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "command::tests::high_level_stderr_child",
                "--nocapture",
            ])
            .env("MINERU_STDERR_CHILD", mode)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stderr, b"", "mode={mode}");
    }
}

#[tokio::test]
async fn high_level_stderr_child() {
    let Ok(mode) = std::env::var("MINERU_STDERR_CHILD") else {
        return;
    };
    let mut context =
        RunContext::with_office_executable(std::env::current_dir().unwrap().join("unused-helper"))
            .unwrap();
    let warnings = Arc::new(AtomicUsize::new(0));
    if mode == "warning" {
        let warnings = Arc::clone(&warnings);
        context.warnings = Some(Arc::new(move |_, _| {
            warnings.fetch_add(1, AtomicOrdering::Relaxed);
        }));
    }
    let missing = tempfile::tempdir().unwrap().path().join("missing.pdf");
    let mut options = RunOptions::new(missing, "output");
    if mode == "static" {
        options.client_side_output_generation = true;
        options.api_url = Some("http://127.0.0.1:1".into());
        assert_eq!(
            run_with_context(options, context)
                .await
                .unwrap_err()
                .to_string(),
            "client-side output generation is unsupported"
        );
    } else {
        options.method = "txt".into();
        assert!(run_with_context(options, context).await.is_err());
        assert_eq!(warnings.load(AtomicOrdering::Relaxed), 1);
    }
}
