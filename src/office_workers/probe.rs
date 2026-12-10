use std::sync::atomic::AtomicUsize;

#[derive(Default)]
pub(super) struct TestProbe {
    pub(super) waited: AtomicUsize,
    pub(super) detached: AtomicUsize,
    pub(super) stdin: AtomicUsize,
    pub(super) stdout: AtomicUsize,
    pub(super) stderr: AtomicUsize,
}

pub(super) const INPUT_CAP: usize = 32 * 1024 * 1024;
pub(super) const OUTPUT_CAP: usize = 64 * 1024 * 1024;
pub(super) const STDERR_CAP: usize = 4096;
/// The fake child emits its markdown behind this marker so the owner's test-mode scan can
/// strip the libtest harness preamble ("running 1 test") that precedes any test stdout.
pub(super) const MARKDOWN_FAKE_MARKER: &[u8] = b"\0__markdown_fake__\0";
